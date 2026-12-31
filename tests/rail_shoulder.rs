//! Check the locating faces in assembly coordinates, including mirrored and split axes.

use cnc_gen::asm::{Item, Motion, Part};
use cnc_gen::brep::Surface;
use cnc_gen::catalog::{M6, rail};
use cnc_gen::geom::V3;
use cnc_gen::model::Model;
use cnc_gen::params::{AxisSpec, DatumKind, DatumRail, DatumSide, Example, Face, GuideKind, RailModel, RibMode, Side};

const EPS: f64 = 1e-6;

fn plate(m: &Model) -> &Part {
    m.layout.parts.iter().find(|p| p.name == "底板").unwrap()
}

fn mounting_holes(p: &Part) -> usize {
    p.body.as_ref().unwrap().cuts.iter().filter(|c| {
        c.through && c.dir == -V3::Z && c.steps.len() == 2 && (2.0 * c.steps[1].0.r - M6.clear).abs() < EPS
    }).count()
}

fn span(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)))
}

/// Locate the actual cylindrical walls of the pins and their holes, independent of
/// where the part origin is and which way its local Z axis points.
fn pin_walls(m: &Model, item: &Item, diameter: f64) -> Vec<(V3, (f64, f64))> {
    let part = &m.layout.parts[item.part];
    part.solid.faces.iter().zip(&part.mesh.faces).filter_map(|(f, mesh)| {
        let Surface::Cylinder { origin, axis, radius, .. } = &f.surface else { return None };
        ((2.0 * *radius - diameter).abs() < EPS && item.place.apply_dir(*axis).z.abs() > 1.0 - EPS)
            .then(|| (item.place.apply(*origin), span(mesh.pts.iter().map(|&p| item.place.apply(p).z))))
    }).collect()
}

/// Check each contact and return the Y extent of the locating features in the assembly.
fn check_datums(m: &Model, upper: bool) -> (f64, f64) {
    let (s, l) = (&m.spec, &m.layout);
    let (guide, block) = match s.guide.kind {
        GuideKind::Rail => ("線性滑軌", "滑塊"),
        GuideKind::Shaft => ("光軸支撐座", "直線軸承座"),
    };
    let (carrier, pin, target, kind, side, z, sign, depth) = if upper {
        ("滑台板", "滑塊定位銷", block, s.carriage.shoulder_kind, s.carriage.shoulder_side, l.dims.carriage_z, -1.0, l.dims.block_datum_drop)
    } else {
        ("底板", "導軌定位銷", guide, s.base.shoulder_kind, s.base.shoulder_side, 0.0, 1.0, s.base.shoulder_height)
    };
    let (diameter, embedded, width, thickness) = if upper {
        (s.carriage.pin_diameter, s.carriage.pin_depth, s.carriage.shoulder_width, l.dims.carriage[2])
    } else {
        (s.base.pin_diameter, s.base.pin_depth, s.base.shoulder_width, l.dims.base_height)
    };
    let (clearance, offsets, rib) = if upper {
        (s.carriage.pin_clearance, &l.dims.block_pin_offsets, l.dims.block_rib)
    } else {
        (s.base.pin_clearance, &l.dims.rail_pin_offsets, l.dims.rail_rib)
    };
    let named = |name: &str| -> Vec<&Item> { l.items.iter().filter(|i| l.parts[i.part].name == name).collect() };
    let carriers = named(carrier);
    assert_eq!(carriers.len(), 1);
    let holder = carriers[0];
    assert_eq!(holder.motion, if upper { Motion::Slide } else { Motion::Fixed });
    assert_eq!(l.parts[holder.part].mesh.open_edges(), 0);
    let points = |i: &Item| l.parts[i.part].solid.vertices.iter().map(|&p| i.place.apply(p)).collect::<Vec<_>>();
    let toward_motor = if s.motor.side == Side::Right { 1.0 } else { -1.0 };
    let plate_points = points(holder);
    let plate_ends = span(plate_points.iter().map(|p| toward_motor * p.x));
    let raised: Vec<_> = plate_points.into_iter().filter(|p| (p.z - z) * sign > EPS).collect();
    let mut targets: Vec<_> = named(target).into_iter().filter(|i| {
        !upper || s.low_load() || (i.place.y < 0.0) == (s.carriage.datum_rail == DatumRail::Left)
    }).collect();
    // Offset rows are reported left to right for rails and tail to motor for blocks.
    let order = |i: &Item| if upper { toward_motor * i.place.x } else { i.place.y };
    targets.sort_by(|a, b| order(a).total_cmp(&order(b)));
    assert_eq!(targets.len(), (if upper { s.guide.blocks } else { s.guide_count() }) as usize);
    let pins = named(pin);
    assert_eq!(pins.len(), if kind == DatumKind::Pin { 2 * targets.len() } else { 0 });
    assert_eq!(2 * offsets.len(), pins.len());
    assert_eq!(rib.is_some(), kind == DatumKind::Rib);
    let holes = pin_walls(m, holder, diameter);
    let cuts = l.parts[holder.part].body.as_ref().unwrap().cuts.iter().filter(|c| c.locating_pin);
    assert_eq!(cuts.clone().count(), pins.len());
    for c in cuts {
        assert!(!c.through);
        assert_eq!(c.dir, V3::Z * -sign);
        assert_eq!(c.steps.len(), 1);
        let (bore, [start, end]) = c.steps[0];
        assert!((2.0 * bore.r - diameter).abs() < EPS);
        assert!(start.abs() < EPS && (end - embedded - clearance).abs() < EPS);
        assert!(thickness - end >= 0.6 - EPS);
    }
    let mut centers: Vec<V3> = Vec::new();
    for item in pins {
        assert_eq!(item.motion, holder.motion);
        let (center, (low, high)) = pin_walls(m, item, diameter)[0];
        assert!((high - low - depth - embedded).abs() < EPS, "wrong {pin} length");
        let bottom = z - sign * (embedded + clearance);
        assert!(holes.iter().any(|&(h, (a, b))| {
            (h - center).xy_norm() < EPS && (a - z.min(bottom)).abs() < EPS && (b - z.max(bottom)).abs() < EPS
        }), "missing Ø{diameter} blind hole at {center:?}");
        assert!(centers.iter().all(|&p| (p - center).xy_norm() > EPS));
        let (buried, exposed) = span(points(item).iter().map(|p| (p.z - z) * sign));
        assert!((buried + embedded).abs() < EPS && (exposed - depth).abs() < EPS);
        centers.push(center);
    }
    if kind == DatumKind::Pin {
        assert!(raised.is_empty(), "pins must replace the integral rib");
    } else {
        assert!((span(raised.iter().map(|p| (p.z - z) * sign)).1 - depth).abs() < EPS);
    }
    let mut accounted = 0;
    for (index, item) in targets.iter().enumerate() {
        assert_eq!(item.motion, holder.motion);
        let vertices = points(item);
        let (lo, hi) = span(vertices.iter().map(|p| p.y));
        let (bottom, top) = span(vertices.iter().map(|p| p.z));
        if upper {
            // A spacer increases the projection but must not reduce the contact height.
            assert!((z - depth - (top - s.carriage.shoulder_height)).abs() < EPS);
        } else {
            assert!(bottom.abs() < EPS, "the guide must still sit on the original plate surface");
        }
        let inward = (l.dims.screw_y - item.place.y).signum();
        let dir = if side == DatumSide::Inward { inward } else { -inward };
        let contact = if dir > 0.0 { hi } else { lo };
        if kind == DatumKind::Pin {
            let (start, end) = span(vertices.iter().map(|p| p.x));
            let hits: Vec<_> = centers.iter().filter(|p| {
                (p.y - contact - dir * 0.5 * diameter).abs() < EPS && p.x > start && p.x < end
            }).map(|p| toward_motor * p.x).collect();
            assert_eq!(hits.len(), 2, "{pin} at Y={contact} on {target} from {start} to {end}");
            // Rail pins are dimensioned from the base, block pins from each individual block.
            let (a, b) = if upper { span(vertices.iter().map(|p| toward_motor * p.x)) } else { plate_ends };
            let (first, last) = span(hits.into_iter());
            let [tail, motor] = offsets[index];
            assert!((first - a - tail).abs() < EPS && (b - last - motor).abs() < EPS, "wrong {pin} offsets");
        } else if !upper || index == 0 {
            // All blocks in a row share a locating face on the underside of the carriage.
            let mut ends = [false; 2];
            let mut measured: f64 = 0.0;
            let (mut first, mut last) = (f64::INFINITY, f64::NEG_INFINITY);
            for p in &raised {
                if (p.y - l.dims.screw_y) * inward >= 0.0 { continue; }
                accounted += 1;
                first = first.min(toward_motor * p.x);
                last = last.max(toward_motor * p.x);
                assert!((p.y - contact) * dir >= -EPS, "rib at {p:?} crosses Y={contact}");
                measured = measured.max((p.y - contact) * dir);
                if (p.y - contact).abs() < EPS && ((p.z - z) * sign - depth).abs() < EPS {
                    let reach = if upper { l.dims.block_shift } else { m.half() };
                    ends[0] |= p.x < -reach;
                    ends[1] |= p.x > reach;
                }
            }
            let rib = rib.unwrap();
            assert!((first - plate_ends.0 - rib.tail).abs() < EPS);
            assert!((plate_ends.1 - last - rib.motor).abs() < EPS);
            assert!((last - first - rib.length).abs() < EPS);
            assert!((measured - width).abs() < EPS, "{carrier} rib width {measured}, expected {width}");
            assert_eq!(ends, [true; 2], "missing {carrier} locating face at Y={contact} for {:?}", s.motor.side);
        }
    }
    assert_eq!(accounted, raised.len(), "unexpected raised edge on the other side of the screw");
    match kind {
        DatumKind::Rib => span(raised.iter().map(|p| p.y)),
        DatumKind::Pin => span(centers.iter().flat_map(|p| [p.y - 0.5 * diameter, p.y + 0.5 * diameter])),
    }
}

fn check_inner_edges(m: &Model) {
    check_datums(m, false);
    assert!(mounting_holes(plate(m)) >= 2);
    assert!(m.clashes().is_empty(), "{:?} {:?} {:?}", m.spec.guide.kind, m.spec.motor.side, m.clashes());
}

/// Read one numeric group per entity on a particular DXF layer.
fn layer_values(part: &Part, entity: &str, layer: &str, group: &str) -> Vec<f64> {
    let drawing = cnc_gen::dxf::drawing(part).unwrap();
    let token = format!("0\n{entity}\n8\n{layer}\n");
    drawing.split(token.as_str()).skip(1).map(|record| {
        let mut lines = record.lines();
        loop {
            let key = lines.next().unwrap();
            assert_ne!(key, "0", "missing DXF group {group} on {layer}");
            let value = lines.next().unwrap();
            if key == group { break value.parse::<f64>().unwrap(); }
        }
    }).collect()
}

#[test]
fn asymmetric_ribs_follow_the_motor_and_leave_the_selected_relief_under_the_blocks() {
    let mut s = Example::PlateRailScrew.spec();
    (s.travel, s.guide.rail, s.carriage.length) = (120.0, RailModel::Mgn9h, 105.0);
    (s.base.rail_shoulder, s.carriage.block_shoulder) = (true, true);
    (s.base.rib.mode, s.base.rib.tail, s.base.rib.motor) = (RibMode::Ends, 10.0, 15.0);
    (s.base.shoulder_land, s.base.shoulder_clearance) = (0.25, 0.3);
    (s.carriage.rib.mode, s.carriage.rib.length, s.carriage.rib.offset) = (RibMode::Length, 80.0, 3.0);
    for motor in [Side::Right, Side::Left] {
        s.motor.side = motor;
        let m = Model::build(&s, 0.1).unwrap();
        check_inner_edges(&m);
        check_datums(&m, true);
        let d = &m.layout.dims;
        let base = d.rail_rib.unwrap();
        let slide = d.block_rib.unwrap();
        assert_eq!([base.tail, base.motor, base.length], [10.0, 15.0, d.base_length - 25.0]);
        assert_eq!([slide.tail, slide.motor, slide.length], [15.5, 9.5, 80.0]);

        // Check both steps at both ends of each raised strip in the machined solid.
        let r = rail(s.guide.rail);
        let face = 0.5 * (d.spacing - r.wr);
        let body = plate(&m).body.as_ref().unwrap();
        for sign in [-1.0, 1.0] {
            for x in [-0.5 * d.base_length + 10.0, 0.5 * d.base_length - 15.0] {
                for (distance, height) in [(0.0, 2.0), (0.25, 2.0), (0.25, r.h1 - 0.3), (3.0, r.h1 - 0.3)] {
                    let y = sign * (face - distance);
                    assert!(body.solid.vertices.iter().any(|p| {
                        (p.x - x).abs() < EPS && (p.y - y).abs() < EPS && (p.z - height).abs() < EPS
                    }), "missing relief vertex at ({x}, {y}, {height})");
                }
            }
        }
        let xs = ["10", "11"].into_iter().flat_map(|key| layer_values(plate(&m), "LINE", "SHOULDER_2", key));
        let (a, b) = span(xs);
        assert!((a + 0.5 * d.base_length - 10.0).abs() < EPS && (0.5 * d.base_length - b - 15.0).abs() < EPS);
    }
    s.base.rib.tail = 1000.0;
    assert!(Model::build(&s, 0.1).is_err());
    s.base.rib.tail = 10.0;
    s.carriage.rib.offset = 30.0;
    assert!(Model::build(&s, 0.1).is_err());
}

#[test]
fn flush_shoulder_ends_leave_room_for_the_end_screws_and_retainer() {
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        let mut s = example.spec();
        s.travel = 120.0;
        s.guide.rail = RailModel::Mgn9h;
        s.base.rail_shoulder = true;
        s.carriage.block_shoulder = true;
        s.base.rib.mode = RibMode::Ends;
        s.carriage.rib.mode = RibMode::Ends;
        for (tail, motor) in [(0.0, 15.0), (10.0, 0.0), (0.0, 0.0)] {
            (s.base.rib.tail, s.base.rib.motor) = (tail, motor);
            (s.carriage.rib.tail, s.carriage.rib.motor) = (tail, motor);
            let model = Model::build(&s, 0.1).unwrap();
            check_datums(&model, false);
            check_datums(&model, true);
            assert!(model.clashes().is_empty(), "{example:?} tail={tail} motor={motor}: {:?}", model.clashes());
        }
    }
}

#[test]
fn flush_outboard_shoulder_respects_rounded_corners_without_limit_switches() {
    let mut s = Example::PlateRailScrew.spec();
    (s.limits.left.enabled, s.limits.right.enabled) = (false, false);
    s.carriage.block_shoulder = true;
    s.carriage.shoulder_side = DatumSide::Outward;
    let standard = Model::build(&s, 0.1).unwrap().layout.dims.carriage[1];
    s.carriage.rib.mode = RibMode::Ends;
    let m = Model::build(&s, 0.1).unwrap();
    assert!(m.layout.dims.carriage[1] > standard);
    check_datums(&m, true);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    s.carriage.width = standard;
    assert!(Model::build(&s, 0.1).err().unwrap().contains("圓角"));
}

#[test]
fn shoulder_pin_centers_can_pass_the_midpoint_but_not_each_other() {
    let mut s = Example::PlateSbrScrew.spec();
    s.carriage.block_shoulder = true;
    s.carriage.shoulder_kind = DatumKind::Pin;
    let length = Model::build(&s, 0.1).unwrap().layout.dims.block_length;
    s.carriage.pin_tail = 0.55 * length;
    s.carriage.pin_motor = 7.0;
    let m = Model::build(&s, 0.1).unwrap();
    check_datums(&m, true);
    assert!(m.layout.dims.block_pin_offsets.iter().all(|&[a, b]| (a - 0.55 * length).abs() < EPS && (b - 7.0).abs() < EPS));
    s.carriage.pin_motor = 0.5 * length;
    assert!(Model::build(&s, 0.1).err().unwrap().contains("交錯"));
}

#[test]
fn pin_centers_reference_each_block_or_base_end_and_only_bores_include_clearance() {
    for (example, motor) in [(Example::PlateRailScrew, Side::Left), (Example::PlateSbrScrew, Side::Right)] {
        let mut s = example.spec();
        (s.travel, s.motor.side) = (120.0, motor);
        (s.base.rail_shoulder, s.carriage.block_shoulder) = (true, true);
        (s.base.shoulder_kind, s.carriage.shoulder_kind) = (DatumKind::Pin, DatumKind::Pin);
        (s.base.pin_tail, s.base.pin_motor, s.base.pin_clearance) = (20.0, 25.0, 0.3);
        (s.carriage.pin_tail, s.carriage.pin_motor, s.carriage.pin_clearance) = (6.0, 7.0, 0.75);
        let restored: AxisSpec = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored, s);
        let m = Model::build(&restored, 0.1).unwrap();
        check_inner_edges(&m);
        check_datums(&m, true);
        let d = &m.layout.dims;
        assert!(d.rail_pin_offsets.iter().all(|&[a, b]| (a - 20.0).abs() < EPS && (b - 25.0).abs() < EPS));
        assert!(d.block_pin_offsets.iter().all(|&[a, b]| (a - 6.0).abs() < EPS && (b - 7.0).abs() < EPS));
        let slide = m.layout.parts.iter().find(|p| p.name == "滑台板").unwrap();
        assert_eq!(layer_values(plate(&m), "CIRCLE", "PIN_6_3", "40"), [2.0; 4]);
        assert_eq!(layer_values(slide, "CIRCLE", "PIN_6_75_BACK", "40"), [2.0; 4]);

        // An impossible explicit offset must not silently fall back to the automatic search.
        s.carriage.pin_motor = d.block_length + 1.0;
        assert!(Model::build(&s, 0.1).is_err());
    }
}

#[test]
fn automatic_pins_keep_the_opposite_end_fixed_and_allow_for_the_selected_hole_clearance() {
    let mut s = Example::PlateRailScrew.spec();
    (s.base.rail_shoulder, s.carriage.block_shoulder) = (true, true);
    (s.base.shoulder_kind, s.carriage.shoulder_kind) = (DatumKind::Pin, DatumKind::Pin);
    (s.base.pin_motor, s.carriage.pin_tail) = (25.0, 6.0);
    (s.carriage.pin_depth, s.carriage.pin_clearance) = (8.8, 0.75);
    let m = Model::build(&s, 0.1).unwrap();
    check_inner_edges(&m);
    check_datums(&m, true);
    let d = &m.layout.dims;
    assert!(d.rail_pin_offsets.iter().all(|&[a, b]| a > 0.0 && (b - 25.0).abs() < EPS));
    assert!(d.block_pin_offsets.iter().all(|&[a, b]| (a - 6.0).abs() < EPS && b > 0.0));
    // 8.8 mm pin + 0.75 mm gap + 0.6 mm remaining wall exceeds the standard 10 mm plate.
    assert_eq!(d.carriage[2], 11.0);
}

#[test]
fn shoulder_size_checks_follow_the_active_method_and_the_available_thickness() {
    let mut s: AxisSpec = serde_json::from_str(r#"{
        "base":{"rail_shoulder":true},
        "carriage":{"block_shoulder":true,"shoulder_kind":"pin"}
    }"#).unwrap();
    assert_eq!([s.base.shoulder_width, s.base.pin_diameter, s.base.pin_depth], [3.0, 4.0, 6.0]);
    assert_eq!([s.carriage.shoulder_width, s.carriage.pin_diameter, s.carriage.pin_depth], [3.0, 4.0, 6.0]);
    assert_eq!((s.base.rib.mode, s.carriage.rib.mode), (RibMode::Auto, RibMode::Auto));
    assert_eq!((s.base.shoulder_land, s.base.shoulder_clearance), (0.3, 0.2));
    assert_eq!([s.base.pin_tail, s.base.pin_motor, s.base.pin_clearance], [0.0, 0.0, 0.5]);
    assert_eq!([s.carriage.pin_tail, s.carriage.pin_motor, s.carriage.pin_clearance], [0.0, 0.0, 0.5]);
    s.base.pin_depth = 20.0;
    s.carriage.shoulder_width = 0.0;
    s.check().unwrap();
    s.base.shoulder_width = 0.0;
    assert!(s.check().unwrap_err().contains("base.shoulder_width"));
    s.base.shoulder_kind = DatumKind::Pin;
    assert!(s.check().unwrap_err().contains("base.pin_depth"));
    s.base.pin_depth = 10.9; // 12 mm plate minus blind-hole clearance and 0.6 mm wall.
    s.base.pin_clearance = 0.6;
    assert!(s.check().unwrap_err().contains("base.pin_clearance"));
    s.base.pin_clearance = 0.5;
    s.carriage.pin_diameter = 0.0;
    assert!(s.check().unwrap_err().contains("carriage.pin_diameter"));
    s.carriage.pin_diameter = 5.0;
    s.carriage.pin_depth = 10.0;
    s.carriage.thickness = 11.0;
    assert!(s.check().unwrap_err().contains("carriage.pin_depth"));
    s.carriage.thickness = 0.0;
    let m = Model::build(&s, 0.1).unwrap();
    assert_eq!(m.layout.dims.carriage[2], 12.0);
    check_datums(&m, false);
    check_datums(&m, true);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    s.carriage.block_shoulder = false;
    let plain = Model::build(&s, 0.1).unwrap();
    assert_eq!(plain.layout.dims.carriage[2], 10.0);
}

#[test]
fn large_outboard_pins_clear_the_switch_dog_without_overriding_manual_width() {
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        let mut s = example.spec();
        s.travel = 100.0;
        s.carriage.block_shoulder = true;
        s.carriage.shoulder_side = DatumSide::Outward;
        s.carriage.shoulder_kind = DatumKind::Pin;
        s.carriage.pin_diameter = 12.0;
        s.carriage.pin_depth = 8.0;
        s.carriage.datum_rail = DatumRail::Right;
        let compact = Model::build(&s, 0.1).unwrap().layout.dims.carriage[1];
        s.carriage.datum_rail = DatumRail::Left;
        let m = Model::build(&s, 0.1).unwrap();
        assert_eq!(m.spec.carriage.width, 0.0);
        assert!(m.layout.dims.carriage[1] > compact);
        check_datums(&m, true);
        assert!(m.clashes().is_empty(), "{:?}", m.clashes());
        s.carriage.width = compact;
        assert!(Model::build(&s, 0.1).err().unwrap().contains("滑塊定位銷"));
    }
}

#[test]
fn custom_dowels_match_their_own_blind_bores_on_both_plates() {
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        let mut s = example.spec();
        s.motor.side = Side::Left;
        (s.base.rail_shoulder, s.carriage.block_shoulder) = (true, true);
        (s.base.shoulder_kind, s.carriage.shoulder_kind) = (DatumKind::Pin, DatumKind::Pin);
        (s.base.pin_diameter, s.base.pin_depth) = (5.0, 4.5);
        (s.carriage.pin_diameter, s.carriage.pin_depth) = (6.0, 7.5);
        (s.base.shoulder_side, s.carriage.shoulder_side) = (DatumSide::Outward, DatumSide::Inward);
        s.carriage.datum_rail = DatumRail::Right;
        let restored: AxisSpec = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored, s);
        let m = Model::build(&restored, 0.1).unwrap();
        check_datums(&m, false);
        check_datums(&m, true);
        assert!(m.clashes().is_empty(), "{example:?}: {:?}", m.clashes());
        let slide = m.layout.parts.iter().find(|p| p.name == "滑台板").unwrap();
        // DXF group 40 is the radius. Layer names specify the depth of the hole,
        // which includes the 0.5 mm gap beyond the end of the installed pin.
        assert_eq!(layer_values(plate(&m), "CIRCLE", "PIN_5", "40"), [2.5; 4]);
        assert_eq!(layer_values(slide, "CIRCLE", "PIN_8_BACK", "40"), [3.0; 4]);
    }
}

#[test]
fn rib_widths_are_independent_in_the_solids_and_in_the_projected_edges() {
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        let mut s = example.spec();
        (s.base.rail_shoulder, s.carriage.block_shoulder) = (true, true);
        (s.base.shoulder_width, s.carriage.shoulder_width) = (2.5, 5.0);
        s.carriage.shoulder_side = DatumSide::Outward;
        let m = Model::build(&s, 0.1).unwrap();
        check_datums(&m, false);
        check_datums(&m, true);
        assert!(m.clashes().is_empty(), "{example:?}: {:?}", m.clashes());
        let slide = m.layout.parts.iter().find(|p| p.name == "滑台板").unwrap();
        let layer = format!("SHOULDER_{}_BACK", m.layout.dims.block_datum_drop.to_string().replace('.', "_"));
        // Sort the Y coordinates of the starting points of the projected lines.
        let mut base_y = layer_values(plate(&m), "LINE", "SHOULDER_2", "20");
        base_y.sort_by(f64::total_cmp);
        assert_eq!(base_y.len(), 4);
        for pair in base_y.chunks_exact(2) {
            assert!((pair[1] - pair[0] - 2.5).abs() < EPS);
        }
        let slide_y = layer_values(slide, "LINE", &layer, "20");
        assert_eq!(slide_y.len(), 4);
        let (low, high) = span(slide_y.into_iter());
        assert!((high - low - 5.0).abs() < EPS);
    }
}

#[test]
fn legacy_datum_rows_round_trip_as_left_and_right() {
    for (row, old, new) in [(DatumRail::Left, "front", "left"), (DatumRail::Right, "back", "right")] {
        for key in [old, new] {
            let spec: AxisSpec = serde_json::from_value(serde_json::json!({"carriage":{"datum_rail":key}})).unwrap();
            assert_eq!(spec.carriage.datum_rail, row);
            assert_eq!(serde_json::to_value(spec).unwrap()["carriage"]["datum_rail"], new);
        }
    }
}

#[test]
fn switching_the_block_row_moves_only_the_carriage_datum() {
    for (example, motor, kind) in [
        (Example::PlateRailScrew, Side::Left, DatumKind::Pin),
        (Example::PlateRailScrew, Side::Right, DatumKind::Rib),
        (Example::PlateSbrScrew, Side::Left, DatumKind::Rib),
        (Example::PlateSbrScrew, Side::Right, DatumKind::Pin),
    ] {
        let mut s = example.spec();
        (s.travel, s.motor.side) = (120.0, motor);
        (s.base.rail_shoulder, s.carriage.block_shoulder) = (true, true);
        (s.base.shoulder_kind, s.carriage.shoulder_kind) = (kind, kind);
        let [left, right] = [DatumRail::Left, DatumRail::Right].map(|row| {
            s.carriage.datum_rail = row;
            let m = Model::build(&s, 0.1).unwrap();
            assert_eq!(m.spec.block_datum_rail(), row);
            assert!(m.clashes().is_empty(), "{example:?} {motor:?} {row:?}: {:?}", m.clashes());
            let base = check_datums(&m, false);
            assert!(base.0 < -EPS && base.1 > EPS);
            (base, check_datums(&m, true))
        });
        let (base_left, (l_min, l_max)) = left;
        let (base_right, (r_min, r_max)) = right;
        assert_eq!(base_left, base_right);
        // From +X looking towards -X the left row is always at negative Y.
        assert!(l_max < -EPS && r_min > EPS);
        assert!((l_min + r_max).abs() < EPS && (l_max + r_min).abs() < EPS);
    }
}

#[test]
fn the_two_plates_locate_independently_and_only_one_row_of_blocks_is_constrained() {
    use DatumKind::{Pin, Rib};
    use DatumSide::{Inward, Outward};
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        for (split, motor, row, lower, upper) in [
            (false, Side::Left, DatumRail::Left, (Rib, Outward), (Pin, Inward)),
            (false, Side::Right, DatumRail::Right, (Rib, Inward), (Rib, Outward)),
            (false, Side::Right, DatumRail::Left, (Pin, Outward), (Rib, Inward)),
            (false, Side::Left, DatumRail::Right, (Pin, Inward), (Pin, Outward)),
            // Select the absent row in the saved options. The only guide must be used.
            (true, Side::Left, DatumRail::Left, (Pin, Outward), (Rib, Inward)),
            (true, Side::Right, DatumRail::Right, (Rib, Inward), (Pin, Outward)),
        ] {
            let mut s = example.spec();
            (s.travel, s.motor.side, s.guide.low_load, s.guide.split) = (120.0, motor, split, split);
            (s.base.rail_shoulder, s.carriage.block_shoulder) = (true, true);
            (s.base.shoulder_kind, s.base.shoulder_side) = lower;
            (s.carriage.shoulder_kind, s.carriage.shoulder_side) = upper;
            s.carriage.datum_rail = row;
            s.carriage.shoulder_height = 1.75;
            let case = format!("{example:?} split={split} {motor:?} {row:?} {lower:?} {upper:?}");
            let m = Model::build(&s, 0.1).unwrap_or_else(|err| panic!("{case}: {err}"));
            let only_rail = if motor == Side::Left { DatumRail::Right } else { DatumRail::Left };
            assert_eq!(m.spec.block_datum_rail(), if split { only_rail } else { row });
            assert_eq!(s.block_shoulder_height(), 1.75);
            assert_eq!(s.rail_shoulder_height(), 2.0);
            if s.guide.kind == GuideKind::Rail {
                assert!(m.layout.dims.block_datum_drop > s.carriage.shoulder_height, "missing spacer in {case}");
            }
            check_datums(&m, false);
            check_datums(&m, true);
            assert!(m.clashes().is_empty(), "{case}: {:?}", m.clashes());
        }
    }
}

#[test]
fn a_rack_clears_an_outward_datum_on_the_motor_side() {
    for (kind, spacing) in [(DatumKind::Pin, 0.0), (DatumKind::Rib, 61.0)] {
        let mut s = AxisSpec::default();
        s.drive.kind = cnc_gen::params::DriveKind::Rack;
        s.motor.face = Face::Back;
        s.guide.spacing = spacing;
        s.carriage.block_shoulder = true;
        s.carriage.shoulder_kind = kind;
        s.carriage.shoulder_side = DatumSide::Outward;
        s.carriage.datum_rail = DatumRail::Right;
        let m = Model::build(&s, 0.1).unwrap();
        check_datums(&m, true);
        assert!(m.clashes().is_empty(), "{kind:?}: {:?}", m.clashes());
        let pinion = m.layout.items.iter().find(|i| m.layout.parts[i.part].name == "小齒輪").unwrap();
        let nearest = m.layout.parts[pinion.part].solid.vertices.iter()
            .map(|&p| pinion.place.apply(p).y).fold(f64::INFINITY, f64::min);
        let edge = 0.5 * (m.layout.dims.spacing + rail(s.guide.rail).w);
        assert!(nearest >= edge + if kind == DatumKind::Pin { 4.0 } else { 3.0 });
    }
}

#[test]
fn a_small_belt_axis_fits_both_the_outward_dowels_and_all_four_payload_holes() {
    let mut s = Example::PlateRailScrew.spec();
    s.drive.kind = cnc_gen::params::DriveKind::Belt;
    s.motor.side = Side::Left;
    s.travel = 120.0;
    s.guide.rail = RailModel::Mgn9h;
    s.base.rail_shoulder = true;
    s.carriage.block_shoulder = true;
    s.carriage.shoulder_kind = DatumKind::Pin;
    s.carriage.shoulder_side = DatumSide::Outward;
    s.carriage.datum_rail = DatumRail::Right;
    let m = Model::build(&s, 0.1).unwrap();
    check_datums(&m, true);
    assert_eq!(m.layout.links.payload.len(), 4);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
}

#[test]
fn block_datums_work_without_base_datums_and_must_reach_below_the_chamfer() {
    let mut s = Example::PlateRailScrew.spec();
    assert!(s.supports_block_shoulder());
    assert_eq!(s.block_shoulder_height(), 0.0);
    s.carriage.block_shoulder = true;
    s.carriage.shoulder_kind = DatumKind::Pin;
    s.guide.blocks = 3;
    let restored: AxisSpec = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(restored, s);
    let m = Model::build(&restored, 0.1).unwrap();
    assert_eq!(m.spec.rail_shoulder_height(), 0.0);
    check_datums(&m, true);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    s.carriage.shoulder_height = 0.5;
    assert!(s.check().unwrap_err().contains("carriage.shoulder_height"));
}

#[test]
fn two_inner_shoulders_are_machined_into_the_plate_and_keep_the_mounting_holes() {
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        let mut s = example.spec();
        assert!(s.supports_rail_shoulder());
        let flat = Model::build(&s, 0.1).unwrap();
        s.base.rail_shoulder = true;
        assert_eq!(s.rail_shoulder_height(), 2.0);
        let m = Model::build(&s, 0.1).unwrap();
        check_inner_edges(&m);
        assert_eq!(m.layout.dims.carriage_z, flat.layout.dims.carriage_z);
        assert_eq!(m.layout.dims.spacing, flat.layout.dims.spacing);
        assert_eq!(m.layout.dims.base_width, flat.layout.dims.base_width);
        assert_eq!(m.layout.dims.base_height, s.base.thickness);
        assert_eq!(mounting_holes(plate(&m)), mounting_holes(plate(&flat)));
        assert!(plate(&m).mass() > plate(&flat).mass());
        assert!(m.mass() > flat.mass());
    }
}

#[test]
fn split_layout_places_the_single_shoulder_towards_the_screw_on_either_motor_side() {
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        let mut s = example.spec();
        (s.travel, s.guide.low_load, s.guide.split) = (120.0, true, true);
        (s.base.rail_shoulder, s.base.shoulder_height) = (true, 1.5);
        for side in [Side::Left, Side::Right] {
            s.motor.side = side;
            check_inner_edges(&Model::build(&s, 0.1).unwrap());
        }
    }
}

#[test]
fn missing_or_inapplicable_shoulder_settings_keep_the_original_geometry() {
    let mut s: AxisSpec = serde_json::from_str(r#"{"base":{"thickness":12},"carriage":{"length":0}}"#).unwrap();
    assert!(!s.base.rail_shoulder);
    assert!(!s.carriage.block_shoulder);
    assert_eq!(s.carriage.shoulder_height, 2.0);
    assert_eq!((s.base.pin_diameter, s.base.pin_depth, s.base.shoulder_width), (4.0, 6.0, 3.0));
    assert_eq!((s.carriage.pin_diameter, s.carriage.pin_depth, s.carriage.shoulder_width), (4.0, 6.0, 3.0));
    assert_eq!((s.base.shoulder_kind, s.base.shoulder_side), (DatumKind::Rib, DatumSide::Inward));
    assert_eq!(s.base.shoulder_height, 2.0);
    assert_eq!(s.rail_shoulder_height(), 0.0);
    s.base.rail_shoulder = true;
    for invalid in [-1.0, 0.0, 99.0] {
        s.base.shoulder_height = invalid;
        assert!(Model::build(&s, 0.1).is_err(), "accepted {invalid} mm");
    }
    for example in [Example::ExtrusionRailBelt, Example::PlateShaftScrew] {
        let mut s = example.spec();
        assert!(!s.supports_rail_shoulder());
        assert_eq!(s.supports_block_shoulder(), example == Example::ExtrusionRailBelt);
        let flat = Model::build(&s, 0.1).unwrap();
        if example == Example::PlateShaftScrew {
            s.carriage.block_shoulder = true;
            assert_eq!(s.block_shoulder_height(), 0.0);
        }
        (s.base.rail_shoulder, s.base.shoulder_height) = (true, 1.75);
        assert_eq!(s.rail_shoulder_height(), 0.0);
        assert_eq!(serde_json::from_str::<AxisSpec>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
        let m = Model::build(&s, 0.1).unwrap();
        assert!((m.mass() - flat.mass()).abs() < EPS);
    }
}

#[test]
fn raised_datums_have_a_separate_dxf_layer_and_the_original_hole_view() {
    let mut s = Example::PlateRailScrew.spec();
    let drawing = |spec: &AxisSpec| cnc_gen::dxf::drawing(plate(&Model::build(spec, 0.1).unwrap())).unwrap();
    let flat = drawing(&s);
    assert!(!flat.contains("SHOULDER_"));
    (s.base.rail_shoulder, s.base.shoulder_height) = (true, 1.5);
    let stepped = drawing(&s);
    assert_eq!(stepped.matches("LINE\n8\nSHOULDER_1_5\n").count(), 4);
    assert!(stepped.contains("LINE\n8\nSECTION\n"));
    assert_eq!(stepped.matches("CIRCLE\n8\nTHRU\n").count(), flat.matches("CIRCLE\n8\nTHRU\n").count());
    assert!(stepped.contains("CIRCLE\n8\nCBORE_"));
}

#[test]
fn dxf_distinguishes_top_and_bottom_pin_bores_and_includes_the_spacer_in_the_rib() {
    let mut s = Example::PlateRailScrew.spec();
    s.base.rail_shoulder = true;
    s.base.shoulder_kind = DatumKind::Pin;
    s.carriage.block_shoulder = true;
    let on_slide = |m: &Model| {
        let p = m.layout.parts.iter().find(|p| p.name == "滑台板").unwrap();
        cnc_gen::dxf::drawing(p).unwrap()
    };
    let m = Model::build(&s, 0.1).unwrap();
    let base = cnc_gen::dxf::drawing(plate(&m)).unwrap();
    assert_eq!(base.matches("CIRCLE\n8\nPIN_6_5\n").count(), 4);
    let rib = on_slide(&m);
    let drop = m.layout.dims.block_datum_drop;
    assert!(drop > s.carriage.shoulder_height);
    let layer = format!("LINE\n8\nSHOULDER_{}_BACK\n", drop.to_string().replace('.', "_"));
    assert_eq!(rib.matches(&layer).count(), 4);
    assert!(rib.contains("LINE\n8\nSECTION\n"));
    s.carriage.shoulder_kind = DatumKind::Pin;
    let pins = on_slide(&Model::build(&s, 0.1).unwrap());
    assert!(!pins.contains("SHOULDER_"));
    assert_eq!(pins.matches("CIRCLE\n8\nPIN_6_5_BACK\n").count(), 4);
}

#[test]
fn the_lowest_block_has_relief_and_excessive_heights_are_rejected_for_each_foot() {
    let mut s = Example::PlateRailScrew.spec();
    (s.base.rail_shoulder, s.guide.rail) = (true, RailModel::Mgn9h);
    let m = Model::build(&s, 0.1).unwrap();
    check_inner_edges(&m);
    let face = 0.5 * (m.layout.dims.spacing - rail(s.guide.rail).wr);
    for p in &plate(&m).body.as_ref().unwrap().solid.vertices {
        if p.z > 1.8 + EPS {
            assert!((p.y.abs() - face).abs() < 0.5);
        }
    }
    (s.travel, s.guide.low_load, s.guide.split, s.motor.side) = (120.0, true, true, Side::Left);
    check_inner_edges(&Model::build(&s, 0.1).unwrap());
    s.base.shoulder_height = 2.1;
    assert!(Model::build(&s, 0.1).err().unwrap().contains("base.shoulder_height"));
    // Unlike a rib, a round pin cannot be relieved under the passing block.
    (s.base.shoulder_kind, s.base.shoulder_height) = (DatumKind::Pin, 2.0);
    assert!(Model::build(&s, 0.1).err().unwrap().contains("base.shoulder_height"));
    s.base.shoulder_height = 1.8;
    let pinned = Model::build(&s, 0.1).unwrap();
    check_datums(&pinned, false);
    assert!(pinned.clashes().is_empty(), "{:?}", pinned.clashes());
    s = Example::PlateSbrScrew.spec();
    (s.base.rail_shoulder, s.base.shoulder_height) = (true, 5.1);
    assert!(Model::build(&s, 0.1).err().unwrap().contains("base.shoulder_height"));
}
