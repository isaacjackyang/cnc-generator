//! Interfaces for AI agents and scripts: parameter files, a report as JSON, and an MCP server over stdio.

use crate::export::What;
#[cfg(test)]
use crate::export::export;
use crate::machine::{Machine, Spec};
use crate::model::{Model, TOLERANCE};
use crate::params::*;
use crate::render::View;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Text of a file or pipe. Windows PowerShell writes redirected output as UTF-16.
fn decode(bytes: &[u8]) -> Result<String, String> {
    let utf16 = |to_u16: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| to_u16([c[0], c[1]])).collect();
        String::from_utf16(&units).map_err(|e| e.to_string())
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|e| e.to_string()),
        _ => String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string()),
    }
}

/// Read a spec from a file path, "-" (stdin) or inline JSON.
pub fn load_spec(arg: &str) -> Result<Spec, String> {
    if arg == "-" {
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut b).map_err(|e| e.to_string())?;
        Spec::parse(&decode(&b)?)
    } else if arg.trim_start().starts_with('{') {
        Spec::parse(arg)
    } else {
        read_spec(Path::new(arg))
    }
}

pub fn read_spec(path: &Path) -> Result<Spec, String> {
    let text = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| decode(&b));
    Spec::parse(&text.map_err(|e| format!("{}: {e}", path.display()))?)
}

pub fn write_spec(s: &Spec, p: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    crate::delivery::save(p, (text + "\n").as_bytes())
}

pub fn schema_of<T: JsonSchema>() -> Value {
    // the defaults of nested objects only repeat what their own definitions say
    let shorten = schemars::transform::RecursiveTransform(|s: &mut schemars::Schema| {
        if s.get("default").is_some_and(|d| d.is_object()) {
            s.remove("default");
        }
    });
    schemars::generate::SchemaSettings::draft2020_12().with_transform(shorten).into_generator().into_root_schema_for::<T>().to_value()
}

fn r(v: f64) -> Value {
    if v.is_finite() { json!((v * 1e4).round() / 1e4 + 0.0) } else { Value::Null }
}

fn list(v: &[f64]) -> Value {
    Value::from(v.iter().map(|x| r(*x)).collect::<Vec<_>>())
}

/// Dimensions, calculation, clashes and parts list.
pub fn report(m: &Machine) -> Value {
    let place = |p: &[f64; 3]| match m {
        Machine::Axis(_) => r(p[0]),
        Machine::Table(_) => list(&p[..2]),
        Machine::Xyz(_) => list(p),
    };
    let clashes: Vec<Value> = m.clashes().iter().map(|c| json!({ "parts": c.parts, "at": list(&[c.at.x, c.at.y, c.at.z]), "carriage_at": place(&c.pos) })).collect();
    let bom: Vec<Value> =
        m.rows().iter().map(|r_| json!({ "kind": r_.source.label_zh(), "name": r_.name, "spec": r_.spec, "material": r_.material.label_zh(), "count": r_.count, "mass_kg": r(r_.mass) })).collect();
    let mut out = match m {
        Machine::Axis(m) => axis_report(m),
        Machine::Table(t) => table_report(t),
        Machine::Xyz(t) => {
            let (d, l) = (&t.dims, &t.loads);
            let mut out = t.table.as_ref().map_or(json!({}), table_report);
            let [x, y, z] = t.bearings();
            out["machine"] = json!({
                "size_mm": list(&d.size),
                "zero_of_room_above_floor_mm": r(d.level),
                "room_below_z_carriage_lowest_and_highest_mm": list(&d.room),
                "lowest_fixed_part_of_z_axis_mm": r(d.base),
                "connecting_plate_mm": r(d.plate),
                "riser_mm": r(d.riser),
                "z_carriage_stands_out_mm": r(d.reach),
                "stand": d.stand.as_ref().map(|k| json!({
                    "profile_mm": list(&k.section),
                    "column_length_mm": r(k.post),
                    "beam_length_mm": r(k.beam),
                    "column_distance_mm": r(k.span),
                    "free_width_mm": r(k.throat),
                    "height_of_beam_above_floor_mm": r(k.height),
                    "frame_of_z": k.frame.as_ref().map(|f| json!({
                        "beam_length_mm": r(f.beam[0]),
                        "upright_length_mm": r(f.upright[0]),
                        "brace_length_mm": f.brace.map(|b| r(b.long())),
                        "lower_edge_above_x_carriage_mm": r(f.under),
                    })),
                    "bending_mm": l.sag.as_ref().map(|s| r(s.total())),
                })),
                "mass_of_z_axis_with_load_kg": r(l.total),
                "blocks_of_x_axis": bearing(x),
                "blocks_of_y_axis": bearing(y),
                "blocks_of_z_axis": bearing(z),
            });
            for (k, name) in [(0, "x_axis"), (1, "y_axis"), (3, "z_axis")] {
                out[name] = t.nth(k).map_or(Value::Null, axis_report);
            }
            out
        }
    };
    let more = json!({
        "checks": m.checks().iter().map(|c| json!({ "name": c.name, "value": c.value, "limit": c.limit, "ok": c.ok })).collect::<Vec<_>>(),
        "failure_ranking": m.failures().iter().map(|w| json!({ "place": w.name, "failure": w.mode, "safety": r(w.safety.min(1e4)), "wanted_safety": w.wanted, "detail": w.detail, "ok": w.ok() })).collect::<Vec<_>>(),
        "recommended_load": m.capacity().iter().map(|c| json!({ "place": c.name, "meaning": c.hint, "now_kg": c.now.map(r), "recommended_kg": c.advised.map(r), "largest_kg": r(c.most), "no_load_failed": c.no_load_failed, "limited_by": c.limit, "note": c.note, "ok": c.ok() })).collect::<Vec<_>>(),
        "mass_kg_without_load": r(m.mass()),
        "warnings": m.warnings(),
        "notes": m.notes(),
        "clashes": clashes,
        "parts": bom,
    });
    if let (Value::Object(out), Value::Object(more)) = (&mut out, more) {
        out.extend(more);
    }
    out
}

fn bearing(b: &crate::tablecalc::Bearing) -> Value {
    json!({ "mass_kg": r(b.mass), "lever_mm": list(&b.lever), "moment_Nm": list(&b.moment), "load_on_one_block_N": r(b.load), "life_km": r(b.life) })
}

fn table_report(t: &crate::table::Table) -> Value {
    let (d, l) = (&t.dims, &t.loads);
    json!({
                "table": {
                    "size_mm": list(&d.size),
                    "face_of_upper_carriage_above_floor_mm": r(d.face),
                    "connecting_plate_mm": r(d.plate),
                    "riser_mm": r(d.riser),
                    "leg_distance_mm": r(d.legs),
                    "link": d.link.as_ref().zip(t.link.as_ref()).map(|(k, c)| if k.kind == Link::Belt {
                        json!({ "kind": k.kind, "belt_teeth": k.belt_teeth, "stock_length": k.stock, "belt_length_mm": r(k.length), "pulley_teeth": k.teeth, "pull_N": r(c.pull), "allowed_pull_N": r(c.pull_allowed), "torque_Nm": r(c.torque), "rpm": r(c.rpm) })
                    } else {
                        json!({ "kind": k.kind, "shaft_diameter_mm": r(k.shaft), "shaft_length_mm": r(k.length), "coupling_mm": list(&k.coupler[..2]), "coupling_torque_Nm": r(k.coupler[2]), "torque_Nm": r(c.torque), "rpm": r(c.rpm), "critical_rpm": r(c.critical_rpm), "lag_mm": r(c.lag) })
                    }),
                    "mass_carried_by_one_x_axis_kg": r(l.carried),
                    "bending_of_y_axis_mm": r(l.bending),
                    "blocks_of_x_axis": bearing(&l.bearings[0]),
                    "blocks_of_y_axis": bearing(&l.bearings[1]),
                },
                "x_axis": axis_report(&t.axes[0]),
                "x2_axis": t.second.as_ref().map(axis_report),
                "y_axis": axis_report(&t.axes[1]),
    })
}

/// Aggregate an input only when every installed cover using it agrees.
fn shared_cover_field<T: PartialEq>(applies: impl Fn(usize) -> bool, get: impl Fn(usize) -> T) -> Option<T> {
    let mut values = (0..2).filter(|&i| applies(i)).map(get);
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

fn axis_report(m: &Model) -> Value {
    let (d, c) = (&m.layout.dims, &m.calc);
    let cover = d.cover.as_ref().map(|k| {
        let spec = &m.spec.cover;
        let kind = if spec.mixed() {
            json!("mixed")
        } else {
            json!(spec.installed_kind(if spec.enabled(0) { 0 } else { 1 }))
        };
        let both = spec.enabled(0) && spec.enabled(1);
        let steel = |i| spec.steel(i);
        let scissors = |i| steel(i) && spec.scissors_at(i);
        let roof = |i| spec.installed_kind(i) == CoverKind::Roof;
        let bellows = |i| spec.installed_kind(i) == CoverKind::Bellows;
        let installed = |i| spec.enabled(i);
        let width_mode = |i| if spec.width_at(i) == 0.0 { "auto" } else { "manual" };
        let height_mode = |i| if spec.height_at(i) == 0.0 { "auto" } else { "manual" };
        let mode = |i| if spec.closed_at(i) > 0.0 { "manual" } else { "auto" };
        let sections_mode = |i| if spec.sections_at(i) > 0 { "manual" } else { "auto" };
        let folds_mode = |i| if spec.folds_at(i) > 0 { "manual" } else { "auto" };
        let depth_mode = |i| if spec.depth_at(i) > 0.0 { "manual" } else { "auto" };
        let end = |i: usize, input: Option<f64>| {
            let enabled = spec.enabled(i);
            let kind = spec.installed_kind(i);
            let mut data = json!({
                "enabled": enabled,
                "kind": kind,
                "count": k.counts[i],
                "count_unit": enabled.then_some(if steel(i) { "section" } else { "fold" }),
                "sections_mode": steel(i).then(|| sections_mode(i)),
                "sections_input": steel(i).then(|| spec.sections_at(i)),
                "folds_mode": bellows(i).then(|| folds_mode(i)),
                "folds_input": bellows(i).then(|| spec.folds_at(i)),
                "closed_mode": enabled.then(|| mode(i)),
                "closed_input_mm": enabled.then(|| r(spec.closed_at(i))),
                "closed_mm": r(k.closed_lengths[i]),
                "extension_input_mm": input.filter(|_| enabled).map(r),
                "extension_mm": r(k.extension[i]),
                "extra_mm": r(k.extra[i]),
                "open_mm": r(k.openings[i]),
                "width_mode": enabled.then(|| width_mode(i)),
                "width_input_mm": enabled.then(|| spec.width_at(i)),
                "width_mm": r(k.widths[i]),
                "height_mode": enabled.then(|| height_mode(i)),
                "height_input_mm": enabled.then(|| spec.height_at(i)),
                "height_mm": r(k.heights[i]),
                "side_clearance_mm": enabled.then(|| spec.side_clearance_at(i)),
                "top_clearance_mm": enabled.then(|| spec.top_clearance_at(i)),
                "bottom_clearance_mm": enabled.then(|| spec.bottom_clearance_at(i)),
                "thickness_mm": steel(i).then(|| spec.thickness_at(i)),
                "overlap_mm": steel(i).then(|| spec.overlap_at(i)),
                "section_clearance_mm": steel(i).then(|| spec.section_clearance_at(i)),
                "scissors": steel(i).then(|| spec.scissors_at(i)),
                "scissors_link_mm": scissors(i).then(|| r(k.scissors_length[i])),
                "rise_mm": roof(i).then(|| spec.rise_at(i)),
                "pitch_mm": bellows(i).then(|| spec.pitch_at(i)),
                "packed_pitch_mm": spec.uses_packed_pitch(i).then(|| spec.packed_pitch_at(i)),
                "skin_mm": bellows(i).then(|| spec.skin_at(i)),
                "depth_mode": bellows(i).then(|| depth_mode(i)),
                "depth_input_mm": bellows(i).then(|| spec.depth_at(i)),
                "depth_mm": bellows(i).then(|| spec.resolved_depth(i)),
            });
            if enabled {
                let connection = |j: usize, target: &str| {
                    let holes: Vec<_> = crate::book::COVER_HOLE_IDS.into_iter().zip(&k.mounts[i][j]).filter_map(|(id, hole)| {
                        let b = hole.as_ref()?;
                        Some(json!({
                            "id": id,
                            "thread": format!("M{}", b.diameter),
                            "clearance_diameter_mm": r(b.clearance),
                            "tap_drill_depth_mm": r(b.depth),
                            "through": b.through,
                            "screw_length_mm": r(b.length),
                            "entry_xyz_mm": list(&[b.at.x, b.at.y, b.at.z]),
                            "drill_direction": list(&[b.dir.x, b.dir.y, b.dir.z]),
                        }))
                    }).collect();
                    json!({ "target": target, "holes": holes })
                };
                data["mounts"] = json!({
                    "frame": "axis_at_midstroke",
                    "fixed": connection(0, if k.extension[i] > 0.0 { "extension_arm" } else { "end_plate" }),
                    "carriage": connection(1, "carriage_plate"),
                });
            }
            data
        };
        json!({
            "kind": kind,
            "sides": spec.active_sides(),
            "economy": spec.economy,
            "extension_mm": (both && k.extension[0] == k.extension[1]).then(|| r(k.extension[0])),
            "tail": end(0, spec.extension_tail),
            "motor": end(1, spec.extension_motor),
            "count_per_side": (both && !spec.mixed() && k.counts[0] == k.counts[1]).then_some(k.count),
            "max_count": k.count,
            "sections_mode": shared_cover_field(steel, sections_mode),
            "sections_input": shared_cover_field(steel, |i| spec.sections_at(i)),
            "folds_mode": shared_cover_field(bellows, folds_mode),
            "folds_input": shared_cover_field(bellows, |i| spec.folds_at(i)),
            "closed_mode": (both && mode(0) == mode(1)).then(|| mode(0)),
            "closed_input_mm": (both && spec.closed_at(0) == spec.closed_at(1)).then(|| r(spec.closed_at(0))),
            "closed_mm": r(k.closed),
            "open_mm": r(k.open),
            "width_mode": shared_cover_field(installed, width_mode),
            "width_input_mm": shared_cover_field(installed, |i| spec.width_at(i)),
            "width_mm": r(k.width),
            "height_mode": shared_cover_field(installed, height_mode),
            "height_input_mm": shared_cover_field(installed, |i| spec.height_at(i)),
            "height_mm": r(k.height),
            "side_clearance_mm": shared_cover_field(installed, |i| spec.side_clearance_at(i)),
            "top_clearance_mm": shared_cover_field(installed, |i| spec.top_clearance_at(i)),
            "bottom_clearance_mm": shared_cover_field(installed, |i| spec.bottom_clearance_at(i)),
            "thickness_mm": shared_cover_field(steel, |i| spec.thickness_at(i)),
            "overlap_mm": shared_cover_field(steel, |i| spec.overlap_at(i)),
            "section_clearance_mm": shared_cover_field(steel, |i| spec.section_clearance_at(i)),
            "scissors": shared_cover_field(steel, |i| spec.scissors_at(i)),
            "scissors_link_mm": shared_cover_field(scissors, |i| k.scissors_length[i]).map(r),
            "rise_mm": shared_cover_field(roof, |i| spec.rise_at(i)),
            "pitch_mm": shared_cover_field(bellows, |i| spec.pitch_at(i)),
            "packed_pitch_mm": shared_cover_field(|i| spec.uses_packed_pitch(i), |i| spec.packed_pitch_at(i)),
            "skin_mm": shared_cover_field(bellows, |i| spec.skin_at(i)),
            "depth_mode": shared_cover_field(bellows, depth_mode),
            "depth_input_mm": shared_cover_field(bellows, |i| spec.depth_at(i)),
            "depth_mm": shared_cover_field(bellows, |i| spec.resolved_depth(i)),
        })
    });
    let mut out = json!({
        "engineering": crate::engineering::report(m),
        "machining": &m.spec.machining,
        "guide": {
            "sbr_support_mm": (m.spec.guide.active_mount()==Some(ShaftMount::Supported)).then(||{
                let s=m.spec.guide.sbr_support();
                json!({"width":s.b,"hole_spacing":s.c,"hole_pitch":s.pitch})
            }),
            "low_load": m.spec.low_load(),
            "split": m.spec.split_guide(),
            "count": m.spec.guide_count(),
            "blocks_total": m.spec.block_count(),
        },
        "cover": cover,
        "travel_mode": m.spec.travel_mode,
        "size_mm": {
            // These lengths are also inputs when switching travel modes. Rounding
            // a fractional stack here can push the other cover over a section boundary.
            "travel_input": m.spec.travel,
            "travel": d.usable_travel,
            "usable_travel": d.usable_travel,
            "mechanical_travel": d.mechanical_travel,
            "travel_center": r(d.travel_center),
            "end_allowance_per_side": r(m.spec.room()),
            "cover_extra": r(d.cover_extra),
            "base": list(&[d.base_length, d.base_width, d.base_height]),
            "carriage": list(&d.carriage),
            "top_of_carriage_above_floor": r(d.base_height + d.carriage_z + d.carriage[2]),
            "guide_spacing": (!m.spec.low_load()).then(|| r(d.spacing)),
            "guide_to_screw": m.spec.low_load().then(|| r(d.spacing)),
            "screw_center_y": (m.spec.drive.kind == DriveKind::Screw).then(|| r(d.screw_y)),
            "end_plate_thickness": r(d.end_thickness),
        },
        "drive": {
            "ratio": r(d.ratio),
            "offset_teeth_motor_driven": d.offset_teeth,
            "offset_shaft_distance_mm": r(d.offset_distance),
            "motor_mount": (d.coupler[0] > 0.0).then_some(m.spec.motor.mount),
            "motor_bracket_mm": d.bracket,
            "mount_bolt_length_mm": (d.mount_bolt > 0.0).then(|| r(d.mount_bolt)),
            "coupler_diameter_length_mm": list(&d.coupler[..2]),
            "coupler_rated_torque_Nm": r(d.coupler[2]),
            "belt_length_mm": r(d.belt_length),
            "rack": d.rack.as_ref().map(|k| {
                let one = crate::catalog::rack_of(&m.spec.drive);
                json!({
                    "pieces": k.bars,
                    "length_mm": r(k.length),
                    "pinion": k.pinion,
                    "pinion_teeth": k.teeth,
                    "pinion_pitch_radius_mm": r(k.radius),
                    "module_mm": k.module,
                    "teeth": k.tooth,
                    "helix_deg": r(k.helix),
                    "backlash_mm": list(&one.backlash),
                    "made_to_order": one.custom,
                    "allowed_force_N": {"rack_bending": r(c.rack_limits[0]), "rack_surface": r(c.rack_limits[1]), "pinion_bending": r(c.rack_limits[2]), "pinion_surface": r(c.rack_limits[3])},
                    "radial_load_on_motor_shaft_N": r(c.shaft_load),
                    "axial_load_on_motor_shaft_N": r(c.shaft_push),
                })
            }),
        },
        "calculation": {
            "travel_per_motor_turn_mm": r(c.per_turn),
            "steps_per_mm_at_16_microsteps": r(c.steps_per_mm),
            "motor_rpm": r(c.motor_rpm),
            "critical_screw_rpm": r(c.critical_rpm),
            "moving_mass_kg": r(c.moving_mass),
            "force_N": r(c.force),
            "torque_needed_Nm": r(c.torque),
            "torque_available_Nm": r(c.torque_available),
            "safety_factor": r(c.safety()),
            "motor_can_only_be_estimated": c.estimated,
            "torque_steady_Nm": r(c.torque_steady),
            "torque_rms_Nm": r(c.torque_rms),
            "torque_lasting_of_servo_Nm": r(c.torque_lasting),
            "inertia_ratio_load_to_rotor": r(c.inertia_ratio()),
            "buckling_load_of_screw_N": r(c.buckling),
            "life_of_guides_km": r(c.block_life),
            "life_of_ball_screw_km": r(c.screw_life),
            "pressure_in_sliding_nut_N_mm2": r(c.thread_pressure),
            "shaft_deflection_mm": r(c.deflection),
            "thrust_of_motor_N": r(c.thrust_motor),
            "thrust_allowed_by_drive_N": r(c.thrust_drive),
            "weakest_part_of_drive": c.thrust_part,
            "thrust_left_for_work_N": r(c.thrust_free),
            "screw_stretch_mm": r(c.screw_stretch),
            "screw_twist_lag_mm": r(c.screw_twist),
            "screw_stiffness_N_per_um": r(c.screw_stiffness),
            "time_for_travel_s": r(c.travel_time),
        },
    });
    let s = &m.spec;
    let shoulder = |kind: DatumKind, side: DatumSide, count: u32, height: f64| {
        let direction = match (s.low_load(), side) {
            (true, DatumSide::Inward) => "toward_screw",
            (true, DatumSide::Outward) => "away_from_screw",
            (false, DatumSide::Inward) => "inward",
            (false, DatumSide::Outward) => "outward",
        };
        json!({"kind": kind, "side": side, "count": count, "direction": direction, "height_mm": height})
    };
    let rib = |datum: &mut Value, width: f64, mode: RibMode, resolved: Option<crate::layout::RibDims>| {
        datum["shoulder_width_mm"] = json!(width);
        datum["rib_mode"] = json!(mode);
        if let Some(k) = resolved {
            datum["rib_length_mm"] = r(k.length);
            datum["rib_offset_mm"] = r(0.5 * (k.tail - k.motor));
            datum["rib_tail_mm"] = r(k.tail);
            datum["rib_motor_mm"] = r(k.motor);
        }
    };
    let pins = |datum: &mut Value, diameter: f64, depth: f64, clearance: f64, projection: f64, input: [f64; 2], offsets: &[[f64; 2]]| {
        datum["pin_count"] = json!(2 * offsets.len());
        datum["pin_diameter_mm"] = json!(diameter);
        datum["pin_depth_mm"] = json!(depth);
        datum["pin_clearance_mm"] = json!(clearance);
        datum["pin_hole_depth_mm"] = r(depth + clearance);
        datum["pin_length_mm"] = r(depth + projection);
        datum["pin_tail_input_mm"] = json!(input[0]);
        datum["pin_motor_input_mm"] = json!(input[1]);
        // Each pair is [tail, motor], in final left-to-right rail order or tail-to-motor block order.
        datum["pin_offsets_mm"] = Value::Array(offsets.iter().map(|pair| list(pair)).collect());
    };
    // Keep the seating planes in size_mm.base[2] and carriage[2], and report the stock separately.
    let [base_stock, carriage_stock] = crate::book::plate_thicknesses(s, d);
    let rise = s.rail_shoulder_height();
    if rise > 0.0 {
        let b = &s.base;
        let mut rail = shoulder(b.shoulder_kind, b.shoulder_side, s.guide_count(), rise);
        match b.shoulder_kind {
            DatumKind::Rib => {
                rib(&mut rail, b.shoulder_width, b.rib.mode, d.rail_rib);
                if s.guide.kind == GuideKind::Rail {
                    rail["shoulder_land_mm"] = json!(b.shoulder_land);
                    rail["shoulder_clearance_mm"] = json!(b.shoulder_clearance);
                    if let Some(height) = crate::book::rail_relief_height(s) {
                        rail["relief_height_mm"] = r(height);
                    }
                }
            }
            DatumKind::Pin => pins(&mut rail, b.pin_diameter, b.pin_depth, b.pin_clearance, rise, [b.pin_tail, b.pin_motor], &d.rail_pin_offsets),
        }
        out["guide"]["rail_shoulder"] = rail;
        out["size_mm"]["base_total_height"] = r(base_stock);
    }
    let contact = s.block_shoulder_height();
    if contact > 0.0 {
        let plate = &s.carriage;
        let mut block = shoulder(plate.shoulder_kind, plate.shoulder_side, 1, contact);
        match plate.shoulder_kind {
            DatumKind::Rib => rib(&mut block, plate.shoulder_width, plate.rib.mode, d.block_rib),
            DatumKind::Pin => pins(&mut block, plate.pin_diameter, plate.pin_depth, plate.pin_clearance, d.block_datum_drop, [plate.pin_tail, plate.pin_motor], &d.block_pin_offsets),
        }
        block["datum_rail"] = json!(s.block_datum_rail());
        block["contact_side"] = json!(s.block_datum_rail().contact_side(plate.shoulder_side));
        block["blocks"] = json!(s.guide.blocks);
        block["drop_mm"] = r(d.block_datum_drop);
        block["spacer_height_mm"] = r((d.block_datum_drop - contact).max(0.0));
        out["guide"]["block_shoulder"] = block;
        out["size_mm"]["carriage_total_thickness"] = r(carriage_stock);
    }
    out
}

pub fn absolute(p: &Path) -> String {
    let s = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string();
    s.trim_start_matches(r"\\?\").to_string()
}

/// Path given by an agent. It may not know the name of the user: `~` stands for the home folder.
fn agent_path(p: &str) -> PathBuf {
    let rest = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\"));
    match (rest, std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => p.into(),
    }
}

fn base64(data: &[u8]) -> String {
    const CODE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { CODE[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExampleArgs {
    /// Which example; the first one if it is missing.
    example: Option<Example>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SpecArgs<S> {
    spec: S,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TableExampleArgs {
    /// Which example; the first one if it is missing.
    example: Option<TableExample>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct XyzExampleArgs {
    /// Which example; the first one if it is missing.
    example: Option<XyzExample>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderArgs<S> {
    spec: S,
    /// Direction to look from; iso if it is missing.
    view: Option<View>,
    /// Position from the left end of usable travel [mm], on X for a multi-axis machine. Defaults to the midpoint.
    position: Option<f64>,
    /// Position of the Y carriage from the front end of its usable travel [mm].
    position_y: Option<f64>,
    /// Height of the Z carriage above the lower end of its usable travel [mm].
    position_z: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs<S> {
    spec: S,
    /// Existing folders receive a separate revision. ~ stands for the home folder.
    folder: String,
    /// Require successful engineering checks and full travel scan before export.
    #[serde(default)]
    strict: bool,
    /// What to write; everything if it is missing.
    what: Option<Vec<What>>,
}

const INSTRUCTIONS: &str = "Generator for CNC linear axes, for tables with two of them and for machines with three. Workflow for one axis: 1) axis_example returns a valid spec. Change what the user wants: base.kind plate/extrusion, \
travel_mode usable (default) sets travel to the working stroke (20–3000 mm). Use travel_mode mechanical to fix the distance between the inner faces of the end plates minus the carriage length (travel 20–10000 mm). \
Mechanical travel equals usable travel plus both end allowances and any extra cover space inside the end plates. In mechanical mode those allowances reduce usable travel, which must still be 20–3000 mm. \
Read size_mm.usable_travel (also size_mm.travel), mechanical_travel and cover_extra for each axis. Render positions use usable travel. \
guide.kind rail/shaft (for SBR use the plate_sbr_screw example or set base.kind plate, guide.kind shaft, guide.shaft_mount supported, guide.shaft_diameter 16/20/25/30), \
guide.low_load true for one guide beside one screw (example plate_single_screw, guide.spacing is then the center distance to the screw, 0 automatic). Belts use two guides. \
With guide.low_load true, use guide.split true (example plate_split_screw) to place the guide and screw on opposite sides for a narrower automatic base and carriage. \
For linear rails and SBR set base.rail_shoulder (plate only) and carriage.block_shoulder independently. Each has shoulder_kind rib/pin, shoulder_side inward/outward and shoulder_height (default 2 mm). carriage.datum_rail selects left (-Y) or right (+Y) viewed from +X toward -X. Single rails use the only row. \
For ribs set shoulder_width and rib.mode auto, length (rib.length and rib.offset, positive toward the motor) or ends (rib.tail and rib.motor setbacks from the plate ends). Linear rails also use base.shoulder_land and base.shoulder_clearance for relief under the blocks. \
For pins set pin_diameter, pin_depth, pin_clearance (extra bore depth), pin_tail and pin_motor (0 automatic, otherwise distance to the pin center from each end of the base plate or each selected block). Read guide.rail_shoulder and guide.block_shoulder for resolved dimensions. Each pin_offsets_mm pair is [tail, motor], in left-to-right rail order or tail-to-motor block order. \
drive.kind screw/belt/rack. drive.screw selects a ball screw (sfu…/sfb…), a trapezoidal screw (t8…/tr…) or a square screw (sq…, sizes after IS 4694, nut made to order). \
For rack and pinion (example: {\"drive\":{\"kind\":\"rack\",\"rack\":\"srfd2\",\"rack_teeth\":\"helical\"}}) drive.rack srfk1/srfd1_5/srfd2/srfd2_5/srfd3 gives the module, \
drive.rack_teeth straight/helical/herringbone, drive.helix 8 to 30 degrees (0 = 15), drive.pinion_teeth (0 automatic) and drive.pinion_hard. Only straight racks and helical ones of srfd2 and srfd3 with 15 degrees are in stock; \
all others are made to order and their allowed forces are estimates (drive.rack.made_to_order in the result). Racks need motor.coupling direct, limit switches on the face opposite to motor.face, and a base plate thick enough for their screws; the motor travels with the carriage. drive.ends plates/units (units: bought FK/FF support units for the screw, not for t8 and tr10), drive.belt_plane vertical/horizontal (then motor.level above/below), motor.model (steppers mk…/so…/cs…, servos \
ecma…/sgm7j…, motor.brake for servos), motor.side left/right, motor.coupling direct/belt/gear with motor.ratio, motor.coupler.kind rigid/beam/jaw/disc, \
motor.mount spacers (plate and four spacers) or one_piece (machined U bracket) for direct drives with a coupler (screw or belt with motor.pulley coupler), \
motor.bracket.wall/web/window_width/window_height (mm, 0 automatic), motor.bracket.flange true for short M5 screws at the driven end, \
cover.kind defaults to none. Set cover.kind_tail and cover.kind_motor independently to none, u_shape, roof or bellows. Omit or use null to inherit cover.kind. For example, kind_tail roof with kind_motor bellows works without cover.kind. \
cover.sides selects both (default), tail (opposite the motor) or motor. An end set to none or excluded by sides is uninstalled. For u_shape and roof set cover.sections (0 automatic or 2–12 per side), thickness (0.5–2 mm) and overlap (3–50 mm). \
For every cover type, set outer width and height independently with cover.width and cover.height (0 automatic by default, 1–5000 mm manual). Override with width_tail, width_motor, height_tail or height_motor. Omit or use null to inherit each setting. Use 0 to restore automatic sizing on that end. If a dimension is too small, use the minimum in the error or automatic sizing. \
Read cover.tail and cover.motor for width_mode and height_mode (auto/manual), width_input_mm and height_input_mm (0 automatic) and actual width_mm and height_mm. Inactive ends have null modes and inputs and zero dimensions. The top level returns the largest actual width and height and reports each mode or input only when all installed ends agree on it. \
Set minimum clearances with cover.side_clearance (on each of the left and right sides) and cover.top_clearance (above), both 0–500 mm and defaulting to 1.5 mm. Override with side_clearance_tail, side_clearance_motor, top_clearance_tail or top_clearance_motor. Omit or use null to inherit. A zero requests zero minimum clearance. \
Read side_clearance_mm and top_clearance_mm on cover.tail and cover.motor as requested minima, including with manual outer dimensions. Actual gaps can be larger. An uninstalled end returns null. Each top-level clearance is null if installed ends disagree on that value. \
Set cover.bottom_clearance to the vertical distance from the reference base's top surface to the lower edge of the cover skirt (default 1 mm, range 0–500 mm). Override with bottom_clearance_tail and bottom_clearance_motor. Omit or use null to inherit. Zero places the skirt at the base surface. The available skirt height limits the setting. \
Changing bottom clearance keeps the upper edge at the same elevation for automatic height. With manual height the whole cover moves vertically. Read bottom_clearance_mm on each installed end. It is null on an unused end or at the top level when the two installed ends differ. \
Override each steel cover independently with cover.sections_tail, sections_motor, thickness_tail, thickness_motor, overlap_tail or overlap_motor. Omit or use null to inherit the corresponding shared setting. A section override of 0 forces automatic sizing even if the shared count is manual. \
For u_shape and roof, cover.section_clearance (0–50 mm, default 0.6) sets the gap between adjacent sections horizontally at the sides and vertically at the top. This affects required outside width and height independently of axial overlap. Override with section_clearance_tail or section_clearance_motor. Omit or use null to inherit. Zero means no gap. Read section_clearance_mm on each steel end and at the top level when all installed steel ends agree. \
Set cover.scissors true for an internal scissor mechanism on steel covers (default false). Override with scissors_tail or scissors_motor. Omit or use null to inherit, false to disable. Automatic sizing reserves room in the compressed length and outer dimensions. Read scissors on each steel end and scissors_link_mm for the hole center distance of one link on each enabled end. The top-level flag compares installed steel ends and the link dimension compares enabled mechanisms only. \
For roof covers use cover.rise (2–40 mm), rise_tail and rise_motor. For bellows use cover.pitch (8–40 mm maximum per fold) and cover.folds (0 automatic or 2–1000 manual). Override them with pitch_tail, pitch_motor, folds_tail and folds_motor. Missing or null overrides inherit the shared value. Set a fold override to 0 to force automatic sizing. \
cover.closed sets the default fully compressed length in mm (0 automatic by default, 1–3400 manual). Each of cover.closed_tail and cover.closed_motor overrides it independently. Omit or use null to inherit, 0 for automatic sizing, or 1–3400 for a supplier length. Uninstalled ends take no space. \
Only bellows with automatic closed length use cover.packed_pitch (compressed thickness per fold, default 2 mm). Override it with packed_pitch_tail or packed_pitch_motor. Omit or use null to inherit. Each active value must be at least 0.5 mm and strictly below that end's maximum pitch. Manual closed lengths retain the setting without applying it. \
Manual fold counts give an estimated stack of count times packed_pitch. Automatic counts include an allowance for rounding up to whole folds. On each end count times maximum pitch must reach the required opening. Read packed_pitch_mm for the applied thickness. It is null on unused ends and at the top level if neither end uses it or the applied values differ. \
For bellows geometry set cover.skin (membrane thickness 0.1–3 mm, default 0.6) and cover.depth (fold depth 1–50 mm, or 0 for automatic by default). Override them with skin_tail, skin_motor, depth_tail and depth_motor. Omit or use null to inherit. A depth of 0 selects 40% of that end's maximum pitch, clamped to 4–12 mm. \
Skin and fold depth apply even with a manual closed length. They do not change packed pitch, closed length or travel. For each bellows read skin_mm, depth_mode (auto/manual), depth_input_mm (0 for automatic) and resolved depth_mm. \
With cover.economy false (default) and no stops, size_mm.cover_extra is the sum of installed compressed lengths. With cover.economy true, set cover.extension_tail and cover.extension_motor in mm from each inner plate face outward to the cover mount. \
Omit or use null for automatic offset (allowing for compressed stops), 0 for no bracket, or a positive value up to 3400. Bracket length is the larger of plate thickness and offset plus 8 mm for the end lug. Check external clearance. \
The result is cover null if neither end is installed. Otherwise cover.sides reports actual installations. cover.kind is the installed type or mixed for two different types (output only). \
Read cover.tail and cover.motor for enabled, kind, count, count_unit (section/fold), width_mm, height_mm and applicable thickness_mm, overlap_mm, rise_mm or pitch_mm. Each end also reports closed_mode (manual/auto), effective closed_input_mm, resolved closed_mm, extension_input_mm, actual extension_mm, internal extra_mm and required open_mm. \
Read sections_mode and sections_input for steel, folds_mode and folds_input for bellows. The mode is auto (input 0) or manual (input is the requested count). count gives the actual number. Type-specific fields are null on inapplicable ends and at the top level when no end uses the field or the applicable ends disagree. \
cover.max_count, closed_mm, open_mm, width_mm and height_mm are maxima. Use each end's count and unit for mixed types. cover.count_per_side requires matching types and counts. closed_mode, closed_input_mm and extension_mm are null unless both covers are installed and share that value. \
The two internal shortfalls add up to size_mm.cover_extra. This increases mechanical travel for fixed usable travel or reduces usable travel for fixed mechanical travel. size_mm.travel_center is the usable midpoint relative to base center (+X right). \
Automatic steel section counts may increase to maintain overlap. If a fixed count or the 12-section limit prevents this, check the minimum length in the error. \
Cover lengths are per side at the extreme positions including overrun and stop compression. Verify mounting and guide details with the supplier. Cover friction is omitted. \
limits.left/right.face front/back, stops.kind none/urethane/nylon and stops.shape round/square for blocks at both ends of the travel. 0 means automatic for most sizes. 2) axis_calculate checks it: read warnings, notes and clashes and correct the spec. \
3) axis_render shows a picture. 4) axis_export writes STEP, STL, DXF, \
parts list (Excel, CSV), design calculation (Word) and pictures into a folder. Lengths are in mm. Front is -Y, right is +X. \
\
Tables work the same way with table_example, table_calculate, table_render and table_export: kind cross (Y lies across X) or h (two X axes carry \
the ends of Y), x_pose and y_pose flat or on_side (turned by 90° about the direction of travel), \
x2 (h only) lets the second X axis lie differently or have its motor elsewhere, raise base/carriage says how a flat X axis beside one on its side is raised, x and y are complete axis specs. y.load is the load \
of the table; the program adds the mass of the Y axis to x.load itself. \
\
Machines with a Z axis: xyz_example, xyz_calculate, xyz_render, xyz_export. table is the spec of X and Y as above, z that of the upright axis (load.mounting vertical; \
its left end is the lower one). mount says how they are combined: on_y (Z on the carriage of Y, which X carries), apart (Z on a stand of its own above the table), yz_apart (X alone moves the \
workpiece, Y stands on columns behind X and carries Z on a triangular frame to the front), xz_apart (Y alone moves the workpiece, X is fixed on a portal and carries Z). yz_apart needs table.kind cross, table.x_pose flat and table.y_pose flat, xz_apart \
table.kind cross and table.y_pose flat. stand: kind column/portal, series, wide, high, raise for higher columns, and on_floor (only yz_apart: no columns, the base of Y lies on the machine) and brace (only yz_apart: diagonal braces of the frame between Z and the Y carriage). room is the free height below the Z carriage, 0 = automatic.";

type ToolResult = Result<Vec<Value>, String>;

fn text(v: &Value) -> Value {
    json!({ "type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default() })
}

fn tools() -> Value {
    let tool = |name: &str, about: &str, schema: Value, reads: bool| json!({ "name": name, "description": about, "inputSchema": schema, "annotations": { "readOnlyHint": reads, "openWorldHint": false } });
    json!([
        tool("axis_example", "Returns a complete valid spec of a linear axis to start from.", schema_of::<ExampleArgs>(), true),
        tool("axis_calculate", "Builds the axis and returns dimensions, motor torque, warnings, clashes and the parts list.", schema_of::<SpecArgs<AxisSpec>>(), true),
        tool("axis_render", "Returns a picture (PNG) of the axis.", schema_of::<RenderArgs<AxisSpec>>(), true),
        tool("axis_export", "Writes STEP, STL, STEP and DXF of the machined parts, parts list (xlsx, csv), design calculation (docx) and pictures into a folder.", schema_of::<ExportArgs<AxisSpec>>(), false),
        tool("table_example", "Returns a complete valid spec of a table with two axes to start from.", schema_of::<TableExampleArgs>(), true),
        tool("table_calculate", "Builds the table and returns dimensions, loads of both axes, warnings, clashes and the parts list.", schema_of::<SpecArgs<TableSpec>>(), true),
        tool("table_render", "Returns a picture (PNG) of the table.", schema_of::<RenderArgs<TableSpec>>(), true),
        tool("table_export", "Writes the same files as axis_export for a table.", schema_of::<ExportArgs<TableSpec>>(), false),
        tool("xyz_example", "Returns a complete valid spec of a machine with three axes to start from.", schema_of::<XyzExampleArgs>(), true),
        tool("xyz_calculate", "Builds the machine and returns dimensions, loads of all axes, bending of the stand, warnings, clashes and the parts list.", schema_of::<SpecArgs<XyzSpec>>(), true),
        tool("xyz_render", "Returns a picture (PNG) of the machine.", schema_of::<RenderArgs<XyzSpec>>(), true),
        tool("xyz_export", "Writes the same files as axis_export for a machine with three axes.", schema_of::<ExportArgs<XyzSpec>>(), false),
    ])
}

/// Runs one of the tools that work on a spec.
fn work<S: DeserializeOwned>(what: &str, a: Value, of: fn(S) -> Spec) -> ToolResult {
    let build = |s: S| Machine::build(&of(s), TOLERANCE);
    match what {
        "calculate" => Ok(vec![text(&report(&build(args::<SpecArgs<S>>(a)?.spec)?))]),
        "render" => {
            let a: RenderArgs<S> = args(a)?;
            let m = build(a.spec)?;
            let half = m.reach();
            let mut pos = [0.0; 3];
            for (k, at) in [a.position, a.position_y, a.position_z].into_iter().enumerate() {
                let Some(at) = at else { continue };
                if !(0.0..=2.0 * half[k]).contains(&at) {
                    return Err(format!("{} must be between 0 and {} mm", ["position", "position_y", "position_z"][k], 2.0 * half[k]));
                }
                pos[k] = at - half[k];
            }
            let png = m.picture(a.view.unwrap_or(View::Iso), (1400, 800), pos)?;
            Ok(vec![json!({ "type": "image", "data": base64(&png), "mimeType": "image/png" })])
        }
        _ => {
            let a: ExportArgs<S> = args(a)?;
            let m = build(a.spec)?;
            let scan = if a.strict { Some(crate::sweep::scan(&m,Default::default(), |_| true)?) } else { None };
            let files = crate::delivery::publish(&m, &agent_path(&a.folder), &a.what.unwrap_or(What::ALL.into()), scan.as_ref())?;
            Ok(vec![text(&json!({ "files": files.iter().map(|f| absolute(f)).collect::<Vec<_>>(), "report": report(&m) }))])
        }
    }
}

fn args<T: DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(if v.is_null() { json!({}) } else { v }).map_err(|e| format!("arguments: {e}"))
}

/// `None`: there is no such tool.
fn run_tool(name: &str, a: Value) -> Option<ToolResult> {
    let (kind, what) = name.split_once('_')?;
    if !["axis", "table", "xyz"].contains(&kind) || !["example", "calculate", "render", "export"].contains(&what) {
        return None;
    }
    Some(match (kind, what) {
        ("axis", "example") => args::<ExampleArgs>(a).map(|a| vec![text(&json!(a.example.unwrap_or(Example::ALL[0]).spec()))]),
        ("xyz", "example") => args::<XyzExampleArgs>(a).map(|a| vec![text(&json!(a.example.unwrap_or(XyzExample::ALL[0]).spec()))]),
        (_, "example") => args::<TableExampleArgs>(a).map(|a| vec![text(&json!(a.example.unwrap_or(TableExample::ALL[0]).spec()))]),
        ("axis", _) => work(what, a, Spec::Axis),
        ("xyz", _) => work(what, a, |s| Spec::Xyz(Box::new(s))),
        _ => work(what, a, |s| Spec::Table(Box::new(s))),
    })
}

const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn call_tool(params: &Value) -> Result<Value, (i64, String)> {
    let name = params["name"].as_str().ok_or((-32602, "missing tool name".to_string()))?;
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    // a defect must not end the server
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_tool(name, args))).unwrap_or_else(|_| Some(Err("internal error".into())));
    match result {
        None => Err((-32602, format!("unknown tool: {name}"))),
        Some(Ok(content)) => Ok(json!({ "content": content })),
        Some(Err(e)) => Ok(json!({ "content": [{ "type": "text", "text": e }], "isError": true })),
    }
}

fn handle(msg: &Value) -> Option<Value> {
    // notifications get no answer
    let id = msg.get("id")?.clone();
    let result = match msg["method"].as_str().unwrap_or("") {
        "initialize" => {
            let asked = msg["params"]["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOLS.iter().find(|p| **p == asked).unwrap_or(&PROTOCOLS[0]);
            let server = json!({ "name": "cnc-gen", "version": env!("CARGO_PKG_VERSION") });
            Ok(json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": server, "instructions": INSTRUCTIONS }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => call_tool(&msg["params"]),
        m => Err((-32601, format!("method not found: {m}"))),
    };
    Some(match result {
        Ok(v) => json!({ "jsonrpc": "2.0", "id": id, "result": v }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    })
}

pub fn run_mcp() -> std::io::Result<()> {
    serve(std::io::stdin().lock(), std::io::stdout().lock())
}

fn serve(mut input: impl BufRead, mut out: impl Write) -> std::io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let answer = match serde_json::from_slice::<Value>(&line) {
            Ok(Value::Object(msg)) => handle(&Value::Object(msg)),
            Ok(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32600, "message": "invalid request" } })),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(a) = answer {
            writeln!(out, "{a}")?;
            out.flush()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: Value) -> Value {
        handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } })).unwrap()["result"].clone()
    }

    #[test]
    fn an_agent_can_design_an_axis() {
        let spec = call("axis_example", json!({ "example": "extrusion_rail_belt" }));
        let mut spec: Value = serde_json::from_str(spec["content"][0]["text"].as_str().unwrap()).unwrap();
        (spec["motor"]["pulley"], spec["motor"]["coupler"]["kind"]) = (json!("coupler"), json!("jaw"));
        let report = call("axis_calculate", json!({ "spec": spec }));
        let report: Value = serde_json::from_str(report["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["clashes"], json!([]));
        assert!(report["parts"].as_array().unwrap().iter().any(|p| p["name"] == "聯軸器（梅花）"));
        let picture = call("axis_render", json!({ "spec": spec, "view": "top" }));
        assert!(picture["content"][0]["data"].as_str().unwrap().starts_with("iVBOR"));
        spec["travle"] = json!(3);
        assert_eq!(call("axis_calculate", json!({ "spec": spec }))["isError"], true);
    }

    #[test]
    fn an_agent_can_design_a_table() {
        let spec = call("table_example", json!({ "example": "h_flat" }));
        let mut spec: Value = serde_json::from_str(spec["content"][0]["text"].as_str().unwrap()).unwrap();
        spec["x_pose"] = json!("on_side");
        let report = call("table_calculate", json!({ "spec": spec }));
        let report: Value = serde_json::from_str(report["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["clashes"], json!([]));
        assert!(report["table"]["leg_distance_mm"].as_f64().unwrap() > 100.0);
        assert!(report["parts"].as_array().unwrap().iter().any(|p| p["name"] == "腳座底板"));
        let render = |y: f64| call("table_render", json!({ "spec": spec, "position": 0, "position_y": y }));
        assert!(render(10.0)["content"][0]["data"].as_str().unwrap().starts_with("iVBOR"));
        assert_eq!(render(5000.0)["isError"], true);
    }

    #[test]
    fn an_agent_can_design_a_machine_with_three_axes() {
        let spec = call("xyz_example", json!({ "example": "xz_portal" }));
        let mut spec: Value = serde_json::from_str(spec["content"][0]["text"].as_str().unwrap()).unwrap();
        spec["stand"]["raise"] = json!(100);
        let report = call("xyz_calculate", json!({ "spec": spec }));
        let report: Value = serde_json::from_str(report["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["clashes"], json!([]));
        assert!(report["machine"]["stand"]["column_length_mm"].as_f64().unwrap() > 200.0);
        assert!(["x_axis", "y_axis", "z_axis"].iter().all(|a| report[a]["drive"].is_object()));
        let render = |z: f64| call("xyz_render", json!({ "spec": spec, "position_z": z }));
        assert!(render(10.0)["content"][0]["data"].as_str().unwrap().starts_with("iVBOR"));
        assert_eq!(render(5000.0)["isError"], true);
        spec["table"]["y_pose"] = json!("on_side");
        assert_eq!(call("xyz_calculate", json!({ "spec": spec }))["isError"], true);
    }

    #[test]
    fn a_machine_with_three_axes_can_be_exported() {
        let folder = std::env::temp_dir().join(format!("cnc-gen-test-xyz-{}", std::process::id()));
        for e in [XyzExample::XzPortal, XyzExample::TableColumn] {
            let spec = Spec::from(e.spec());
            let m = Machine::build(&spec, 0.1).unwrap();
            let files = export(&m, &folder, &What::ALL).unwrap();
            let of = |ext: &str| files.iter().filter(|f| f.extension().is_some_and(|e| e == ext)).count();
            let made = m.parts().iter().filter(|p| p.source == crate::asm::Source::Made).count();
            assert_eq!((of("step"), of("stl"), of("csv"), of("xlsx"), of("docx")), (made + 1, 1, 1, 1, 1));
            let step = std::fs::read_to_string(folder.join("xyz_machine.step")).unwrap();
            assert_eq!(step.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE").count(), m.items().len());
            assert_eq!(read_spec(&folder.join("xyz_machine.json")).unwrap(), spec);
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }

    #[test]
    fn a_table_can_be_exported() {
        let folder = std::env::temp_dir().join(format!("cnc-gen-test-table-{}", std::process::id()));
        let spec = Spec::from(TableExample::HOnSide.spec());
        let m = Machine::build(&spec, 0.1).unwrap();
        let files = export(&m, &folder, &What::ALL).unwrap();
        let of = |ext: &str| files.iter().filter(|f| f.extension().is_some_and(|e| e == ext)).count();
        let made = m.parts().iter().filter(|p| p.source == crate::asm::Source::Made).count();
        assert_eq!((of("step"), of("stl"), of("csv"), of("xlsx"), of("docx")), (made + 1, 1, 1, 1, 1));
        let step = std::fs::read_to_string(folder.join("xy_table.step")).unwrap();
        assert_eq!(step.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE").count(), m.items().len());
        assert_eq!(read_spec(&folder.join("xy_table.json")).unwrap(), spec);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_server_survives_bad_input() {
        let input = b"\n{oops\n[1]\n{\"method\":\"notifications/initialized\"}\n{\"id\":1,\"method\":\"tools/list\"}\n{\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"no\"}}\n{\"id\":3,\"method\":\"x\"}\n";
        let mut out = Vec::new();
        serve(&input[..], &mut out).unwrap();
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[2]["result"]["tools"].as_array().unwrap().len(), 12);
        assert_eq!([&lines[0], &lines[1], &lines[3], &lines[4]].map(|l| l["error"]["code"].as_i64().unwrap()), [-32700, -32600, -32602, -32601]);
    }

    #[test]
    fn files_in_any_encoding() {
        let text = serde_json::to_string(&Example::ShaftBeltGear.spec()).unwrap();
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(text.encode_utf16().flat_map(|u| u.to_le_bytes()));
        for bytes in [text.as_bytes().to_vec(), [b"\xEF\xBB\xBF", text.as_bytes()].concat(), utf16] {
            assert_eq!(Spec::parse(&decode(&bytes).unwrap()).unwrap(), Spec::Axis(Example::ShaftBeltGear.spec()));
        }
        assert_eq!([&b"M"[..], b"Ma", b"Man"].map(base64), ["TQ==", "TWE=", "TWFu"]);
    }

    #[test]
    fn everything_can_be_exported() {
        let folder = std::env::temp_dir().join(format!("cnc-gen-test-{}", std::process::id()));
        let mut spec = Example::HeavyBallScrew.spec();
        spec.travel = 200.0;
        let spec = Spec::Axis(spec);
        let m = Machine::build(&spec, 0.1).unwrap();
        let files = export(&m, &folder, &What::ALL).unwrap();
        let of = |ext: &str| files.iter().filter(|f| f.extension().is_some_and(|e| e == ext)).collect::<Vec<_>>();
        let made = m.parts().iter().filter(|p| p.source == crate::asm::Source::Made).count();
        assert_eq!((of("step").len(), of("png").len(), of("stl").len(), of("csv").len()), (made + 1, 2, 1, 1));
        assert_eq!((of("xlsx").len(), of("docx").len()), (1, 1));
        assert!(of("dxf").len() > 5 && files.iter().all(|f| f.metadata().unwrap().len() > 300));
        // every occurrence is in the assembly
        let step = std::fs::read_to_string(folder.join("linear_axis.step")).unwrap();
        assert_eq!(step.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE").count(), m.items().len());
        assert_eq!(read_spec(&folder.join("linear_axis.json")).unwrap(), spec);
        for f in of("dxf") {
            let text = std::fs::read_to_string(f).unwrap();
            assert!(text.contains("OUTLINE") && text.ends_with("EOF\n") && text.lines().count() % 2 == 0, "{}", f.display());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
