//! Check the assembled scissor pivots in world coordinates, including moving axes.

use cnc_gen::asm::{Item, Motion, Of, Part, Spot};
use cnc_gen::brep::Surface;
use cnc_gen::geom::{Placement, V3};
use cnc_gen::model::Model;
use cnc_gen::params::{AxisSpec, Cover, CoverKind, CoverSides, Pose, Side, TableSpec, TravelMode};
use cnc_gen::table::Table;

const EPS: f64 = 1e-6;

#[test]
fn inverted_coupler_hub_follows_the_spider_during_the_scissor_stroke() {
    use cnc_gen::params::{CouplerKind, Example, PulleyDrive};
    for side in [Side::Left, Side::Right] {
        let mut s = Example::ExtrusionRailBelt.spec();
        s.motor.side = side;
        s.motor.pulley = PulleyDrive::Coupler;
        s.motor.coupler.kind = CouplerKind::Jaw;
        s.cover = Cover { kind: CoverKind::UShape, scissors: true, sides: CoverSides::Tail, ..Cover::default() };
        let m = Model::build(&s, 0.1).unwrap();
        let coupling: Vec<_> = m.layout.items.iter()
            .filter(|i| m.layout.parts[i.part].name.starts_with("聯軸器"))
            .map(|i| match i.motion {
                Motion::Spin(rate) => i.place.axis * rate,
                _ => panic!("stationary coupler part"),
            }).collect();
        assert_eq!(coupling.len(), 3);
        assert!(coupling[0].norm() > EPS);
        assert!(coupling.iter().all(|v| (*v - coupling[0]).norm() < EPS));
        assert!(m.clashes().is_empty(), "{side:?} {:?}", m.clashes());
    }
}

/// The two bars are at different elevations on the same pin.
fn on_axis(point: V3, pin: Placement) -> bool {
    (point - pin.apply(V3::ZERO)).cross(pin.axis).norm() < EPS
}

/// Check one installed mechanism. Work from the hole positions on the rigid
/// links rather than reproducing the angle calculation from Item::placed.
fn check_mechanism(parts: &[Part], items: &[Item], n: usize, length: f64, poses: &[Spot]) {
    let named = |prefix: &str| -> Vec<&Item> {
        items.iter().filter(|i| parts[i.part].name.starts_with(prefix)).collect()
    };
    let links = named("剪刀連桿");
    let mut centers = named("剪刀中心銷");
    let joints = named("剪刀關節銷");
    assert_eq!(links.len(), 2 * n);
    assert_eq!(centers.len(), n);
    assert_eq!(joints.len(), 2 * (n - 1));
    assert_eq!(links.iter().filter(|i| parts[i.part].name.contains("半桿")).count(), 4);
    assert!(length.is_finite() && length > 0.0);
    for part in parts.iter().filter(|p| p.name.starts_with("剪刀")) {
        assert_eq!(part.mesh.open_edges(), 0, "{} {}", part.name, part.spec);
        assert!(part.mesh.volume() > 0.0, "{} {}", part.name, part.spec);
    }

    let gaps = (n - 1) as f64;
    centers.sort_by(|a, b| a.motion.follow().total_cmp(&b.motion.follow()));
    for (k, pin) in centers.iter().enumerate() {
        assert_eq!(pin.motion, Motion::Section(k as f64 / gaps));
    }
    for pin in &joints {
        assert!(matches!(pin.motion, Motion::Scissor { joint: true, .. }));
    }
    let mut pairs = vec![Vec::new(); n];
    for link in links {
        let Motion::Scissor { follow, length: span, gaps: steps, joint: false, .. } = link.motion else {
            panic!("unexpected link motion: {:?}", link.motion);
        };
        assert_eq!(steps, gaps);
        assert!((span - length).abs() < EPS);
        let k = (follow * gaps).round() as usize;
        assert!((follow - k as f64 / gaps).abs() < EPS);
        // Inward-facing cylinders are the bores, not the rounded ends of the bar.
        let bore = |x: f64| parts[link.part].solid.faces.iter().any(|face| {
            matches!(&face.surface, Surface::Cylinder { origin, axis, .. }
                if !face.same_sense && axis.cross(V3::Z).norm() < EPS && (*origin - V3::X * x).xy_norm() < EPS)
        });
        assert!(bore(0.0), "missing center hole at section {k}");
        assert_eq!(bore(-0.5 * length), k > 0, "negative arm at section {k}");
        assert_eq!(bore(0.5 * length), k + 1 < n, "positive arm at section {k}");
        pairs[k].push(link);
    }

    for &pos in poses {
        let pins: Vec<_> = joints.iter().map(|i| i.placed(pos)).collect();
        // Each joint must receive one positive and one negative endpoint,
        // with neither endpoint matching any other joint.
        let mut hits = vec![[0; 2]; pins.len()];
        for (k, pair) in pairs.iter().enumerate() {
            assert_eq!(pair.len(), 2);
            let center = centers[k].placed(pos);
            let mut levels = [0.0; 2];
            for (layer, bar) in pair.iter().enumerate() {
                let place = bar.placed(pos);
                let origin = place.apply(V3::ZERO);
                assert!(on_axis(origin, center), "off center: {k} at {pos:?}");
                assert!(place.axis.cross(center.axis).norm() < EPS);
                levels[layer] = origin.dot(center.axis);
                for (end, x) in [-0.5 * length, 0.5 * length].into_iter().enumerate() {
                    if (k == 0 && end == 0) || (k + 1 == n && end == 1) { continue; }
                    let point = place.apply(V3::X * x);
                    let mut matches = pins.iter().enumerate().filter(|(_, pin)| on_axis(point, **pin));
                    let (j, pin) = matches.next().unwrap_or_else(|| panic!("unconnected hole: {point:?}, section {k}, pose {pos:?}"));
                    assert!(matches.next().is_none(), "coincident pins at {pos:?}");
                    assert!(place.axis.cross(pin.axis).norm() < EPS);
                    let joint_follow = (k as f64 + end as f64 - 0.5) / gaps;
                    assert!((joints[j].motion.follow() - joint_follow).abs() < EPS);
                    hits[j][end] += 1;
                }
            }
            assert!((levels[0] - levels[1]).abs() > EPS, "links share a layer at {k}");
        }
        assert!(hits.iter().all(|&h| h == [1, 1]), "{pos:?}: {hits:?}");
    }
}

#[test]
fn every_link_stays_on_its_pins_through_the_stroke_and_overrun() {
    for side in [Side::Left, Side::Right] {
        for (end, sides, kind, sections) in [
            (0, CoverSides::Tail, CoverKind::UShape, 2),
            (1, CoverSides::Motor, CoverKind::Roof, 6),
        ] {
            let mut s = AxisSpec {
                travel: 180.0,
                cover: Cover { kind, sides, sections, scissors: true, ..Cover::default() },
                ..AxisSpec::default()
            };
            s.motor.side = side;
            let m = Model::build(&s, 0.1).unwrap();
            let d = m.layout.dims.cover.unwrap();
            assert_eq!(d.counts[end], sections);
            assert_eq!(d.scissors_length[1 - end], 0.0);
            let limit = m.half() + s.crash();
            let poses = [-limit, -m.half(), -0.37 * m.half(), 0.0, 0.63 * m.half(), m.half(), limit].map(|x| [x, 0.0, 0.0]);
            check_mechanism(&m.layout.parts, &m.layout.items, sections as usize, d.scissors_length[end], &poses);
            assert!(m.clashes().is_empty(), "{side:?} {kind:?}: {:?}", m.clashes());
        }
    }
}

#[test]
fn both_stacks_round_trip_and_a_short_manual_stack_is_rejected() {
    let mut s = AxisSpec {
        cover: Cover { kind: CoverKind::UShape, kind_motor: Some(CoverKind::Roof), sections_tail: Some(4), sections_motor: Some(6), scissors: true, ..Cover::default() },
        ..AxisSpec::default()
    };
    let m = Model::build(&s, 0.1).unwrap();
    let d = &m.layout.dims;
    let before = d.cover.unwrap();
    assert!(before.scissors_length.iter().all(|&length| length > 0.0));
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    s.travel_mode = TravelMode::Mechanical;
    s.travel = d.mechanical_travel;
    let inverse = Model::build(&s, 0.1).unwrap();
    assert!((inverse.layout.dims.usable_travel - d.usable_travel).abs() < EPS);
    let after = inverse.layout.dims.cover.unwrap();
    assert_eq!(before.counts, after.counts);
    for i in 0..2 {
        assert!((before.closed_lengths[i] - after.closed_lengths[i]).abs() < EPS);
        assert!((before.scissors_length[i] - after.scissors_length[i]).abs() < EPS);
    }
    s.travel_mode = TravelMode::Usable;
    s.travel = d.usable_travel;
    s.cover.closed_tail = Some(before.closed_lengths[0] - 1.0);
    let error = Model::build(&s, 0.1).err().expect("short stack must fail");
    assert!(error.contains("收合") && error.contains("尾端"), "{error}");
}

#[test]
fn bellows_and_disabled_steel_never_create_scissor_parts() {
    let s = AxisSpec {
        cover: Cover { kind: CoverKind::Bellows, kind_motor: Some(CoverKind::Roof), scissors: true, scissors_motor: Some(false), ..Cover::default() },
        ..AxisSpec::default()
    };
    let m = Model::build(&s, 0.1).unwrap();
    assert_eq!(m.layout.dims.cover.unwrap().scissors_length, [0.0; 2]);
    assert!(!m.layout.parts.iter().any(|p| p.name.starts_with("剪刀")));
    assert!(!m.layout.items.iter().any(|i| matches!(i.motion, Motion::Scissor { .. })));
}

#[test]
fn side_mounted_y_linkage_follows_both_table_axes() {
    let mut s = TableSpec { y_pose: Pose::OnSide, ..TableSpec::default() };
    s.y.motor.side = Side::Left;
    s.y.cover = Cover { kind: CoverKind::UShape, sides: CoverSides::Tail, sections: 5, scissors: true, ..Cover::default() };
    let t = Table::build(&s, 0.1).unwrap();
    let d = t.axes[1].layout.dims.cover.unwrap();
    let [x, y, _] = t.reach();
    let poses = [[-x, y, 0.0], [0.0; 3], [0.5 * x, -0.37 * y, 0.0], [x, -y, 0.0]];
    check_mechanism(&t.parts, &t.items, 5, d.scissors_length[0], &poses);
    let fixed = t.items.iter().find(|i| t.parts[i.part].name == "剪刀中心銷" && i.motion == Motion::Section(0.0)).unwrap();
    assert_eq!(fixed.of, Of::Y);
    let delta = fixed.placed([x, y, 0.0]).apply(V3::ZERO) - fixed.place.apply(V3::ZERO);
    assert!((delta - V3::X * x).norm() < EPS);
}
