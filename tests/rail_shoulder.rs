//! Check the locating faces in assembly coordinates, including mirrored and split axes.

use cnc_gen::asm::{Item, Motion, Part};
use cnc_gen::brep::Surface;
use cnc_gen::catalog::{M6, rail};
use cnc_gen::geom::V3;
use cnc_gen::model::Model;
use cnc_gen::params::{AxisSpec, DatumKind, DatumSide, Example, Face, GuideKind, RailModel, Side};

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
fn pin_axes(m: &Model, item: &Item) -> Vec<V3> {
    m.layout.parts[item.part].solid.faces.iter().filter_map(|f| {
        let Surface::Cylinder { origin, axis, radius, .. } = &f.surface else { return None };
        ((*radius - 2.0).abs() < EPS && item.place.apply_dir(*axis).z.abs() > 1.0 - EPS)
            .then(|| item.place.apply(*origin))
    }).collect()
}

fn check_datums(m: &Model, upper: bool) {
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
    let named = |name: &str| -> Vec<&Item> { l.items.iter().filter(|i| l.parts[i.part].name == name).collect() };
    let carriers = named(carrier);
    assert_eq!(carriers.len(), 1);
    let holder = carriers[0];
    assert_eq!(holder.motion, if upper { Motion::Slide } else { Motion::Fixed });
    assert_eq!(l.parts[holder.part].mesh.open_edges(), 0);
    let points = |i: &Item| l.parts[i.part].solid.vertices.iter().map(|&p| i.place.apply(p)).collect::<Vec<_>>();
    let raised: Vec<_> = points(holder).into_iter().filter(|p| (p.z - z) * sign > EPS).collect();
    let targets: Vec<_> = named(target).into_iter().filter(|i| {
        !upper || s.low_load() || (i.place.y < 0.0) == (s.carriage.datum_rail == Face::Front)
    }).collect();
    assert_eq!(targets.len(), (if upper { s.guide.blocks } else { s.guide_count() }) as usize);
    let pins = named(pin);
    assert_eq!(pins.len(), if kind == DatumKind::Pin { 2 * targets.len() } else { 0 });
    let holes = pin_axes(m, holder);
    let mut centers: Vec<V3> = Vec::new();
    for item in pins {
        assert_eq!(item.motion, holder.motion);
        let center = pin_axes(m, item)[0];
        assert!(holes.iter().any(|&h| (h - center).xy_norm() < EPS), "missing hole at {center:?}");
        assert!(centers.iter().all(|&p| (p - center).xy_norm() > EPS));
        let (buried, exposed) = span(points(item).iter().map(|p| (p.z - z) * sign));
        assert!(buried < 0.0 && (exposed - depth).abs() < EPS);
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
            let hits = centers.iter().filter(|p| (p.y - contact - dir * 2.0).abs() < EPS && p.x > start && p.x < end).count();
            assert_eq!(hits, 2, "{pin} at Y={contact} on {target} from {start} to {end}");
        } else if !upper || index == 0 {
            // All blocks in a row share a locating face on the underside of the carriage.
            let mut ends = [false; 2];
            for p in &raised {
                if (p.y - l.dims.screw_y) * inward >= 0.0 { continue; }
                accounted += 1;
                assert!((p.y - contact) * dir >= -EPS, "rib at {p:?} crosses Y={contact}");
                if (p.y - contact).abs() < EPS && ((p.z - z) * sign - depth).abs() < EPS {
                    let reach = if upper { l.dims.block_shift } else { m.half() };
                    ends[0] |= p.x < -reach;
                    ends[1] |= p.x > reach;
                }
            }
            assert_eq!(ends, [true; 2], "missing {carrier} locating face at Y={contact} for {:?}", s.motor.side);
        }
    }
    assert_eq!(accounted, raised.len(), "unexpected raised edge on the other side of the screw");
}

fn check_inner_edges(m: &Model) {
    check_datums(m, false);
    assert!(mounting_holes(plate(m)) >= 2);
    assert!(m.clashes().is_empty(), "{:?} {:?} {:?}", m.spec.guide.kind, m.spec.motor.side, m.clashes());
}

#[test]
fn the_two_plates_locate_independently_and_only_one_row_of_blocks_is_constrained() {
    use DatumKind::{Pin, Rib};
    use DatumSide::{Inward, Outward};
    for example in [Example::PlateRailScrew, Example::PlateSbrScrew] {
        for (split, motor, row, lower, upper) in [
            (false, Side::Left, Face::Front, (Rib, Outward), (Pin, Inward)),
            (false, Side::Right, Face::Back, (Rib, Inward), (Rib, Outward)),
            (false, Side::Right, Face::Front, (Pin, Outward), (Rib, Inward)),
            (false, Side::Left, Face::Back, (Pin, Inward), (Pin, Outward)),
            // Select the absent row in the saved options. The only guide must be used.
            (true, Side::Left, Face::Front, (Pin, Outward), (Rib, Inward)),
            (true, Side::Right, Face::Back, (Rib, Inward), (Pin, Outward)),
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
        s.carriage.datum_rail = Face::Back;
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
    s.carriage.datum_rail = Face::Back;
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
