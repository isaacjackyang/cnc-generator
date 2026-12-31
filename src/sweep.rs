//! Full-stroke interference inspection. Linear relative motion is intersected
//! analytically along a set of rays. Other independent axes, rotating parts,
//! scissors and flexible covers use bounded samples of their actual motion.

use crate::asm::{Item, Motion, Part, Source, Spot};
use crate::brep::Surface;
use crate::clash::{RAYS, Shape, common_at_depth, distance, get, inside, shape};
use crate::geom::{V3, v3};
use crate::machine::Machine;
use std::borrow::Cow;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const AXES: [V3; 3] = [V3::X, V3::Y, V3::Z];
const ZERO: Spot = [0.0; 3];
const EPS: f64 = 1e-8;
const MAX_POSES: usize = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Maximum travel increment for dimensions that need sampling [mm].
    pub step_mm: f64,
    /// A collision witness must be at least this far inside both meshes [mm].
    pub tolerance_mm: f64,
    /// Additionally find positive surface separations below this threshold [mm].
    /// Zero disables clearance inspection.
    pub clearance_mm: f64,
    /// Include the overrun up to 0.2 mm before the mechanical stops.
    pub include_overrun: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { step_mm: 5.0, tolerance_mm: 0.08, clearance_mm: 0.0, include_overrun: true }
    }
}

impl Config {
    pub fn check(&self) -> Result<(), String> {
        for (name, value, low, high) in [
            ("行程掃描步距", self.step_mm, 0.01, 1000.0),
            ("干涉檢查容差", self.tolerance_mm, 0.0001, 1.0),
            ("間隙警示距離", self.clearance_mm, 0.0, 100.0),
        ] {
            if !(low..=high).contains(&value) {
                return Err(format!("{name}須介於 {low} 與 {high} mm"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Hit {
    /// Indices into Machine::items(). Repeated parts remain distinguishable.
    pub items: [usize; 2],
    pub parts: [String; 2],
    /// Coordinates of carriages relative to the centers of their travels [mm].
    pub pos: Spot,
    /// World location of the witness or midpoint of the measured gap [mm].
    pub at: [f64; 3],
    /// None indicates penetration. Positive values are clearance warnings.
    pub gap_mm: Option<f64>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Report {
    // Raw mesh sweeps have no source design and cannot authorize a formal export.
    #[serde(skip)]
    source: Option<Box<(crate::machine::Spec, Config)>>,
    pub config: Config,
    pub ends: Spot,
    /// Number of component pairs surviving the swept-bounds test.
    pub pairs: usize,
    /// Pair evaluations, counting a continuous linear pass as one.
    pub poses: usize,
    /// At most one record per pair of occurrences, preferring interference.
    pub hits: Vec<Hit>,
}

impl Report {
    pub(crate) fn matches(&self, model: &Machine) -> bool {
        self.source.as_deref().is_some_and(|(spec, config)| *config == self.config && *spec == model.spec())
    }

    pub fn clashes(&self) -> usize {
        self.hits.iter().filter(|h| h.gap_mm.is_none()).count()
    }

    pub fn ok(&self) -> bool {
        self.clashes() == 0
    }
}

/// A progress callback receives values in [0, 1]. Returning false cancels
/// the scan. No partial scan is ever reported as a successful inspection.
pub fn scan(m: &Machine, cfg: Config, progress: impl Fn(f32) -> bool + Sync) -> Result<Report, String> {
    let mut ends = m.reach();
    if cfg.include_overrun {
        for (k, end) in ends.iter_mut().enumerate() {
            if let Some(axis) = m.nth([0, 1, 3][k]) {
                *end += (axis.spec.overrun() - 0.2).max(0.0);
            }
        }
    }
    let mut report = scan_parts(m.parts(), m.items(), ends, cfg, progress)?;
    report.source = Some(Box::new((m.spec(), cfg)));
    Ok(report)
}

fn xyz(p: V3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn vec3(a: Spot) -> V3 {
    v3(a[0], a[1], a[2])
}

// Only ignore spin of an exact solid of revolution. A row of holes, teeth or
// flats must remain in motion even if the outer diameter happens to be round.
fn axisymmetric(part: &Part) -> bool {
    part.slim.is_none()
        && !part.solid.faces.is_empty()
        && part.solid.faces.iter().all(|face| match &face.surface {
            Surface::Plane { normal, .. } => normal.xy_norm() < EPS,
            Surface::Cylinder { origin, axis, .. } | Surface::Cone { origin, axis, .. } | Surface::Torus { origin, axis, .. } => {
                origin.xy_norm() < EPS && axis.xy_norm() < EPS
            }
            Surface::Sphere { origin, .. } => origin.xy_norm() < EPS,
            Surface::BSpline(_) => false,
        })
}

struct Body<'a> {
    item: &'a Item,
    part: &'a Part,
    middle: Shape,
    // Bounds of the deformation after removing all linear translations.
    lo: Spot,
    hi: Spot,
    speed: Spot,
    nonlinear: bool,
    spin: Option<f64>,
}

impl<'a> Body<'a> {
    fn new(part: &'a Part, item: &'a Item, ends: Spot) -> Self {
        let middle = shape(part, item, ZERO);
        let mesh = part.slim.as_ref().unwrap_or(&part.mesh);
        let linear = Item { motion: Motion::Section(item.motion.follow()), ..item.clone() };
        let speed = xyz(linear.shift([1.0; 3]));
        let k = item.of.index();
        let spin = item.motion.rate().filter(|r| r.abs() > EPS && !axisymmetric(part));
        let nonlinear = ends[k] > 0.0 && (spin.is_some() || matches!(item.motion, Motion::Scissor { .. } | Motion::Bellows(_)));
        let (mut lo, mut hi) = (xyz(middle.lo), xyz(middle.hi));
        if nonlinear {
            if let Some((a, b)) = item.scissor_sweep(mesh, ends, linear.shift(ends)) {
                (lo, hi) = (xyz(a), xyz(b));
            } else if spin.is_some() {
                // Bound every circular path about the part's own (tilted) axis.
                let axis = item.place.axis;
                let origin = item.place.apply(V3::ZERO);
                for &p in mesh.faces.iter().flat_map(|f| &f.pts) {
                    let center = xyz(origin + axis * p.z);
                    for d in 0..3 {
                        let radius = p.xy_norm() * (1.0 - get(axis, d).powi(2)).max(0.0).sqrt();
                        lo[d] = lo[d].min(center[d] - radius);
                        hi[d] = hi[d].max(center[d] + radius);
                    }
                }
            } else {
                // Each point of a stretching bellows moves affinely.
                for x in [-ends[k], ends[k]] {
                    let mut pos = ZERO;
                    pos[k] = x;
                    let to = item.mover(pos);
                    let shift = linear.shift(pos);
                    for &p in mesh.faces.iter().flat_map(|f| &f.pts) {
                        let q = xyz(to(p) - shift);
                        for d in 0..3 {
                            lo[d] = lo[d].min(q[d]);
                            hi[d] = hi[d].max(q[d]);
                        }
                    }
                }
            }
        }
        Self { item, part, middle, lo, hi, speed, nonlinear, spin }
    }

    fn changes(&self, k: usize) -> bool {
        self.nonlinear && self.item.of.index() == k
    }

    fn at(&self, pos: Spot) -> Cow<'_, Shape> {
        if self.nonlinear && pos[self.item.of.index()] != 0.0 {
            Cow::Owned(shape(self.part, self.item, pos))
        } else {
            let d = self.item.shift(pos);
            if d == V3::ZERO { Cow::Borrowed(&self.middle) } else { Cow::Owned(self.middle.moved(d)) }
        }
    }

    fn name(&self) -> String {
        if self.part.source == Source::Screw { format!("{} {}", self.part.name, self.part.spec) } else { self.part.name.clone() }
    }
}

#[derive(Clone, Copy, Default)]
struct Range {
    lo: f64,
    hi: f64,
}

impl Range {
    fn len(self) -> f64 {
        self.hi - self.lo
    }

    /// Include each boundary, center, and an interior point on each side.
    fn samples(self, step: f64) -> Vec<f64> {
        let n = (self.len() / (2.0 * step)).ceil().max(1.0) as usize;
        let mut all = vec![self.lo, self.hi, (self.lo + self.hi) * 0.5];
        if self.lo < 0.0 && self.hi > 0.0 {
            all.push(0.0);
        }
        for j in 1..n {
            let u = 0.5 * self.len() * (j as f64 / n as f64);
            all.extend([self.lo + u, self.hi - u]);
        }
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
        all
    }
}

#[derive(Clone, Copy, Default)]
struct Pass {
    axis: usize,
    range: Range,
    speed: [f64; 2],
}

impl Pass {
    fn velocity(self) -> f64 {
        self.speed[0] - self.speed[1]
    }

    fn shift(self, i: usize, q: f64) -> V3 {
        AXES[self.axis] * (self.speed[i] * q)
    }
}

struct Job {
    ids: [usize; 2],
    pass: Pass,
    grid: [Vec<f64>; 3],
    poses: usize,
}

fn excessive() -> String {
    "掃描組合超過計算上限，請加大步距、縮小間隙警示範圍或分軸檢查，這次檢查未完成".into()
}

impl Job {
    fn plan(ids: [usize; 2], a: &Body<'_>, b: &Body<'_>, ends: Spot, cfg: Config, remaining: usize) -> Result<Option<Job>, String> {
        let mut pass = Pass::default();
        let mut saving = 0.0;
        let mut ranges = [Range::default(); 3];
        let mut steps = [cfg.step_mm; 3];
        // All carriage movements use world X, Y or Z. Work in the relative
        // frame: common travel cancels and independent coordinates clip exactly.
        let pad = if cfg.clearance_mm > 0.0 { cfg.clearance_mm } else { -2.0 * cfg.tolerance_mm };
        for k in 0..3 {
            let speed = [a.speed[k], b.speed[k]];
            let rel = speed[0] - speed[1];
            let changes = a.changes(k) || b.changes(k);
            let mut r = Range { lo: -ends[k], hi: ends[k] };
            let d0 = b.lo[k] - a.hi[k] - pad;
            let d1 = b.hi[k] - a.lo[k] + pad;
            if rel.abs() < EPS {
                if d0 > 0.0 || d1 < 0.0 {
                    return Ok(None);
                }
                if !changes {
                    continue;
                }
            } else {
                let (l, h) = (d0 / rel, d1 / rel);
                r.lo = r.lo.max(l.min(h));
                r.hi = r.hi.min(l.max(h));
                if r.hi < r.lo {
                    return Ok(None);
                }
                // Reduce the transverse step for thin, translating bodies.
                let width = (a.hi[k] - a.lo[k]).min(b.hi[k] - b.lo[k]);
                steps[k] = steps[k].min((width * 0.5 / rel.abs()).max(0.01));
            }
            if !changes {
                // Analytically sweep whichever dimension saves the most samples.
                let cost = r.len() / steps[k];
                if cost > saving {
                    pass = Pass { axis: k, range: r, speed };
                    saving = cost;
                }
            } else {
                let rates = [a, b].map(|body| if body.changes(k) { body.spin.map(f64::abs) } else { None });
                let fastest = rates.iter().flatten().copied().fold(0.0, f64::max);
                if fastest > 0.0 {
                    // Avoid synchronizing samples with whole turns of a shaft.
                    steps[k] = steps[k].min(std::f64::consts::TAU / (32.0 * fastest));
                    let periodic =
                        [a, b].into_iter().all(|body| !body.changes(k) || body.spin.is_some_and(|rate| (rate.abs() - fastest).abs() < 1e-10));
                    if rel.abs() < EPS && periodic {
                        let half = std::f64::consts::PI / fastest;
                        r.lo = r.lo.max(-half);
                        r.hi = r.hi.min(half);
                    }
                }
            }
            ranges[k] = r;
        }
        if pass.velocity() != 0.0 {
            ranges[pass.axis] = Range::default();
        }
        let mut poses = 1usize;
        let mut grid = [Vec::new(), Vec::new(), Vec::new()];
        for k in 0..3 {
            if ranges[k].len() / steps[k] > (remaining / poses) as f64 {
                return Err(excessive());
            }
            grid[k] = ranges[k].samples(steps[k]);
            poses = poses.saturating_mul(grid[k].len());
            if poses > remaining {
                return Err(excessive());
            }
        }
        Ok(Some(Self { ids, pass, grid, poses }))
    }
}

/// For every ray in the common cross section, intersect the intervals of
/// signed occupancies over the entire sweep. The relative displacement where
/// two interval centers coincide maximizes their common thickness. No travel
/// discretization is involved on this coordinate.
fn swept_contact(a: &Shape, b: &Shape, pass: Pass, tol: f64) -> Option<(f64, V3)> {
    let w = pass.axis;
    let (u, v) = ((w + 1) % 3, (w + 2) % 3);
    let overlap = [u, v].map(|k| {
        let lo = get(a.lo, k).max(get(b.lo, k));
        let len = get(a.hi, k).min(get(b.hi, k)) - lo;
        (lo, len)
    });
    if overlap.iter().any(|&(_, len)| len <= 2.0 * tol) {
        return None;
    }
    let from = [overlap[0].0 + 0.0031 * overlap[0].1, overlap[1].0 + 0.0017 * overlap[1].1];
    let step = [0.99523 * overlap[0].1 / RAYS as f64, 0.99731 * overlap[1].1 / RAYS as f64];
    let [ra, rb] = [a, b].map(|s| inside(s, u, v, w, from, step));
    let speed = pass.velocity();
    for (i, (aa, bb)) in ra.iter().zip(&rb).enumerate() {
        let mut point = ZERO;
        point[u] = from[0] + (i / RAYS) as f64 * step[0] + 0.5 * step[0];
        point[v] = from[1] + (i % RAYS) as f64 * step[1] + 0.5 * step[1];
        for &(a0, a1) in aa {
            if a1 - a0 <= 2.0 * tol {
                continue;
            }
            for &(b0, b1) in bb {
                if b1 - b0 <= 2.0 * tol {
                    continue;
                }
                let q0 = (b0 - a1 + 2.0 * tol) / speed;
                let q1 = (b1 - a0 - 2.0 * tol) / speed;
                let lo = pass.range.lo.max(q0.min(q1));
                let hi = pass.range.hi.min(q0.max(q1));
                if hi <= lo {
                    continue;
                }
                let best = (0.5 * (q0 + q1)).clamp(lo, hi);
                // Near a slanted face the center of the first interval may
                // be within tolerance. Recheck the two half-intervals.
                for q in [best, (best + lo) * 0.5, (best + hi) * 0.5] {
                    let left = (a0 + pass.speed[0] * q).max(b0 + pass.speed[1] * q);
                    let right = (a1 + pass.speed[0] * q).min(b1 + pass.speed[1] * q);
                    if right - left <= 2.0 * tol {
                        continue;
                    }
                    point[w] = 0.5 * (left + right);
                    let at = vec3(point);
                    if [a, b].iter().enumerate().all(|(j, s)| {
                        let local = at - pass.shift(j, q);
                        s.tris.iter().all(|t| distance(local, t) > tol)
                    }) {
                        return Some((q, at));
                    }
                }
            }
        }
    }
    None
}

// Clearance uses a hierarchy of triangle bounds. At the leaves, find the
// closest point of the Minkowski difference of the two triangles, including
// the full segment of relative translation. A witness stores the midpoint of
// the actual surface locations and the carriage position that produced it.
#[derive(Clone, Copy, Default)]
struct Witness {
    delta: V3,
    at: V3,
    q: f64,
}

impl Witness {
    fn d2(self) -> f64 {
        self.delta.dot(self.delta)
    }
    fn combine(self, other: Self, t: f64) -> Self {
        Self { delta: self.delta.lerp(other.delta, t), at: self.at.lerp(other.at, t), q: self.q + (other.q - self.q) * t }
    }
}

/// The closest point to the origin in one, two, three or four support
/// points. Keep only the subsimplex on which that point lies.
fn reduce(simplex: &mut [Witness; 4], count: &mut usize) -> Witness {
    let n = *count;
    if n == 4 {
        let [p, a, b, c] = simplex.map(|w| w.delta);
        let (u, v, w) = (a - p, b - p, c - p);
        let det = u.dot(v.cross(w));
        if det.abs() > 1e-16 {
            let (s, t, z) = (-p.dot(v.cross(w)) / det, -u.dot(p.cross(w)) / det, -u.dot(v.cross(p)) / det);
            if s >= 0.0 && t >= 0.0 && z >= 0.0 && s + t + z <= 1.0 {
                // These two mesh surfaces meet. No positive gap can remain.
                return Witness::default();
            }
        }
    }
    let mut best = simplex[0];
    let mut keep = [0usize; 3];
    *count = 1;
    for i in 0..n {
        let a = simplex[i];
        if a.d2() < best.d2() {
            best = a;
            keep[0] = i;
            *count = 1;
        }
        for j in i + 1..n {
            let b = simplex[j];
            let ab = b.delta - a.delta;
            let l2 = ab.dot(ab);
            if l2 <= 1e-24 {
                continue;
            }
            let t = -a.delta.dot(ab) / l2;
            if t > 0.0 && t < 1.0 {
                let candidate = a.combine(b, t);
                if candidate.d2() < best.d2() {
                    best = candidate;
                    keep = [i, j, 0];
                    *count = 2;
                }
            }
            for (k, &c) in simplex[..n].iter().enumerate().skip(j + 1) {
                let ac = c.delta - a.delta;
                let normal = ab.cross(ac);
                let den = normal.dot(normal);
                if den <= 1e-24 {
                    continue;
                }
                let v = ac.cross(a.delta).dot(normal) / den;
                let w = a.delta.cross(ab).dot(normal) / den;
                if v <= 0.0 || w <= 0.0 || v + w >= 1.0 {
                    continue;
                }
                let candidate = a.combine(b, v / (1.0 - w)).combine(c, w);
                if candidate.d2() < best.d2() {
                    best = candidate;
                    keep = [i, j, k];
                    *count = 3;
                }
            }
        }
    }
    for i in 0..*count {
        simplex[i] = simplex[keep[i]];
    }
    best
}

fn triangle_gap(a: &[V3; 3], b: &[V3; 3], pass: Pass, limit: f64) -> Option<Witness> {
    let support = |axis: V3| {
        let q = if get(axis, pass.axis) * pass.velocity() > 0.0 { pass.range.lo } else { pass.range.hi };
        let cmp = |x: &&V3, y: &&V3| x.dot(axis).total_cmp(&y.dot(axis));
        let p = *a.iter().min_by(cmp).unwrap() + pass.shift(0, q);
        let r = *b.iter().max_by(cmp).unwrap() + pass.shift(1, q);
        Witness { delta: p - r, at: (p + r) * 0.5, q }
    };
    let mut simplex = [support(V3::X); 4];
    let mut n = 1;
    let mut point = simplex[0];
    for _ in 0..32 {
        let d = point.d2().sqrt();
        if d < EPS {
            break;
        }
        let next = support(point.delta);
        let lower = point.delta.dot(next.delta) / d;
        if lower >= limit {
            return None;
        }
        if d - lower < 1e-9 {
            break;
        }
        simplex[n] = next;
        n += 1;
        point = reduce(&mut simplex, &mut n);
    }
    (point.d2() < limit * limit).then_some(point)
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: Spot,
    hi: Spot,
}

impl Bounds {
    fn gap2(self, other: Self, pass: Pass) -> f64 {
        let mut sum = 0.0;
        for k in 0..3 {
            let speed = if pass.axis == k { pass.velocity() } else { 0.0 };
            let (u, v) = (speed * pass.range.lo, speed * pass.range.hi);
            let d = (self.lo[k] + u.min(v) - other.hi[k]).max(other.lo[k] - self.hi[k] - u.max(v)).max(0.0);
            sum += d * d;
        }
        sum
    }
}

struct Node {
    bounds: Bounds,
    children: Option<Box<[Node; 2]>>,
    triangles: std::ops::Range<usize>,
}

impl Node {
    fn build(tris: &mut [[V3; 3]], start: usize) -> Self {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &p in tris.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(get(p, k));
                hi[k] = hi[k].max(get(p, k));
            }
        }
        let end = start + tris.len();
        let children = if tris.len() <= 5 {
            None
        } else {
            let length = |k: &usize| hi[*k] - lo[*k];
            let axis = (0..3).max_by(|a, b| length(a).total_cmp(&length(b))).unwrap();
            let center = |tri: &[V3; 3]| get(tri[0] + tri[1] + tri[2], axis);
            let half = tris.len() / 2;
            tris.select_nth_unstable_by(half, |a, b| center(a).total_cmp(&center(b)));
            let (left, right) = tris.split_at_mut(half);
            Some(Box::new([Self::build(left, start), Self::build(right, start + half)]))
        };
        Self { bounds: Bounds { lo, hi }, children, triangles: start..end }
    }
}

struct Proximity<'a> {
    a: &'a [[V3; 3]],
    b: &'a [[V3; 3]],
    pass: Pass,
    limit: f64,
    best: Option<Witness>,
}

impl Proximity<'_> {
    fn visit(&mut self, a: &Node, b: &Node) {
        if self.limit < EPS || a.bounds.gap2(b.bounds, self.pass) >= self.limit * self.limit {
            return;
        }
        let split_a = a.children.is_some() && (b.children.is_none() || a.triangles.len() >= b.triangles.len());
        if split_a {
            for child in a.children.as_deref().unwrap() {
                self.visit(child, b);
            }
        } else if let Some(kids) = &b.children {
            for child in kids.iter() {
                self.visit(a, child);
            }
        } else {
            for i in a.triangles.clone() {
                for j in b.triangles.clone() {
                    if let Some(w) = triangle_gap(&self.a[i], &self.b[j], self.pass, self.limit) {
                        self.limit = w.d2().sqrt();
                        self.best = Some(w);
                        if self.limit < EPS {
                            return;
                        }
                    }
                }
            }
        }
    }
}

fn nearest(a: &Shape, b: &Shape, pass: Pass, limit: f64) -> Option<Witness> {
    let [mut ta, mut tb] = [a, b].map(|s| s.tris.clone());
    let (na, nb) = (Node::build(&mut ta, 0), Node::build(&mut tb, 0));
    let mut query = Proximity { a: &ta, b: &tb, pass, limit, best: None };
    query.visit(&na, &nb);
    query.best
}

const STOPPED: &str = "已取消全行程干涉檢查，未產生判定";

struct Counter<'a, F> {
    progress: &'a F,
    cancelled: AtomicBool,
    done: AtomicUsize,
    last: Mutex<usize>,
    total: usize,
}

impl<F: Fn(f32) -> bool> Counter<'_, F> {
    fn add(&self, n: usize) -> bool {
        let done = self.done.fetch_add(n, Ordering::Relaxed) + n;
        let mut last = self.last.lock().unwrap();
        if done >= *last + (self.total / 500).max(1) && !self.cancelled.load(Ordering::Relaxed) {
            *last = done;
            if !(self.progress)(0.05 + 0.94 * done as f32 / self.total as f32) {
                self.cancelled.store(true, Ordering::Relaxed);
            }
        }
        !self.cancelled.load(Ordering::Relaxed)
    }
}

fn inspect<F: Fn(f32) -> bool>(job: &Job, bodies: &[Body<'_>], cfg: Config, tracker: &Counter<'_, F>) -> (usize, Option<Hit>) {
    let [a, b] = job.ids.map(|id| &bodies[id]);
    let mut poses = 0;
    let mut gap = cfg.clearance_mm;
    let mut near = None;
    let pass = job.pass;
    let record = |pos, at, gap_mm| Hit { items: job.ids, parts: [a.name(), b.name()], pos, at: xyz(at), gap_mm };
    for &x in &job.grid[0] {
        for &y in &job.grid[1] {
            for &z in &job.grid[2] {
                if tracker.cancelled.load(Ordering::Relaxed) {
                    return (poses, None);
                }
                let mut pos = [x, y, z];
                let (sa, sb) = (a.at(pos), b.at(pos));
                let bounds = |s: &Shape| Bounds { lo: xyz(s.lo), hi: xyz(s.hi) };
                let apart = bounds(&sa).gap2(bounds(&sb), pass);
                let contact = if apart > 0.0 {
                    None
                } else if pass.velocity() != 0.0 {
                    swept_contact(&sa, &sb, pass, cfg.tolerance_mm).map(|(q, p)| {
                        pos[pass.axis] = q;
                        p
                    })
                } else {
                    common_at_depth(&sa, &sb, cfg.tolerance_mm)
                };
                poses += 1;
                if let Some(at) = contact {
                    tracker.add(1 + job.poses - poses);
                    return (poses, Some(record(pos, at, None)));
                }
                // An intended mating surface with zero gap remains a contact;
                // only positive separations are reported as clearance warnings.
                if apart < gap * gap
                    && let Some(w) = nearest(&sa, &sb, pass, gap)
                {
                    gap = w.d2().sqrt();
                    if pass.velocity() != 0.0 {
                        pos[pass.axis] = w.q;
                    }
                    near = (gap >= EPS).then(|| record(pos, w.at, Some(gap)));
                    if gap < EPS {
                        gap = 0.0;
                    }
                }
                if !tracker.add(1) {
                    return (poses, None);
                }
            }
        }
    }
    (poses, near)
}

/// Also available for custom assemblies. `ends` are half-travel limits [mm]
/// already including any overrun selected by the caller.
pub fn scan_parts(parts: &[Part], items: &[Item], ends: Spot, cfg: Config, progress: impl Fn(f32) -> bool + Sync) -> Result<Report, String> {
    cfg.check()?;
    if ends.iter().any(|x| !x.is_finite() || *x < 0.0) {
        return Err("行程範圍必須為非負有限值".into());
    }
    if !progress(0.0) {
        return Err(STOPPED.into());
    }
    let mut bodies = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        if !progress(0.02 * i as f32 / items.len() as f32) {
            return Err(STOPPED.into());
        }
        let part = parts.get(item.part).ok_or("干涉檢查遇到不存在的零件")?;
        let body = Body::new(part, item, ends);
        if body.middle.tris.is_empty() || body.lo.iter().chain(&body.hi).any(|x| !x.is_finite()) {
            return Err(format!("{} 的網格無效，無法完成干涉檢查", part.name));
        }
        bodies.push(body);
    }
    let mut jobs = Vec::new();
    let mut total = 0;
    for i in 0..bodies.len() {
        if !progress(0.02 + 0.03 * i as f32 / bodies.len() as f32) {
            return Err(STOPPED.into());
        }
        for j in i + 1..bodies.len() {
            if let Some(job) = Job::plan([i, j], &bodies[i], &bodies[j], ends, cfg, MAX_POSES - total)? {
                total += job.poses;
                jobs.push(job);
            }
        }
    }
    // Process long jobs first, then sort the output by assembly occurrence.
    jobs.sort_by_key(|job| std::cmp::Reverse(job.poses));
    let tracker = Counter { progress: &progress, done: AtomicUsize::new(0), last: Mutex::new(0), cancelled: AtomicBool::new(false), total };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8).min(jobs.len());
    let next = AtomicUsize::new(0);
    let mut result = Report { source: None, config: cfg, ends, pairs: jobs.len(), poses: 0, hits: vec![] };
    std::thread::scope(|scope| {
        let run = || {
            let mut poses = 0;
            let mut hits = Vec::new();
            while !tracker.cancelled.load(Ordering::Relaxed) {
                let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                let (n, hit) = inspect(job, &bodies, cfg, &tracker);
                poses += n;
                hits.extend(hit);
            }
            (poses, hits)
        };
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(run)).collect();
        for worker in workers {
            let (n, hits) = worker.join().unwrap();
            result.poses += n;
            result.hits.extend(hits);
        }
    });
    if tracker.cancelled.load(Ordering::Relaxed) || !progress(1.0) {
        return Err(STOPPED.into());
    }
    result.hits.sort_by_key(|h| (h.gap_mm.is_some(), h.items));
    Ok(result)
}
