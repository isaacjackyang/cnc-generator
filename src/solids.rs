//! Solids made of outlines: extruded along Z or turned around it.

use crate::brep::*;
use crate::bspline::*;
use crate::geom::*;
use std::f64::consts::{PI, TAU};

const MAX_ARC_STEP: f64 = 6.0 * PI / 180.0;

/// Accuracy of fitted curves [mm].
pub const FIT: f64 = 1e-6;

/// Part of an outline in the XY plane.
#[derive(Clone, Debug)]
pub enum Seg {
    Line { a: V3, b: V3 },
    /// Counter-clockwise if `to` is larger than `from`.
    Arc { c: V3, r: f64, from: f64, to: f64 },
    Curve(BSpline),
}

impl Seg {
    pub fn start(&self) -> V3 {
        match self {
            Seg::Line { a, .. } => *a,
            Seg::Arc { c, r, from, .. } => *c + v2(from.cos(), from.sin()) * *r,
            Seg::Curve(b) => b.start(),
        }
    }

    pub fn end(&self) -> V3 {
        match self {
            Seg::Line { b, .. } => *b,
            Seg::Arc { c, r, to, .. } => *c + v2(to.cos(), to.sin()) * *r,
            Seg::Curve(b) => b.end(),
        }
    }

    /// Points from the start to the end whose chords are off by less than `tol`.
    pub fn points(&self, tol: f64) -> Vec<V3> {
        match self {
            Seg::Line { a, b } => vec![*a, *b],
            Seg::Arc { c, r, from, to } => {
                let n = arc_segments(*r, to - from, tol, MAX_ARC_STEP);
                let at = |i: usize| from + (to - from) * i as f64 / n as f64;
                (0..=n).map(|i| *c + v2(at(i).cos(), at(i).sin()) * *r).collect()
            }
            Seg::Curve(b) => b.sample_params(tol, 8).into_iter().map(|t| b.eval(t)).collect(),
        }
    }
}

/// Closed outline in the XY plane, counter-clockwise.
#[derive(Clone, Debug)]
pub struct Path(pub Vec<Seg>);

impl Path {
    pub fn circle(c: V3, r: f64) -> Path {
        Path(vec![Seg::Arc { c, r, from: 0.0, to: PI }, Seg::Arc { c, r, from: PI, to: TAU }])
    }

    pub fn polygon(corners: &[V3]) -> Path {
        Path((0..corners.len()).map(|i| Seg::Line { a: corners[i], b: corners[(i + 1) % corners.len()] }).collect())
    }

    /// Two half circles of the radius `r` around the origin and the point (`length`, 0), and the tangents between them.
    pub fn slot(length: f64, r: f64) -> Path {
        Path(vec![
            Seg::Arc { c: V3::ZERO, r, from: 0.5 * PI, to: 1.5 * PI },
            Seg::Line { a: v2(0.0, -r), b: v2(length, -r) },
            Seg::Arc { c: v2(length, 0.0), r, from: -0.5 * PI, to: 0.5 * PI },
            Seg::Line { a: v2(length, r), b: v2(0.0, r) },
        ])
    }

    /// Rectangle around the origin with rounded corners.
    pub fn rounded(w: f64, h: f64, r: f64) -> Path {
        Path::rounded_box(v2(-0.5 * w, -0.5 * h), v2(0.5 * w, 0.5 * h), r)
    }

    /// Rectangle between two corners, its corners rounded with the radius `r`.
    pub fn rounded_box(lo: V3, hi: V3, r: f64) -> Path {
        if r <= 0.0 {
            return Path::polygon(&[lo, v2(hi.x, lo.y), hi, v2(lo.x, hi.y)]);
        }
        let arc = |x: f64, y: f64, k: f64| Seg::Arc { c: v2(x, y), r, from: k * 0.5 * PI, to: (k + 1.0) * 0.5 * PI };
        Path(vec![
            Seg::Line { a: v2(lo.x + r, lo.y), b: v2(hi.x - r, lo.y) },
            arc(hi.x - r, lo.y + r, 3.0),
            Seg::Line { a: v2(hi.x, lo.y + r), b: v2(hi.x, hi.y - r) },
            arc(hi.x - r, hi.y - r, 0.0),
            Seg::Line { a: v2(hi.x - r, hi.y), b: v2(lo.x + r, hi.y) },
            arc(lo.x + r, hi.y - r, 1.0),
            Seg::Line { a: v2(lo.x, hi.y - r), b: v2(lo.x, lo.y + r) },
            arc(lo.x + r, lo.y + r, 2.0),
        ])
    }

    /// Rectangle whose corners are cut off by `c` in both directions.
    pub fn chamfered(w: f64, h: f64, c: f64) -> Path {
        let (x, y) = (0.5 * w, 0.5 * h);
        Path::polygon(&[
            v2(x - c, -y), v2(x, c - y), v2(x, y - c), v2(x - c, y), v2(c - x, y), v2(-x, y - c), v2(-x, c - y), v2(c - x, -y),
        ])
    }

    /// Hexagon with the distance `across` between two sides, two of its sides parallel to X.
    pub fn hexagon(across: f64) -> Path {
        let r = across / 3f64.sqrt();
        Path::polygon(&[0, 1, 2, 3, 4, 5].map(|k| V3::X.rot_z(k as f64 * PI / 3.0) * r))
    }

    /// Circle of the radius `r` drawn out by `half` to both sides, which gives a slot.
    pub fn stadium(half: V3, r: f64) -> Path {
        let l = half.norm();
        if l < 1e-9 {
            return Path::circle(V3::ZERO, r);
        }
        Path::slot(2.0 * l, r).moved(v2(-l, 0.0)).rotated(half.angle())
    }

    pub fn rotated(self, angle: f64) -> Path {
        let turn = |s| match s {
            Seg::Line { a, b } => Seg::Line { a: a.rot_z(angle), b: b.rot_z(angle) },
            Seg::Arc { c, r, from, to } => Seg::Arc { c: c.rot_z(angle), r, from: from + angle, to: to + angle },
            Seg::Curve(b) => Seg::Curve(b.map(|p| p.rot_z(angle))),
        };
        Path(self.0.into_iter().map(turn).collect())
    }

    pub fn moved(self, by: V3) -> Path {
        let shift = |s| match s {
            Seg::Line { a, b } => Seg::Line { a: a + by, b: b + by },
            Seg::Arc { c, r, from, to } => Seg::Arc { c: c + by, r, from, to },
            Seg::Curve(b) => Seg::Curve(b.map(|p| p + by)),
        };
        Path(self.0.into_iter().map(shift).collect())
    }

    /// Closed polyline, the first point not repeated.
    pub fn polyline(&self, tol: f64) -> Vec<V3> {
        self.0.iter().flat_map(|s| { let mut p = s.points(tol); p.pop(); p }).collect()
    }
}

/// Plane face at the height `z`, the first loop outside. The loops may run in any direction.
pub fn flat(s: &mut Solid, z: f64, up: bool, loops: Vec<Vec<OEdge>>) {
    let surface = Surface::Plane { origin: V3::Z * z, normal: if up { V3::Z } else { -V3::Z }, xdir: V3::X };
    s.face(surface, true, loops, FaceMesh::Planar);
}

pub fn flipped(outline: Vec<OEdge>) -> Vec<OEdge> {
    outline.into_iter().rev().map(|(e, forward)| (e, !forward)).collect()
}

/// Adds the walls along an outline between two heights. `outward`: the material is inside. Returns the edges at both heights.
pub fn walls(s: &mut Solid, path: &Path, z: [f64; 2], outward: bool, tol: f64) -> [Vec<OEdge>; 2] {
    let n = path.0.len();
    let corners: Vec<[usize; 2]> = path.0.iter().map(|g| z.map(|z| s.vertex(g.start().with_z(z)))).collect();
    let lines: Vec<usize> = corners.iter().map(|c| s.line(c[0], c[1])).collect();
    let mut rims = [Vec::new(), Vec::new()];
    for (i, seg) in path.0.iter().enumerate() {
        let k = (i + 1) % n;
        let pts = seg.points(tol);
        let mut edge = |level: usize| {
            let lift = |p: V3| p.with_z(z[level]);
            let (v0, v1) = (corners[i][level], corners[k][level]);
            let curve = match seg {
                Seg::Line { .. } => Curve::Line,
                Seg::Arc { c, r, from, to } => {
                    let axis = if to > from { V3::Z } else { -V3::Z };
                    Curve::Circle { center: lift(*c), axis, xdir: V3::X, radius: *r }
                }
                Seg::Curve(b) => {
                    let mut b = b.map(lift);
                    // the neighbors have calculated these points, too, with other rounding
                    let last = b.ctrl.len() - 1;
                    (b.ctrl[0], b.ctrl[last]) = (s.vertices[v0], s.vertices[v1]);
                    Curve::BSpline(b)
                }
            };
            s.edge(curve, v0, v1, pts.iter().map(|p| lift(*p)).collect())
        };
        let [low, high] = [edge(0), edge(1)];
        let (surface, same) = match (seg, &s.edges[low].curve, &s.edges[high].curve) {
            (Seg::Line { a, b }, ..) => {
                let along = (*b - *a).normalized();
                let normal = along.cross(V3::Z) * if outward { 1.0 } else { -1.0 };
                (Surface::Plane { origin: a.with_z(z[0]), normal, xdir: along }, true)
            }
            (Seg::Arc { c, r, from, to }, ..) => {
                (Surface::Cylinder { origin: c.with_z(0.0), axis: V3::Z, xdir: V3::X, radius: *r }, (to > from) == outward)
            }
            (_, Curve::BSpline(l), Curve::BSpline(h)) => {
                let ctrl = l.ctrl.iter().zip(&h.ctrl).map(|(p, q)| vec![*p, *q]).collect();
                (Surface::BSpline(BSplineSurface { du: l.degree, dv: 1, ku: l.knots.clone(), kv: vec![0.0, 0.0, 1.0, 1.0], ctrl }), outward)
            }
            _ => unreachable!("both edges have the kind of the segment"),
        };
        let g = s.edges[low].poly.iter().zip(&s.edges[high].poly).map(|(&p, &q)| vec![p, q]).collect();
        let outline = vec![(low, true), (lines[k], true), (high, false), (lines[i], false)];
        let outline = if outward { outline } else { flipped(outline) };
        s.face(surface, same, vec![outline], FaceMesh::Grid { g, flip: !outward });
        rims[0].push((low, true));
        rims[1].push((high, true));
    }
    rims
}

/// How an outline moves while it is swept along Z.
#[derive(Clone, Copy, PartialEq)]
pub enum Sweep {
    /// Turns around Z [rad]: helical gears.
    Turn,
    /// Shifts along X [mm]: helical racks.
    Shift,
}

/// Walls of an outline that turns or shifts evenly between stations of (height, turn or shift). An outline that shifts must have no arcs.
/// The material is inside. Returns the edges at the lowest and at the highest station.
pub fn swept(s: &mut Solid, path: &Path, sweep: Sweep, stations: &[(f64, f64)], tol: f64) -> [Vec<OEdge>; 2] {
    let n = path.0.len();
    let place = |p: V3, (z, by): (f64, f64)| if sweep == Sweep::Turn { p.rot_z(by).with_z(z) } else { (p + V3::X * by).with_z(z) };
    let segs: Vec<Vec<V3>> = path.0.iter().map(|g| g.points(tol)).collect();
    let far = segs.iter().flatten().map(|p| p.xy_norm()).fold(0.0, f64::max);
    let corners: Vec<Vec<usize>> = stations.iter().map(|at| path.0.iter().map(|g| s.vertex(place(g.start(), *at))).collect()).collect();
    let rims: Vec<Vec<usize>> = stations
        .iter()
        .enumerate()
        .map(|(k, &at)| {
            (0..n).map(|i| {
                let (v0, v1) = (corners[k][i], corners[k][(i + 1) % n]);
                let curve = match &path.0[i] {
                    Seg::Line { .. } => Curve::Line,
                    Seg::Arc { c, r, from, to } => Curve::Circle { center: place(*c, at), axis: if to > from { V3::Z } else { -V3::Z }, xdir: V3::X, radius: *r },
                    Seg::Curve(b) => {
                        let mut b = b.map(|p| place(p, at));
                        let last = b.ctrl.len() - 1;
                        (b.ctrl[0], b.ctrl[last]) = (s.vertices[v0], s.vertices[v1]);
                        Curve::BSpline(b)
                    }
                };
                s.edge(curve, v0, v1, segs[i].iter().map(|p| place(*p, at)).collect())
            }).collect()
        })
        .collect();
    for (k, w) in stations.windows(2).enumerate() {
        let ([a, b], turns) = ([w[0], w[1]], sweep == Sweep::Turn);
        let steps = if turns { arc_segments(far, b.1 - a.1, tol, 0.5 * MAX_ARC_STEP) } else { 1 };
        let at = |j: usize| { let t = j as f64 / steps as f64; (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) };
        let twist = turns.then(|| TwistSpline::new(a.1, b.1, a.0, b.0, &[], 1e-6 / far.max(1.0)));
        let sides: Vec<usize> = (0..n).map(|i| {
            let (v0, v1, p) = (corners[k][i], corners[k + 1][i], path.0[i].start());
            let curve = twist.as_ref().map_or(Curve::Line, |t| {
                let mut c = t.sweep_point(p);
                let last = c.ctrl.len() - 1;
                (c.ctrl[0], c.ctrl[last]) = (s.vertices[v0], s.vertices[v1]);
                Curve::BSpline(c)
            });
            s.edge(curve, v0, v1, (0..=steps).map(|j| place(p, at(j))).collect())
        }).collect();
        for i in 0..n {
            let next = (i + 1) % n;
            let (low, high) = (rims[k][i], rims[k + 1][i]);
            let (surface, same) = match (&path.0[i], &twist) {
                (Seg::Line { a: p, b: q }, None) => {
                    let (o, along) = (place(*p, a), (*q - *p).normalized());
                    (Surface::Plane { origin: o, normal: along.cross(place(*p, b) - o).normalized(), xdir: along }, true)
                }
                (Seg::Arc { c, r, from, to }, Some(_)) => (Surface::Cylinder { origin: *c, axis: V3::Z, xdir: V3::X, radius: *r }, to > from),
                (Seg::Line { a: p, b: q }, Some(t)) => (Surface::BSpline(t.sweep_curve(&BSpline { degree: 1, knots: vec![0.0, 0.0, 1.0, 1.0], ctrl: vec![*p, *q] })), true),
                (Seg::Curve(c), Some(t)) => (Surface::BSpline(t.sweep_curve(c)), true),
                (Seg::Curve(c), None) => {
                    let ctrl = c.ctrl.iter().map(|p| vec![place(*p, a), place(*p, b)]).collect();
                    (Surface::BSpline(BSplineSurface { du: c.degree, dv: 1, ku: c.knots.clone(), kv: vec![0.0, 0.0, 1.0, 1.0], ctrl }), true)
                }
                (Seg::Arc { .. }, None) => unreachable!("arcs do not stay round when they shift"),
            };
            // the points at the border are those of the edges
            let m = segs[i].len();
            let g = (0..m).map(|q| (0..=steps).map(|j| match (q, j) {
                (_, 0) => s.edges[low].poly[q],
                (_, j) if j == steps => s.edges[high].poly[q],
                (0, j) => s.edges[sides[i]].poly[j],
                (q, j) if q == m - 1 => s.edges[sides[next]].poly[j],
                _ => place(segs[i][q], at(j)),
            }).collect()).collect();
            s.face(surface, same, vec![vec![(low, true), (sides[next], true), (high, false), (sides[i], false)]], FaceMesh::Grid { g, flip: false });
        }
    }
    [0, rims.len() - 1].map(|k| rims[k].iter().map(|e| (*e, true)).collect())
}

/// Plate between two heights with holes through it.
pub fn plate(outline: &Path, holes: &[Path], z: [f64; 2], tol: f64) -> Result<Solid, String> {
    let mut s = Solid::default();
    let mut loops = [Vec::new(), Vec::new()];
    for (i, path) in std::iter::once(outline).chain(holes).enumerate() {
        for (all, rim) in loops.iter_mut().zip(walls(&mut s, path, z, i == 0, tol)) {
            all.push(rim);
        }
    }
    for (i, loops) in loops.into_iter().enumerate() {
        flat(&mut s, z[i], i == 1, loops);
    }
    finished(s)
}

/// Integral ribs running along X. Each open YZ profile goes from low Y to high Y
/// on the seating plane. A rib may terminate inside the plate or flush with an end.
pub(crate) fn ribbed_plate(outline: &Path, z: [f64; 2], top: bool, x: [f64; 2], profiles: &[Vec<V3>], tol: f64) -> Result<Solid, String> {
    let mut s = Solid::default();
    let rims = walls(&mut s, outline, z, true, tol);
    let seat = usize::from(top);
    // A flush rib shares an edge with the end wall. Split only the edge on the
    // seat, keeping one continuous wall for the end-plate mounting holes.
    let mut flush = false;
    for (i, seg) in outline.0.iter().enumerate() {
        if let Seg::Line { a, b } = *seg {
            if (a.x - b.x).abs() < 1e-8 && x.iter().any(|v| (a.x - v).abs() < 1e-8) {
                let mut ys = vec![a.y, b.y];
                for p in profiles {
                    ys.extend([p[0].x, p[p.len() - 1].x]);
                }
                ys.sort_by(f64::total_cmp);
                ys.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
                if a.y > b.y { ys.reverse(); }
                if (ys[0] - a.y).abs() > 1e-8 || (ys[ys.len()-1] - b.y).abs() > 1e-8 {
                    return Err("凸邊超出滑台端部直邊，請增加退縮量或滑台寬度".into());
                }
                let id = rims[seat][i].0;
                let last = s.edges[id].v1;
                let mut edges = vec![(id, true)];
                let mut prev = id;
                for &y in &ys[1..ys.len() - 1] {
                    let point = v3(a.x, y, z[seat]);
                    let v = s.vertex(point);
                    s.edges[prev].v1 = v;
                    s.edges[prev].poly[1] = point;
                    prev = s.line(v, last);
                    edges.push((prev, true));
                }
                let face = &mut s.faces[i];
                let rim = &mut face.loops[0];
                let pos = rim.iter().position(|e| e.0 == id).unwrap();
                if !rim[pos].1 { edges = flipped(edges); }
                rim.splice(pos..=pos, edges);
                face.mesh = FaceMesh::Planar;
                flush = true;
            }
        }
    }
    flat(&mut s, z[1 - seat], !top, vec![rims[1 - seat].clone()]);

    // Reuse lines along adjoining faces, including the split perimeter above.
    fn panel(s: &mut Solid, ids: &[usize], normal: V3) {
        let mut rim = Vec::new();
        for i in 0..ids.len() {
            let (a, b) = (ids[i], ids[(i + 1) % ids.len()]);
            let edge = s.edges.iter().position(|e| (e.v0 == a && e.v1 == b) || (e.v0 == b && e.v1 == a))
                .unwrap_or_else(|| s.line(a, b));
            rim.push((edge, s.edges[edge].v0 == a));
        }
        let xdir = if normal.x.abs() > 0.5 { V3::Y } else { V3::X };
        s.face(Surface::Plane { origin: s.vertices[ids[0]], normal, xdir }, true, vec![rim], FaceMesh::Planar);
    }
    for profile in profiles {
        let ends = x.map(|at| {
            profile.iter().map(|p| {
                let v = v3(at, p.x, p.y);
                s.vertices.iter().position(|q| (*q - v).norm() < 1e-8).unwrap_or_else(|| s.vertex(v))
            }).collect::<Vec<_>>()
        });
        panel(&mut s, &ends[0], -V3::X);
        panel(&mut s, &ends[1], V3::X);
        for i in 1..profile.len() {
            let (a, b) = (&ends[0], &ends[1]);
            let delta = s.vertices[a[i]] - s.vertices[a[i - 1]];
            let normal = V3::X.cross(delta).normalized() * if top { 1.0 } else { -1.0 };
            panel(&mut s, &[a[i-1], a[i], b[i], b[i-1]], normal);
        }
    }
    // The remaining open edges bound the horizontal seat. An inset rib leaves
    // an inner loop. Ribs spanning the full length split it into separate faces.
    let mut uses = vec![0; s.edges.len()];
    for f in &s.faces {
        for &(edge, _) in f.loops.iter().flatten() { uses[edge] += 1; }
    }
    let mut open: Vec<_> = uses.iter().enumerate().filter_map(|(k, &n)| (n == 1).then_some(k)).collect();
    let mut loops = Vec::new();
    while !open.is_empty() {
        let first = open.remove(0);
        let mut rim = vec![(first, true)];
        let mut v = s.edges[first].v1;
        while v != s.edges[first].v0 {
            let next = open.iter().position(|&k| s.edges[k].v0 == v || s.edges[k].v1 == v)
                .ok_or("凸邊與安裝面的交界未封閉，請檢查兩端退縮量")?;
            let k = open.remove(next);
            let edge = &s.edges[k];
            let forward = edge.v0 == v;
            rim.push((k, forward));
            v = if forward { edge.v1 } else { edge.v0 };
        }
        if flush { flat(&mut s, z[seat], top, vec![rim]); } else { loops.push(rim); }
    }
    if !flush { flat(&mut s, z[seat], top, loops); }
    finished(s)
}

/// Solid of revolution around Z. `profile`: radii and heights of its edges, from the lower to the upper end face.
pub fn revolve(profile: &[(f64, f64)], tol: f64) -> Result<Solid, String> {
    let mut s = Solid::default();
    // the points at both ends of a cone belong together
    let n = arc_segments(profile.iter().map(|p| p.0).fold(0.0, f64::max), PI, tol, MAX_ARC_STEP).max(6);
    let rings: Vec<[(usize, usize); 2]> = profile
        .iter()
        .map(|&(r, z)| {
            let at = |a: f64| v3(r * a.cos(), r * a.sin(), z);
            let v = [s.vertex(at(0.0)), s.vertex(at(PI))];
            [0, 1].map(|half| {
                let poly = (0..=n).map(|i| at(PI * (half as f64 + i as f64 / n as f64))).collect();
                let curve = Curve::Circle { center: V3::Z * z, axis: V3::Z, xdir: V3::X, radius: r };
                (s.edge(curve, v[half], v[1 - half], poly), v[half])
            })
        })
        .collect();
    let rim = |i: usize| rings[i].iter().map(|e| (e.0, true)).collect::<Vec<OEdge>>();
    let last = profile.len() - 1;
    flat(&mut s, profile[0].1, false, vec![rim(0)]);
    for i in 0..last {
        let ((r0, z0), (r1, z1)) = (profile[i], profile[i + 1]);
        if z0 == z1 {
            // what grows wider shows its lower side
            let loops = if r1 > r0 { vec![rim(i + 1), rim(i)] } else { vec![rim(i), rim(i + 1)] };
            flat(&mut s, z0, r1 < r0, loops);
            continue;
        }
        let surface = if r0 == r1 {
            Surface::Cylinder { origin: V3::ZERO, axis: V3::Z, xdir: V3::X, radius: r0 }
        } else {
            let half_angle = ((r1 - r0).abs() / (z1 - z0)).atan();
            let (z, axis, radius) = if r1 > r0 { (z0, V3::Z, r0) } else { (z1, -V3::Z, r1) };
            Surface::Cone { origin: V3::Z * z, axis, xdir: V3::X, radius, half_angle }
        };
        let lines = [0, 1].map(|h| s.line(rings[i][h].1, rings[i + 1][h].1));
        for h in 0..2 {
            let (low, high) = (rings[i][h].0, rings[i + 1][h].0);
            let g = s.edges[low].poly.iter().zip(&s.edges[high].poly).map(|(&p, &q)| vec![p, q]).collect();
            let outline = vec![(low, true), (lines[1 - h], true), (high, false), (lines[h], false)];
            s.face(surface.clone(), true, vec![outline], FaceMesh::Grid { g, flip: false });
        }
    }
    flat(&mut s, profile[last].1, true, vec![rim(last)]);
    finished(s)
}

/// A solid all of whose faces are complete: the loops of plane faces get their direction.
pub fn finished(mut s: Solid) -> Result<Solid, String> {
    for fi in 0..s.faces.len() {
        if !matches!(s.faces[fi].mesh, FaceMesh::Planar) {
            continue;
        }
        for li in 0..s.faces[fi].loops.len() {
            let pts = plane_points(&s.faces[fi], &s.loop_poly(&s.faces[fi].loops[li]));
            if (signed_area(&pts) > 0.0) != (li == 0) {
                let outline = std::mem::take(&mut s.faces[fi].loops[li]);
                s.faces[fi].loops[li] = flipped(outline);
            }
        }
    }
    s.check().map_err(|e| format!("內部拓樸錯誤 (internal topology error): {e}"))?;
    Ok(s)
}

pub fn signed_area(pts: &[(f64, f64)]) -> f64 {
    let Some(&(x, y)) = pts.first() else { return 0.0 };
    let double = |w: &[(f64, f64)]| (w[0].0 - x) * (w[1].1 - y) - (w[1].0 - x) * (w[0].1 - y);
    0.5 * pts.windows(2).map(double).sum::<f64>()
}

/// Coordinates in a plane face, in which its outer loop runs counter-clockwise.
pub fn plane_points(face: &Face, pts: &[V3]) -> Vec<(f64, f64)> {
    let Surface::Plane { origin, normal, xdir } = &face.surface else { unreachable!("only plane faces are triangulated") };
    let y = (if face.same_sense { *normal } else { -*normal }).cross(*xdir);
    pts.iter().map(|&p| ((p - *origin).dot(*xdir), (p - *origin).dot(y))).collect()
}

/// Directions and origin of a part or of a hole. Exact for directions along the axes.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub o: V3,
    pub x: V3,
    pub y: V3,
    pub z: V3,
}

impl Frame {
    /// Z along `z`, X along `x`; both have the length 1 and are at a right angle.
    pub fn new(o: V3, z: V3, x: V3) -> Frame {
        Frame { o, x, y: z.cross(x), z }
    }
    pub fn dir(&self, d: V3) -> V3 {
        self.x * d.x + self.y * d.y + self.z * d.z
    }
    pub fn point(&self, p: V3) -> V3 {
        self.o + self.dir(p)
    }
    /// The same directions with another origin, given in this frame.
    pub fn at(&self, p: V3) -> Frame {
        Frame { o: self.point(p), ..*self }
    }
    pub fn place(&self) -> Placement {
        Placement::facing(self.o, self.z, self.x)
    }
}

impl Solid {
    /// Moves the solid from the frame into the coordinates in which the frame is given.
    pub fn mapped(mut self, f: &Frame) -> Solid {
        let (p, d) = (|q: &mut V3| *q = f.point(*q), |q: &mut V3| *q = f.dir(*q));
        self.vertices.iter_mut().for_each(p);
        for e in &mut self.edges {
            e.poly.iter_mut().for_each(p);
            match &mut e.curve {
                Curve::Line => {}
                Curve::Circle { center, axis, xdir, .. } => {
                    p(center);
                    d(axis);
                    d(xdir);
                }
                Curve::BSpline(b) => *b = b.map(|q| f.point(q)),
            }
        }
        for face in &mut self.faces {
            match &mut face.surface {
                Surface::Plane { origin, normal: axis, xdir }
                | Surface::Cylinder { origin, axis, xdir, .. }
                | Surface::Cone { origin, axis, xdir, .. }
                | Surface::Sphere { origin, axis, xdir, .. }
                | Surface::Torus { origin, axis, xdir, .. } => {
                    p(origin);
                    d(axis);
                    d(xdir);
                }
                Surface::BSpline(b) => *b = b.map(|q| f.point(q)),
            }
            match &mut face.mesh {
                FaceMesh::Grid { g, .. } => g.iter_mut().flatten().for_each(p),
                FaceMesh::Triangles { pts, .. } => pts.iter_mut().for_each(p),
                FaceMesh::Planar => {}
            }
        }
        self
    }

    /// Takes over everything of another solid. Returns the number that its edges have to be raised by.
    fn append(&mut self, other: Solid) -> usize {
        let (v, e) = (self.vertices.len(), self.edges.len());
        self.vertices.extend(other.vertices);
        self.edges.extend(other.edges.into_iter().map(|x| Edge { v0: x.v0 + v, v1: x.v1 + v, ..x }));
        self.faces.extend(other.faces.into_iter().map(|mut f| {
            f.loops.iter_mut().flatten().for_each(|o| o.0 += e);
            f
        }));
        e
    }
}

fn distance_to(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// Smallest wall between two holes, and between a hole and the edge of the face it starts from [mm].
pub(crate) const WALL: f64 = 0.6;

/// Whether an outline lies inside of a plane face, with some room to all its edges.
fn fits(s: &Solid, face: &Face, outline: &[V3]) -> bool {
    let shape = plane_points(face, outline);
    face.loops.iter().enumerate().all(|(i, l)| {
        let border = plane_points(face, &s.loop_poly(l));
        let n = border.len();
        let inside = crate::mesh::point_in_poly(shape[0], &border) == (i == 0);
        // the outline may also surround a hole
        let apart = i == 0 || !crate::mesh::point_in_poly(border[0], &shape);
        inside && apart && shape.iter().all(|q| (0..n).all(|k| distance_to(*q, border[k], border[(k + 1) % n]) >= WALL - 0.05))
    })
}

/// The plane face at a point whose outer side looks along `normal`.
fn face_at(s: &Solid, at: V3, normal: V3, outline: &[V3]) -> Option<usize> {
    (0..s.faces.len()).find(|&i| {
        let Surface::Plane { origin, normal: n, .. } = &s.faces[i].surface else { return false };
        let n = if s.faces[i].same_sense { *n } else { -*n };
        n.dot(normal) > 1.0 - 1e-9 && (at - *origin).dot(n).abs() < 1e-6 && fits(s, &s.faces[i], outline)
    })
}

/// Shape of a hole at one of its depths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bore {
    pub r: f64,
    /// Half of the way by which a slot is longer than a round hole, across the direction of the hole.
    pub half: V3,
    /// The same at a right angle to it, which gives a rectangular opening with the corner radius `r`.
    pub wide: V3,
}

pub fn round(r: f64) -> Bore {
    Bore { r, half: V3::ZERO, wide: V3::ZERO }
}

/// Slot; `half` as in [`Bore`].
pub fn slotted(r: f64, half: V3) -> Bore {
    Bore { r, half, wide: V3::ZERO }
}

impl Bore {
    /// Outline in the frame of the hole.
    pub fn path(&self, f: &Frame) -> Path {
        let [a, b] = [self.half, self.wide].map(|h| v2(h.dot(f.x), h.dot(f.y)));
        if b == V3::ZERO {
            return Path::stadium(a, self.r);
        }
        Path::rounded(2.0 * (a.norm() + self.r), 2.0 * (b.norm() + self.r), self.r).rotated(a.angle())
    }
}

/// A hole in a part, for checks and drawings.
#[derive(Clone, Debug)]
pub struct Cut {
    pub at: V3,
    pub dir: V3,
    /// Shape and depths of every step.
    pub steps: Vec<(Bore, [f64; 2])>,
    pub through: bool,
    /// A precision locating bore, not a clearance or tapping drill.
    pub locating_pin: bool,
    /// Nominal ISO metric thread diameter. The solid uses the tapping drill.
    pub thread_mm: Option<f64>,
}

impl Cut {
    /// Round holes that together take up the same space: middle, radius and length.
    fn rods(&self) -> impl Iterator<Item = (V3, f64, f64)> + '_ {
        self.steps.iter().flat_map(move |(b, z)| {
            let [n, m] = [b.half, b.wide].map(|h| (h.norm() / (0.5 * b.r)).ceil() as i32);
            let at = move |i: i32, k: i32| b.half * (i as f64 / n.max(1) as f64) + b.wide * (k as f64 / m.max(1) as f64);
            (-n..=n).flat_map(move |i| (-m..=m).map(move |k| (self.at + self.dir * z[0] + at(i, k), b.r, z[1] - z[0])))
        })
    }

    fn clear_of(&self, other: &Cut) -> bool {
        let across = self.dir.cross(other.dir);
        self.rods().all(|(p, r, l)| {
            other.rods().all(|(q, s, m)| {
                let (room, d) = (r + s + WALL, q - p);
                if across.norm() < 1e-9 {
                    // side by side, or one behind the other
                    let ends = [d.dot(self.dir), (d + other.dir * m).dot(self.dir)];
                    let behind = ends[0].min(ends[1]) >= l + WALL || ends[0].max(ends[1]) <= -WALL;
                    let beside = (d - self.dir * d.dot(self.dir)).norm();
                    // a hole may end at the bottom of a wider one that comes from the other side
                    let joins = self.through && (ends[0].min(ends[1]) - l).abs() < 1e-6 && beside + r <= s - 0.1;
                    return behind || joins || beside >= room;
                }
                let (along, back) = (d.dot(self.dir), -d.dot(other.dir));
                d.dot(across).abs() >= room
                    || along + s + WALL <= 0.0
                    || along - s - WALL >= l
                    || back + r + WALL <= 0.0
                    || back - r - WALL >= m
            })
        })
    }
}

/// A part that is made of a plate or a bar with holes, in the coordinates of the assembly.
#[derive(Clone, Debug)]
pub struct Body {
    pub solid: Solid,
    pub outline: Path,
    pub inner: Vec<Path>,
    /// Optional YZ end view of a plate profiled along X. The main view and drilling datum stay in XY.
    pub end_section: Option<Path>,
    /// X limits of the raised features projected from the base section.
    pub rib_x: Option<[f64; 2]>,
    /// Raised strip on the back of a plate, in drawing XY and projection below the seating plane.
    pub back_rib: Option<(Path, f64)>,
    /// Drawing annotations and actual root undercuts, in machining coordinates.
    pub machining_notes: Vec<String>,
    pub reliefs: Vec<crate::machining::Relief>,
    /// Frame of the outline, whose Z is the direction of the thickness.
    pub frame: Frame,
    pub z: [f64; 2],
    pub cuts: Vec<Cut>,
    pub tol: f64,
}

/// Frame for outlines across an axis of the assembly: X shows (y, z), Y shows (x, z) and Z shows (x, y).
pub fn across(axis: V3) -> Frame {
    if axis.x.abs() > 0.5 {
        Frame::new(V3::ZERO, V3::X, V3::Y)
    } else if axis.y.abs() > 0.5 {
        Frame::new(V3::ZERO, -V3::Y, V3::X)
    } else {
        Frame::new(V3::ZERO, V3::Z, V3::X)
    }
}

impl Body {
    /// Extrudes an outline along an axis of the assembly between two of its coordinates.
    pub fn new(axis: V3, outline: Path, inner: Vec<Path>, range: [f64; 2], tol: f64) -> Result<Body, String> {
        let frame = across(axis);
        let mut z = range.map(|v| axis.dot(frame.z) * v);
        z.sort_by(f64::total_cmp);
        if z[1] - z[0] < 0.1 {
            return Err("零件的厚度或長度太小 (a part is too thin or too short)".into());
        }
        let solid = plate(&outline, &inner, z, tol)?.mapped(&frame);
        Ok(Body { solid, outline, inner, end_section: None, rib_x: None, back_rib: None,
            machining_notes: Vec::new(), reliefs: Vec::new(), frame, z, cuts: Vec::new(), tol })
    }

    /// The hole that these steps give, or nothing if it does not fit. `through`: the last step goes to the other side.
    fn cut(&self, at: V3, dir: V3, steps: &[(Bore, f64)], through: bool) -> Option<(Cut, usize, Option<usize>)> {
        let frame = Frame::new(at, dir, if dir.x.abs() > 0.5 { V3::Y } else { V3::X });
        let ring = |b: &Bore, z: f64| b.path(&frame).polyline(0.05).into_iter().map(|p| frame.point(p.with_z(z))).collect::<Vec<V3>>();
        let entry = face_at(&self.solid, at, -dir, &ring(&steps.first()?.0, 0.0))?;
        let (mut z, mut all) = (0.0, Vec::new());
        for (b, l) in steps {
            all.push((*b, [z, z + l]));
            z += l;
        }
        let mut exit = None;
        let last = steps.last()?.0;
        let (depth, i) = self.behind(at, dir)?;
        if through {
            let start = all.last()?.1[0];
            if depth <= start + 0.05 || !fits(&self.solid, &self.solid.faces[i], &ring(&last, depth)) {
                return None;
            }
            all.last_mut()?.1[1] = depth;
            exit = Some(i);
        } else if z > depth - WALL + 1e-9 {
            return None;
        }
        let cut = Cut { at, dir, steps: all, through, locating_pin: false, thread_mm: None };
        self.cuts.iter().all(|c| cut.clear_of(c)).then_some((cut, entry, exit))
    }

    /// A finished solid that gets holes.
    pub fn of(solid: Solid, tol: f64) -> Body {
        Body { solid, outline: Path(Vec::new()), inner: Vec::new(), end_section: None, rib_x: None, back_rib: None,
            machining_notes: Vec::new(), reliefs: Vec::new(), frame: across(V3::Z), z: [0.0; 2], cuts: Vec::new(), tol }
    }

    /// The next face that looks away from a point, and how far it is. A slanted face counts only if there is no other one, and with
    /// some room, because a hole meets it earlier at its side.
    fn behind(&self, at: V3, dir: V3) -> Option<(f64, usize)> {
        let depth = |i: usize, slanted: bool| {
            let f = &self.solid.faces[i];
            let Surface::Plane { origin, normal, .. } = &f.surface else { return None };
            let n = if f.same_sense { *normal } else { -*normal };
            let depth = (*origin - at).dot(dir);
            let inside = || {
                let p = plane_points(f, &[at + dir * depth])[0];
                f.loops.iter().enumerate().all(|(k, l)| crate::mesh::point_in_poly(p, &plane_points(f, &self.solid.loop_poly(l))) == (k == 0))
            };
            if !slanted {
                return (n.dot(dir) > 1.0 - 1e-9 && depth > 1e-6 && inside()).then_some((depth, i));
            }
            let c = n.dot(dir);
            let depth = (*origin - at).dot(n) / c;
            let there = || {
                let p = plane_points(f, &[at + dir * depth])[0];
                f.loops.iter().enumerate().all(|(k, l)| crate::mesh::point_in_poly(p, &plane_points(f, &self.solid.loop_poly(l))) == (k == 0))
            };
            let room = 5.0 * (1.0 / (c * c) - 1.0).max(0.0).sqrt();
            (c > 0.2 && depth > room + 1.0 && there()).then_some((depth - room, i))
        };
        let next = |slanted: bool| (0..self.solid.faces.len()).filter_map(|i| depth(i, slanted)).min_by(|a, b| a.0.total_cmp(&b.0));
        next(false).or_else(|| next(true))
    }

    /// Way through the material from a point on a face to its other side.
    pub fn depth_at(&self, at: V3, dir: V3) -> Option<f64> {
        self.behind(at, dir).map(|b| b.0)
    }

    pub fn can_drill(&self, at: V3, dir: V3, steps: &[(Bore, f64)], through: bool) -> bool {
        self.cut(at, dir, steps, through).is_some()
    }

    /// Makes a hole with steps, each of them with a shape and a length.
    pub fn drill(&mut self, at: V3, dir: V3, steps: &[(Bore, f64)], through: bool) -> Result<(), String> {
        let (cut, entry, exit) = self.cut(at, dir, steps, through).ok_or_else(|| {
            format!("Ø{:.1} 的孔在 ({:.1}, {:.1}, {:.1}) 放不下，會碰到邊緣或別的孔 (a hole does not fit)", 2.0 * steps[0].0.r, at.x, at.y, at.z)
        })?;
        let x = if dir.x.abs() > 0.5 { V3::Y } else { V3::X };
        let frame = Frame::new(at, dir, x);
        let shapes: Vec<(Path, [f64; 2])> = cut
            .steps
            .iter()
            .map(|(b, z)| (b.path(&frame), *z))
            .collect();
        feature(&mut self.solid, &frame, &shapes, false, entry, exit, self.tol);
        self.cuts.push(cut);
        Ok(())
    }

    pub fn finished(self) -> Result<Solid, String> {
        finished(self.solid)
    }
}

/// Adds a hole or (`boss`) something that stands on a face. The shapes follow each other along the Z axis of the frame. The solid
/// has to be `finished` afterwards.
fn feature(s: &mut Solid, frame: &Frame, shapes: &[(Path, [f64; 2])], boss: bool, entry: usize, exit: Option<usize>, tol: f64) {
    let mut part = Solid::default();
    let rims: Vec<[Vec<OEdge>; 2]> = shapes.iter().map(|(path, z)| walls(&mut part, path, *z, boss, tol)).collect();
    let size = |p: &Path| p.0.iter().map(|g| g.start().xy_norm()).fold(0.0, f64::max);
    for i in 1..shapes.len() {
        let wider = size(&shapes[i].0) > size(&shapes[i - 1].0);
        let (before, after) = (rims[i - 1][1].clone(), rims[i][0].clone());
        flat(&mut part, shapes[i].1[0], wider != boss, if wider { vec![after, before] } else { vec![before, after] });
    }
    let last = rims.len() - 1;
    if exit.is_none() {
        flat(&mut part, shapes[last].1[1], boss, vec![rims[last][1].clone()]);
    }
    let shift = s.append(part.mapped(frame));
    let raised = |rim: &Vec<OEdge>| rim.iter().map(|(e, f)| (e + shift, *f)).collect::<Vec<OEdge>>();
    for (face, rim) in [(Some(entry), &rims[0][0]), (exit, &rims[last][1])] {
        if let Some(i) = face {
            s.faces[i].loops.push(raised(rim));
            s.faces[i].mesh = FaceMesh::Planar;
        }
    }
}

/// Outlines on top of each other along Z, each with its length, and a hole through all of them.
pub fn stack(sections: &[(Path, f64)], bore: Option<Path>, tol: f64) -> Result<Solid, String> {
    let mut s = Solid::default();
    let mut z = 0.0;
    let size = |p: &Path| p.polyline(0.1).iter().map(|q| q.xy_norm()).fold(0.0, f64::max);
    let mut rims = Vec::new();
    for (path, length) in sections {
        rims.push(walls(&mut s, path, [z, z + length], true, tol));
        z += length;
    }
    let hole = bore.map(|b| walls(&mut s, &b, [0.0, z], false, tol));
    let last = rims.len() - 1;
    for (level, up) in [(0, false), (1, true)] {
        let mut loops = vec![rims[if up { last } else { 0 }][level].clone()];
        loops.extend(hole.as_ref().map(|h| h[level].clone()));
        flat(&mut s, if up { z } else { 0.0 }, up, loops);
    }
    let mut at = 0.0;
    for i in 1..sections.len() {
        at += sections[i - 1].1;
        let wider = size(&sections[i].0) > size(&sections[i - 1].0);
        let (before, after) = (rims[i - 1][1].clone(), rims[i][0].clone());
        flat(&mut s, at, !wider, if wider { vec![after, before] } else { vec![before, after] });
    }
    finished(s)
}

/// Adds shapes on the face at the origin of the frame, whose Z axis looks away from the material, and keeps the solid complete.
pub fn with_boss(mut s: Solid, frame: &Frame, shapes: &[(Path, f64)], tol: f64) -> Result<Solid, String> {
    let mut z = 0.0;
    let shapes: Vec<(Path, [f64; 2])> = shapes
        .iter()
        .map(|(p, l)| {
            z += l;
            (p.clone(), [z - l, z])
        })
        .collect();
    let outline: Vec<V3> = shapes[0].0.polyline(0.05).into_iter().map(|p| frame.point(p)).collect();
    let entry = face_at(&s, frame.o, frame.z, &outline).ok_or("內部錯誤：凸台不在平面上 (a boss is not on a face)")?;
    feature(&mut s, frame, &shapes, true, entry, None, tol);
    finished(s)
}

/// Cuts pockets into the face at the origin of the frame, whose Z axis looks into the material.
pub fn with_pocket(mut s: Solid, frame: &Frame, shapes: &[(Path, f64)], tol: f64) -> Result<Solid, String> {
    let mut z = 0.0;
    let shapes: Vec<(Path, [f64; 2])> = shapes
        .iter()
        .map(|(p, l)| {
            z += l;
            (p.clone(), [z - l, z])
        })
        .collect();
    let outline: Vec<V3> = shapes[0].0.polyline(0.05).into_iter().map(|p| frame.point(p)).collect();
    let entry = face_at(&s, frame.o, -frame.z, &outline).ok_or("內部錯誤：凹槽不在平面上 (a pocket is not on a face)")?;
    feature(&mut s, frame, &shapes, false, entry, None, tol);
    finished(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::mesh_solid;

    fn volume(mut s: Solid) -> f64 {
        let m = mesh_solid(&mut s).unwrap();
        assert_eq!(m.open_edges(), 0);
        m.volume()
    }

    #[test]
    fn plates_with_holes() {
        let outline = Path::slot(30.0, 10.0);
        let holes = [Path::circle(V3::ZERO, 4.0), Path::polygon(&[v2(28.0, -2.0), v2(32.0, -2.0), v2(32.0, 2.0), v2(28.0, 2.0)])];
        let v = volume(plate(&outline, &holes, [-1.0, 4.0], 1e-4).unwrap());
        let area = PI * 100.0 + 600.0 - PI * 16.0 - 16.0;
        assert!((v / (5.0 * area) - 1.0).abs() < 1e-4, "{v} {}", 5.0 * area);
    }

    #[test]
    fn turned_parts() {
        let v = volume(revolve(&[(3.0, 0.0), (4.0, 1.0), (4.0, 6.0), (2.0, 6.0), (2.0, 9.0), (5.0, 9.0), (5.0, 10.0)], 1e-4).unwrap());
        let exact = PI * (37.0 / 3.0 + 80.0 + 12.0 + 25.0);
        assert!((v / exact - 1.0).abs() < 2e-4, "{v} {exact}");
    }

    /// An arc that runs clockwise makes a hollow in the outline.
    #[test]
    fn hollow_arcs() {
        let path = Path(vec![
            Seg::Line { a: v2(0.0, 0.0), b: v2(20.0, 0.0) },
            Seg::Line { a: v2(20.0, 0.0), b: v2(20.0, 10.0) },
            Seg::Line { a: v2(20.0, 10.0), b: v2(15.0, 10.0) },
            Seg::Arc { c: v2(10.0, 10.0), r: 5.0, from: 0.0, to: -PI },
            Seg::Line { a: v2(5.0, 10.0), b: v2(0.0, 10.0) },
            Seg::Line { a: v2(0.0, 10.0), b: v2(0.0, 0.0) },
        ]);
        let v = volume(plate(&path, &[], [0.0, 2.0], 1e-4).unwrap());
        assert!((v - 2.0 * (200.0 - 12.5 * PI)).abs() < 0.02, "{v}");
    }

    /// Holes from all sides, with steps, blind and through.
    #[test]
    fn drilled_blocks() {
        let mut b = Body::new(V3::X, Path::rounded_box(v2(-30.0, -10.0), v2(30.0, 40.0), 4.0), Vec::new(), [100.0, 120.0], 1e-4).unwrap();
        b.drill(v3(100.0, 0.0, 15.0), V3::X, &[(round(11.0), 14.0), (round(9.0), 0.0)], true).unwrap();
        b.drill(v3(120.0, 20.0, 15.0), -V3::X, &[(round(4.0), 5.0), (slotted(2.0, V3::Z * 1.0), 0.0)], true).unwrap();
        b.drill(v3(110.0, 30.0, 0.0), -V3::Y, &[(round(2.1), 12.0)], false).unwrap();
        b.drill(v3(110.0, 5.0, -10.0), V3::Z, &[(round(2.5), 10.0)], false).unwrap();
        // into the bore, over the edge, into another hole
        assert!(!b.can_drill(v3(105.0, 0.0, -10.0), V3::Z, &[(round(2.5), 25.0)], false));
        assert!(!b.can_drill(v3(118.0, 5.0, 40.0), -V3::Z, &[(round(2.5), 5.0)], false));
        assert!(!b.can_drill(v3(110.0, 30.0, 2.0), -V3::Y, &[(round(2.1), 12.0)], false));
        let v = volume(b.finished().unwrap());
        let block = 20.0 * (3000.0 - (4.0 - PI) * 16.0);
        let slot = PI * 16.0 * 5.0 + (PI * 4.0 + 8.0) * 15.0;
        let exact = block - PI * (121.0 * 14.0 + 81.0 * 6.0) - slot - PI * (2.1f64.powi(2) * 12.0 + 2.5f64.powi(2) * 10.0);
        assert!((v / exact - 1.0).abs() < 1e-4, "{v} {exact}");
    }

    #[test]
    fn stacks_and_bosses() {
        let s = stack(&[(Path::circle(V3::ZERO, 8.0), 1.0), (Path::hexagon(10.0), 7.0), (Path::circle(V3::ZERO, 8.0), 1.0)], Some(Path::circle(V3::ZERO, 2.5)), 1e-4).unwrap();
        let top = Frame::new(v3(0.0, 0.0, 9.0), V3::Z, V3::X);
        assert!(with_boss(s.clone(), &top, &[(Path::circle(V3::ZERO, 1.0), 2.0)], 1e-4).is_err());
        let hexagon = 0.5 * 3f64.sqrt() * 100.0;
        let exact = 2.0 * PI * 64.0 + 7.0 * hexagon - 9.0 * PI * 6.25;
        let v = volume(s);
        assert!((v / exact - 1.0).abs() < 1e-4, "{v} {exact}");
        let s = plate(&Path::chamfered(20.0, 20.0, 3.0), &[], [0.0, 5.0], 1e-4).unwrap();
        let s = with_boss(s, &Frame::new(v3(0.0, 0.0, 5.0), V3::Z, V3::X), &[(Path::circle(V3::ZERO, 5.0), 2.0), (Path::circle(V3::ZERO, 2.0), 10.0)], 1e-4).unwrap();
        let s = with_pocket(s, &Frame::new(v3(7.0, 0.0, 5.0), -V3::Z, V3::X), &[(Path::hexagon(2.0), 3.0)], 1e-4).unwrap();
        let exact = 5.0 * (400.0 - 18.0) + PI * 90.0 - 3.0 * 0.5 * 3f64.sqrt() * 4.0;
        let v = volume(s);
        assert!((v / exact - 1.0).abs() < 1e-4, "{v} {exact}");
    }
}
