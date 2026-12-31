//! Verify the actual STEP cylinders in the assembled frame, including reversed axes.

use cnc_gen::asm::{Item, Motion, Source};
use cnc_gen::brep::Surface;
use cnc_gen::catalog::{M2, M3, M4, M5, M6};
use cnc_gen::geom::V3;
use cnc_gen::model::Model;
use cnc_gen::params::{AxisSpec, Cover, CoverKind, CoverSides, Example, Side};

const EPS: f64 = 1e-6;
const TABS: [&str; 2] = ["護罩固定端鎖片", "護罩滑台端鎖片"];

/// Project each coaxial cylinder onto the drill line. Each half of a round
/// bore has its own face, but their two axial spans count as one feature.
fn cylinders(m: &Model, x: f64, entry: V3, dir: V3, diameter: f64, inside: bool, name: Option<&str>) -> Vec<(usize, f64, f64)> {
    let mut hits = Vec::new();
    for (index, item) in m.layout.items.iter().enumerate() {
        let part = &m.layout.parts[item.part];
        if let Some(wanted) = name {
            if part.name != wanted { continue; }
        } else if part.source != Source::Screw {
            continue;
        }
        let solid = &part.solid;
        let to = item.mover([x, 0.0, 0.0]);
        for face in &solid.faces {
            let Surface::Cylinder { origin, axis, radius, .. } = &face.surface else { continue };
            if face.same_sense == inside || (2.0 * radius - diameter).abs() > EPS { continue; }
            if (to(*origin) - entry).cross(dir).norm() > EPS || (to(*origin + *axis) - to(*origin)).cross(dir).norm() > EPS {
                continue;
            }
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for &(e, _) in face.loops.iter().flatten() {
                let edge = &solid.edges[e];
                for vertex in [edge.v0, edge.v1] {
                    let d = (to(solid.vertices[vertex]) - entry).dot(dir);
                    lo = lo.min(d);
                    hi = hi.max(d);
                }
            }
            if !hits.contains(&(index, lo, hi)) { hits.push((index, lo, hi)); }
        }
    }
    hits
}

/// Opposing coplanar faces must overlap strictly along all six in-plane
/// edge normals. A bellows touching a tab along just one crease fails.
fn face_contact(a: [V3; 3], b: [V3; 3]) -> bool {
    let normal = |[p, q, r]: [V3; 3]| (q - p).cross(r - p).normalized();
    let n = normal(a);
    if b.iter().any(|&p| (p - a[0]).dot(n).abs() > EPS) || n.dot(normal(b)) > -1.0 + EPS {
        return false;
    }
    [a, b].into_iter().all(|t| (0..3).all(|i| {
        let axis = n.cross(t[(i + 1) % 3] - t[i]).normalized();
        let range = |tri: [V3; 3]| {
            let [u, v, w] = tri.map(|p| p.dot(axis));
            (u.min(v).min(w), u.max(v).max(w))
        };
        let ((lo, hi), (p, q)) = (range(a), range(b));
        hi.min(q) - lo.max(p) > EPS
    }))
}

fn check_mounts(s: &AxisSpec) {
    let m = Model::build(s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    let installed = (0..2).filter(|&i| s.cover.enabled(i)).count();
    for name in TABS {
        let tabs = m.layout.items.iter().map(|item| &m.layout.parts[item.part]).filter(|part| part.name == name);
        assert_eq!(tabs.clone().count(), 2 * installed, "{name}");
        for part in tabs {
            assert_eq!(part.body.as_ref().unwrap().cuts.len(), 2, "{name} must have two holes");
        }
    }
    let motor = if s.motor.side == Side::Right { 1.0 } else { -1.0 };
    let limit = m.half() + s.crash();
    for x in [-limit, 0.0, 0.41 * m.half(), limit] {
        let mut screws = Vec::new();
        let mut tabs = Vec::new();
        let faces = |item: &Item| {
            let to = item.mover([x, 0.0, 0.0]);
            m.layout.parts[item.part].mesh.triangles().map(move |t| t.map(&to))
        };
        for (i, side) in [-motor, motor].into_iter().enumerate() {
            for (joint, tab) in TABS.into_iter().enumerate() {
                let moving = joint == 1;
                let d = &m.layout.dims;
                let end = if moving { x + side * 0.5 * d.carriage[0] } else {
                    side * (0.5 * d.base_length + c.extension[i]) - d.travel_center
                };
                let rim: Vec<_> = m.layout.items.iter().filter(|item| {
                    item.place.x * side > 0.0 && match item.motion {
                        Motion::Bellows(_) => true,
                        Motion::Section(f) => f == joint as f64,
                        _ => false,
                    }
                }).flat_map(faces).filter(|t| t.iter().any(|p| (p.x - end).abs() < EPS)).collect();
                let target = if moving { "滑台板" } else if c.extension[i] > 0.0 {
                    "護罩延伸支架"
                } else {
                    ["尾端板", "馬達端板"][i]
                };
                for (k, hole) in c.mounts[i][joint].iter().enumerate() {
                    assert_eq!(hole.is_some(), s.cover.enabled(i), "end {i}, {tab}");
                    let Some(b) = hole else { continue };
                    let metric = [M2, M3, M4, M5, M6].into_iter().find(|m| m.d == b.diameter).unwrap();
                    assert_eq!(b.clearance, metric.clear);
                    assert!((b.dir.norm() - 1.0).abs() < EPS);
                    assert!(side * b.at.x > 0.0, "wrong physical end for {target} at {:?}", b.at);
                    let at = b.at + V3::X * if moving { x } else { 0.0 };
                    let taps = cylinders(&m, x, at, b.dir, metric.tap, true, Some(target));
                    let tap = taps.iter().find(|(_, lo, hi)| lo.abs() < EPS && *hi > EPS)
                        .unwrap_or_else(|| panic!("no matching tap in {target} at {at:?}, X={x}: {taps:?}"));
                    assert!((tap.2 - b.depth).abs() < EPS);
                    let clear = cylinders(&m, x, at, b.dir, b.clearance, true, Some(tab));
                    let hole = clear.iter().find(|(_, lo, hi)| *lo < -EPS && hi.abs() < EPS)
                        .unwrap_or_else(|| panic!("no clearance hole against {target} at {at:?}, X={x}: {clear:?}"));
                    if k % 2 == 0 {
                        assert!(!tabs.contains(&hole.0), "two pairs share one {tab}");
                        tabs.push(hole.0);
                        assert!(faces(&m.layout.items[hole.0]).any(|a| rim.iter().any(|&b| face_contact(a, b))),
                            "{tab} at {at:?} has no contact area with cover {i}, X={x}");
                    } else {
                        assert_eq!(tabs.last(), Some(&hole.0), "pair on different {tab} parts, end {i}");
                    }
                    let bolts = cylinders(&m, x, at, b.dir, b.diameter, false, None);
                    let screw = bolts.iter().find(|(_, lo, hi)| {
                        (*lo - hole.1).abs() < EPS && *hi > EPS && (hi - lo - b.length).abs() < EPS
                    }).unwrap_or_else(|| panic!("no seated screw through {tab} at {at:?}, X={x}: {bolts:?}"));
                    assert!(b.through || screw.2 <= tap.2 + EPS, "screw bottoms in {target}");
                    assert!(!screws.contains(&screw.0), "two mounting points share a screw");
                    screws.push(screw.0);
                }
            }
        }
        assert_eq!(tabs.len(), 4 * installed);
        assert_eq!(screws.len(), 8 * installed);
    }
    assert!(m.clashes().is_empty(), "{:?} {:?}", s.motor.side, m.clashes());
}

#[test]
fn each_installed_cover_has_fixed_and_moving_mounts() {
    for side in [Side::Left, Side::Right] {
        let mut s = AxisSpec::default();
        s.motor.side = side;
        for (kind, sides) in [(CoverKind::UShape, CoverSides::Tail), (CoverKind::Bellows, CoverSides::Motor)] {
            s.cover = Cover { kind, sides, ..Cover::default() };
            check_mounts(&s);
        }
        s.cover = Cover {
            kind: CoverKind::Roof, scissors: true, kind_motor: Some(CoverKind::Bellows),
            economy: true, extension_tail: Some(0.0), extension_motor: Some(20.0), ..Cover::default()
        };
        check_mounts(&s);
    }
}

#[test]
fn offset_drive_and_split_guide_tabs_contact_the_cover() {
    for (example, kind, economy) in [
        (Example::HeavyBallScrew, CoverKind::Roof, true),
        (Example::HeavyBallScrew, CoverKind::Bellows, false),
        (Example::PlateSplitScrew, CoverKind::Bellows, false),
    ] {
        let mut s = example.spec();
        s.motor.side = Side::Left;
        s.cover = Cover { kind, economy, ..Cover::default() };
        check_mounts(&s);
    }
}

#[test]
fn very_short_bellows_stagger_the_two_connections() {
    for (example, closed, economy) in [
        (Example::PlateSplitScrew, 1.0, false),
        (Example::HeavyBallScrew, 3.0, false),
        (Example::ExtrusionRailBelt, 5.0, true),
    ] {
        let mut s = example.spec();
        s.cover = Cover { kind: CoverKind::Bellows, closed, economy, ..Cover::default() };
        check_mounts(&s);
    }
}

#[test]
fn disabled_cover_ends_leave_no_tabs_or_unused_end_plate_holes() {
    let mut s = AxisSpec::default();
    let bare = Model::build(&s, 0.1).unwrap();
    assert!(bare.layout.items.iter().all(|i| !TABS.contains(&bare.layout.parts[i.part].name.as_str())));
    let holes = |m: &Model, name: &str| {
        m.layout.parts.iter().find(|p| p.name == name).unwrap().body.as_ref().unwrap().cuts.len()
    };
    for (sides, used, unused) in [(CoverSides::Motor, "馬達端板", "尾端板"), (CoverSides::Tail, "尾端板", "馬達端板")] {
        s.cover = Cover { kind: CoverKind::UShape, sides, ..Cover::default() };
        let m = Model::build(&s, 0.1).unwrap();
        assert_eq!(holes(&m, unused), holes(&bare, unused));
        assert_eq!(holes(&m, used), holes(&bare, used) + 4);
        assert_eq!(holes(&m, "滑台板"), holes(&bare, "滑台板") + 4);
    }
}
