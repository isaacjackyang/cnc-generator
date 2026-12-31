//! What fails first: safety factors of bearing blocks, screws, plates and drives under cutting forces, weight and acceleration, the weakest first.
//!
//! The load path comes from the finished assembly. Everything that moves together is one body, which its bearing blocks hold and whose nut
//! holds it along the travel. The body is taken as rigid to share its loads between its supports. Then its joints are looked at: a group of
//! screws in one plane carries whatever is on the side that they alone hold. Plates and profiles are cut by many planes, and the forces on one
//! side of a plane bend, pull and twist what is cut there. Parts that touch count as one piece; separate pieces share a moment as a couple
//! and bend on their own under the shear force, as in a frame without diagonals. These are estimates by hand formulas, not finite elements.

use crate::asm::{Item, Material, Of, Part, Source};
use crate::book::Check;
use crate::calc::{G, LIFE, SAFETY, SHOCK};
use crate::catalog::{block_static, stock};
use crate::geom::*;
use crate::machine::{Machine, Spec};
use crate::office::{Block, Tone};
use crate::params::*;

/// Wanted safety: against yielding, against slipping or opening of a joint, and static safety of bearing blocks. THK gives 2 to 5 for
/// machines with vibration.
pub const YIELD: f64 = 2.0;
pub const JOINT: f64 = 1.5;
pub const STATIC: f64 = 3.0;
/// Friction between aluminium parts, the low end of what is usual.
pub const GRIP: f64 = 0.1;
/// Planes across a body in each direction, besides those through screw holes.
const CUTS: usize = 36;

/// A place that may fail.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Weak {
    pub name: String,
    /// What happens then.
    pub mode: &'static str,
    /// How many times the load may grow until that happens, and how many times are wanted.
    pub safety: f64,
    pub wanted: f64,
    pub detail: String,
    /// Items of the assembly that belong to it.
    #[serde(skip)]
    pub items: Vec<usize>,
}

impl Weak {
    pub fn ok(&self) -> bool {
        self.safety >= self.wanted
    }
    pub fn times(&self) -> String {
        if self.safety >= 100.0 { "> 100".into() } else { plain(self.safety, if self.safety < 10.0 { 2 } else { 1 }) }
    }
    /// Below 1 more is asked of it than is wanted.
    pub fn rank(&self) -> f64 {
        self.safety / self.wanted
    }
}

fn at(v: V3, k: usize) -> f64 {
    [v.x, v.y, v.z][k]
}

fn axis(k: usize) -> V3 {
    [V3::X, V3::Y, V3::Z][k]
}

fn times(a: V3, b: V3) -> V3 {
    v3(a.x * b.x, a.y * b.y, a.z * b.z)
}

/// Solves a small linear system in place; directions without any stiffness stay at rest.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    let big = a.iter().flatten().fold(0.0, |m: f64, v| m.max(v.abs())).max(1e-300);
    for i in 0..N {
        let p = (i..N).max_by(|p, q| a[*p][i].abs().total_cmp(&a[*q][i].abs())).unwrap_or(i);
        a.swap(i, p);
        b.swap(i, p);
        if a[i][i].abs() < 1e-14 * big {
            continue;
        }
        for j in 0..N {
            if j != i {
                let q = a[j][i] / a[i][i];
                for k in i..N {
                    a[j][k] -= q * a[i][k];
                }
                b[j] -= q * b[i];
            }
        }
    }
    std::array::from_fn(|i| if a[i][i].abs() < 1e-14 * big { 0.0 } else { b[i] / a[i][i] })
}

/// A support of a rigid body: its place, its stiffness along X, Y and Z, and against turning [mm² of that].
#[derive(Clone, Copy, Debug)]
struct Hold {
    p: V3,
    k: V3,
    turn: f64,
}

/// Force [N] and moment [N·mm] with which each support holds a body that is pushed with `f` and turned with `m` about the origin.
fn share(holds: &[Hold], f: V3, m: V3) -> Vec<(V3, V3)> {
    let sum = holds.iter().map(|h| h.k.x + h.k.y + h.k.z).sum::<f64>().max(1e-12);
    let c = holds.iter().fold(V3::ZERO, |s, h| s + h.p * ((h.k.x + h.k.y + h.k.z) / sum));
    // lengths near 1 keep the numbers alike
    let size = holds.iter().map(|h| h.p.dist(c) + h.turn.sqrt()).fold(1.0, f64::max);
    let answer = |u: V3, t: V3| holds.iter().map(move |h| (times(h.k, u + t.cross((h.p - c) * (1.0 / size))), t * (h.turn / (size * size)))).collect::<Vec<_>>();
    let mut a = [[0.0; 6]; 6];
    for col in 0..6 {
        let (u, t) = if col < 3 { (axis(col), V3::ZERO) } else { (V3::ZERO, axis(col - 3)) };
        let (mut fs, mut ms) = (V3::ZERO, V3::ZERO);
        for (h, (f, m)) in holds.iter().zip(answer(u, t)) {
            fs += f;
            ms += ((h.p - c) * (1.0 / size)).cross(f) + m;
        }
        for r in 0..3 {
            (a[r][col], a[r + 3][col]) = (at(fs, r), at(ms, r));
        }
    }
    let about = (m - c.cross(f)) * (1.0 / size);
    let x = solve(a, [f.x, f.y, f.z, about.x, about.y, about.z]);
    answer(v3(x[0], x[1], x[2]), v3(x[3], x[4], x[5])).into_iter().map(|(f, m)| (f, m * size)).collect()
}

/// Which carriages move an item: X, Y, Z.
type Mask = [bool; 3];

fn mask(i: &Item) -> Mask {
    let own = i.motion.follow() > 0.99;
    match i.of {
        Of::X => [own, false, false],
        Of::Y => [true, own, false],
        Of::ZOnY => [true, true, own],
        Of::Z => [false, false, own],
        Of::YAlone => [false, own, false],
        Of::ZOnYAlone => [false, true, own],
        Of::ZOnX => [true, false, own],
    }
}

/// Something that connects two parts in a plane.
#[derive(Clone, Debug)]
struct Edge {
    /// The part at the head and the one behind it, as places in the list of the body.
    ends: [usize; 2],
    p: V3,
    /// From head to tip.
    dir: V3,
    item: usize,
    d: f64,
    /// Force that holds the parts together [N].
    clamp: f64,
    slot: bool,
}

/// A load on a part, in the middle position of the machine.
#[derive(Clone, Copy, Debug)]
struct Push {
    node: usize,
    p: V3,
    f: V3,
    m: V3,
}

/// Screws in one plane that alone hold one side: the parts of that side, and the screws.
struct Joint {
    side: Vec<bool>,
    /// Pointing away from the other side.
    away: V3,
    edges: Vec<usize>,
    /// A rail is held near each block only.
    rail: bool,
}

/// What a plane cuts out of one part.
#[derive(Clone, Debug)]
struct Slice {
    node: usize,
    area: f64,
    c: [f64; 2],
    /// ∫u², ∫v² and ∫uv about its own center.
    i: [f64; 3],
    lo: [f64; 2],
    hi: [f64; 2],
    rim: Vec<[f64; 2]>,
}

/// Parts that touch.
#[derive(Clone, Debug)]
struct Piece {
    slices: Vec<Slice>,
    area: f64,
    c: [f64; 2],
    i: [f64; 3],
    slope: [f64; 2],
}

struct Cut {
    k: usize,
    c: f64,
    pieces: Vec<Piece>,
    area: f64,
    mid: [f64; 2],
    i: [f64; 3],
    /// Free height of separate pieces.
    free: f64,
}

struct Bearing {
    item: usize,
    /// Load ratings: dynamic, static [N], and static moments about travel, across and upright [N·mm].
    c: f64,
    c0: f64,
    m0: [f64; 3],
    out: V3,
    way: V3,
}

struct Body {
    mask: Mask,
    /// Items that are parts, not screws.
    nodes: Vec<usize>,
    main: usize,
    edges: Vec<Edge>,
    weights: Vec<(usize, V3, f64)>,
    holds: Vec<(usize, Hold)>,
    blocks: Vec<Bearing>,
    joints: Vec<Joint>,
    cuts: Vec<Cut>,
    /// The axis that moves it.
    own: Option<usize>,
}

fn shift(m: Mask, pos: V3) -> V3 {
    v3(if m[0] { pos.x } else { 0.0 }, if m[1] { pos.y } else { 0.0 }, if m[2] { pos.z } else { 0.0 })
}

/// Force in a screw of class 8.8 after tightening [N]: TR Fastenings, friction 0.14.
fn preload(d: f64) -> f64 {
    match d {
        d if d < 2.5 => 900.0,
        d if d < 3.5 => 2250.0,
        d if d < 4.5 => 3900.0,
        d if d < 5.5 => 6380.0,
        d if d < 7.0 => 9010.0,
        d if d < 9.0 => 16550.0,
        d if d < 11.0 => 26200.0,
        _ => 38400.0,
    }
}

/// Pull that the slot of a profile may bear [N]: Ganter GN 10b for slots 8 and 10. That of slot 6 is an estimate.
fn slot_pull(spec: &str) -> f64 {
    if spec.contains("槽 10") { 5500.0 } else if spec.contains("槽 8") { 2500.0 } else { 500.0 }
}

/// Yield strength of a part [N/mm²].
fn strength(p: &Part) -> f64 {
    match p.material {
        Material::Plate(s) => stock(s).strength,
        // Ganter GN 10b, and otherwise A6063-T5
        Material::Profile => if p.spec.contains("GN 10b") { 195.0 } else { 145.0 },
        Material::Steel => 205.0,
        _ => 110.0,
    }
}

const MINOR: [&str; 14] = ["極限", "馬達板", "馬達側板", "壓板", "端板", "擋塊", "護罩", "螺帽座", "夾座", "輪", "馬達座", "開關", "張緊", "剪刀"];

fn bears(p: &Part) -> bool {
    p.source == Source::Made && !MINOR.iter().any(|m| p.name.contains(m))
}

fn is_block(p: &Part) -> bool {
    p.name == "滑塊" || p.name == "直線軸承座"
}

fn is_drive(p: &Part) -> bool {
    p.source == Source::Bought && matches!(p.name.as_str(), "梯形螺帽" | "滾珠螺帽" | "方形螺帽") || p.name.ends_with("皮帶夾座") || p.name.ends_with("齒條馬達板")
}

fn is_rail(p: &Part) -> bool {
    matches!(p.name.as_str(), "線性滑軌" | "光軸支撐座" | "光軸")
}

/// The base of an axis itself.
fn is_base(p: &Part) -> bool {
    p.name == "底板" || p.name.ends_with(" 底板") || p.name.ends_with("鋁擠型底座")
}

fn groups(n: usize, pairs: impl Iterator<Item = [usize; 2]>) -> Vec<usize> {
    let mut to: Vec<usize> = (0..n).collect();
    fn top(to: &mut [usize], mut i: usize) -> usize {
        while to[i] != i {
            to[i] = to[to[i]];
            i = to[i];
        }
        i
    }
    for [a, b] in pairs {
        let (a, b) = (top(&mut to, a), top(&mut to, b));
        to[a] = b;
    }
    (0..n).map(|i| top(&mut to, i)).collect()
}

struct Shape {
    tris: Vec<[V3; 3]>,
    lo: V3,
    hi: V3,
}

fn shape(p: &Part, i: &Item) -> Shape {
    let to = i.place.mover();
    let tris: Vec<[V3; 3]> = p.mesh.triangles().map(|t| t.map(&to)).collect();
    let all = || tris.iter().flatten();
    let f = |g: fn(f64, f64) -> f64, s: f64| all().fold(v3(s, s, s), |a, b| v3(g(a.x, b.x), g(a.y, b.y), g(a.z, b.z)));
    Shape { lo: f(f64::min, f64::INFINITY), hi: f(f64::max, f64::NEG_INFINITY), tris }
}

/// Where a line is inside of a part.
fn inside(s: &Shape, o: V3, d: V3) -> Vec<[f64; 2]> {
    let mut hits: Vec<f64> = s.tris.iter().filter_map(|[a, b, c]| {
        let (e, f) = (*b - *a, *c - *a);
        let h = d.cross(f);
        let det = e.dot(h);
        if det.abs() < 1e-12 {
            return None;
        }
        let r = o - *a;
        let u = r.dot(h) / det;
        let q = r.cross(e);
        let v = d.dot(q) / det;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| f.dot(q) / det)
    }).collect();
    hits.sort_by(f64::total_cmp);
    hits.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    hits.chunks_exact(2).map(|c| [c[0], c[1]]).collect()
}

/// The parts that a screw goes through, with the place where each begins.
fn layers(shapes: &[Shape], o: V3, d: V3, m: f64, long: f64) -> Vec<(usize, f64, f64)> {
    let side = if d.x.abs() > 0.5 { V3::Y } else { V3::X };
    let up = d.cross(side);
    // beside the clearance hole, below the head
    let r = 0.6 * m + 0.35;
    let near = |s: &Shape| (0..3).all(|k| {
        let (a, b) = (at(o, k), at(o + d * long, k));
        a.min(b) - r <= at(s.hi, k) && a.max(b) + r >= at(s.lo, k)
    });
    let mut out: Vec<(usize, f64, f64)> = shapes.iter().enumerate().filter(|(_, s)| near(s)).filter_map(|(n, s)| {
        let rays = [(0.83, 0.56), (-0.56, 0.83), (-0.83, -0.56), (0.56, -0.83)].map(|(a, b)| {
            let all = inside(s, o + side * (a * r) + up * (b * r), d);
            all.into_iter().map(|[a, b]| [a.max(-0.05), b.min(long)]).filter(|i| i[1] - i[0] > 0.4).min_by(|a, b| a[0].total_cmp(&b[0]))
        });
        let hit: Vec<[f64; 2]> = rays.into_iter().flatten().collect();
        (hit.len() >= 2).then(|| (n, hit.iter().map(|i| i[0]).sum::<f64>() / hit.len() as f64, hit.iter().map(|i| i[1]).sum::<f64>() / hit.len() as f64))
    }).collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

/// What the plane at `c` across the direction `k` cuts out of a part.
fn slice(s: &Shape, node: usize, k: usize, c: f64) -> Option<Slice> {
    if c <= at(s.lo, k) || c >= at(s.hi, k) {
        return None;
    }
    let (ku, kv) = ((k + 1) % 3, (k + 2) % 3);
    let (mut a, mut su, mut sv, mut i) = (0.0, 0.0, 0.0, [0.0; 3]);
    let mut rim: Vec<[f64; 2]> = Vec::new();
    // the middle of the part keeps the numbers small
    let (u0, v0) = (0.5 * (at(s.lo, ku) + at(s.hi, ku)), 0.5 * (at(s.lo, kv) + at(s.hi, kv)));
    for t in &s.tris {
        let h = t.map(|p| at(p, k) - c);
        let above = h.map(|h| h >= 0.0);
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut ends = [[0.0; 2]; 2];
        let mut n = 0;
        for e in 0..3 {
            let f = (e + 1) % 3;
            if above[e] != above[f] {
                let p = t[e] + (t[f] - t[e]) * (h[e] / (h[e] - h[f]));
                ends[n] = [at(p, ku) - u0, at(p, kv) - v0];
                n += 1;
            }
        }
        let normal = (t[1] - t[0]).cross(t[2] - t[0]);
        // the solid is on the left
        let along = [-at(normal, kv), at(normal, ku)];
        let [mut p, mut q] = ends;
        if (q[0] - p[0]) * along[0] + (q[1] - p[1]) * along[1] < 0.0 {
            (p, q) = (q, p);
        }
        let x = p[0] * q[1] - q[0] * p[1];
        a += 0.5 * x;
        su += (p[0] + q[0]) * x / 6.0;
        sv += (p[1] + q[1]) * x / 6.0;
        i[0] += x * (p[0] * p[0] + p[0] * q[0] + q[0] * q[0]) / 12.0;
        i[1] += x * (p[1] * p[1] + p[1] * q[1] + q[1] * q[1]) / 12.0;
        i[2] += x * (p[0] * q[1] + 2.0 * p[0] * p[1] + 2.0 * q[0] * q[1] + q[0] * p[1]) / 24.0;
        rim.extend([p, q]);
    }
    if a < 1.0 {
        return None;
    }
    let (cu, cv) = (su / a, sv / a);
    let far = |a: f64, b: f64| rim.iter().copied().max_by(|p, q| (p[0] * a + p[1] * b).total_cmp(&(q[0] * a + q[1] * b))).unwrap_or_default();
    let corners: Vec<[f64; 2]> = [(1.0, 0.01), (1.0, 1.0), (0.01, 1.0), (-1.0, 1.0), (-1.0, 0.01), (-1.0, -1.0), (0.01, -1.0), (1.0, -1.0)].map(|(a, b)| far(a, b)).map(|p| [p[0] + u0, p[1] + v0]).into();
    let edge = |j: usize, g: fn(f64, f64) -> f64, s: f64| corners.iter().fold(s, |m, p| g(m, p[j]));
    Some(Slice {
        node,
        area: a,
        c: [cu + u0, cv + v0],
        i: [i[0] - a * cu * cu, i[1] - a * cv * cv, i[2] - a * cu * cv],
        lo: [0, 1].map(|j| edge(j, f64::min, f64::INFINITY)),
        hi: [0, 1].map(|j| edge(j, f64::max, f64::NEG_INFINITY)),
        rim: corners,
    })
}

/// Area, center and second moments of several shapes together.
fn joined(all: &[(f64, [f64; 2], [f64; 3])]) -> (f64, [f64; 2], [f64; 3]) {
    let a: f64 = all.iter().map(|s| s.0).sum();
    let c = [0, 1].map(|j| all.iter().map(|s| s.0 * s.1[j]).sum::<f64>() / a);
    let mut i = [0.0; 3];
    for (b, d, own) in all {
        let (u, v) = (d[0] - c[0], d[1] - c[1]);
        i[0] += own[0] + b * u * u;
        i[1] += own[1] + b * v * v;
        i[2] += own[2] + b * u * v;
    }
    (a, c, i)
}

/// Gradient of the stress along u and v that gives ∫σu = mu and ∫σv = mv.
fn gradient(i: &[f64; 3], mu: f64, mv: f64) -> [f64; 2] {
    let det = i[0] * i[1] - i[2] * i[2];
    if det <= 0.0 { [0.0; 2] } else { [(mu * i[1] - mv * i[2]) / det, (mv * i[0] - mu * i[2]) / det] }
}

fn cut(shapes: &[Shape], nodes: &[usize], k: usize, c: f64) -> Option<Cut> {
    let all: Vec<Slice> = nodes.iter().filter_map(|n| slice(&shapes[*n], *n, k, c)).collect();
    if all.is_empty() {
        return None;
    }
    let touch = |a: &Slice, b: &Slice| (0..2).all(|j| a.lo[j] <= b.hi[j] + 0.3 && b.lo[j] <= a.hi[j] + 0.3);
    let pairs: Vec<[usize; 2]> = (0..all.len()).flat_map(|a| (0..a).map(move |b| [a, b])).filter(|[a, b]| touch(&all[*a], &all[*b])).collect();
    let group = groups(all.len(), pairs.into_iter());
    let mut names = group.clone();
    names.sort();
    names.dedup();
    let pieces: Vec<Piece> = names.iter().map(|g| {
        let slices: Vec<Slice> = all.iter().zip(&group).filter(|(_, h)| *h == g).map(|(s, _)| s.clone()).collect();
        let (area, c, i) = joined(&slices.iter().map(|s| (s.area, s.c, s.i)).collect::<Vec<_>>());
        Piece { slices, area, c, i, slope: [0.0; 2] }
    }).collect();
    let (area, mid, i) = joined(&pieces.iter().map(|p| (p.area, p.c, p.i)).collect::<Vec<_>>());
    Some(Cut { k, c, pieces, area, mid, i, free: 0.0 })
}

fn cuts(shapes: &[Shape], nodes: &[usize], edges: &[Edge]) -> Vec<Cut> {
    let mut out = Vec::new();
    for k in 0..3 {
        let lo = nodes.iter().map(|n| at(shapes[*n].lo, k)).fold(f64::INFINITY, f64::min);
        let hi = nodes.iter().map(|n| at(shapes[*n].hi, k)).fold(f64::NEG_INFINITY, f64::max);
        if hi <= lo {
            continue;
        }
        let step = (hi - lo) / CUTS as f64;
        // through the holes as well, just beside their middles
        let mut all: Vec<f64> = (0..CUTS).map(|i| lo + (i as f64 + 0.487) * step).collect();
        let mut holes: Vec<f64> = edges.iter().filter(|e| at(e.dir, k).abs() < 0.5).map(|e| at(e.p, k) + 0.013).collect();
        holes.sort_by(f64::total_cmp);
        holes.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        all.extend(holes.into_iter().take(80));
        all.sort_by(f64::total_cmp);
        let mut line: Vec<Cut> = all.into_iter().filter_map(|c| cut(shapes, nodes, k, c)).collect();
        // how far separate pieces run side by side, and how they lean
        let mut from = 0;
        while from < line.len() {
            let n = line[from].pieces.len();
            let mut to = from;
            while n > 1 && to + 1 < line.len() && line[to + 1].pieces.len() > 1 {
                to += 1;
            }
            if n > 1 {
                let free = line[to].c - line[from].c + step;
                line[from..=to].iter_mut().for_each(|c| c.free = free);
                for j in from..=to {
                    let other = if j < to { j + 1 } else if j > from { j - 1 } else { continue };
                    if line[other].pieces.len() != line[j].pieces.len() {
                        continue;
                    }
                    let d = line[other].c - line[j].c;
                    let to: Vec<[f64; 2]> = line[j].pieces.iter().map(|p| {
                        let near = |q: &&Piece| (q.c[0] - p.c[0]).hypot(q.c[1] - p.c[1]);
                        line[other].pieces.iter().min_by(|a, b| near(a).total_cmp(&near(b))).map_or(p.c, |q| q.c)
                    }).collect();
                    for (p, q) in line[j].pieces.iter_mut().zip(to) {
                        p.slope = [(q[0] - p.c[0]) / d, (q[1] - p.c[1]) / d];
                    }
                }
            }
            from = to + 1;
        }
        out.append(&mut line);
    }
    out
}

/// Largest equivalent stress in every part that a plane cuts [N/mm²]. `f` and `m`: what pushes on the lower side, about the origin.
fn stresses(c: &Cut, f: V3, m: V3, mut found: impl FnMut(usize, f64)) {
    let (ku, kv) = ((c.k + 1) % 3, (c.k + 2) % 3);
    let mut o = [0.0; 3];
    (o[c.k], o[ku], o[kv]) = (c.c, c.mid[0], c.mid[1]);
    let m = m - v3(o[0], o[1], o[2]).cross(f);
    let (n, shear, twist) = (at(f, c.k), [at(f, ku), at(f, kv)], at(m, c.k));
    let slope = gradient(&c.i, -at(m, kv), at(m, ku));
    let base = |p: [f64; 2]| n / c.area + slope[0] * (p[0] - c.mid[0]) + slope[1] * (p[1] - c.mid[1]);
    let several = c.pieces.len() > 1;
    // leaning pieces take a part of the shear force along themselves
    let mut rest = shear;
    if several {
        for p in &c.pieces {
            let n = base(p.c) * p.area;
            (rest[0], rest[1]) = (rest[0] - n * p.slope[0], rest[1] - n * p.slope[1]);
        }
        if rest[0].hypot(rest[1]) > shear[0].hypot(shear[1]) {
            rest = shear;
        }
    }
    let polar: f64 = c.pieces.iter().map(|p| p.area * ((p.c[0] - c.mid[0]).powi(2) + (p.c[1] - c.mid[1]).powi(2))).sum();
    let thin = |s: &Slice| {
        let (a, b) = (s.hi[0] - s.lo[0], s.hi[1] - s.lo[1]);
        let (a, b) = (a.max(b), a.min(b));
        // a rectangle, with the share of it that is solid
        (a * b.powi(3) / 3.0 * (1.0 - 0.63 * b / a) * (s.area / (a * b)).min(1.0), b)
    };
    let stiff: f64 = c.pieces.iter().flat_map(|p| &p.slices).map(|s| thin(s).0).sum();
    for p in &c.pieces {
        let part = p.area / c.area;
        let mut v = [rest[0] * part, rest[1] * part];
        let mut local = [0.0; 2];
        if several {
            if polar > 0.0 {
                let turn = twist * p.area / polar;
                (v[0], v[1]) = (v[0] - turn * (p.c[1] - c.mid[1]), v[1] + turn * (p.c[0] - c.mid[0]));
            }
            local = gradient(&p.i, 0.5 * c.free * v[0], 0.5 * c.free * v[1]);
        }
        for s in &p.slices {
            let mut tau = 1.5 * v[0].hypot(v[1]) / p.area;
            if !several && stiff > 0.0 {
                tau += twist.abs() * thin(s).1 / stiff;
            }
            let most = s.rim.iter().map(|q| base(*q).abs() + (local[0] * (q[0] - p.c[0]) + local[1] * (q[1] - p.c[1])).abs()).fold(0.0, f64::max);
            found(s.node, (most * most + 3.0 * tau * tau).sqrt());
        }
    }
}

/// Joints that hold a side of the body alone.
fn joints(n: usize, edges: &[Edge], rail: impl Fn(usize) -> bool) -> Vec<Joint> {
    let mut planes: Vec<(V3, f64, Vec<usize>)> = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        let d = if e.dir.x + e.dir.y + e.dir.z < 0.0 { -e.dir } else { e.dir };
        let c = e.p.dot(d);
        match planes.iter_mut().find(|(n, o, _)| n.dot(d) > 0.999 && (*o - c).abs() < 0.4) {
            Some(p) => p.2.push(i),
            None => planes.push((d, c, vec![i])),
        }
    }
    let mut out = Vec::new();
    for (_, _, own) in planes {
        let group = groups(n, edges.iter().enumerate().filter(|(i, _)| !own.contains(i)).map(|(_, e)| e.ends));
        let mut sides: Vec<usize> = own.iter().flat_map(|i| edges[*i].ends.map(|e| group[e])).collect();
        sides.sort();
        sides.dedup();
        let mut done: Vec<Vec<usize>> = Vec::new();
        for s in sides {
            let mine: Vec<usize> = own.iter().copied().filter(|i| (group[edges[*i].ends[0]] == s) != (group[edges[*i].ends[1]] == s)).collect();
            let mut others: Vec<usize> = mine.iter().map(|i| { let e = edges[*i].ends.map(|e| group[e]); if e[0] == s { e[1] } else { e[0] } }).collect();
            others.sort();
            others.dedup();
            // the same screws seen from the other side say the same
            if others.len() != 1 || done.contains(&mine) {
                continue;
            }
            let e = &edges[mine[0]];
            let away = if group[e.ends[0]] == s { -e.dir } else { e.dir };
            let side: Vec<bool> = group.iter().map(|g| *g == s).collect();
            let count = side.iter().filter(|s| **s).count();
            let rail = count == 1 && side.iter().position(|s| *s).is_some_and(&rail);
            done.push(mine.clone());
            out.push(Joint { side, away, edges: mine, rail });
        }
    }
    out
}

/// Everything about the machine that does not depend on the load.
struct Path {
    bodies: Vec<Body>,
}

fn block_of(s: &AxisSpec, item: usize, i: &Item) -> Bearing {
    let (c, c0, m) = block_static(s);
    Bearing { item, c, c0, m0: m, out: i.place.apply_dir(V3::Z), way: axis(i.of.index()) }
}

impl Path {
    fn new(m: &Machine) -> Path {
        let (parts, items) = (m.parts(), m.items());
        let spec = |k: usize| m.nth(if k == 2 { 3 } else { k }).or_else(|| m.nth(0)).map(|m| m.spec.clone()).unwrap_or_default();
        let mut masks: Vec<Mask> = Vec::new();
        for i in items {
            let k = mask(i);
            if !masks.contains(&k) {
                masks.push(k);
            }
        }
        // what is carried comes before what carries it
        masks.sort_by_key(|m| std::cmp::Reverse(m.iter().filter(|m| **m).count()));
        let mut bodies = Vec::new();
        for own in masks {
            let here = |i: &Item| mask(i) == own;
            let nodes: Vec<usize> = (0..items.len()).filter(|i| here(&items[*i]) && parts[items[*i].part].source != Source::Screw).collect();
            if nodes.is_empty() {
                continue;
            }
            let part = |n: usize| &parts[items[nodes[n]].part];
            let shapes: Vec<Shape> = nodes.iter().map(|i| shape(&parts[items[*i].part], &items[*i])).collect();
            let screws: Vec<usize> = (0..items.len()).filter(|i| here(&items[*i]) && parts[items[*i].part].name.ends_with("內六角螺絲")).collect();
            let nuts: Vec<(V3, f64)> = items.iter().filter(|i| here(i) && parts[i.part].name == "鋁擠型滑塊螺帽").map(|i| (i.place.apply(V3::ZERO), slot_pull(&parts[i.part].spec))).collect();
            let mut edges = Vec::new();
            for s in screws {
                let (i, p) = (&items[s], &parts[items[s].part]);
                let Some((d, long)) = p.spec.trim_start_matches('M').split_once('×').and_then(|(a, b)| Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))) else { continue };
                let (o, dir) = (i.place.apply(V3::ZERO), -i.place.apply_dir(V3::Z));
                let slot = nuts.iter().find(|(n, _)| {
                    let t = (*n - o).dot(dir);
                    t > 0.0 && t < long + 6.0 && (*n - o - dir * t).norm() < 1.0
                });
                let clamp = slot.map_or(preload(d), |s| s.1.min(preload(d)));
                let mut all = layers(&shapes, o, dir, d, long);
                // the mouth of a slot is wider than the screw: the profile is around its nut
                if let Some((at_nut, _)) = slot {
                    let around = |n: usize| (0..3).all(|k| at(shapes[n].lo, k) - 0.5 < at(*at_nut, k) && at(*at_nut, k) < at(shapes[n].hi, k) + 0.5);
                    let profile = (0..nodes.len()).find(|n| part(*n).material == Material::Profile && around(*n) && !all.iter().any(|l| l.0 == *n));
                    let from = all.last().map_or(0.0, |l| l.2);
                    all.extend(profile.map(|n| (n, from, long)));
                }
                edges.extend(all.windows(2).map(|w| Edge { ends: [w[0].0, w[1].0], p: o + dir * w[1].1, dir, item: s, d, clamp, slot: slot.is_some() }));
            }

            let mass = |n: usize| part(n).mass();
            let heavy = |list: &mut dyn Iterator<Item = usize>| list.max_by(|a, b| mass(*a).total_cmp(&mass(*b)));
            let main = heavy(&mut (0..nodes.len()).filter(|n| bears(part(*n)))).unwrap_or(0);
            let group = groups(nodes.len(), edges.iter().map(|e| e.ends));
            // parts without screws, such as a shaft in its bearings, hang on the heaviest one of their axis
            let bearing: Vec<bool> = (0..nodes.len()).map(|n| (0..nodes.len()).any(|o| group[o] == group[n] && bears(part(o)))).collect();
            let hook = |n: usize| if bearing[n] { n } else {
                heavy(&mut (0..nodes.len()).filter(|o| bears(part(*o)) && items[nodes[*o]].of == items[nodes[n]].of && shapes[*o].lo.y <= shapes[n].hi.y + 60.0 && shapes[*o].hi.y >= shapes[n].lo.y - 60.0)).unwrap_or(main)
            };
            let weights: Vec<(usize, V3, f64)> = (0..nodes.len()).map(|n| (hook(n), items[nodes[n]].place.apply(part(n).mesh.center()), mass(n))).collect();

            let mut holds = Vec::new();
            let mut blocks = Vec::new();
            let mut moved_by = None;
            for n in 0..nodes.len() {
                let i = &items[nodes[n]];
                let (k, p) = (i.of.index(), 0.5);
                let middle = (shapes[n].lo + shapes[n].hi) * p;
                if !own[k] {
                    continue;
                }
                let way = axis(k);
                if is_block(part(n)) {
                    let b = block_of(&spec(k), nodes[n], i);
                    let long = at(shapes[n].hi - shapes[n].lo, k);
                    holds.push((hook(n), Hold { p: middle, k: v3(1.0, 1.0, 1.0) - way * (1.0 - 1e-7), turn: (0.1 * long).powi(2) }));
                    blocks.push(b);
                    moved_by = Some(k);
                }
            }
            for n in 0..nodes.len() {
                let i = &items[nodes[n]];
                if own[i.of.index()] && is_drive(part(n)) {
                    holds.push((hook(n), Hold { p: (shapes[n].lo + shapes[n].hi) * 0.5, k: axis(i.of.index()), turn: 0.0 }));
                }
            }

            // what stands still: its feet, or the whole base of an axis
            let mut resting = vec![false; nodes.len()];
            if own == [false; 3] {
                let ground = (0..nodes.len()).filter(|n| bears(part(*n))).map(|n| shapes[n].lo.z).fold(f64::INFINITY, f64::min);
                for n in (0..nodes.len()).filter(|n| bears(part(*n))) {
                    let s = &shapes[n];
                    let flat = is_base(part(n)) && (m.axis().is_some() || s.lo.z < ground + 0.6);
                    if !flat && (m.axis().is_some() || s.lo.z > ground + 0.6) {
                        continue;
                    }
                    (0..nodes.len()).filter(|o| flat && group[*o] == group[n]).for_each(|o| resting[o] = true);
                    for (x, y) in [(s.lo.x, s.lo.y), (s.lo.x, s.hi.y), (s.hi.x, s.lo.y), (s.hi.x, s.hi.y)] {
                        holds.push((n, Hold { p: v3(x, y, s.lo.z), k: v3(1.0, 1.0, 1.0), turn: 1.0 }));
                    }
                }
            }
            let joints = joints(nodes.len(), &edges, |n| is_rail(part(n)));
            let mut all = Vec::new();
            let mut names: Vec<usize> = (0..nodes.len()).filter(|n| bears(part(*n)) && !resting[*n]).map(|n| group[n]).collect();
            names.sort();
            names.dedup();
            // separate stands are looked at one by one, but one body on blocks is one piece
            if own == [false; 3] {
                for g in names {
                    let of: Vec<usize> = (0..nodes.len()).filter(|n| group[*n] == g && bears(part(*n))).collect();
                    all.extend(cuts(&shapes, &of, &edges));
                }
            } else {
                let of: Vec<usize> = (0..nodes.len()).filter(|n| bears(part(*n))).collect();
                all = cuts(&shapes, &of, &edges);
            }
            bodies.push(Body { mask: own, nodes, main, edges, weights, holds, blocks, joints, cuts: all, own: moved_by });
        }
        Path { bodies }
    }

    /// The part of a body that takes a load from outside: its carriage, or the rail below a block.
    fn node(&self, b: usize, m: &Machine, wanted: impl Fn(&Part, usize) -> bool) -> usize {
        let b = &self.bodies[b];
        (0..b.nodes.len()).find(|n| wanted(&m.parts()[m.items()[b.nodes[*n]].part], b.nodes[*n])).unwrap_or(b.main)
    }
}

/// A load that a carriage carries: on which body, where, and its mass.
struct Payload {
    body: usize,
    node: usize,
    p: V3,
    mass: f64,
}

struct Case {
    pos: V3,
    /// Cutting force on the tool, and the acceleration of every axis [mm/s²].
    cut: V3,
    rush: V3,
}

fn cases(m: &Machine, cut: V3, rush: V3) -> Vec<Case> {
    let half = m.reach();
    let mut spots: Vec<V3> = vec![V3::ZERO];
    for s in 0..8 {
        let sign = |k: usize| if s >> k & 1 == 0 { -half[k] } else { half[k] };
        let p = v3(sign(0), sign(1), sign(2));
        if !spots.iter().any(|q| q.dist(p) < 1e-9) {
            spots.push(p);
        }
    }
    let mut out = Vec::new();
    for pos in spots {
        for s in 0..8 {
            let sign = |k: usize| if s >> k & 1 == 0 { -at(cut, k) } else { at(cut, k) };
            let c = v3(sign(0), sign(1), sign(2));
            // without a force there is nothing to turn round
            if !out.iter().any(|o: &Case| o.pos.dist(pos) < 1e-9 && o.cut.dist(c) < 1e-9) {
                out.push(Case { pos, cut: c, rush: V3::ZERO });
            }
        }
        for k in 0..3 {
            for s in [-1.0, 1.0] {
                out.push(Case { pos, cut: V3::ZERO, rush: axis(k) * (s * at(rush, k)) });
            }
        }
    }
    out
}

/// What failure is worst so far.
struct Worst {
    all: Vec<(String, Weak)>,
}

impl Worst {
    fn put(&mut self, key: &str, safety: f64, make: impl FnOnce() -> Weak) {
        match self.all.iter_mut().find(|a| a.0 == key) {
            Some(a) if a.1.safety <= safety => {}
            Some(a) => a.1 = make(),
            None => self.all.push((key.into(), make())),
        }
    }
}

const AXES: [&str; 3] = ["X", "Y", "Z"];

fn from_structure(m: &Machine) -> Vec<Weak> {
    let (parts, items) = (m.parts(), m.items());
    let path = Path::new(m);
    let (cutting, loads) = match m.spec() {
        Spec::Axis(s) => (s.cutting, [s.load.mass, 0.0, 0.0]),
        Spec::Table(t) => (t.cutting, [t.x.load.mass, t.y.load.mass, 0.0]),
        Spec::Xyz(t) => (t.cutting, [t.table.x.load.mass, t.table.y.load.mass, t.z.load.mass]),
    };
    let heights = match m {
        Machine::Axis(_) => [0.0; 3],
        Machine::Table(t) => [0.0, t.spec.load_height, 0.0],
        Machine::Xyz(t) => match t.spec.mount {
            ZMount::Apart | ZMount::XzApart => [0.0, t.spec.table.load_height, t.spec.load_height],
            ZMount::YzApart => [t.spec.table.load_height, 0.0, t.spec.load_height],
            ZMount::OnY => [0.0, 0.0, t.spec.load_height],
        },
    };
    let upright = matches!(m, Machine::Axis(a) if a.spec.load.mounting == Mounting::Vertical);
    let down = if upright { -V3::X } else { -V3::Z };
    let named = |i: usize| &parts[items[i].part];

    // the face of the carriage of every axis: its body, its part, the middle of its face and where it looks
    let carriage = |k: usize| {
        let b = path.bodies.iter().position(|b| b.own == Some(k))?;
        let body = &path.bodies[b];
        let n = path.node(b, m, |p, i| p.name.ends_with("滑台板") && items[i].of.index() == k && items[i].motion.follow() > 0.99);
        let out = body.blocks.first()?.out;
        let i = &items[body.nodes[n]];
        let (lo, hi) = {
            let to = i.place.mover();
            named(body.nodes[n]).mesh.faces.iter().flat_map(|f| &f.pts).map(|p| to(*p)).fold((v3(1e9, 1e9, 1e9), v3(-1e9, -1e9, -1e9)), |(a, b), p| (v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)), v3(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z))))
        };
        let half = (hi - lo) * 0.5;
        Some((b, n, (lo + hi) * 0.5 + out * out.dot(half).abs(), out, lo))
    };
    let faces: Vec<_> = (0..3).map(carriage).collect();
    let (load_offset, point_offset) = if let Machine::Axis(a) = m {
        let input = a.spec.load.engineering;
        let [x, y, z] = input.center_mm;
        let [u, v] = input.point_xy_mm;
        (v3(x, y, z), v3(u, v, 0.0))
    } else { (V3::ZERO, V3::ZERO) };
    let mut payloads = Vec::new();
    for k in 0..3 {
        if let Some((body, node, p, out, _)) = faces[k].filter(|_| loads[k] > 0.0) {
            payloads.push(Payload { body, node, p: p + out * heights[k] + load_offset, mass: loads[k] });
        }
    }
    // the tool, and what it cuts
    let tool = faces[2].map(|(b, n, p, out, lo)| (b, n, (p + out * heights[2]).with_z(lo.z - cutting.tool)));
    let work = match m {
        Machine::Axis(_) => faces[0],
        Machine::Table(_) => faces[1],
        Machine::Xyz(t) => match t.spec.mount {
            ZMount::OnY => None,
            ZMount::YzApart => faces[0],
            ZMount::Apart | ZMount::XzApart => faces[1],
        },
    }
    .map(|(b, n, p, out, _)| (b, n, p + out * cutting.height + point_offset));

    let rush = (0..3).fold(V3::ZERO, |s, k| s + m.nth(if k == 2 { 3 } else { k }).map_or(V3::ZERO, |a| axis(k) * a.spec.load.acceleration));
    let cut = v3(cutting.x, cutting.y, cutting.z);
    let mut worst = Worst { all: Vec::new() };
    for case in cases(m, cut, rush) {
        let mut pushes: Vec<Vec<Push>> = vec![Vec::new(); path.bodies.len()];
        for (b, body) in path.bodies.iter().enumerate() {
            let pull = down * (1e3 * G) - shift(body.mask, case.rush);
            pushes[b].extend(body.weights.iter().map(|(node, p, mass)| Push { node: *node, p: *p, f: pull * (1e-3 * mass), m: V3::ZERO }));
        }
        for l in &payloads {
            let pull = down * (1e3 * G) - shift(path.bodies[l.body].mask, case.rush);
            pushes[l.body].push(Push { node: l.node, p: l.p, f: pull * (1e-3 * l.mass), m: V3::ZERO });
        }
        if case.cut.norm() > 0.0 {
            if let Some((b, node, p)) = tool {
                pushes[b].push(Push { node, p, f: case.cut, m: V3::ZERO });
            }
            if let Some((b, node, p)) = work {
                // below a tool the workpiece is cut where the tool is, otherwise above the middle
                let p = tool.map_or(p, |(t, _, q)| (q + shift(path.bodies[t].mask, case.pos) - shift(path.bodies[b].mask, case.pos)).with_z(p.z));
                pushes[b].push(Push { node, p, f: -case.cut, m: V3::ZERO });
            }
        }
        for b in 0..path.bodies.len() {
            let body = &path.bodies[b];
            if body.holds.is_empty() {
                continue;
            }
            let holds: Vec<Hold> = body.holds.iter().map(|h| h.1).collect();
            // stands that are not joined hold only what is on them
            let still = body.mask == [false; 3];
            let mut backs = vec![(V3::ZERO, V3::ZERO); holds.len()];
            let group = if still { groups(body.nodes.len(), body.edges.iter().map(|e| e.ends)) } else { vec![0; body.nodes.len()] };
            let mut names = group.clone();
            names.sort();
            names.dedup();
            for g in names {
                let own: Vec<usize> = (0..holds.len()).filter(|h| group[body.holds[*h].0] == g).collect();
                if own.is_empty() {
                    continue;
                }
                let (f, t) = pushes[b].iter().filter(|p| group[p.node] == g).fold((V3::ZERO, V3::ZERO), |(f, t), p| (f + p.f, t + p.p.cross(p.f) + p.m));
                let list: Vec<Hold> = own.iter().map(|h| holds[*h]).collect();
                own.iter().zip(share(&list, f, t)).for_each(|(h, r)| backs[*h] = r);
            }
            // the blocks
            for (k, (f, t)) in body.blocks.iter().zip(&backs) {
                let across = k.out.cross(k.way);
                let p = f.dot(k.out).abs() + f.dot(across).abs();
                let turn = [k.way, across, k.out].map(|a| t.dot(a).abs());
                let used = p / k.c0 + turn.iter().zip(k.m0).map(|(t, m)| t / m).sum::<f64>();
                let a = items[k.item].of.index();
                let name = if m.axis().is_some() { "滑塊".to_string() } else { format!("{} 軸滑塊", AXES[a]) };
                let safety = 1.0 / used.max(1e-9);
                worst.put(&format!("static{a}"), safety, || Weak {
                    name: format!("{name}（靜態負荷與力矩）"),
                    mode: "滾道壓出凹痕，移動不順、間隙變大",
                    safety,
                    wanted: STATIC,
                    detail: format!("{}：最大一個受力 {p:.0} N、力矩 {} N·m；基本額定靜負荷 C0 = {:.0} N", named(k.item).spec, plain(1e-3 * turn.iter().fold(0.0, |a: f64, b| a.max(*b)), 2), k.c0),
                    items: vec![k.item],
                });
                if case.cut.norm() > 0.0 {
                    let load = SHOCK * used * k.c0;
                    let life = 50.0 * (k.c / load).powi(3);
                    let safety = (life / LIFE).cbrt();
                    worst.put(&format!("life{a}"), safety, || Weak {
                        name: format!("{name}（持續切削的壽命）"),
                        mode: "提早磨損、間隙變大",
                        safety,
                        wanted: 1.0,
                        detail: format!("一直以這個切削力加工時約 {life:.0} km，需要 {LIFE:.0} km"),
                        items: vec![k.item],
                    });
                }
            }
            // what holds the body pushes on the one below
            if let Some(k) = body.own {
                let mut lower = body.mask;
                lower[k] = false;
                if let Some(a) = path.bodies.iter().position(|b| b.mask == lower) {
                    let move_ = shift(body.mask, case.pos) - shift(lower, case.pos);
                    for ((_, h), (f, t)) in body.holds.iter().zip(&backs) {
                        let p = h.p + move_;
                        let thrust = h.turn == 0.0;
                        let other = &path.bodies[a];
                        let near = |n: usize| {
                            let i = other.nodes[n];
                            let (part, item) = (named(i), &items[i]);
                            if item.of.index() != k {
                                return None;
                            }
                            if thrust {
                                return part.name.ends_with("馬達端板").then(|| at(item.place.apply(V3::ZERO) - p, (k + 1) % 3).hypot(at(item.place.apply(V3::ZERO) - p, (k + 2) % 3)));
                            }
                            let c = item.place.apply(part.mesh.center()) - p;
                            is_rail(part).then(|| at(c, (k + 1) % 3).hypot(at(c, (k + 2) % 3)) + if part.name == "光軸" { 200.0 } else { 0.0 })
                        };
                        let node = (0..other.nodes.len()).filter_map(|n| Some((n, near(n)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0);
                        // a shaft without screws lies on its base
                        let node = node.filter(|n| other.edges.iter().any(|e| e.ends.contains(n))).unwrap_or_else(|| {
                            let gap = |n: usize| { let c = items[other.nodes[n]].place.apply(V3::ZERO) - p; at(c, (k + 1) % 3).hypot(at(c, (k + 2) % 3)) };
                            (0..other.nodes.len()).filter(|n| is_base(named(other.nodes[*n])) && items[other.nodes[*n]].of.index() == k).min_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(other.main)
                        });
                        pushes[a].push(Push { node, p, f: *f, m: *t });
                    }
                }
            }
            // joints: what pushes on their side, with the supports there
            let backs: Vec<Push> = body.holds.iter().zip(&backs).map(|((n, h), (f, t))| Push { node: *n, p: h.p, f: -*f, m: -*t }).collect();
            let all: Vec<Push> = pushes[b].iter().chain(&backs).copied().collect();
            for j in &body.joints {
                let sum = |list: &[&Push]| list.iter().fold((V3::ZERO, V3::ZERO), |(f, t), p| (f + p.f, t + p.p.cross(p.f) + p.m));
                let mine: Vec<&Push> = all.iter().filter(|p| j.side[p.node]).collect();
                let mut look = |edges: &[usize], f: V3, t: V3| {
                    let holds: Vec<Hold> = edges.iter().map(|e| { let e = &body.edges[*e]; Hold { p: e.p, k: v3(1.0, 1.0, 1.0), turn: (1.5 * e.d).powi(2) } }).collect();
                    for (e, (f, t)) in edges.iter().zip(share(&holds, f, t)) {
                        let e = &body.edges[*e];
                        let pull = f.dot(j.away).max(0.0);
                        let slide = (f - j.away * f.dot(j.away)).norm();
                        // bending of a single screw opens the joint at its edge
                        let bend = (t - j.away * t.dot(j.away)).norm() / (1.5 * e.d);
                        let turn = t.dot(j.away).abs() / (1.5 * e.d);
                        let need = pull + bend + (slide + turn) / GRIP;
                        let safety = e.clamp / need.max(1e-9);
                        let names = e.ends.map(|n| named(body.nodes[n]).name.clone());
                        worst.put(&format!("joint{}-{}", names[0], names[1]), safety, || Weak {
                            name: format!("{} ↔ {} 的螺絲", names[0], names[1]),
                            mode: if (slide + turn) / GRIP > pull + bend { "接合面滑動、位置跑掉，螺絲接著鬆脫" } else if e.slot { "接合面張開，滑塊螺帽從槽口拉出" } else { "接合面張開，螺絲鬆脫或拉斷" },
                            safety,
                            wanted: JOINT,
                            detail: format!("{}{} 共 {} 顆；最吃力的一顆受拉 {:.0} N、受剪 {:.0} N，夾緊力以 {:.0} N 計", named(e.item).spec, if e.slot { "（滑塊螺帽）" } else { "" }, j.edges.len(), pull + bend, slide + turn, e.clamp),
                            items: j.edges.iter().map(|e| body.edges[*e].item).collect(),
                        });
                    }
                };
                if j.rail {
                    for p in mine.iter().filter(|p| p.m.norm() > 0.0 || p.f.norm() > 0.0) {
                        let mut near = j.edges.clone();
                        near.sort_by(|a, b| body.edges[*a].p.dist(p.p).total_cmp(&body.edges[*b].p.dist(p.p)));
                        near.truncate(2);
                        let (f, t) = sum(&[p]);
                        look(&near, f, t);
                    }
                } else {
                    let (f, t) = sum(&mine);
                    look(&j.edges, f, t);
                }
            }
            // plates and profiles
            for c in &body.cuts {
                let own = group[c.pieces[0].slices[0].node];
                let (f, t) = all.iter().filter(|p| at(p.p, c.k) < c.c && (!still || group[p.node] == own)).fold((V3::ZERO, V3::ZERO), |(f, t), p| (f + p.f, t + p.p.cross(p.f) + p.m));
                stresses(c, f, t, |n, s| {
                    let part = named(body.nodes[n]);
                    let limit = strength(part);
                    let safety = limit / s.max(1e-9);
                    worst.put(&format!("part{}", part.name), safety, || Weak {
                        name: part.name.clone(),
                        mode: "永久彎曲變形；反覆受力可能先出現裂紋",
                        safety,
                        wanted: YIELD,
                        detail: format!("最大應力約 {} N/mm²，降伏 {limit:.0} N/mm²（{}）", plain(s, 1), part.material.label_zh()),
                        items: vec![body.nodes[n]],
                    });
                });
            }
        }
    }
    worst.all.into_iter().map(|w| w.1).collect()
}

/// The checks of the machine as safety factors, with the cutting force as a thrust of every axis.
fn from_checks(m: &Machine) -> Vec<Weak> {
    let push = |a: &mut AxisSpec, f: f64| a.load.force = a.load.force.max(f.abs());
    let (all, cut): (Vec<Check>, bool) = match m {
        Machine::Axis(a) => (crate::book::checks(a), a.spec.cutting.any()),
        Machine::Table(t) => {
            let mut s = t.spec.clone();
            let c = s.cutting;
            push(&mut s.x, c.x);
            push(&mut s.y, c.y);
            (crate::tablecalc::table_checks(&t.loaded(s, t.fixed.top.clone())), c.any())
        }
        Machine::Xyz(t) => {
            let mut s = t.spec.clone();
            let c = s.cutting;
            push(&mut s.table.x, c.x);
            push(&mut s.table.y, c.y);
            push(&mut s.z, c.z);
            (crate::xyzcalc::xyz_checks(&t.loaded(s)), c.any())
        }
    };
    let (parts, items) = (m.parts(), m.items());
    all.into_iter()
        .filter(|c| c.margin > 0.0 && !["齒數", "干涉", "防墜", "慣量比"].iter().any(|n| c.name.contains(n)))
        // with a cutting force the structure gives the life of the blocks
        .filter(|c| !(cut && c.name.contains("滑塊壽命")))
        .map(|c| {
            let n = c.name.as_str();
            let has = |s: &str| n.contains(s);
            let (mode, part): (&'static str, &[&str]) = if has("馬達") {
                (if has("轉速") { "扭矩不足、轉不上去" } else if has("均方根") { "馬達過熱停機" } else { "步進馬達失步或伺服過載停機，位置跑掉" }, &["馬達"])
            } else if has("臨界轉速") {
                ("高速時甩動、異音", if has("長軸") { &["長軸"] } else { &["螺桿"] })
            } else if has("挫曲") {
                ("螺桿彎掉", &["螺桿"])
            } else if has("支撐座") {
                ("支撐座軸承損壞", &["支撐座"])
            } else if has("滾珠螺桿") {
                ("螺帽滾珠提早磨損", &["滾珠螺"])
            } else if has("牙面壓力") {
                ("螺帽牙面磨掉、背隙變大", &["梯形螺帽", "方形螺帽"])
            } else if has("齒條") || has("小齒輪") {
                (if has("彎曲") { "齒根斷裂、跳齒" } else { "齒面點蝕磨耗、背隙變大" }, if has("小齒輪") { &["小齒輪"] } else { &["齒條"] })
            } else if has("皮帶") {
                ("跳齒或斷裂", if has("長皮帶") { &["長皮帶"] } else { &["同步帶"] })
            } else if has("聯軸器") {
                ("聯軸器打滑或損壞", &["聯軸器"])
            } else if has("滾轉力矩") {
                ("超出滑塊容許滾轉力矩", &["滑塊", "直線軸承"])
            } else if has("定位誤差") {
                ("超過指定定位誤差", &["螺桿", "皮帶", "齒條"])
            } else if has("滑塊壽命") {
                ("提早磨損、間隙變大", &["滑塊", "直線軸承"])
            } else if has("擋塊") {
                ("擋塊壓壞，撞擊傳到端板", &["擋塊", "緩衝"])
            } else if has("下垂") || has("落後") {
                ("變形過大、精度變差，還不到斷裂", if has("光軸") { &["光軸"] } else if has("長軸") { &["長軸"] } else { &["鋁擠型底座", " 底板", "直樑", "橫樑"] })
            } else {
                ("超過容許值", &[])
            };
            let of = AXES.iter().position(|a| n.starts_with(&format!("{a} 軸")) || n.starts_with(&format!("{a}2 軸")));
            // the tool sinks because of the frame, and a stand has no axis
            let list = items.iter().enumerate().filter(|(_, i)| of.is_none_or(|k| i.of.index() == k) && part.iter().any(|p| parts[i.part].name.contains(p)) && !parts[i.part].name.contains("馬達板") && !parts[i.part].name.contains("馬達端板") && !parts[i.part].name.contains("馬達側板") && !parts[i.part].name.contains("齒條墊條"));
            let list: Vec<usize> = list.map(|i| i.0).collect();
            let wanted = if has("扭矩") && has("馬達") { SAFETY } else { 1.0 };
            // life goes with the third power of the load
            let safety = if has("壽命") { c.margin.cbrt() } else { c.margin };
            Weak { name: c.name.clone(), mode, safety, wanted, detail: format!("{}，容許 {}", c.value, c.limit), items: list }
        })
        .collect()
}

pub(crate) fn rank(m: &Machine) -> Vec<Weak> {
    let mut all = from_structure(m);
    all.extend(from_checks(m));
    all.sort_by(|a, b| a.rank().total_cmp(&b.rank()));
    all
}

/// The ranking for the design calculation.
pub(crate) fn failure_blocks(m: &Machine) -> Vec<Block> {
    let all = m.failures();
    let (cut, tool) = match m.spec() {
        Spec::Axis(s) => (s.cutting, false),
        Spec::Table(t) => (t.cutting, false),
        Spec::Xyz(t) => (t.cutting, true),
    };
    let height = if tool { "放工件的滑台面或機台面" } else { "滑台面" };
    let first = all.first().map_or(String::new(), |w| format!("最先失效的是「{}」：{}（安全係數 {} 倍，需要 ≥ {} 倍）。", w.name, w.mode, w.times(), plain(w.wanted, 2)));
    let force = if cut.any() {
        format!("切削力 X {} N、Y {} N、Z {} N，正反方向都算，切削點在{height}上方 {} mm{}。", plain(cut.x, 1), plain(cut.y, 1), plain(cut.z, 1), plain(cut.height, 1), if tool { format!("、刀尖在 Z 滑台下緣下方 {} mm", plain(cut.tool, 1)) } else { String::new() })
    } else {
        "沒有輸入切削力，只算重量與加減速。".into()
    };
    let rows = all.iter().enumerate().map(|(n, w)| {
        let tone = if w.ok() { Tone::Good } else { Tone::Bad };
        vec![(format!("{}", n + 1), Tone::Plain), (w.name.clone(), Tone::Plain), (format!("{} 倍", w.times()), tone), (format!("≥ {} 倍", plain(w.wanted, 2)), Tone::Plain), (w.mode.to_string(), Tone::Plain), (w.detail.clone(), Tone::Plain)]
    });
    vec![
        Block::Text(format!("{first}{force}安全係數是負荷再放大幾倍才會失效（轉速類是轉速的倍數），依「安全係數 ÷ 需要值」由小到大排列。")),
        Block::Table { widths: vec![6, 21, 11, 9, 20, 33], head: ["名次", "位置", "安全係數", "需要", "會怎麼壞", "依據"].map(String::from).into(), rows: rows.collect() },
        Block::Text(format!("算法：每一組會動的零件當成剛體，把力分給滑塊、螺帽與腳座；螺絲依位置分擔拉力、剪力與力矩，接合面靠摩擦（µ = {GRIP}）傳力，8.8 級螺絲鎖到額定預緊力；板件、鋁擠型與斜撐用許多平面切開，由切面的面積與慣性矩算彎曲、拉壓、剪切與扭轉的合成應力。取各軸在行程中央與兩端、各方向切削力與加減速中最壞的一種。需要值：降伏 {YIELD} 倍、接合面 {JOINT} 倍、滑塊靜態 {STATIC} 倍（THK：有振動時 2～5 倍）。槽 10 與槽 8 的槽口拉力取 Ganter GN 10b 的 5500 與 2500 N，槽 6 沒有型錄值，以 500 N 估計。")),
        Block::Text("這是手算公式的概算，不是有限元素分析：沒有算孔邊應力集中、焊道、薄壁局部變形、振動共振與疲勞壽命。適合找出弱點，不能當成強度證明。".into()),
    ]
}

impl Machine {
    /// Everything that may fail, the weakest first. The first call has to calculate it.
    pub fn failures(&self) -> &[Weak] {
        self.failure_cell().get_or_init(|| rank(self))
    }
    pub fn known_failures(&self) -> Option<&[Weak]> {
        self.failure_cell().get().map(|v| v.as_slice())
    }
    fn failure_cell(&self) -> &std::sync::OnceLock<Vec<Weak>> {
        match self {
            Machine::Axis(m) => &m.failures,
            Machine::Table(t) => &t.failures,
            Machine::Xyz(t) => &t.failures,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::catalog_section;
    use crate::model::TOLERANCE;

    fn close(a: f64, b: f64, part: f64) {
        assert!((a - b).abs() <= part * b.abs().max(1e-9), "{a} instead of {b}");
    }

    fn built(s: impl Into<Spec>) -> Machine {
        Machine::build(&s.into(), TOLERANCE).unwrap()
    }

    #[test]
    fn supports_share_a_load() {
        let hold = |x: f64| Hold { p: v3(x, 0.0, 0.0), k: v3(1.0, 1.0, 1.0), turn: 0.0 };
        // 100 N at a quarter of the way: 75 and 25 N
        let r = share(&[hold(0.0), hold(200.0)], v3(0.0, 0.0, -100.0), v3(50.0, 0.0, 0.0).cross(v3(0.0, 0.0, -100.0)));
        close(r[0].0.z, -75.0, 1e-6);
        close(r[1].0.z, -25.0, 1e-6);
        // one support alone carries the moment
        let one = share(&[Hold { p: V3::ZERO, k: v3(1.0, 1.0, 1.0), turn: 9.0 }], V3::ZERO, v3(0.0, 500.0, 0.0));
        close(one[0].1.y, 500.0, 1e-6);
    }

    /// A box between two corners.
    fn brick(lo: V3, hi: V3) -> Shape {
        let c = |i: usize| v3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let tris = quads.iter().flat_map(|q| [[c(q[0]), c(q[1]), c(q[2])], [c(q[0]), c(q[2]), c(q[3])]]).collect();
        Shape { tris, lo, hi }
    }

    fn worst(c: &Cut, f: V3, m: V3) -> f64 {
        let mut most = 0.0;
        stresses(c, f, m, |_, s| most = f64::max(most, s));
        most
    }

    #[test]
    fn a_cantilever_bends_as_in_the_book() {
        // 20 wide and 10 high, 100 N at its end 150 mm behind the plane
        let s = [brick(V3::ZERO, v3(200.0, 20.0, 10.0))];
        let c = cut(&s, &[0], 0, 50.0).unwrap();
        close(c.area, 200.0, 1e-9);
        close(c.i[1], 20.0 * 1000.0 / 12.0, 1e-9);
        let f = v3(0.0, 0.0, -100.0);
        let bend = 100.0 * 150.0 / (20.0 * 100.0 / 6.0);
        let tau = 1.5 * 100.0 / 200.0;
        close(worst(&c, f, v3(200.0, 10.0, 0.0).cross(f)), (bend * bend + 3.0 * tau * tau as f64).sqrt(), 1e-6);
        // pull
        let f = v3(1000.0, 0.0, 0.0);
        close(worst(&c, f, v3(0.0, 10.0, 5.0).cross(f)), 5.0, 1e-6);
    }

    #[test]
    fn two_posts_carry_a_moment_as_a_couple() {
        let s = [brick(V3::ZERO, v3(10.0, 10.0, 100.0)), brick(v3(90.0, 0.0, 0.0), v3(100.0, 10.0, 100.0))];
        let c = cut(&s, &[0, 1], 2, 50.0).unwrap();
        assert_eq!(c.pieces.len(), 2);
        // 90 mm apart: 9000 N·mm are 100 N of pull and push on 100 mm², with a little bending of each
        let sigma = worst(&c, V3::ZERO, v3(0.0, 9000.0, 0.0));
        assert!((1.0..1.2).contains(&sigma), "{sigma}");
    }

    /// The slots of the drawn profiles are near enough to those of the makers.
    #[test]
    fn cut_profiles_are_like_the_catalog() {
        let mut seen = 0;
        for m in [built(XyzExample::BedColumn.spec()), built(TableExample::HFlat.spec())] {
            for i in m.items() {
                let p = &m.parts()[i.part];
                if p.material != Material::Profile {
                    continue;
                }
                let s = shape(p, i);
                let k = (0..3).max_by(|a, b| at(s.hi - s.lo, *a).total_cmp(&at(s.hi - s.lo, *b))).unwrap();
                // a short post is no beam
                if at(s.hi - s.lo, k) < 100.0 {
                    continue;
                }
                let c = cut(&[s], &[0], k, at(i.place.apply(p.mesh.center()), k) + 0.37);
                let c = c.unwrap();
                let all = [Series::S20, Series::S30, Series::S40, Series::S40B, Series::S45, Series::S45B, Series::S45H];
                let known = all.into_iter().flat_map(|q| (1..=4).flat_map(move |a| (1..=2).filter_map(move |b| catalog_section(q, a, b)))).find(|q| p.spec.contains(q.name));
                if let Some(q) = known {
                    let (lo, hi) = (c.i[0].min(c.i[1]), c.i[0].max(c.i[1]));
                    close(c.area, q.mass / 2.7e-3, 0.15);
                    close(lo, q.inertia[0].min(q.inertia[1]), 0.2);
                    close(hi, q.inertia[0].max(q.inertia[1]), 0.2);
                    seen += 1;
                }
            }
        }
        assert!(seen > 3);
    }

    #[test]
    fn axes_and_tables_are_understood() {
        understood(std::iter::once(AxisSpec::default().into()).chain(TableExample::ALL.iter().map(|e| e.spec().into())));
    }

    #[test]
    fn machines_with_three_axes_are_understood() {
        let half = XyzExample::ALL.len() / 2;
        understood(XyzExample::ALL.iter().take(half).map(|e| e.spec().into()));
    }

    #[test]
    fn other_machines_with_three_axes_are_understood() {
        let half = XyzExample::ALL.len() / 2;
        understood(XyzExample::ALL.iter().skip(half).map(|e| e.spec().into()));
    }

    fn understood(all: impl Iterator<Item = Spec>) {
        for m in all.map(built) {
            let t = std::time::Instant::now();
            let path = Path::new(&m);
            let joined: Vec<usize> = path.bodies.iter().flat_map(|b| b.edges.iter().map(|e| e.item)).collect();
            for (n, i) in m.items().iter().enumerate() {
                let p = &m.parts()[i.part];
                assert!(!p.name.ends_with("內六角螺絲") || joined.contains(&n), "{} {} holds nothing", p.name, p.spec);
            }
            assert!(path.bodies.iter().all(|b| !b.holds.is_empty()));
            let all = m.failures();
            println!("{} items: {:.1?}", m.items().len(), t.elapsed());
            for (w, next) in all.iter().zip(&all[1..]) {
                assert!(w.rank() <= next.rank());
            }
            // the examples hold their own weight and that of their loads
            let bad: Vec<_> = all.iter().filter(|w| !w.ok()).collect();
            assert!(bad.is_empty(), "{bad:?}");
            assert!(all.iter().any(|w| !w.items.is_empty() && w.name.contains("螺絲")));
            assert!(all.iter().any(|w| w.name.contains("滑塊（靜態") || w.name.contains("軸滑塊（靜態")));
            let mut names: Vec<&str> = all.iter().map(|w| w.name.as_str()).collect();
            names.sort();
            let n = names.len();
            names.dedup();
            assert_eq!(n, names.len());
        }
    }

    #[test]
    fn a_push_on_the_carriage_goes_through_its_blocks() {
        let mut s = AxisSpec::default();
        s.cutting = Cutting { z: 2000.0, height: 0.0, ..Cutting::default() };
        let m = Machine::build(&s.clone().into(), TOLERANCE).unwrap();
        let find = |m: &Machine, name: &str| m.failures().iter().find(|w| w.name.contains(name)).unwrap().clone();
        let blocks = m.items().iter().filter(|i| m.parts()[i.part].name == "滑塊").count() as f64;
        let mass = m.axis().unwrap().calc.moving_mass;
        let (_, c0, _) = block_static(&s);
        let one = (2000.0 + 9.81 * mass) / blocks;
        let got = find(&m, "滑塊（靜態");
        close(got.safety, c0 / one, 0.1);
        assert_eq!(got.items.len(), 1);
        // pulled up, the screws of the blocks share the same force: four each
        assert!(find(&m, "滑軌").safety < 2250.0 / ((2000.0 - 9.81 * mass) / blocks / 4.0));

        // twice the height, twice the lever: a force across bends more
        let safety = |height: f64| {
            s.cutting = Cutting { y: 200.0, height, ..Cutting::default() };
            find(&Machine::build(&s.clone().into(), TOLERANCE).unwrap(), "滑塊（靜態").safety
        };
        let mut safety = safety;
        let (low, high) = (safety(20.0), safety(200.0));
        assert!(high < 0.5 * low, "{high} {low}");
    }

    #[test]
    fn a_tool_loads_the_frame_and_the_weakest_part_is_named() {
        let mut s = XyzExample::BedColumn.spec();
        s.cutting = Cutting { x: 150.0, y: 150.0, z: 150.0, ..Cutting::default() };
        let m = Machine::build(&s.clone().into(), TOLERANCE).unwrap();
        let all = m.failures();
        for name in ["Z 軸安裝板", "Z 軸斜撐", "Z 軸直樑", "機架立柱"] {
            let w = all.iter().find(|w| w.name == name).unwrap_or_else(|| panic!("{name}"));
            assert!(w.safety > 1.0 && w.safety < 1000.0, "{w:?}");
            assert_eq!(m.parts()[m.items()[w.items[0]].part].name, name);
        }
        let doc = format!("{:?}", failure_blocks(&m));
        assert!(doc.contains(&all[0].name) && doc.contains("不是有限元素"));
        s.cutting.x = -1.0;
        assert!(Machine::build(&s.into(), TOLERANCE).is_err());
    }
}
