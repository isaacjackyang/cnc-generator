//! Finds parts that take up the same space, with the carriages in the middle and at all mechanical ends.

use crate::asm::{Item, Motion, Part, Source, Spot};
use crate::geom::*;
use std::borrow::Cow;

/// Rays in both directions through the space that two boxes share.
pub(crate) const RAYS: usize = 26;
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
pub(crate) struct Shape {
    pub(crate) tris: Vec<[V3; 3]>,
    pub(crate) lo: V3,
    pub(crate) hi: V3,
}

pub(crate) fn get(p: V3, k: usize) -> f64 {
    [p.x, p.y, p.z][k]
}

impl Shape {
    pub(crate) fn moved(&self, d: V3) -> Shape {
        Shape { tris: self.tris.iter().map(|t| t.map(|p| p + d)).collect(), lo: self.lo + d, hi: self.hi + d }
    }
}

pub(crate) fn shape(part: &Part, item: &Item, pos: Spot) -> Shape {
    let to = item.mover(pos);
    let tris: Vec<[V3; 3]> = part.slim.as_ref().unwrap_or(&part.mesh).triangles().map(|t| t.map(&to)).collect();
    let (mut lo, mut hi) = (v3(f64::MAX, f64::MAX, f64::MAX), v3(f64::MIN, f64::MIN, f64::MIN));
    for p in tris.iter().flatten() {
        lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    Shape { tris, lo, hi }
}

/// Distance of a point to a triangle.
pub(crate) fn distance(p: V3, [a, b, c]: &[V3; 3]) -> f64 {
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
pub(crate) fn inside(s: &Shape, u: usize, v: usize, w: usize, lo: [f64; 2], step: [f64; 2]) -> Vec<Vec<(f64, f64)>> {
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
            from..if to < 0.0 { 0 } else { (to as usize).saturating_add(1).min(RAYS) }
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
    common_at_depth(a, b, DEPTH)
}

pub(crate) fn common_at_depth(a: &Shape, b: &Shape, depth: f64) -> Option<V3> {
    let lo = [0, 1, 2].map(|k| get(a.lo, k).max(get(b.lo, k)));
    let hi = [0, 1, 2].map(|k| get(a.hi, k).min(get(b.hi, k)));
    let size = [0, 1, 2].map(|k| hi[k] - lo[k]);
    if size.iter().any(|s| *s < 2.0 * depth) {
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
                if z1 - z0 < 2.0 * depth {
                    continue;
                }
                let mut c = [0.0; 3];
                c[u] = from[0] + ((i / RAYS) as f64 + 0.5) * step[0];
                c[v] = from[1] + ((i % RAYS) as f64 + 0.5) * step[1];
                c[w] = 0.5 * (z0 + z1);
                let p = v3(c[0], c[1], c[2]);
                if a.tris.iter().chain(&b.tris).all(|t| distance(p, t) > depth) {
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
    // Cache each non-linear pose once at each end of its own axis. Other
    // carriages can only translate that geometry, including its exact bounds.
    let poses: Vec<_> = items.iter().map(|i| {
        let k = i.of.index();
        if ends[k] <= 0.0 || !matches!(i.motion, Motion::Spin(_) | Motion::Roll(_) | Motion::Bellows(_) | Motion::Scissor { .. }) {
            return None;
        }
        Some([ends[k], -ends[k]].map(|end| {
            let mut pos = [0.0; 3];
            pos[k] = end;
            shape(&parts[i.part], i, pos)
        }))
    }).collect();
    let pose = |i: usize, mut pos: Spot| {
        let k = items[i].of.index();
        let body = if let Some(pair) = &poses[i] && pos[k] != 0.0 {
            let index = usize::from(pos[k] < 0.0);
            pos[k] = 0.0;
            &pair[index]
        } else {
            &middle[i]
        };
        (body, items[i].shift(pos))
    };
    // how a part moves with each of the carriages
    let ways: Vec<[V3; 3]> = items.iter().map(|i| [i.shift([1.0, 0.0, 0.0]), i.shift([0.0, 1.0, 0.0]), i.shift([0.0, 0.0, 1.0])]).collect();
    let mut jobs: Vec<(usize, usize, Spot)> = Vec::new();
    for pos in places {
        let moved: Vec<_> = (0..items.len()).map(|i| {
            let (body, offset) = pose(i, pos);
            (body.lo + offset, body.hi + offset)
        }).collect();
        let changes = |i: usize, k| poses[i].is_some() && items[i].of.index() == k;
        for i in 0..items.len() {
            for j in i + 1..items.len() {
                // Equal translation permits reuse only when neither part also
                // rotates, folds or moves sideways on this carriage.
                if (0..3).any(|k| pos[k] != 0.0 && ways[i][k] == ways[j][k] && !changes(i, k) && !changes(j, k)) {
                    continue;
                }
                let (a, b) = (moved[i], moved[j]);
                let apart = (0..3).any(|c| get(a.0, c).max(get(b.0, c)) > get(a.1, c).min(get(b.1, c)) - 2.0 * DEPTH);
                if !apart {
                    jobs.push((i, j, pos));
                }
            }
        }
    }
    let at = |i: usize, pos: Spot| {
        let (body, offset) = pose(i, pos);
        if offset == V3::ZERO { Cow::Borrowed(body) } else { Cow::Owned(body.moved(offset)) }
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
            if *drive == DriveKind::Rack {
                (s.limits.left.face, s.limits.right.face, s.base.thickness) = (Face::Front, Face::Front, 12.0);
            }
            out.push((format!("{drive:?} direct"), s.clone()));
            if *drive == DriveKind::Rack {
                continue;
            }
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

    /// Base and motor for a module that belong together.
    fn rack_spec(m: RackModel, base: BaseKind) -> AxisSpec {
        let mut s = AxisSpec { travel: 220.0, ..AxisSpec::default() };
        (s.drive.kind, s.drive.rack, s.base.kind) = (DriveKind::Rack, m, base);
        let k = RackModel::ALL.iter().position(|r| *r == m).unwrap();
        s.base.thickness = [12.0, 15.0, 16.0, 20.0, 22.0][k];
        s.base.series = [Series::S20, Series::S30, Series::S30, Series::S40, Series::S45B][k];
        s.motor.model = [MotorModel::Mk17h2a8417, MotorModel::Csm22323, MotorModel::Csm22323, MotorModel::Mk34h2a8850, MotorModel::Ecma0807][k];
        s.guide.rail = [RailModel::Mgn12h, RailModel::Hgh15ca, RailModel::Hgh20ca, RailModel::Hgh20ca, RailModel::Hgh20ca][k];
        s
    }

    #[test]
    fn racks() {
        let mut specs = Vec::new();
        for m in RackModel::ALL {
            for base in BaseKind::ALL {
                for (side, face, blocks, travel) in [(Side::Right, Face::Back, 2, 220.0), (Side::Left, Face::Back, 1, 333.0), (Side::Right, Face::Front, 3, 1200.0), (Side::Left, Face::Front, 2, 2600.0)] {
                    let mut s = rack_spec(*m, *base);
                    (s.motor.side, s.motor.face, s.guide.blocks, s.travel) = (side, face, blocks, travel);
                    let other = if face == Face::Front { Face::Back } else { Face::Front };
                    (s.limits.left.face, s.limits.right.face) = (other, other);
                    specs.push((format!("{m:?} {base:?} {side:?} {face:?} {blocks} {travel}"), s));
                }
            }
        }
        problems(specs);
    }

    /// Slanted teeth mesh as well, with both hands of the arrangement.
    #[test]
    fn slanted_racks() {
        let mut specs = Vec::new();
        for (i, m) in RackModel::ALL.iter().enumerate() {
            for (k, (teeth, helix)) in [(RackTeeth::Helical, 0.0), (RackTeeth::Herringbone, 0.0), (RackTeeth::Helical, 30.0), (RackTeeth::Herringbone, 8.0)].into_iter().enumerate() {
                for (base, side, face, blocks, travel) in [(BaseKind::Plate, Side::Right, Face::Back, 2, 220.0), (BaseKind::Extrusion, Side::Left, Face::Front, 1, 333.0), (BaseKind::Plate, Side::Left, Face::Front, 2, 1300.0)] {
                    let mut s = rack_spec(*m, base);
                    (s.drive.rack_teeth, s.drive.helix, s.drive.pinion_hard) = (teeth, helix, (i + k) % 2 == 0);
                    (s.motor.side, s.motor.face, s.guide.blocks, s.travel) = (side, face, blocks, travel);
                    s.suit_rack();
                    s.support_rack();
                    specs.push((format!("{m:?} {teeth:?} {helix} {base:?} {side:?} {face:?} {travel}"), s));
                }
            }
        }
        problems(specs);
    }

    /// Screws with a square thread, whose nuts are drawn like the trapezoidal ones, in both kinds of bearings.
    #[test]
    fn square_screws() {
        let mut specs = Vec::new();
        for m in ScrewModel::ALL.iter().filter(|m| m.kind() == ThreadKind::Square) {
            for (ends, base, coupling) in [(ScrewEnds::Plates, BaseKind::Plate, Coupling::Direct), (ScrewEnds::Units, BaseKind::Plate, Coupling::Belt), (ScrewEnds::Plates, BaseKind::Extrusion, Coupling::Gear), (ScrewEnds::Units, BaseKind::Extrusion, Coupling::Direct)] {
                if ends == ScrewEnds::Units && crate::catalog::units(*m).is_none() {
                    continue;
                }
                let mut s = AxisSpec { travel: 200.0, ..AxisSpec::default() };
                (s.drive.kind, s.drive.screw, s.drive.ends, s.base.kind, s.motor.coupling) = (DriveKind::Screw, *m, ends, base, coupling);
                (s.motor.model, s.guide.rail, s.base.series) = (MotorModel::Csm22323, RailModel::Hgh15ca, Series::S30);
                specs.push((format!("{m:?} {ends:?} {base:?} {coupling:?}"), s));
            }
        }
        problems(specs);
    }

    /// Many arrangements of racks at random: they are refused with a reason or fit together.
    #[test]
    #[ignore = "takes a minute; run it after changes to the shapes of the rack drive"]
    fn random_racks() {
        let mut seed = 20261230u64;
        let mut roll = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut specs = Vec::new();
        for i in 0..600 {
            let mut s = rack_spec(RackModel::ALL[roll(5)], BaseKind::ALL[roll(2)]);
            (s.drive.rack_teeth, s.drive.helix, s.drive.pinion_hard) = (RackTeeth::ALL[roll(3)], [0.0, 0.0, 8.0, 19.5, 30.0][roll(5)], roll(2) == 0);
            let all = crate::catalog::pinions_of(&s.drive).1;
            s.drive.pinion_teeth = if roll(2) == 0 { 0 } else { all[roll(all.len())].teeth };
            if roll(2) == 0 {
                s.motor.model = MOTORS[roll(5)];
            }
            (s.motor.side, s.motor.face, s.travel) = (Side::ALL[roll(2)], Face::ALL[roll(2)], 40.0 + 7.3 * roll(400) as f64);
            (s.guide.blocks, s.base.high, s.base.count) = (1 + roll(3) as u32, 1 + roll(2) as u32, roll(3) as u32);
            s.limits.kind = SwitchKind::ALL[roll(SwitchKind::ALL.len())];
            s.stops.kind = StopKind::ALL[roll(StopKind::ALL.len())];
            if roll(3) == 0 {
                (s.guide.kind, s.guide.shaft_diameter) = (GuideKind::Shaft, [12.0, 16.0, 20.0][roll(3)]);
            }
            if roll(3) == 0 {
                (s.carriage.width, s.carriage.thickness) = (90.0 + 10.0 * roll(20) as f64, 10.0 + roll(12) as f64);
            }
            if roll(3) == 0 {
                s.base.series = Series::ALL[roll(Series::ALL.len())];
            }
            if roll(4) == 0 {
                s.cover.kind = CoverKind::ALL[roll(CoverKind::ALL.len())];
            }
            s.suit_rack();
            s.support_rack();
            specs.push((i, s));
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (bad, refused) = (std::sync::Mutex::new(Vec::new()), std::sync::Mutex::new(Vec::new()));
        std::thread::scope(|t| {
            for _ in 0..12 {
                t.spawn(|| {
                    while let Some((i, s)) = specs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let of = || format!("{i} {:?} {:?} {:?}", s.drive.rack, s.drive.rack_teeth, s.base.kind);
                        let l = match layout(s, 0.1) {
                            Ok(l) => l,
                            Err(e) => {
                                refused.lock().unwrap().push(e);
                                continue;
                            }
                        };
                        if l.parts.iter().any(|p| p.mesh.open_edges() != 0 || p.mesh.volume() <= 0.0) {
                            bad.lock().unwrap().push(format!("{}: open", of()));
                        }
                        let found = clashes(&l.parts, &l.items, [0.5 * l.dims.usable_travel + s.overrun() - 0.2, 0.0, 0.0]);
                        if !found.is_empty() {
                            bad.lock().unwrap().push(format!("{}: {:?} {}", of(), found.iter().take(3).map(|c| (&c.parts, c.at, c.pos)).collect::<Vec<_>>(), serde_json::to_string(s).unwrap()));
                        }
                    }
                });
            }
        });
        let (bad, mut refused) = (bad.into_inner().unwrap(), refused.into_inner().unwrap());
        let count = refused.len();
        refused.sort();
        refused.dedup();
        println!("{} of {} refused:\n{}", count, specs.len(), refused.join("\n"));
        assert!(bad.is_empty(), "{}\n{}", bad.len(), bad.join("\n"));
        assert!(count < specs.len() / 3, "{count} refused");
    }

    /// All travels in small steps with every rack: the screws always find a place in a usual base.
    #[test]
    fn racks_of_every_length() {
        let one = |m: RackModel, teeth: RackTeeth| {
            for base in BaseKind::ALL {
                for i in 0..12 {
                    let mut s = rack_spec(m, *base);
                    (s.travel, s.drive.rack_teeth) = (100.0 + 83.0 * i as f64, teeth);
                    s.suit_rack();
                    s.support_rack();
                    let l = layout(&s, 0.5).unwrap_or_else(|e| panic!("{m:?} {teeth:?} {base:?} {}: {e}", s.travel));
                    assert!(l.items.iter().any(|i| l.parts[i.part].name == "齒條"));
                }
            }
        };
        std::thread::scope(|t| {
            for m in RackModel::ALL {
                t.spawn(move || RackTeeth::ALL.iter().for_each(|teeth| one(*m, *teeth)));
            }
        });
    }

    /// The gear does not only pass the rack: with a hand of its own or half a pitch away it would cut into it.
    #[test]
    fn teeth_of_racks_are_close() {
        for teeth in RackTeeth::ALL {
            let mut s = rack_spec(RackModel::Srfd2, BaseKind::Plate);
            s.drive.rack_teeth = *teeth;
            s.suit_rack();
            let l = layout(&s, 0.02).unwrap();
            let radius = l.dims.rack.as_ref().unwrap().radius;
            let count = |turn: f64| {
                let mut items = l.items.clone();
                for i in items.iter_mut().filter(|i| l.parts[i.part].name == "小齒輪") {
                    let Motion::Roll(_) = i.motion else { panic!("the pinion rolls") };
                    let [x, _, z] = i.place.frame();
                    // turned around its own axis
                    let y = z.cross(x);
                    i.place = Placement::facing(i.place.apply(V3::ZERO), z, x * turn.cos() + y * turn.sin());
                }
                clashes(&l.parts, &items, [0.0; 3]).iter().filter(|c| c.parts.iter().any(|p| p == "小齒輪") && c.parts.iter().any(|p| p == "齒條")).count()
            };
            assert_eq!(count(0.0), 0, "{teeth:?}");
            for play in [-0.3, 0.3] {
                assert!(count(play / radius) > 0, "{teeth:?} {play}");
            }
        }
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
    fn low_load_has_one_guide_beside_one_screw() {
        use crate::catalog::{rail, shaft_block};

        for (example, base, side, blocks) in [
            (Example::PlateRailScrew, BaseKind::Plate, Side::Right, 2),
            (Example::PlateRailScrew, BaseKind::Extrusion, Side::Left, 1),
            (Example::PlateSbrScrew, BaseKind::Plate, Side::Left, 3),
            (Example::PlateShaftScrew, BaseKind::Plate, Side::Right, 2),
        ] {
            let mut s = example.spec();
            (s.travel, s.base.kind, s.motor.side, s.guide.blocks, s.guide.low_load) = (120.0, base, side, blocks, true);
            if example == Example::PlateSbrScrew {
                s.motor.mount = MotorMount::OnePiece;
                s.motor.bracket.flange = true;
                s.guide.spacing = 45.0;
            }
            let l = layout(&s, 0.1).unwrap_or_else(|e| panic!("{example:?} {base:?}: {e}"));
            let d = l.dims.spacing;
            assert!(d > 0.0 && (s.guide.spacing == 0.0 || d == s.guide.spacing));
            let y = if side == Side::Left { d } else { -d };
            let positions = |name: &str| l.items.iter().filter(|i| l.parts[i.part].name == name).map(|i| i.place.y).collect::<Vec<_>>();
            assert_eq!(positions("梯形螺桿"), [0.0]);
            let (guide, block, pitch) = match s.guide.kind {
                GuideKind::Rail => ("線性滑軌", "滑塊", rail(s.guide.rail).b),
                GuideKind::Shaft => ("光軸", "直線軸承座", shaft_block(s.guide.shaft_diameter, s.guide.shaft_mount).unwrap().b),
            };
            assert_eq!(positions(guide), [y]);
            assert_eq!(positions(block), vec![y; blocks as usize]);
            if example == Example::PlateSbrScrew {
                assert_eq!(positions("光軸支撐座"), [y]);
                assert_eq!(positions("一體式馬達座").len(), 1);
                assert_eq!(l.dims.mount_bolt, 16.0);
            }
            // Machining coordinates precede the rotation for a left-hand motor.
            let plate = l.parts.iter().find(|p| p.name == "滑台板").unwrap().body.as_ref().unwrap();
            let holes = |at: f64| plate.cuts.iter().filter(|c| c.through && c.dir == -V3::Z && ((c.at.y - at).abs() - 0.5 * pitch).abs() < 1e-6).count();
            assert_eq!(holes(-d), 4 * blocks as usize);
            assert_eq!(holes(d), 0);
            let hits = clashes(&l.parts, &l.items, [0.5 * s.travel + s.overrun() - 0.2, 0.0, 0.0]);
            assert!(hits.is_empty(), "{example:?} {base:?}: {hits:?}");
        }
    }

    #[test]
    fn low_load_round_trips_and_only_applies_to_screws() {
        let mut s: AxisSpec = serde_json::from_str(r#"{"guide":{"kind":"rail"},"travel":120}"#).unwrap();
        assert!(!s.guide.low_load && !s.low_load());
        s.guide.low_load = true;
        let saved = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<AxisSpec>(&saved).unwrap(), s);
        assert!(s.low_load());
        s.drive.kind = DriveKind::Belt;
        assert!(!s.low_load());
        let l = layout(&s, 0.1).unwrap();
        assert_eq!(l.items.iter().filter(|i| l.parts[i.part].name == "線性滑軌").count(), 2);
        assert_eq!(l.items.iter().filter(|i| l.parts[i.part].name == "滑塊").count(), 2 * s.guide.blocks as usize);
    }

    #[test]
    fn split_guide_keeps_the_drive_and_carriage_aligned() {
        use crate::catalog::{profile, rail, shaft_block};

        for (example, base, side) in [
            (Example::PlateSingleScrew, BaseKind::Plate, Side::Right),
            (Example::PlateSbrScrew, BaseKind::Plate, Side::Left),
            (Example::PlateSingleScrew, BaseKind::Extrusion, Side::Left),
        ] {
            let mut s = example.spec();
            (s.travel, s.base.kind, s.motor.side) = (120.0, base, side);
            (s.guide.low_load, s.guide.split) = (true, false);
            if example == Example::PlateSbrScrew {
                s.motor.mount = MotorMount::OnePiece;
                s.motor.bracket.flange = true;
            }
            let old = layout(&s, 0.1).unwrap();
            assert_eq!(old.dims.screw_y, 0.0);
            s.guide.split = true;
            let l = layout(&s, 0.1).unwrap_or_else(|e| panic!("{example:?} {base:?}: {e}"));
            let d = &l.dims;
            let sign = if side == Side::Left { -1.0 } else { 1.0 };
            let guide_y = d.screw_y - sign * d.spacing;
            assert!(d.screw_y * sign > 0.0 && guide_y * sign < 0.0);
            assert!((d.base_length - d.carriage[0] - 2.0 * s.room() - s.travel).abs() < 1e-6);
            if base == BaseKind::Plate {
                assert!(d.base_width < old.dims.base_width && d.carriage[1] < old.dims.carriage[1]);
            } else {
                // The slot grid may require a different center distance from that of a plate.
                let grid = profile(s.base.series).grid;
                assert!(l.items.iter().filter(|i| l.parts[i.part].name == "鋁擠型底座").any(|i| {
                    (0..d.cells).any(|k| (i.place.y + (k as f64 + 0.5 - 0.5 * d.cells as f64) * grid - guide_y).abs() < 1e-6)
                }));
            }
            let check = |name: &str, count: usize, y: f64| {
                let items: Vec<_> = l.items.iter().filter(|i| l.parts[i.part].name == name).collect();
                assert_eq!(items.len(), count, "{name}");
                assert!(items.iter().all(|i| (i.place.y - y).abs() < 1e-6), "{name} expected at {y}");
            };
            for name in ["梯形螺桿", "螺帽座", "步進馬達", "聯軸器（切槽撓性）"] {
                check(name, 1, d.screw_y);
            }
            let pitch = if example == Example::PlateSbrScrew {
                check("光軸", 1, guide_y);
                check("光軸支撐座", 1, guide_y);
                check("直線軸承座", s.guide.blocks as usize, guide_y);
                check("一體式馬達座", 1, d.screw_y);
                assert_eq!(d.mount_bolt, 16.0);
                shaft_block(s.guide.shaft_diameter, s.guide.shaft_mount).unwrap().b
            } else {
                check("線性滑軌", 1, guide_y);
                check("滑塊", s.guide.blocks as usize, guide_y);
                rail(s.guide.rail).b
            };
            // Align both rows of counterbores with the guide after any left-hand rotation.
            let plate = l.parts.iter().find(|p| p.name == "滑台板").unwrap().body.as_ref().unwrap();
            for row in [guide_y - 0.5 * pitch, guide_y + 0.5 * pitch] {
                let holes = plate.cuts.iter().filter(|c| c.through && c.dir == -V3::Z && (sign * c.at.y - row).abs() < 1e-6);
                assert_eq!(holes.count(), 2 * s.guide.blocks as usize);
            }
            let hits = clashes(&l.parts, &l.items, [0.5 * s.travel + s.overrun() - 0.2, 0.0, 0.0]);
            assert!(hits.is_empty(), "{example:?} {base:?}: {hits:?}");
        }
    }

    #[test]
    fn split_guide_allows_stops_and_manual_widths() {
        let mut s = Example::PlateSplitScrew.spec();
        s.stops.kind = StopKind::Urethane;
        let with_stops = layout(&s, 0.1).unwrap();
        assert!(with_stops.dims.stop[0] > 0.0 && with_stops.dims.screw_y > 0.0);
        let hits = clashes(&with_stops.parts, &with_stops.items, [0.5 * s.travel + s.overrun() - 0.2, 0.0, 0.0]);
        assert!(hits.is_empty(), "{hits:?}");
        s.stops.kind = StopKind::None;
        (s.base.width, s.carriage.width, s.guide.spacing) = (75.0, 95.0, 35.0);
        let d = layout(&s, 0.1).unwrap().dims;
        assert_eq!([d.base_width, d.carriage[1], d.spacing], [75.0, 95.0, 35.0]);
        (s.base.width, s.carriage.width) = (0.0, 0.0);
        (s.limits.left.enabled, s.limits.right.enabled) = (false, false);
        for split in [true, false] {
            s.guide.split = split;
            let l = layout(&s, 0.1).unwrap();
            assert!(l.dims.carriage[1] >= 2.0 * (l.dims.spacing - l.dims.screw_y) + 30.0);
        }
    }

    #[test]
    fn split_guide_is_opt_in_and_only_for_one_guide_and_a_screw() {
        assert!(!Example::PlateSingleScrew.spec().split_guide() && Example::PlateSplitScrew.spec().split_guide());
        let mut s: AxisSpec = serde_json::from_str(r#"{"guide":{"low_load":true},"travel":120}"#).unwrap();
        assert!(!s.guide.split && !s.split_guide());
        (s.guide.split, s.guide.spacing) = (true, 40.0);
        assert!(s.split_guide());
        let saved = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<AxisSpec>(&saved).unwrap(), s);
        assert_eq!(layout(&s, 0.1).unwrap().dims.spacing, 40.0);
        s.guide.spacing = 0.0;
        for (single, drive) in [(false, DriveKind::Screw), (true, DriveKind::Belt)] {
            (s.guide.low_load, s.drive.kind) = (single, drive);
            assert!(!s.split_guide());
            let l = layout(&s, 0.1).unwrap();
            assert_eq!(l.dims.screw_y, 0.0);
            assert_eq!(l.items.iter().filter(|i| l.parts[i.part].name == "線性滑軌").count(), 2);
        }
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
        let mut s = Example::PlateSbrScrew.spec();
        s.base.kind = BaseKind::Extrusion;
        assert!(layout(&s, 0.1).is_err_and(|e| e.contains("SBR") && e.contains("板材")));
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
                    s.suit_rack();
                    s.support_rack();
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

    /// The same motor, pilot and four fastening holes, now in one machined part.
    #[test]
    fn one_piece_motor_mounts() {
        use crate::catalog::M5;

        for (i, model) in crate::motors::shapes().into_iter().enumerate() {
            let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
            s.motor.model = model;
            s.motor.side = if i % 4 < 2 { Side::Right } else { Side::Left };
            match i % 6 {
                0 => {}
                1 => (s.drive.screw, s.drive.ends) = (ScrewModel::Sfu1605, ScrewEnds::Units),
                n => {
                    (s.drive.kind, s.motor.pulley) = (DriveKind::Belt, PulleyDrive::Coupler);
                    s.drive.belt_plane = if n < 4 { BeltPlane::Vertical } else { BeltPlane::Horizontal };
                    (s.motor.face, s.motor.level) = (Face::ALL[n % 2], Level::ALL[n % 2]);
                }
            }
            assert_eq!(s.motor.mount, MotorMount::Spacers);
            let old = layout(&s, 0.1).unwrap_or_else(|e| panic!("{model:?}: {e}"));
            let plate = old.parts.iter().find(|p| p.name == "馬達板").unwrap().body.as_ref().unwrap();
            s.motor.mount = MotorMount::OnePiece;
            let l = layout(&s, 0.1).unwrap_or_else(|e| panic!("{model:?}: {e}"));
            assert!(!l.parts.iter().any(|p| matches!(p.name.as_str(), "馬達板" | "鋁間隔柱")), "{model:?}");
            let mut mounts = l.items.iter().filter(|i| l.parts[i.part].name == "一體式馬達座");
            let mount = mounts.next().expect("missing motor mount");
            assert!(mounts.next().is_none() && mount.motion == Motion::Fixed);
            assert_eq!(mount.place.x > 0.0, s.motor.side == Side::Right);
            let part = &l.parts[mount.part];
            assert_eq!(part.source, Source::Made);
            part.solid.check().unwrap();
            let body = part.body.as_ref().unwrap();
            assert_eq!(body.cuts.len(), plate.cuts.len() + 2);
            assert_eq!(body.cuts.iter().filter(|c| c.through && c.steps[0].0.wide != V3::ZERO).count(), 2);
            let mut bolts = 0;
            for hole in &plate.cuts {
                let cut = body.cuts.iter().find(|c| c.at.dist(hole.at) < 1e-6 && c.dir == hole.dir).expect("hole moved");
                assert!(cut.through && cut.steps.iter().map(|s| s.0).eq(hole.steps.iter().map(|s| s.0)));
                if cut.steps.len() == 1 && cut.steps[0].0.r == 0.5 * M5.clear {
                    // Each long clearance hole ends at a tapped hole in the supporting plate.
                    let depth = cut.steps[0].1[1];
                    let end = cut.at + cut.dir * depth;
                    assert!(depth > hole.steps[0].1[1]);
                    assert!(l.parts.iter().filter_map(|p| p.body.as_ref()).flat_map(|b| &b.cuts).any(|c| {
                        c.at.dist(end) < 1e-6 && c.dir == cut.dir && c.steps[0].0.r == 0.5 * M5.tap
                    }), "{model:?}: missing thread at {end:?}");
                    bolts += 1;
                }
            }
            assert_eq!(bolts, 4, "{model:?}");
            assert!(l.parts.iter().all(|p| p.mesh.open_edges() == 0 && p.mesh.volume() > 0.0), "{model:?}");
            let hits = clashes(&l.parts, &l.items, [0.5 * s.travel + s.overrun() - 0.2, 0.0, 0.0]);
            assert!(hits.is_empty(), "{model:?}: {hits:?}");
        }
    }

    #[test]
    fn one_piece_mount_rejects_an_oversized_coupler() {
        let mut s = AxisSpec::default();
        (s.motor.mount, s.motor.coupler.diameter) = (MotorMount::OnePiece, 90.0);
        assert!(layout(&s, 0.1).is_err_and(|e| e.contains("一體式馬達座")));
    }

    #[test]
    fn one_piece_mount_windows_and_flanges() {
        use crate::catalog::M5;

        let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
        s.motor.mount = MotorMount::OnePiece;
        s.motor.bracket = MotorBracket { wall: 12.0, web: 10.0, window_width: 12.0, window_height: 10.0, flange: false };
        let mut cases = vec![s.clone()];
        s.motor.bracket = MotorBracket { wall: 6.0, web: 10.0, window_width: 12.0, window_height: 18.0, flange: true };
        cases.push(s.clone());
        (s.drive.screw, s.drive.ends, s.motor.side) = (ScrewModel::Sfu1605, ScrewEnds::Units, Side::Left);
        cases.push(s.clone());
        (s.drive.kind, s.drive.ends, s.motor.pulley, s.motor.model) = (DriveKind::Belt, ScrewEnds::Plates, PulleyDrive::Coupler, MotorModel::Ecma0604);
        for face in Face::ALL {
            s.motor.face = *face;
            cases.push(s.clone());
        }
        (s.drive.belt_plane, s.motor.side) = (BeltPlane::Horizontal, Side::Right);
        for level in Level::ALL {
            s.motor.level = *level;
            cases.push(s.clone());
        }
        for s in cases {
            let b = &s.motor.bracket;
            let l = layout(&s, 0.1).unwrap();
            assert_eq!(l.dims.bracket.as_ref(), Some(b));
            let part = l.parts.iter().find(|p| p.name == "一體式馬達座").unwrap();
            assert!(part.mesh.open_edges() == 0 && part.mesh.volume() > 0.0);
            let cuts = &part.body.as_ref().unwrap().cuts;
            let windows: Vec<_> = cuts.iter().filter(|c| c.steps[0].0.wide != V3::ZERO).collect();
            assert_eq!(windows.len(), 2);
            assert_eq!(windows[0].dir, -windows[1].dir);
            for window in windows {
                let (shape, z) = window.steps[0];
                assert!(window.through && (z[1] - b.wall).abs() < 1e-6);
                assert!((2.0 * (shape.half.norm() + shape.r) - b.window_width).abs() < 1e-6);
                assert!((2.0 * (shape.wide.norm() + shape.r) - b.window_height).abs() < 1e-6);
            }
            let pilot = cuts.iter().find(|c| c.steps[0].0.r >= 0.5 * l.motor.pilot[0]).unwrap();
            assert!((pilot.steps[0].1[1] - b.web).abs() < 1e-6);
            let holes: Vec<_> = cuts.iter().filter(|c| c.steps.len() == 1 && c.steps[0].0.r == 0.5 * M5.clear).collect();
            assert_eq!(holes.len(), 4);
            assert!(if b.flange { l.dims.mount_bolt == 16.0 } else { l.dims.mount_bolt > 16.0 });
            let spec = format!("M5×{}", l.dims.mount_bolt);
            for c in holes {
                let depth = c.steps[0].1[1];
                assert!(c.through && if b.flange { (depth - 8.0).abs() < 1e-6 } else { depth > b.web });
                let at = if s.motor.side == Side::Left { v3(-c.at.x, -c.at.y, c.at.z) } else { c.at };
                assert!(l.items.iter().any(|i| l.parts[i.part].spec == spec && i.place.apply(V3::ZERO).dist(at) < 1e-6));
            }
            let hits = clashes(&l.parts, &l.items, [0.5 * s.travel + s.overrun() - 0.2, 0.0, 0.0]);
            assert!(hits.is_empty(), "{hits:?}");
        }
    }

    #[test]
    fn one_piece_flange_clears_shaft_ends() {
        for diameter in [16.0, 20.0] {
            let mut s = AxisSpec { travel: 120.0, ..AxisSpec::default() };
            (s.guide.kind, s.guide.shaft_mount, s.guide.shaft_diameter) = (GuideKind::Shaft, ShaftMount::Ends, diameter);
            s.motor.mount = MotorMount::OnePiece;
            let old = layout(&s, 0.1).unwrap();
            s.motor.bracket.flange = true;
            let l = layout(&s, 0.1).unwrap();
            assert!(l.dims.spacing > old.dims.spacing);
            assert_eq!(l.dims.mount_bolt, 16.0);
            assert!(clashes(&l.parts, &l.items, [0.0; 3]).is_empty());
            s.guide.spacing = old.dims.spacing;
            assert!(layout(&s, 0.1).is_err_and(|e| e.contains("光軸端孔")));
        }
    }

    #[test]
    fn one_piece_mount_uses_short_screws_even_with_a_long_coupler() {
        let mut s = Example::PlateSbrScrew.spec();
        s.motor.mount = MotorMount::OnePiece;
        s.motor.coupler.length = 150.0;
        s.motor.bracket.flange = true;
        s.motor.bracket.wall = 4.0;
        let l = layout(&s, 0.1).unwrap();
        assert_eq!(l.dims.mount_bolt, 16.0);
        assert!(clashes(&l.parts, &l.items, [0.0; 3]).is_empty());
        s.motor.bracket.flange = false;
        assert!(s.check().is_err_and(|e| e.contains("側壁厚度")));
        s.motor.mount = MotorMount::Spacers;
        assert!(s.check().is_ok());
    }

    #[test]
    fn one_piece_mount_rejects_oversized_windows() {
        let mut s = AxisSpec::default();
        s.motor.mount = MotorMount::OnePiece;
        for (w, h) in [(80.0, 10.0), (12.0, 60.0)] {
            (s.motor.bracket.window_width, s.motor.bracket.window_height) = (w, h);
            assert!(layout(&s, 0.1).is_err(), "{w} × {h}");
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
