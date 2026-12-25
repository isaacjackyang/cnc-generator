//! Finds parts that take up the same space, with the carriages in the middle and at all mechanical ends.

use crate::asm::{Item, Motion, Part, Source, Spot};
use crate::geom::*;
use std::borrow::Cow;

/// Rays in both directions through the space that two boxes share.
const RAYS: usize = 26;
/// Fits and the chords of curved faces overlap by less than this [mm].
const DEPTH: f64 = 0.08;

#[derive(Clone, Debug)]
pub struct Clash {
    pub parts: [String; 2],
    pub at: V3,
    /// Places of the carriages.
    pub pos: Spot,
}

#[derive(Clone)]
struct Shape {
    tris: Vec<[V3; 3]>,
    lo: V3,
    hi: V3,
}

fn get(p: V3, k: usize) -> f64 {
    [p.x, p.y, p.z][k]
}

impl Shape {
    fn moved(&self, d: V3) -> Shape {
        Shape { tris: self.tris.iter().map(|t| t.map(|p| p + d)).collect(), lo: self.lo + d, hi: self.hi + d }
    }
}

fn shape(part: &Part, item: &Item, pos: Spot) -> Shape {
    let place = item.placed(pos);
    let to = place.mover();
    let tris: Vec<[V3; 3]> = part.slim.as_ref().unwrap_or(&part.mesh).triangles().map(|t| t.map(&to)).collect();
    let (mut lo, mut hi) = (v3(f64::MAX, f64::MAX, f64::MAX), v3(f64::MIN, f64::MIN, f64::MIN));
    for p in tris.iter().flatten() {
        lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    Shape { tris, lo, hi }
}

/// Distance of a point to a triangle.
fn distance(p: V3, [a, b, c]: &[V3; 3]) -> f64 {
    let n = (*b - *a).cross(*c - *a);
    let edge = |a: V3, b: V3| {
        let d = b - a;
        let l = d.dot(d);
        let t = if l > 0.0 { ((p - a).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 };
        p.dist(a + d * t)
    };
    let inside = [(*a, *b), (*b, *c), (*c, *a)].iter().all(|(a, b)| (*b - *a).cross(p - *a).dot(n) >= 0.0);
    if inside && n.norm() > 0.0 { ((p - *a).dot(n) / n.norm()).abs() } else { edge(*a, *b).min(edge(*b, *c)).min(edge(*c, *a)) }
}

/// Ranges inside of a shape along the axis `w` for every ray.
fn inside(s: &Shape, u: usize, v: usize, w: usize, lo: [f64; 2], step: [f64; 2]) -> Vec<Vec<(f64, f64)>> {
    let mut hits: Vec<Vec<(f64, f64)>> = vec![Vec::new(); RAYS * RAYS];
    for t in &s.tris {
        let p = t.map(|q| (get(q, u), get(q, v)));
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-12 {
            continue;
        }
        let range = |k: usize| {
            let c = |i: usize| if k == 0 { p[i].0 } else { p[i].1 };
            let at = |x: f64| (x - lo[k]) / step[k] - 0.5;
            let from = at(c(0).min(c(1)).min(c(2))).ceil().max(0.0) as usize;
            let to = at(c(0).max(c(1)).max(c(2))).floor();
            from..if to < 0.0 { 0 } else { (to as usize + 1).min(RAYS) }
        };
        for i in range(0) {
            for k in range(1) {
                let q = (lo[0] + (i as f64 + 0.5) * step[0], lo[1] + (k as f64 + 0.5) * step[1]);
                let side = |a: (f64, f64), b: (f64, f64)| ((b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0)) / area;
                let (w0, w1, w2) = (side(p[1], p[2]), side(p[2], p[0]), side(p[0], p[1]));
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    hits[i * RAYS + k].push((w0 * get(t[0], w) + w1 * get(t[1], w) + w2 * get(t[2], w), area.signum()));
                }
            }
        }
    }
    hits.into_iter()
        .map(|mut h| {
            h.sort_by(|a, b| a.0.total_cmp(&b.0));
            // a surface that looks against the ray is an entrance
            let mut out = Vec::new();
            let mut start = None;
            for (z, up) in h {
                match start {
                    None if up < 0.0 => start = Some(z),
                    Some(from) if up > 0.0 => {
                        out.push((from, z));
                        start = None;
                    }
                    _ => {}
                }
            }
            out
        })
        .collect()
}

/// A point inside of both shapes that is not just at their surfaces.
fn common(a: &Shape, b: &Shape) -> Option<V3> {
    let lo = [0, 1, 2].map(|k| get(a.lo, k).max(get(b.lo, k)));
    let hi = [0, 1, 2].map(|k| get(a.hi, k).min(get(b.hi, k)));
    let size = [0, 1, 2].map(|k| hi[k] - lo[k]);
    if size.iter().any(|s| *s < 2.0 * DEPTH) {
        return None;
    }
    // along the longest side the rays are closest to each other
    let w = (0..3).max_by(|i, k| size[*i].total_cmp(&size[*k])).unwrap();
    let (u, v) = ((w + 1) % 3, (w + 2) % 3);
    // not quite evenly, so that no ray runs along an edge
    let from = [lo[u] + 0.0031 * size[u], lo[v] + 0.0017 * size[v]];
    let step = [size[u] * 0.99523 / RAYS as f64, size[v] * 0.99731 / RAYS as f64];
    let [ra, rb] = [a, b].map(|s| inside(s, u, v, w, from, step));
    for i in 0..RAYS * RAYS {
        for x in &ra[i] {
            for y in &rb[i] {
                let (z0, z1) = (x.0.max(y.0), x.1.min(y.1));
                if z1 - z0 < 2.0 * DEPTH {
                    continue;
                }
                let mut c = [0.0; 3];
                c[u] = from[0] + ((i / RAYS) as f64 + 0.5) * step[0];
                c[v] = from[1] + ((i % RAYS) as f64 + 0.5) * step[1];
                c[w] = 0.5 * (z0 + z1);
                let p = v3(c[0], c[1], c[2]);
                if a.tris.iter().chain(&b.tris).all(|t| distance(p, t) > DEPTH) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// `ends`: how far the carriages can move from the middle until they touch something; 0 if there is no such axis.
pub fn clashes(parts: &[Part], items: &[Item], ends: Spot) -> Vec<Clash> {
    let middle: Vec<Shape> = items.iter().map(|i| shape(&parts[i.part], i, [0.0; 3])).collect();
    let steps = |k: usize| if ends[k] > 0.0 { vec![0.0, ends[k], -ends[k]] } else { vec![0.0] };
    let places: Vec<Spot> = steps(0).into_iter().flat_map(|a| steps(1).into_iter().map(move |b| [a, b])).flat_map(|[a, b]| steps(2).into_iter().map(move |c| [a, b, c])).collect();
    // how a part moves with each of the carriages
    let ways: Vec<[V3; 3]> = items.iter().map(|i| [i.shift([1.0, 0.0, 0.0]), i.shift([0.0, 1.0, 0.0]), i.shift([0.0, 0.0, 1.0])]).collect();
    let mut jobs: Vec<(usize, usize, Spot)> = Vec::new();
    for pos in places {
        let moved: Vec<V3> = items.iter().map(|i| i.shift(pos)).collect();
        for i in 0..items.len() {
            for j in i + 1..items.len() {
                // two parts are where they were if only a carriage has moved that moves both of them
                if (0..3).any(|k| pos[k] != 0.0 && ways[i][k] == ways[j][k]) {
                    continue;
                }
                let (a, b, d) = (&middle[i], &middle[j], moved[j] - moved[i]);
                let apart = (0..3).any(|c| get(a.lo, c).max(get(b.lo, c) + get(d, c)) > get(a.hi, c).min(get(b.hi, c) + get(d, c)) - 2.0 * DEPTH);
                if !apart {
                    jobs.push((i, j, pos));
                }
            }
        }
    }
    let at = |i: usize, pos: Spot| {
        let (item, d) = (&items[i], items[i].shift(pos));
        if pos == [0.0; 3] {
            Cow::Borrowed(&middle[i])
        } else if matches!(item.motion, Motion::Spin(_)) {
            Cow::Owned(shape(&parts[item.part], item, pos))
        } else if d == V3::ZERO {
            Cow::Borrowed(&middle[i])
        } else {
            Cow::Owned(middle[i].moved(d))
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 12);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut found: Vec<(usize, Clash)> = std::thread::scope(|s| {
        let work = || {
            let mut out = Vec::new();
            loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(&(i, j, pos)) = jobs.get(k) else { return out };
                if let Some(at) = common(&at(i, pos), &at(j, pos)) {
                    let name = |i: usize| {
                        let p = &parts[items[i].part];
                        if p.source == Source::Screw { format!("{} {}", p.name, p.spec) } else { p.name.clone() }
                    };
                    out.push((k, Clash { parts: [name(i), name(j)], at, pos }));
                }
            }
        };
        let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    found.sort_by_key(|f| f.0);
    let mut out: Vec<Clash> = Vec::new();
    for (_, c) in found {
        if !out.iter().any(|o| o.parts == c.parts) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::layout;
    use crate::params::*;

    const MOTORS: [MotorModel; 5] = [MotorModel::Mk17h2a8417, MotorModel::Csm22323, MotorModel::Mk34h2a8850, MotorModel::Ecma0604, MotorModel::Ecma0807];

    /// Problems of all specs of a list; specs that are refused on purpose are only printed.
    fn problems(specs: Vec<(String, AxisSpec)>) {
        let mut bad = Vec::new();
        let (n, start, mut refused) = (specs.len(), std::time::Instant::now(), 0);
        for (name, s) in specs {
            let l = match layout(&s, 0.1) {
                Ok(l) => l,
                Err(e) => {
                    refused += 1;
                    println!("REFUSED {name}: {e}");
                    continue;
                }
            };
            for p in &l.parts {
                if p.mesh.open_edges() != 0 || p.mesh.volume() <= 0.0 {
                    bad.push(format!("{name}: {} {} is not closed", p.name, p.spec));
                }
            }
            for c in clashes(&l.parts, &l.items, [0.5 * s.travel + s.overrun() - 0.2, 0.0, 0.0]) {
                bad.push(format!("{name}: {} × {} at {:.1?} pos {:.0?}", c.parts[0], c.parts[1], (c.at.x, c.at.y, c.at.z), c.pos));
            }
        }
        println!("{n} specs, {refused} refused, {:.1?}", start.elapsed());
        assert!(bad.is_empty(), "{} problems\n{}", bad.len(), bad.join("\n"));
        assert_eq!(refused, 0, "of {n} specs");
    }

    fn drives() -> Vec<(String, AxisSpec)> {
        let mut out = Vec::new();
        for drive in DriveKind::ALL {
            let mut s = AxisSpec { travel: 150.0, ..AxisSpec::default() };
            s.drive.kind = *drive;
            out.push((format!("{drive:?} direct"), s.clone()));
            if *drive == DriveKind::Belt {
                s.motor.pulley = PulleyDrive::Coupler;
                out.push((format!("{drive:?} coupler"), s.clone()));
            }
            for coupling in [Coupling::Belt, Coupling::Gear] {
                for offset in Offset::ALL {
                    (s.motor.coupling, s.motor.offset, s.motor.ratio) = (coupling, *offset, 2.0);
                    out.push((format!("{drive:?} {coupling:?} {offset:?}"), s.clone()));
                }
            }
        }
        out
    }

    fn structure(base: BaseKind, guide: GuideKind, mount: ShaftMount) {
        let of = |(n, mut s): (String, AxisSpec)| {
            (s.base.kind, s.guide.kind, s.guide.shaft_mount) = (base, guide, mount);
            if mount == ShaftMount::Supported {
                s.guide.shaft_diameter = 16.0;
            }
            (format!("{base:?} {guide:?} {mount:?} {n}"), s)
        };
        problems(drives().into_iter().map(of).collect());
    }

    #[test]
    fn plate_rail() {
        structure(BaseKind::Plate, GuideKind::Rail, ShaftMount::Ends);
    }
    #[test]
    fn plate_shaft() {
        structure(BaseKind::Plate, GuideKind::Shaft, ShaftMount::Ends);
    }
    /// All diameters of the catalog, with two blocks close together as well.
    #[test]
    fn every_shaft() {
        let mut all = Vec::new();
        for mount in ShaftMount::ALL {
            for d in crate::catalog::shaft_sizes(*mount) {
                for (blocks, drive) in [(1, DriveKind::Screw), (2, DriveKind::Belt)] {
                    let mut s = AxisSpec::default();
                    (s.guide.kind, s.guide.shaft_mount, s.guide.shaft_diameter, s.guide.blocks, s.drive.kind) = (GuideKind::Shaft, *mount, *d, blocks, drive);
                    all.push((format!("{mount:?} {d} {blocks} {drive:?}"), s));
                }
            }
        }
        problems(all);
    }

    #[test]
    fn plate_supported() {
        structure(BaseKind::Plate, GuideKind::Shaft, ShaftMount::Supported);
    }
    #[test]
    fn extrusion_rail() {
        structure(BaseKind::Extrusion, GuideKind::Rail, ShaftMount::Ends);
    }
    #[test]
    fn extrusion_shaft() {
        structure(BaseKind::Extrusion, GuideKind::Shaft, ShaftMount::Ends);
    }
    #[test]
    fn extrusion_supported() {
        // a profile cannot carry the supports
        let mut s = AxisSpec::default();
        (s.base.kind, s.guide.kind, s.guide.shaft_mount) = (BaseKind::Extrusion, GuideKind::Shaft, ShaftMount::Supported);
        assert!(layout(&s, 0.1).is_err());
    }

    /// Every shape of a motor with one kind of drive.
    fn motors(change: impl Fn(&mut AxisSpec, usize)) {
        let list = crate::motors::shapes().into_iter().enumerate().map(|(i, model)| {
            let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
            s.motor.model = model;
            change(&mut s, i);
            (format!("{model:?} {:?} {:?} {:?} {:?}", s.drive.kind, s.motor.coupling, s.motor.offset, s.motor.coupler.kind), s)
        });
        problems(list.collect());
    }

    #[test]
    fn examples_and_large_profiles() {
        let mut list: Vec<_> = Example::ALL.iter().map(|e| (format!("{e:?}"), e.spec())).collect();
        for (series, kind) in Series::ALL.iter().zip([SwitchKind::Microswitch, SwitchKind::Inductive].into_iter().cycle()) {
            for count in [0, 2] {
                let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
                (s.base.kind, s.base.series, s.base.count, s.limits.kind) = (BaseKind::Extrusion, *series, count, kind);
                list.push((format!("{series:?} {count} {kind:?}"), s));
            }
        }
        problems(list);
    }
    /// The carriage touches the stops where the axis says so, after the limit switches and before the end plates.
    #[test]
    fn stops_at_the_ends() {
        let mut list = Vec::new();
        for (kind, shape) in [(StopKind::Urethane, StopShape::Round), (StopKind::Nylon, StopShape::Square)] {
            for drive in DriveKind::ALL {
                for (guide, base) in [(GuideKind::Rail, BaseKind::Plate), (GuideKind::Rail, BaseKind::Extrusion), (GuideKind::Shaft, BaseKind::Plate)] {
                    let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
                    (s.stops.kind, s.stops.shape, s.drive.kind, s.guide.kind, s.base.kind) = (kind, shape, *drive, guide, base);
                    let name = format!("{kind:?} {drive:?} {guide:?} {base:?}");
                    let l = layout(&s, 0.1).unwrap_or_else(|e| panic!("{name}: {e}"));
                    let all: Vec<_> = l.items.iter().filter(|i| l.parts[i.part].name.ends_with("擋塊")).collect();
                    assert_eq!(all.len(), 4, "{name}");
                    // one drawing for all of them
                    assert!(all.iter().all(|i| i.part == all[0].part), "{name}");
                    let carriage = 0.5 * l.dims.carriage[0];
                    let inside = all.iter().map(|i| {
                        let (a, b) = l.parts[i.part].mesh.bbox();
                        i.place.apply(a).x.abs().min(i.place.apply(b).x.abs())
                    }).fold(f64::INFINITY, f64::min);
                    assert!((inside - carriage - 0.5 * s.travel - s.overrun()).abs() < 0.01, "{name}: {inside}");
                    assert!(s.overrun() >= s.limits.overtravel + 1.9 && s.crash() < s.room());
                    // half a millimetre farther it does touch them
                    let hits = clashes(&l.parts, &l.items, [0.5 * s.travel + s.overrun() + 0.5, 0.0, 0.0]);
                    assert!(hits.iter().any(|c| c.parts.iter().any(|p| p.ends_with("擋塊")) && c.parts.iter().any(|p| p == "滑台板")), "{name}");
                    list.push((name, s));
                }
            }
        }
        problems(list);
    }

    /// One to eight blocks on every rail; that many are there, evenly spaced on the carriage.
    #[test]
    fn numbers_of_blocks() {
        let mut list = Vec::new();
        for blocks in limits::BLOCKS {
            for (kind, drive, base) in [(GuideKind::Rail, DriveKind::Screw, BaseKind::Plate), (GuideKind::Rail, DriveKind::Belt, BaseKind::Extrusion), (GuideKind::Shaft, DriveKind::Screw, BaseKind::Plate)] {
                let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
                (s.guide.blocks, s.guide.kind, s.drive.kind, s.base.kind) = (blocks, kind, drive, base);
                let l = layout(&s, 0.2).unwrap();
                let name = if kind == GuideKind::Rail { "滑塊" } else { "直線軸承座" };
                let mut x: Vec<f64> = l.items.iter().filter(|i| l.parts[i.part].name == name).map(|i| i.place.apply(l.parts[i.part].mesh.center()).x).collect();
                assert_eq!(x.len(), 2 * blocks as usize);
                x.sort_by(f64::total_cmp);
                x.dedup_by(|a, b| (*a - *b).abs() < 0.01);
                assert_eq!(x.len(), blocks as usize);
                let steps: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
                assert!(steps.iter().all(|d| (d - steps[0]).abs() < 0.01 && *d > l.dims.block_length), "{steps:?}");
                list.push((format!("{blocks} {kind:?} {drive:?}"), s));
            }
        }
        problems(list);
    }
    #[test]
    fn motors_with_rigid_and_beam_couplers() {
        for kind in [CouplerKind::Rigid, CouplerKind::Beam] {
            motors(|s, _| s.motor.coupler.kind = kind);
        }
    }
    #[test]
    fn motors_with_jaw_and_disc_couplers() {
        for kind in [CouplerKind::Jaw, CouplerKind::Disc] {
            motors(|s, _| s.motor.coupler.kind = kind);
        }
    }
    #[test]
    fn motors_with_a_belt_and_a_coupler() {
        for turn in 0..2 {
            motors(|s, i| (s.drive.kind, s.motor.pulley, s.motor.coupler.kind) = (DriveKind::Belt, PulleyDrive::Coupler, CouplerKind::ALL[(i + 2 * turn) % 4]));
        }
    }
    #[test]
    fn motors_in_the_pulley() {
        for plane in BeltPlane::ALL {
            // the shafts of large motors need a large belt
            motors(|s, i| {
                (s.drive.kind, s.drive.belt, s.drive.belt_plane) = (DriveKind::Belt, BeltModel::Htd5x15, *plane);
                s.motor.level = Level::ALL[i % 2];
            });
        }
    }
    #[test]
    fn motors_beside_a_screw() {
        for (coupling, offset) in [(Coupling::Belt, Offset::Beside), (Coupling::Gear, Offset::Below)] {
            motors(|s, _| (s.motor.coupling, s.motor.offset, s.motor.ratio) = (coupling, offset, 1.5));
        }
    }
    #[test]
    fn motors_beside_a_belt() {
        for (coupling, offset) in [(Coupling::Gear, Offset::Beside), (Coupling::Belt, Offset::Below)] {
            motors(|s, _| (s.drive.kind, s.motor.coupling, s.motor.offset, s.motor.ratio) = (DriveKind::Belt, coupling, offset, 1.5));
        }
    }

    #[test]
    fn every_motor_with_and_without_a_brake() {
        let mut list = Vec::new();
        for model in MotorModel::ALL {
            for brake in [false, true] {
                if brake && crate::motors::motor(*model).brake[0] == 0.0 {
                    continue;
                }
                // beside the base, where the length matters
                let mut s = AxisSpec { travel: 60.0, ..AxisSpec::default() };
                (s.motor.model, s.motor.brake, s.motor.coupling) = (*model, brake, Coupling::Belt);
                list.push((format!("{model:?} {brake}"), s));
            }
        }
        problems(list);
    }

    #[test]
    fn screws_and_rails() {
        let mut list = Vec::new();
        let base = AxisSpec { travel: 120.0, ..AxisSpec::default() };
        for (i, screw) in ScrewModel::ALL.iter().enumerate() {
            for rail in [RailModel::ALL[i % RailModel::ALL.len()], RailModel::ALL[(i + 3) % RailModel::ALL.len()]] {
                let mut s = base.clone();
                (s.drive.screw, s.guide.rail) = (*screw, rail);
                (s.motor.model, s.guide.blocks) = (MOTORS[i % 3], 1 + i as u32 % 2);
                list.push((format!("{screw:?} {rail:?}"), s));
            }
        }
        problems(list);
    }
    #[test]
    fn trapezoidal_screws_with_offset_motors() {
        let mut list = Vec::new();
        for (i, screw) in ScrewModel::ALL.iter().filter(|m| !crate::catalog::screw(**m).ball).enumerate() {
            for (k, coupling) in [Coupling::Belt, Coupling::Gear].into_iter().enumerate() {
                let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
                (s.drive.screw, s.motor.coupling, s.motor.model) = (*screw, coupling, MOTORS[(i + k) % 3]);
                s.motor.offset = if (i + k) % 2 == 0 { Offset::Beside } else { Offset::Below };
                s.base.kind = if i % 4 < 2 { BaseKind::Extrusion } else { BaseKind::Plate };
                s.guide.kind = if i % 3 == 0 { GuideKind::Shaft } else { GuideKind::Rail };
                s.guide.shaft_diameter = 16.0;
                list.push((format!("{screw:?} {coupling:?} {:?} {:?} {:?}", s.motor.offset, s.base.kind, s.guide.kind), s));
            }
        }
        problems(list);
    }
    #[test]
    fn screws_in_support_units() {
        let mut list = Vec::new();
        let screws = ScrewModel::ALL.iter().filter(|m| crate::catalog::units(**m).is_some());
        for (i, screw) in screws.enumerate() {
            for (k, coupling) in [Coupling::Direct, Coupling::Belt, Coupling::Gear].into_iter().enumerate() {
                let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
                (s.drive.screw, s.drive.ends, s.motor.coupling, s.motor.model) = (*screw, ScrewEnds::Units, coupling, MOTORS[(i + k) % 3]);
                s.motor.offset = if (i + k) % 2 == 0 { Offset::Beside } else { Offset::Below };
                s.base.kind = if (i + k) % 4 < 2 { BaseKind::Extrusion } else { BaseKind::Plate };
                s.guide.kind = if (i + k) % 3 == 0 { GuideKind::Shaft } else { GuideKind::Rail };
                s.guide.shaft_diameter = if i % 2 == 0 { 25.0 } else { 12.0 };
                list.push((format!("{screw:?} {coupling:?} {:?} {:?} {:?}", s.motor.offset, s.base.kind, s.guide.kind), s));
            }
        }
        problems(list);
    }
    #[test]
    fn belts_and_rails() {
        let base = AxisSpec { travel: 120.0, ..AxisSpec::default() };
        let mut list = Vec::new();
        for (i, belt) in BeltModel::ALL.iter().enumerate() {
            for rail in [RailModel::ALL[i % RailModel::ALL.len()], RailModel::ALL[(i + 4) % RailModel::ALL.len()]] {
                let mut s = base.clone();
                (s.drive.kind, s.drive.belt, s.guide.rail) = (DriveKind::Belt, *belt, rail);
                s.motor.model = MOTORS[i % 3];
                list.push((format!("{belt:?} {rail:?}"), s));
            }
        }
        problems(list);
    }

    fn horizontal(base: BaseKind, guide: GuideKind, level: Level) {
        let mut list = Vec::new();
        for (i, belt) in BeltModel::ALL.iter().enumerate() {
            const WAYS: [(Coupling, PulleyDrive); 4] = [
                (Coupling::Direct, PulleyDrive::MotorShaft),
                (Coupling::Direct, PulleyDrive::Coupler),
                (Coupling::Belt, PulleyDrive::MotorShaft),
                (Coupling::Gear, PulleyDrive::MotorShaft),
            ];
            // two of them for every belt, so that each way meets every pitch
            for (coupling, pulley) in [WAYS[i % 4], WAYS[(i + 2) % 4]] {
                let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
                (s.base.kind, s.guide.kind) = (base, guide);
                (s.drive.kind, s.drive.belt, s.drive.belt_plane) = (DriveKind::Belt, *belt, BeltPlane::Horizontal);
                (s.motor.coupling, s.motor.pulley, s.motor.level, s.motor.ratio) = (coupling, pulley, level, 2.0);
                s.motor.model = MOTORS[i % 5];
                s.motor.coupler.kind = CouplerKind::ALL[i % 4];
                list.push((format!("{base:?} {guide:?} {level:?} {belt:?} {coupling:?} {pulley:?}"), s));
            }
        }
        problems(list);
    }

    #[test]
    fn horizontal_belt_on_a_plate() {
        horizontal(BaseKind::Plate, GuideKind::Rail, Level::Above);
    }
    #[test]
    fn horizontal_belt_on_a_profile() {
        horizontal(BaseKind::Extrusion, GuideKind::Rail, Level::Below);
    }
    #[test]
    fn horizontal_belt_between_shafts() {
        horizontal(BaseKind::Plate, GuideKind::Shaft, Level::Below);
    }
    #[test]
    fn horizontal_belt_between_shafts_on_a_profile() {
        horizontal(BaseKind::Extrusion, GuideKind::Shaft, Level::Above);
    }

    /// With every direction of the belt, the strand in the clamp moves along with the carriage.
    #[test]
    fn the_belt_moves_with_the_carriage() {
        for (plane, face, level) in [
            (BeltPlane::Vertical, Face::Front, Level::Above),
            (BeltPlane::Vertical, Face::Back, Level::Above),
            (BeltPlane::Horizontal, Face::Back, Level::Above),
            (BeltPlane::Horizontal, Face::Back, Level::Below),
        ] {
            let mut s = AxisSpec::default();
            (s.drive.kind, s.drive.belt_plane, s.motor.face, s.motor.level) = (DriveKind::Belt, plane, face, level);
            let l = layout(&s, 0.1).unwrap();
            let clamp = &l.items[l.items.iter().position(|i| l.parts[i.part].name == "皮帶夾座").unwrap()].place;
            let mut wheels = 0;
            for i in l.items.iter().filter(|i| l.parts[i.part].name.contains("帶輪") || l.parts[i.part].name.contains("惰輪（")) {
                let Motion::Spin(per_mm) = i.motion else { panic!() };
                let middle = v3(i.place.x, i.place.y, i.place.z);
                // towards the strand that is clamped
                let r = if plane == BeltPlane::Vertical { V3::Z } else { V3::Y } * 6.366;
                assert!((v3(0.0, clamp.y, clamp.z) - v3(0.0, 0.0, l.dims.drive_z)).dot(r) > 0.0);
                let speed = (i.place.axis * per_mm).cross(r);
                assert!((speed.x - 1.0).abs() < 0.01, "{plane:?} {face:?} {level:?} {}: {speed:?} {middle:?}", l.parts[i.part].name);
                wheels += 1;
            }
            assert_eq!(wheels, 2);
        }
    }

    #[test]
    fn sides_and_switches() {
        let mut list = Vec::new();
        for kind in SwitchKind::ALL {
            for side in Side::ALL {
                for face in Face::ALL {
                    for (left, right) in [(Face::Front, Face::Front), (Face::Front, Face::Back), (Face::Back, Face::Back)] {
                        let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
                        (s.motor.coupling, s.motor.side, s.motor.face) = (Coupling::Belt, *side, *face);
                        (s.limits.kind, s.limits.left.face, s.limits.right.face) = (*kind, left, right);
                        s.base.kind = if left == right { BaseKind::Extrusion } else { BaseKind::Plate };
                        list.push((format!("{kind:?} {side:?} {face:?} {left:?} {right:?}"), s));
                    }
                }
            }
        }
        problems(list);
    }

    #[test]
    fn an_overlap_is_found() {
        let mut l = layout(&AxisSpec::default(), 0.1).unwrap();
        let motor = l.items.iter().position(|i| l.parts[i.part].name.contains("馬達") && l.parts[i.part].source == Source::Bought).unwrap();
        l.items[motor].place.x -= 5.0;
        assert!(!clashes(&l.parts, &l.items, [150.0, 0.0, 0.0]).is_empty());
    }
}
