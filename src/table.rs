//! A table with two axes: X below, Y across it. Both are laid out as single axes; here they are put together with plates, uprights
//! and gussets.
//!
//! X travels along +X and Y along +Y. An axis on its side is turned by 90° about its direction of travel. The screws are chosen so that
//! everything can be put together: uprights and gussets onto the connecting plate, then the Y axis, then all of it onto the X axis.

use crate::asm::*;
use crate::catalog::*;
use crate::capacity::Capacity;
use crate::failure::Weak;
use crate::clash::{Clash, clashes};
use crate::geom::*;
use crate::calc::{Twin, turning};
use crate::layout::{Dims, Layout, Links, Pad, Port, layout_on, least_teeth, put_coupler, rack_hint, up_to};
use crate::model::{Model, Row, mass, rows};
use crate::params::*;
use crate::parts;
use crate::solids::*;
use crate::tablecalc::{LinkCalc, Loads, link_calc, link_needs, loads};
use std::f64::consts::TAU;
use std::sync::{Arc, OnceLock};

/// Free space between parts that pass each other.
pub(crate) const GAP: f64 = 2.0;
/// Depth of the gussets of the connection and of the feet.
pub(crate) const RIB: f64 = 40.0;
/// Half of the length of a foot.
const FOOT: f64 = 36.0;
/// How far the plate below a raised flat axis stands out at both sides, for the screws to the machine.
const FLANGE: f64 = 24.0;
/// Up to this height the riser on a carriage is one block; the screws would be too long for a higher one.
pub(crate) const SOLID: f64 = 42.0;

/// Diameters of long shafts.
pub const LINK_SHAFTS: [f64; 7] = [8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 30.0];
/// By how much the lower axes are nearer to each other than the long belt would be tight at [mm]. The idler takes the rest.
const SLACK: f64 = 0.15;

/// The link between the two lower axes, if one motor drives both [mm].
#[derive(Clone, Debug)]
pub struct LinkDims {
    pub kind: Link,
    /// Between the middles of the pulleys of the long belt, or between the ends of the shafts that the long one connects.
    pub distance: f64,
    /// Length of the belt or of the long shaft.
    pub length: f64,
    /// Teeth of the pulleys and of the belt, and whether this belt is a stock length.
    pub teeth: u32,
    pub belt_teeth: u32,
    pub stock: bool,
    /// Diameter of the long shaft, and outer diameter, length and rated torque [N·m] of its couplings.
    pub shaft: f64,
    pub coupler: [f64; 3],
}

/// Main dimensions of the connection [mm].
#[derive(Clone, Debug)]
pub struct TableDims {
    /// Everything together, with the carriages in the middle.
    pub size: [f64; 3],
    pub plate: f64,
    /// Block on the lower carriage, below the connecting plate or behind its upright; 0 if there is none.
    pub riser: f64,
    /// Half of the connecting plate along Y.
    pub half: f64,
    /// Distance of the connections of the H type; 0 for a cross.
    pub legs: f64,
    /// Face of the upper carriage, or its middle if it looks sideways, above the lowest point.
    pub face: f64,
    /// Middles of the connections along Y.
    pub pads: Vec<f64>,
    /// Where the axes are.
    pub lower: Vec<Frame>,
    pub upper: Frame,
    pub link: Option<LinkDims>,
    /// Height of what the machine stands on, in the coordinates of its parts.
    pub ground: f64,
}

/// The finished table without what its Y carriage carries.
pub(crate) struct Stage<'a> {
    pub parts: &'a [Part],
    pub items: &'a [Item],
    /// The Y axis and where it is.
    pub y: &'a Layout,
    pub at: Frame,
    pub ground: f64,
}

/// What the Y carriage carries besides the load of the spec: its mass, and its center of gravity in the world with the carriages in the
/// middle, for all places of its own carriage that have to be looked at.
#[derive(Clone, Debug)]
pub(crate) struct Top {
    pub mass: f64,
    pub centers: Vec<V3>,
}

pub struct Table {
    pub spec: TableSpec,
    /// X and Y; the load of X is what its carriage has to move.
    pub axes: [Model; 2],
    /// The second lower axis of the H type, if its motor is at another place than that of the first one.
    pub second: Option<Model>,
    pub parts: Arc<Vec<Part>>,
    pub items: Arc<Vec<Item>>,
    pub dims: TableDims,
    pub loads: Loads,
    pub link: Option<LinkCalc>,
    pub notes: Vec<String>,
    pub(crate) fixed: Fixed,
    clashes: OnceLock<Vec<Clash>>,
    pub(crate) capacity: OnceLock<Vec<Capacity>>,
    pub(crate) failures: OnceLock<Vec<Weak>>,
}

/// What does not change with the loads, for calculating again without making the parts.
#[derive(Clone)]
pub(crate) struct Fixed {
    first_joint: usize,
    lower: Vec<Dims>,
    /// What a link adds to the motor: moving parts of the second axis, turning parts, and efficiency.
    twin: Option<Twin>,
    /// Turning parts of the second lower axis.
    second: f64,
    pub top: Option<Top>,
}

impl Top {
    /// With another mass at `places`, one for each center.
    pub fn plus(&self, more: f64, places: &[V3]) -> Top {
        let mass = self.mass + more;
        Top { mass, centers: self.centers.iter().zip(places).map(|(c, p)| (*c * self.mass + *p * more) * (1.0 / mass)).collect() }
    }
}

/// One of the lower axes.
struct Leg {
    /// Middle of the connection along Y.
    y: f64,
    /// Side to which a carriage looks that looks sideways: 1 is +Y.
    n: f64,
    at: Frame,
    /// Which of the lower layouts.
    of: usize,
}

/// A lower axis and what the connection on its carriage looks like.
struct Under {
    l: Layout,
    /// Middles of its feet along X; none if it lies on the machine.
    feet: Vec<f64>,
    on_side: bool,
    /// Places of the payload screws.
    px: f64,
    py: f64,
    /// Height of the base, and of the connection above it: the carriage with the block on it.
    bh: f64,
    ct: f64,
    block: f64,
    /// Half of the connecting plate along Y, and half of the upright along X.
    half: f64,
    half_x: f64,
    /// Where the screws of the upper axis may be, from the middle of the connection.
    along: Vec<f64>,
    /// How far the connection and the feet reach at least, and how much space there has to be.
    reach: f64,
    wide: f64,
}

impl Under {
    /// `t`: thickness of the plates.
    fn new(s: &TableSpec, l: Layout, feet: Vec<f64>, on_side: bool, t: f64) -> Result<Under, String> {
        let d = &l.dims;
        let Some(first) = l.links.payload.first() else {
            return Err("X 軸的滑台上沒有空位鎖連接板，請把滑台加長或加寬 (no room for the connecting plate on the carriage)".into());
        };
        let (px, py) = (first.x.abs(), first.y.abs());
        let (bh, wc, y_side) = (d.base_height, d.carriage[1], s.y_pose == Pose::OnSide);
        let top = d.carriage_z + d.carriage[2];
        let half_x = (px + 12.0).max(40.0);
        // a block on a sideways carriage, if its upright would meet the end plates or an offset motor
        let mut block = 0.0;
        if on_side {
            let pass = 0.5 * d.usable_travel + s.x.crash() + half_x;
            let own = Frame::new(V3::ZERO, V3::Z, V3::X);
            let high = most(edges(&l, &own).into_iter().filter(|e| !e.0).filter_map(|e| between(e.1, V3::X, [-pass, pass])).flatten().map(|p| p.z));
            if high + GAP > top {
                block = up_to(high + GAP - top, 1.0).max(6.0);
            }
        }
        let ct = top + block;
        // half of the connecting plate along Y, and where the upright of a sideways carriage stands on it
        let half = if on_side { 0.5 * (bh + ct + t + RIB) } else if y_side { (0.5 * wc).max(46.0) } else { 0.5 * wc + 24.0 };
        let band = [bh + ct - half, bh + ct - half + t];
        let along: Vec<f64> = if y_side {
            down(half - t - 10.0, 14.0, 2.0)
        } else if on_side {
            let apart = |v: f64| v < band[0] - 7.0 || v > band[1] + 7.0;
            down(half - 9.0, 14.0, 1.0).into_iter().filter(|a| apart(*a) && apart(-a)).collect()
        } else {
            // beside the carriage, where the screws can be reached from below
            down(half - 10.0, 0.5 * wc + 7.5, 1.0)
        };
        let mut reach = if on_side { half + t + RIB } else { half };
        let mut wide = if on_side { reach } else { 0.5 * d.base_width.max(wc) + 8.0 };
        if !on_side && !feet.is_empty() {
            let foot = 0.5 * d.base_width + FLANGE;
            (reach, wide) = (reach.max(foot), wide.max(foot));
        }
        Ok(Under { l, feet, on_side, px, py, bh, ct, block, half, half_x, along, reach, wide })
    }
}

/// All points of an axis in the world, and whether they move with the carriage.
pub(crate) fn cloud(l: &Layout, at: &Frame) -> Vec<(bool, V3)> {
    let mut out = Vec::new();
    for i in &l.items {
        let to = i.place.mover();
        out.extend(l.parts[i.part].mesh.faces.iter().flat_map(|f| &f.pts).map(|p| (i.motion.rides(), at.point(to(*p)))));
    }
    out
}

/// All edges of an axis in the world, and whether they move with the carriage.
pub(crate) fn edges(l: &Layout, at: &Frame) -> Vec<(bool, [V3; 2])> {
    let mut out = Vec::new();
    for i in &l.items {
        let to = i.place.mover();
        for f in &l.parts[i.part].mesh.faces {
            let pts: Vec<V3> = f.pts.iter().map(|p| at.point(to(*p))).collect();
            out.extend((0..pts.len()).map(|k| (i.motion.rides(), [pts[k], pts[(k + 1) % pts.len()]])));
        }
    }
    out
}

/// Both ends of what an edge has between two planes across `n`. A long part has no corner there, but it is there.
pub(crate) fn between([p, q]: [V3; 2], n: V3, [a, b]: [f64; 2]) -> Option<[V3; 2]> {
    let (u, v) = (p.dot(n), q.dot(n));
    if u.max(v) < a || u.min(v) > b {
        return None;
    }
    let cut = |w: f64| if (v - u).abs() < 1e-9 { p } else { p + (q - p) * ((w - u) / (v - u)) };
    Some([if u < a { cut(a) } else if u > b { cut(b) } else { p }, if v < a { cut(a) } else if v > b { cut(b) } else { q }])
}

pub(crate) fn most(all: impl Iterator<Item = f64>) -> f64 {
    all.fold(f64::NEG_INFINITY, f64::max)
}

/// Numbers from `a` down to `b`.
pub(crate) fn down(a: f64, b: f64, step: f64) -> Vec<f64> {
    (0..).map(|i| a - step * i as f64).take_while(|v| *v >= b - 1e-9).collect()
}

/// Two plates at a right angle with gussets behind the second one.
pub(crate) struct Corner<'a> {
    /// Origin at the edge on the side of the gussets, Z into the height of the upright, X to the gussets.
    pub(crate) j: Frame,
    /// The plate below the origin, and the upright.
    pub(crate) plate: usize,
    pub(crate) upright: usize,
    /// Thicknesses of both.
    pub(crate) tp: f64,
    pub(crate) t: f64,
    pub(crate) height: f64,
    /// Half of the length of the upright along Y.
    pub(crate) half: f64,
    /// Depth of the gussets.
    pub(crate) rib: f64,
    /// Screw heads that stay free: on the upright (y, z) and on the plate (x, y).
    pub(crate) on_upright: Vec<(f64, f64)>,
    pub(crate) on_plate: Vec<(f64, f64)>,
    /// Whether a screw head may be at this point of the lower side of the plate, in the world.
    pub(crate) free: &'a dyn Fn(V3) -> bool,
    pub(crate) name: &'a str,
}

impl Corner<'_> {
    /// Places of the gussets along Y.
    pub(crate) fn build(&self, a: &mut Asm) -> Result<Vec<f64>, String> {
        let (j, t) = (&self.j, self.t);
        let m = if t < 15.0 { M5 } else { M6 };
        let near = 0.5 * t + 6.0;
        let under = |x: f64, y: f64| j.point(v3(x, y, -self.tp));
        let parts = [0.6, 0.5, 0.7, 0.4];
        let mut found = None;
        'search: for share in [0.75, 0.6, 0.45, 0.35] {
            let gz = (share * self.height).clamp(22.0, 90.0);
            if gz > self.height {
                continue;
            }
            let fits = |y: f64| {
                self.on_upright.iter().all(|(v, z)| z - 6.0 > gz || (v - y).abs() >= near)
                    && self.on_plate.iter().all(|(x, v)| *x < -6.0 || x - 6.0 > self.rib || (v - y).abs() >= near)
                    && parts.iter().any(|k| (self.free)(under(k * self.rib, y)))
            };
            for y in down(self.half - 0.5 * t, 0.8 * t, 1.0) {
                if fits(y) && fits(-y) {
                    found = Some((gz, vec![-y, y]));
                    break 'search;
                }
            }
            if fits(0.0) {
                found = Some((gz, vec![0.0]));
                break;
            }
        }
        let (gz, ys) = found.ok_or_else(|| format!("{}旁邊沒有空位放肋板，請把滑台或底座加寬 (no room for gussets)", self.name))?;
        // the upright first: its screws are the ones that carry
        let layers = [Layer::Clear(self.plate, V3::ZERO), Layer::Tap(self.upright, 14.0)];
        let mut wanted = vec![-(self.half - 9.0), self.half - 9.0];
        if self.half > 40.0 {
            wanted.push(0.0);
        }
        let mut count = 0;
        for y in wanted {
            let inward = if y > 0.0 { -1.0 } else { 1.0 };
            let points: Vec<V3> = (0..16).map(|i| under(-0.5 * t, y + inward * 1.5 * i as f64)).filter(|p| (self.free)(*p)).collect();
            count += a.bolt_first(m, &points, j.z, &layers, Head::Flush)?.is_some() as u32;
        }
        if count < 2 {
            return Err(format!("{}鎖不到連接板上，請把滑台或底座加寬 (no room for the screws of an upright)", self.name));
        }
        let axis = v3(j.y.x.abs(), j.y.y.abs(), j.y.z.abs());
        let f = across(axis);
        for y in &ys {
            let corners = [(0.0, 0.0), (self.rib, 0.0), (self.rib, 8.0), (8.0, gz), (0.0, gz)];
            let mut flat: Vec<V3> = corners.iter().map(|(x, z)| j.point(v3(*x, *y, *z))).map(|p| v2(p.dot(f.x), p.dot(f.y))).collect();
            let area: f64 = (0..flat.len()).map(|i| flat[i].cross(flat[(i + 1) % flat.len()]).z).sum();
            if area < 0.0 {
                flat.reverse();
            }
            let mid = j.point(v3(0.0, *y, 0.0)).dot(axis);
            let body = Body::new(axis, Path::polygon(&flat), vec![], [mid - 0.5 * t, mid + 0.5 * t], a.tol)?;
            let mut sizes = [gz, self.rib];
            sizes.sort_by(|a, b| b.total_cmp(a));
            let spec = format!("{} {}×{}×{}", a.plate_name(), plain(sizes[0], 1), plain(sizes[1], 1), plain(t, 1));
            let g = a.made(&format!("{}肋板", self.name), spec, PLATE, body);
            let below: Vec<V3> = parts.iter().map(|k| under(k * self.rib, *y)).filter(|p| (self.free)(*p)).collect();
            let behind: Vec<V3> = parts.iter().map(|k| j.point(v3(-t, *y, k * gz))).collect();
            for (points, dir, from) in [(below, j.z, self.plate), (behind, j.x, self.upright)] {
                let layers = [Layer::Clear(from, V3::ZERO), Layer::Tap(g, 14.0)];
                if a.bolt_first(m, &points, dir, &layers, Head::Flush)?.is_none() {
                    return Err(format!("{}的肋板沒有空位鎖螺絲 (no room for the screws of a gusset)", self.name));
                }
            }
        }
        Ok(ys)
    }
}

/// The same axis seen in a mirror as far as the choice between front and back goes.
fn flipped(s: &AxisSpec) -> AxisSpec {
    let other = |f: Face| if f == Face::Front { Face::Back } else { Face::Front };
    let mut s = s.clone();
    s.motor.face = other(s.motor.face);
    s.limits.left.face = other(s.limits.left.face);
    s.limits.right.face = other(s.limits.right.face);
    s
}

/// Where something stands out below the base of an axis, along its travel: a motor, for example.
pub(crate) fn hanging(l: &Layout) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for i in &l.items {
        let to = i.place.mover();
        let low = l.parts[i.part].mesh.faces.iter().flat_map(|f| &f.pts).map(|p| to(*p)).filter(|p| p.z < -l.dims.base_height - 0.05);
        let r = low.fold([f64::INFINITY, f64::NEG_INFINITY], |r, p| [r[0].min(p.x), r[1].max(p.x)]);
        if r[0] <= r[1] {
            // the motor of a rack travels with the carriage
            let way = if i.motion.rides() { l.dims.reach } else { 0.0 };
            out.push([r[0] - way, r[1] + way]);
        }
    }
    out
}

/// Whether something of this half length fits at `c` between the things that hang.
pub(crate) fn clear_of(c: f64, half: f64, things: &[[f64; 2]]) -> bool {
    things.iter().all(|[a, b]| c + half + GAP <= *a || c - half - GAP >= *b)
}

/// Middles of the feet of an axis on its side, clear of the things behind its base.
fn feet(d: &Dims, things: &[[f64; 2]]) -> Result<Vec<f64>, String> {
    let x = 0.5 * d.centered_span() - FOOT - 8.0;
    let short = "X 軸太短，立著時放不下腳座；請把行程加長，或把馬達改成不在底座背面 (the X axis is too short for its feet)";
    if x < 0.0 {
        return Err(short.into());
    }
    let inwards = |side: f64| down(x, 0.0, 1.0).into_iter().map(|v| side * v).find(|c| clear_of(*c, FOOT, things));
    match (inwards(-1.0), inwards(1.0)) {
        (Some(a), Some(b)) if b - a >= 2.0 * FOOT + 8.0 => Ok(vec![a, b]),
        (a, b) => {
            // one foot, as near to the middle as it can be
            let at = (0..=x as i64).flat_map(|v| [-v as f64, v as f64]).find(|c| clear_of(*c, FOOT, things));
            at.or(a).or(b).map(|c| vec![c]).ok_or(short.into())
        }
    }
}

/// An axis on its side with its feet.
fn with_feet(s: &AxisSpec, tol: f64, port: Option<&Port>) -> Result<(Layout, Vec<f64>), String> {
    let mut things = Vec::new();
    loop {
        let pads = |d: &Dims| -> Result<Vec<Pad>, String> {
            let pad = |c: f64| Pad { c, a: down(26.0, 14.0, 2.0), b: [8.0, 0.5 * d.base_width - 9.0] };
            Ok(feet(d, &things)?.into_iter().map(pad).collect())
        };
        let l = layout_on(s, tol, &pads, port)?;
        let at = feet(&l.dims, &things)?;
        let found = hanging(&l);
        if !things.is_empty() || at.iter().all(|c| clear_of(*c, FOOT, &found)) {
            return Ok((l, at));
        }
        things = found;
    }
}

/// How far something hangs below the base of an axis.
pub(crate) fn under_base(l: &Layout) -> f64 {
    let own = Frame::new(V3::ZERO, V3::Z, V3::X);
    (cloud(l, &own).iter().map(|(_, p)| -p.z).fold(f64::NEG_INFINITY, f64::max) - l.dims.base_height).max(0.0)
}

/// A riser on a carriage that would be too high for one block with screws through it: a plate and two walls along X.
/// `z`: top of the carriage, bottom and top of the connecting plate. `covered`: where parts stand on that plate.
#[allow(clippy::too_many_arguments)]
fn stand(a: &mut Asm, plate: usize, [long, wide]: [f64; 2], y0: f64, [low, z0, z1]: [f64; 3], t: f64, payload: &[V3], thread: Layer, covered: &[[f64; 4]]) -> Result<(), String> {
    let t = t.max(12.0);
    let (hx, hy, top) = (0.5 * long, 0.5 * wide, low + t);
    let bottom = a.block("滑座墊高底板", TABLE, V3::Z, v3(-hx, y0 - hy, low), v3(hx, y0 + hy, top), 0.0)?;
    for p in payload {
        a.bolt(M5, p.with_z(top), -V3::Z, &[Layer::Clear(bottom, V3::ZERO), thread], Head::Flush)?;
    }
    // the walls stand beside the heads of these screws
    let py = most(payload.iter().map(|p| (p.y - y0).abs()));
    let outside = hy - 0.5 * t;
    let inside = py - 5.5 - 0.5 * t;
    let y = if outside - 0.5 * t >= py + 5.5 { outside } else { inside };
    if y < 0.5 * t + 1.0 {
        return Err("滑台太窄，放不下滑座墊高的兩片側板；請把滑台加寬或改用底板墊高 (the carriage is too narrow for a high riser)".into());
    }
    let along = |side: f64, y: f64, z: f64| -> Vec<V3> { down(hx - 8.0, 6.0, 1.0).into_iter().map(|x| v3(side * x, y, z)).collect() };
    for y in [y0 - y, y0 + y] {
        let wall = a.block("滑座墊高側板", TABLE, V3::Y, v3(-hx, y - 0.5 * t, top), v3(hx, y + 0.5 * t, z0), 0.0)?;
        let (mut feet, mut heads) = (0, 0);
        for side in [-1.0, 1.0] {
            feet += a.bolt_first(M5, &along(side, y, low), V3::Z, &[Layer::Clear(bottom, V3::ZERO), Layer::Tap(wall, 12.0)], Head::Flush)?.is_some() as u32;
            let free = |p: &V3| covered.iter().all(|[x0, x1, y0, y1]| p.x < x0 - 6.0 || p.x > x1 + 6.0 || p.y < y0 - 6.0 || p.y > y1 + 6.0);
            let points: Vec<V3> = along(side, y, z1).into_iter().filter(free).collect();
            heads += a.bolt_first(M5, &points, -V3::Z, &[Layer::Clear(plate, V3::ZERO), Layer::Tap(wall, 12.0)], Head::Flush)?.is_some() as u32;
        }
        if feet < 2 || heads == 0 {
            return Err("滑座墊高的側板沒有空位鎖螺絲；請把滑台加長或改用底板墊高 (no room for the screws of the riser on the carriage)".into());
        }
    }
    Ok(())
}

/// Half of the length along X that the connecting plate needs for its screws. On a flat axis it stays within the carriage, which
/// comes close to the end plates.
fn plate_half(u: &Under) -> f64 {
    if u.on_side { u.half_x } else { (u.px + 10.0).min((u.px + 7.0).max(0.5 * u.l.dims.carriage[0])) }
}

/// Blocks below a flat axis whose twin stands on its side, so that both connections have the same height.
fn raise(a: &mut Asm, u: &Under, leg: &Leg, [floor, t]: [f64; 2], (screw, layer): (Metric, Layer)) -> Result<(), String> {
    let (w, bottom) = (0.5 * u.l.dims.base_width, leg.at.o.z - u.bh);
    for c in u.feet.iter().copied() {
        let own: Vec<V3> = u.l.links.seats.iter().map(|p| leg.at.point(*p)).filter(|p| (p.x - c).abs() < FOOT).collect();
        let block = a.block("墊高座", SILVER, V3::Z, v3(c - FOOT, leg.y - w, floor), v3(c + FOOT, leg.y + w, bottom), 0.0)?;
        for p in &own {
            a.bolt(screw, p.with_z(floor), V3::Z, &[Layer::Clear(block, V3::ZERO), layer], Head::Flush)?;
        }
        let plate = a.block("墊高座底板", SILVER, V3::Z, v3(c - FOOT, leg.y - w - FLANGE, floor - t), v3(c + FOOT, leg.y + w + FLANGE, floor), 4.0)?;
        for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            a.drill(plate, v3(c + 24.0 * x, leg.y + y * (w + 0.5 * FLANGE), floor), -V3::Z, &[(round(0.5 * M8.clear), 0.0)], true)?;
        }
        let layers = [Layer::Clear(plate, V3::ZERO), Layer::Tap(block, (bottom - floor - 1.0).min(14.0))];
        let mut count = 0;
        for (x, y) in [(1.0, 1.0), (-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0)] {
            let points: Vec<V3> = (0..20).flat_map(|i| (0..14).map(move |k| (i, k))).map(|(i, k)| v3(c + x * (FOOT - 7.0 - 1.5 * k as f64), leg.y + y * (w - 7.0 - 1.5 * i as f64), floor - t)).filter(|p| (p.y - leg.y) * y > 0.0).collect();
            count += a.bolt_first(M5, &points, V3::Z, &layers, Head::Flush)?.is_some() as u32;
        }
        if count < 2 {
            return Err("墊高座沒有空位鎖底板，請把 X 軸底座加寬 (no room for the screws below a raised axis)".into());
        }
    }
    Ok(())
}

/// Adds an axis to the parts of the table.
pub(crate) fn join(parts: &mut Vec<Part>, items: &mut Vec<Item>, l: &Layout, at: &Frame, of: Of, name: &str) {
    let index: Vec<usize> = l
        .parts
        .iter()
        .map(|p| {
            let title = if p.source == Source::Made { format!("{name}{}", p.name) } else { p.name.clone() };
            let same = |q: &Part| {
                let alike = || (q.mesh.volume() / p.mesh.volume() - 1.0).abs() < 1e-9 && q.mesh.faces.len() == p.mesh.faces.len();
                p.source != Source::Made && q.name == title && q.spec == p.spec && alike()
            };
            parts.iter().position(same).unwrap_or_else(|| {
                parts.push(Part { name: title, ..p.clone() });
                parts.len() - 1
            })
        })
        .collect();
    items.extend(l.items.iter().map(|i| {
        let to = |d: V3| at.dir(i.place.apply_dir(d));
        let place = Placement::facing(at.point(i.place.apply(V3::ZERO)), to(V3::Z), to(V3::X));
        Item { part: index[i.part], place, motion: i.motion, of }
    }));
}

/// The two standing X axes are mirrored in part: the parts they share are counted
/// together, the others get the number of their axis. The first `n` parts belong to the first one.
fn share(parts: &mut Vec<Part>, items: &mut [Item], n: usize) {
    let equal = |a: &Part, b: &Part| {
        let points = |p: &Part| p.mesh.faces.iter().flat_map(|f| f.pts.clone()).collect::<Vec<V3>>();
        let (a_pts, b_pts) = (points(a), points(b));
        a.name == b.name && a.spec == b.spec && a_pts.len() == b_pts.len() && a_pts.iter().zip(&b_pts).all(|(a, b)| (*a - *b).norm() < 1e-6)
    };
    let mut to: Vec<usize> = (0..parts.len()).collect();
    let mut twins = vec![false; parts.len()];
    for k in (n..parts.len()).filter(|k| parts[*k].source == Source::Made) {
        if let Some(q) = (0..n).find(|q| !twins[*q] && equal(&parts[*q], &parts[k])) {
            to[k] = q;
            (twins[q], twins[k]) = (true, true);
        }
    }
    for (k, p) in parts.iter_mut().enumerate() {
        if p.source == Source::Made && !twins[k] {
            p.name = p.name.replacen("X 軸", if k < n { "X1 軸" } else { "X2 軸" }, 1);
        }
    }
    // close the gaps
    let mut left = 0;
    let new: Vec<usize> = (0..parts.len()).map(|k| if to[k] == k { left += 1; left - 1 } else { new_of(&to, k) }).collect();
    items.iter_mut().for_each(|i| i.part = new[i.part]);
    let mut k = 0;
    parts.retain(|_| {
        k += 1;
        to[k - 1] == k - 1
    });
}

/// Place of a part among those that stay, for one that has gone.
fn new_of(to: &[usize], k: usize) -> usize {
    (0..to[k]).filter(|q| to[*q] == *q).count()
}

/// What both lower axes need for their link. `towards`: direction from one axis to the other in its own frame.
fn ports(s: &TableSpec, x: &AxisSpec, need: [f64; 2], towards: impl Fn(usize) -> V3) -> Result<[Port; 2], String> {
    let b = belt(s.link_belt);
    let screws = x.drive.kind == DriveKind::Screw;
    // the shaft that the link sits on
    let bore = if screws {
        let k = screw(x.drive.screw);
        match x.drive.units() {
            Some((_, free)) => free.journal[0],
            None if k.turned() => k.journal,
            None => k.d,
        }
    } else {
        belt(x.drive.belt).shaft.d
    };
    let teeth = if s.link_teeth > 0 { s.link_teeth } else { b.usual.max(least_teeth(&b, bore)) };
    if s.link == Link::Belt && teeth < least_teeth(&b, bore) {
        return Err(format!("連動帶輪只有 {teeth} 齒，Ø{bore} 的軸孔至少要 {0} 齒 (link_teeth must be at least {0})", least_teeth(&b, bore)));
    }
    let shaft = if s.link_shaft > 0.0 { s.link_shaft } else { need[0].max(bore) };
    let all = couplers(x.motor.coupler.kind);
    let fits = |c: &&CouplerSize| c.bore >= shaft.max(bore);
    let strong = |c: &&CouplerSize| c.rated(shaft.min(bore)) >= need[1];
    let coupler = all.iter().filter(fits).find(strong).or(all.iter().rfind(fits));
    let coupler = match coupler {
        Some(c) => *c,
        None if s.link == Link::Belt => all[0],
        None => return Err(format!("{}聯軸器裝不下 Ø{shaft} 的長軸，最大 Ø{}；請改小長軸或換聯軸器型式 (link_shaft is too large for the couplings)", x.motor.coupler.kind.label_zh(), all[all.len() - 1].bore)),
    };
    Ok([0, 1].map(|k| Port { link: s.link, motor: k == 0, towards: towards(k), belt: b, teeth, coupler, shaft }))
}

/// End of the link on one axis in the world: place, direction, turning vector and diameter of the shaft.
type End = (V3, V3, V3, f64);

/// The long belt around both pulleys, or the long shaft with its couplings.
fn long_link(a: &mut Asm, q: &Port, kind: CouplerKind, p1: End, p2: End) -> Result<LinkDims, String> {
    let (tol, along) = (a.tol, p2.0 - p1.0);
    let distance = along.norm();
    if (along.y - distance).abs() > 1e-6 || (p1.2 - p2.2).norm() > 1e-9 {
        return Err("兩支 X 軸的連動位置沒有對齊 (the ends of the link are not in line)".into());
    }
    let mut d = LinkDims { kind: q.link, distance, length: 0.0, teeth: 0, belt_teeth: 0, stock: false, shaft: 0.0, coupler: [0.0; 3] };
    if q.link == Link::Belt {
        let b = q.belt;
        let r = parts::pulley_radii(&b, q.teeth)[0];
        let n = ((parts::belt_length(distance + SLACK, [r, r])) / b.pitch).round() as u32;
        (d.teeth, d.belt_teeth, d.length) = (q.teeth, n, n as f64 * b.pitch);
        d.stock = closed_belts(b.pitch).contains(&n);
        let spec = format!("{} {} {n}T L={}", b.name, if d.stock { "閉口" } else { "訂製接合環形" }, plain(d.length, 1));
        a.bought("長皮帶（連動）", &spec, BELT, &Frame::new(p1.0, p1.1, V3::Y), || parts::belt_band(&b, [V3::ZERO, v2(distance, 0.0)], [r, r], tol))?;
        return Ok(d);
    }
    let c = q.coupler;
    let hub = 0.5 * (c.l - c.gap);
    let from = c.l - hub + 0.5;
    d.length = distance - 2.0 * from;
    d.shaft = q.shaft;
    d.coupler = [c.d, c.l, c.rated(q.shaft.min(p1.3))];
    if d.length < 2.0 * hub + 5.0 {
        return Err("兩支 X 軸太近，放不下長軸和兩個聯軸器；請把 Y 軸行程加長 (no room for the long shaft between the X axes)".into());
    }
    for p in [p1, p2] {
        a.motion = Motion::Spin(p.2.dot(p.1));
        put_coupler(a, kind, &c, [p.3, q.shaft], &Frame::new(p.0, p.1, V3::X))?;
    }
    a.motion = Motion::Spin(p1.2.y);
    let at = Frame::new(p1.0 + V3::Y * from, V3::Y, V3::X);
    a.bought("長軸（連動）", &format!("Ø{} L={}", q.shaft, plain(d.length, 1)), BRIGHT, &at, || parts::turned(&[(q.shaft, d.length)], [None, None], tol))?;
    a.motion = Motion::Fixed;
    Ok(d)
}

/// What holds the screws of the base of an axis.
pub(crate) fn seat(k: &Links) -> (Metric, Layer) {
    (k.seat_screw, k.seat_layer)
}

impl Table {
    /// Some parts belong to only one of the lower axes.
    pub fn items_differ(&self) -> bool {
        self.parts.iter().any(|p| p.name.starts_with("X2"))
    }

    /// The axes with their names: X, X2 if it is calculated on its own, and Y.
    pub fn named(&self) -> Vec<(&'static str, &Model)> {
        [("X", Some(&self.axes[0])), ("X2", self.second.as_ref()), ("Y", Some(&self.axes[1]))].into_iter().filter_map(|(n, m)| Some((n, m?))).collect()
    }

    pub fn build(s: &TableSpec, tol: f64) -> Result<Table, String> {
        Table::carrying(s, tol, 0.0, &mut |_| Ok(None))
    }

    /// A table whose Y carriage carries something that is made as soon as the place of that carriage is known. `lift`: how much higher
    /// than necessary a Y axis on its side is.
    pub(crate) fn carrying(s: &TableSpec, tol: f64, lift: f64, top: &mut dyn FnMut(&Stage) -> Result<Option<Top>, String>) -> Result<Table, String> {
        s.check()?;
        // what the long shaft has to carry is known only when everything is there
        let mut need = [0.0; 2];
        for _ in 0..3 {
            let t = Table::build_with(s, tol, need, lift, top)?;
            match link_needs(&t, need) {
                Some(more) => need = more,
                None => return Ok(t),
            }
        }
        Table::build_with(s, tol, need, lift, top)
    }

    /// `need`: least diameter of a long shaft, and least torque of its couplings.
    fn build_with(s: &TableSpec, tol: f64, need: [f64; 2], lift: f64, top: &mut dyn FnMut(&Stage) -> Result<Option<Top>, String>) -> Result<Table, String> {
        let y_side = s.y_pose == Pose::OnSide;
        let named = |name: &'static str| move |e: String| format!("{name} 軸：{e}");
        let linked = s.linked();
        let axis = s.lower();
        let (other, other_pose) = if linked { (s.lower_second(), s.x_pose) } else { s.second() };
        // which of the lower axes are on their side
        let on_side = [s.x_pose == Pose::OnSide, other_pose == Pose::OnSide];
        let two = s.kind == TableKind::H;
        let mixed = two && on_side[0] != on_side[1];
        // a flat axis beside a standing one has to be raised: it gets feet as well
        let low_carriage = mixed && s.raise == Raise::Carriage;
        let lower = |s: &AxisSpec, side: bool, port: Option<&Port>| -> Result<(Layout, Vec<f64>), String> {
            if low_carriage && !side {
                let l = layout_on(s, tol, &|_| Ok(Vec::new()), port)?;
                // the base lies on the machine like that of any flat axis, if nothing hangs below it
                if under_base(&l) < 0.01 {
                    return Ok((l, vec![]));
                }
            }
            if side || mixed { with_feet(s, tol, port) } else { layout_on(s, tol, &|_| Ok(Vec::new()), port).map(|l| (l, vec![])) }
        };
        // Linked belts turn the same way. Linked offset screws must be at the same height on upright axes.
        let mirrored = !(linked && (axis.drive.kind == DriveKind::Belt || axis.split_guide()));
        let sides: &[f64] = if two { &[-1.0, 1.0] } else { &[-1.0] };
        let looks = |k: usize| if !on_side[k] { 1.0 } else if mirrored { sides[k] } else { -1.0 };
        let ports = if linked { Some(ports(s, &axis, need, |k| if on_side[k] { V3::Z * -sides[k] * looks(k) } else { V3::Y * -sides[k] })?) } else { None };
        let port = |k: usize| ports.as_ref().map(|p| &p[k]);
        let first = lower(&axis, on_side[0], port(0)).map_err(named("X"))?;
        let t = if s.plate > 0.0 { s.plate } else if first.0.dims.carriage[2] <= 12.0 { 12.0 } else { 15.0 };
        let mut lowers = vec![Under::new(s, first.0, first.1, on_side[0], t)?];
        if two && (on_side[1] || linked || mixed || other != axis) {
            let (l, feet) = lower(&if on_side[1] && mirrored { flipped(&other) } else { other.clone() }, on_side[1], port(1)).map_err(named("X2"))?;
            lowers.push(Under::new(s, l, feet, on_side[1], t)?);
        }
        let under = |k: usize| &lowers[k.min(lowers.len() - 1)];
        // the lower axes; the height of an upright axis is that of the middle of its carriage
        let place = |y: f64, k: usize| {
            let (n, of, u) = (looks(k), k.min(lowers.len() - 1), under(k));
            if u.on_side {
                let o = v3(0.0, y - n * 0.5 * (u.ct + t + RIB - u.bh), 0.0);
                Leg { y, n, at: Frame::new(o, V3::Y * n, V3::X), of }
            } else {
                Leg { y, n, at: Frame::new(v3(0.0, y, 0.0), V3::Z, V3::X), of }
            }
        };
        // how far the lower axes and their feet reach to the front and to the back of their connection
        let extent: Vec<[f64; 2]> = (0..sides.len())
            .map(|k| {
                let l = place(0.0, k);
                cloud(&under(k).l, &l.at).iter().fold([under(k).reach; 2], |r, (_, p)| [r[0].max(-p.y), r[1].max(p.y)])
            })
            .collect();
        // how much farther apart than the connections the ends of the link are
        let port_at = |leg: &Leg| lowers[leg.of].l.links.port.map(|p| (leg.at.point(p.at), leg.at.dir(p.dir), leg.at.dir(p.omega), p.bore));
        let more = if linked { [0, 1].map(|k| port_at(&place(0.0, k)).map_or(0.0, |p| p.0.y)) } else { [0.0; 2] };
        let more = more[1] - more[0];
        let belt_link = ports.as_ref().map(|p| &p[0]).filter(|p| p.link == Link::Belt);
        // distance of the connections for a long belt with this number of teeth, and the other way round
        let around = |q: &Port| TAU * parts::pulley_radii(&q.belt, q.teeth)[0];
        let legs_for = |q: &Port, n: u32| 0.5 * (n as f64 * q.belt.pitch - around(q)) - SLACK - more;
        let teeth_for = |q: &Port, legs: f64| ((2.0 * (legs + more + SLACK) + around(q)) / q.belt.pitch).round().max(1.0) as u32;
        let widest: Vec<f64> = extent.iter().map(|e| e[0].max(e[1])).collect();
        let halves: Vec<f64> = (0..sides.len()).map(|k| under(k).half).collect();
        let half = most(halves.iter().copied());
        let in_the_way = "Y 軸底座下方（背面）的馬達擋住連接板的位置；請把 Y 軸行程加長，或把馬達改到旁邊 (the motor below the Y axis is in the way of the connecting plate)".to_string() + rack_hint(&s.y);
        let distance = |d: &Dims, things: &[[f64; 2]]| -> Result<f64, String> {
            let far = (d.centered_span() - 2.0 * half - 2.0).floor();
            let least = (under(0).wide + under(1).wide + 10.0).max(extent[0][1] + extent[1][0] + 10.0).ceil();
            if far < least {
                return Err(format!("橫樑只有 {} mm，兩支 X 軸放不下；Y 軸行程至少要再加 {} mm (y.travel is too short for two legs)", plain(d.base_length, 1), plain(least - far, 0)));
            }
            let fits = |v: f64, half: &[f64]| clear_of(-0.5 * v, half[0], things) && clear_of(0.5 * v, half[1], things);
            let auto = || {
                let all = match belt_link {
                    None => down(far, least, 1.0),
                    Some(q) => {
                        // a stock belt if the legs are not much closer together with it
                        let (stock, other): (Vec<u32>, Vec<u32>) = (teeth_for(q, least)..=teeth_for(q, far)).rev().partition(|n| closed_belts(q.belt.pitch).contains(n));
                        let near = |n: &u32| legs_for(q, *n) >= 0.8 * far;
                        let order = stock.iter().filter(|n| near(n)).chain(&other).chain(stock.iter().filter(|n| !near(n)));
                        order.map(|n| legs_for(q, *n)).filter(|v| (least..=far).contains(v)).collect()
                    }
                };
                let best = if y_side { None } else { all.iter().find(|v| fits(**v, &widest)) };
                best.or(all.iter().find(|v| fits(**v, &halves))).copied().ok_or(in_the_way.to_string())
            };
            // a long belt fits only at the distances that belong to a whole number of teeth
            let wanted = match belt_link {
                Some(q) if s.leg_distance > 0.0 => {
                    let n = teeth_for(q, s.leg_distance);
                    [n, n + 1, n - 1].map(|n| legs_for(q, n)).into_iter().find(|v| (least..=far).contains(v)).unwrap_or(s.leg_distance)
                }
                _ => s.leg_distance,
            };
            match wanted {
                0.0 => auto(),
                v if v < least || v > far => Err(format!("兩腳間距 {} mm 不行，這組尺寸要在 {least} ~ {far} mm 之間 (leg_distance must be between {least} and {far})", plain(v, 1))),
                v if !fits(v, &halves) => Err(format!("兩腳間距 {} mm 不行：{in_the_way}", plain(v, 1))),
                v => Ok(v),
            }
        };
        let centers = |d: &Dims, things: &[[f64; 2]]| -> Result<Vec<f64>, String> {
            if s.kind == TableKind::H {
                return distance(d, things).map(|v| vec![-0.5 * v, 0.5 * v]);
            }
            // in the middle, or as near to it as possible
            let far = (0.5 * d.centered_span() - half - 1.0).max(0.0) as i64;
            let all: Vec<f64> = (0..=far).flat_map(|v| [-v as f64, v as f64]).collect();
            let best = if y_side { None } else { all.iter().find(|c| clear_of(**c, widest[0], things)) };
            best.or(all.iter().find(|c| clear_of(**c, half, things))).map(|c| vec![*c]).ok_or(in_the_way.to_string())
        };
        let mut things = Vec::new();
        let (upper, middles) = loop {
            let pads = |d: &Dims| {
                let pad = |(k, c): (usize, f64)| Pad { c, a: under(k).along.clone(), b: [8.0, 0.5 * d.base_width - 9.0] };
                Ok(centers(d, &things)?.into_iter().enumerate().map(pad).collect())
            };
            let l = layout_on(&s.y, tol, &pads, None).map_err(named("Y"))?;
            let c = centers(&l.dims, &things)?;
            let found = hanging(&l);
            let need = if y_side { &halves } else { &widest };
            if !things.is_empty() || c.iter().zip(need).all(|(c, need)| clear_of(*c, *need, &found)) {
                break (l, c);
            }
            things = found;
        };
        let d2 = upper.dims.clone();
        let bh2 = d2.base_height;
        let ct2 = d2.carriage_z + d2.carriage[2];

        let mut legs: Vec<Leg> = middles.iter().enumerate().map(|(k, y)| place(*y, k)).collect();
        // the long belt or shaft between the lower axes
        let mut link_parts = None;
        let mut link_dims = None;
        if let Some(ports) = &ports {
            let ends = [0, 1].map(|k| port_at(&legs[k]));
            let [Some(p), Some(q)] = ends else { return Err("X 軸沒有接連動的位置 (the X axis has no place for the link)".into()) };
            let mut a = Asm::of(tol, s.x.plates);
            let d = long_link(&mut a, &ports[0], axis.motor.coupler.kind, p, q)?;
            let (parts, items) = a.finish(false)?;
            let l = Layout { parts, items, dims: Dims::default(), notes: vec![], motor: lowers[0].l.motor, links: lowers[0].l.links.clone() };
            (link_parts, link_dims) = (Some(l), Some(d));
        }

        // the upper axis: first without its height
        let mut back = 0.0;
        if y_side {
            // the back of the upright base, so that the axis is about in the middle and all screws below it are free
            let want = -0.5 * (bh2 + ct2);
            let blocked = |x: f64| lowers.iter().filter(|u| !u.on_side).flat_map(|u| [-u.px, u.px]).any(|p| p > x - t - 5.5 && p < x + 5.5);
            back = (0..200).map(|i| want + if i % 2 == 0 { -0.5 } else { 0.5 } * i as f64).find(|x| !blocked(*x)).unwrap_or(want);
        }
        let standing = |z: f64| {
            if y_side { Frame::new(v3(back + bh2, 0.0, z), V3::X, V3::Y) } else { Frame::new(v3(0.0, 0.0, z), V3::Z, V3::Y) }
        };
        let upper_cloud = cloud(&upper, &standing(0.0));
        let wide = most(upper_cloud.iter().map(|(_, p)| p.x.abs())).max(-(back - t - RIB));

        // height of the connecting plate: clear of everything that the carriage passes
        let world = Frame::new(V3::ZERO, V3::Z, V3::X);
        let link_edges = link_parts.as_ref().map(|l| edges(l, &world)).unwrap_or_default();
        let upper_edges = edges(&upper, &standing(0.0));
        // the lowest place for the connecting plate on each leg, in the heights of that leg
        let lowest = legs.iter().map(|leg| {
            let u = &lowers[leg.of];
            let own = edges(&u.l, &leg.at);
            let pass = 0.5 * u.l.dims.usable_travel + s.x.crash() + wide.max(plate_half(u) - 0.1);
            let fixed = most(own.iter().chain(&link_edges).filter(|e| !e.0).filter_map(|e| between(e.1, V3::X, [-pass, pass])).flatten().map(|p| p.z));
            let sliding = most(own.iter().filter(|e| e.0).flat_map(|e| e.1).map(|p| p.z));
            // how far something hangs below the base of the upper axis where it crosses this leg or the link
            let mut hangs = 0.0;
            if !y_side {
                let r = own.iter().flat_map(|e| e.1).map(|p| (p.y - leg.y).abs()).fold(u.reach, f64::max) + GAP;
                let mut over = vec![[leg.y - r, leg.y + r]];
                if link_edges.iter().any(|e| between(e.1, V3::X, [-pass, pass]).is_some()) {
                    over.push([legs[0].y, legs[1].y]);
                }
                hangs = most(upper_edges.iter().flat_map(|e| over.iter().filter_map(|r| between(e.1, V3::Y, *r))).flatten().map(|p| -bh2 - p.z)).max(0.0);
            }
            let clear = (fixed + GAP).max(fixed + GAP - t + hangs);
            if u.on_side {
                return Ok(clear.max(sliding + GAP).max(u.py + 12.0).ceil());
            }
            let more = clear.max(sliding) - u.ct;
            let riser = if more > 0.01 { up_to(more, 1.0).max(6.0) } else { 0.0 };
            if riser > 90.0 {
                return Err(format!("X 軸的馬達或帶輪比滑台高 {} mm，Y 軸過不去；請把馬達改到下方或直結 (parts of the X axis are in the way of the Y axis)", plain(riser, 0)));
            }
            Ok(u.ct + riser)
        });
        let lowest: Vec<f64> = lowest.collect::<Result<_, String>>()?;
        // a raised axis can be set to any height, all others stand on the same ground
        let raised = |u: &Under| mixed && !u.on_side;
        let mut z0 = most(legs.iter().zip(&lowest).filter(|(l, _)| !raised(&lowers[l.of])).map(|(_, z)| *z));
        for (leg, z) in legs.iter_mut().zip(&lowest) {
            if raised(&lowers[leg.of]) {
                leg.at.o.z = z0 - z;
            }
        }
        // the lowest point that the feet have to leave room for
        let low_of = |leg: &Leg| {
            let u = &lowers[leg.of];
            let own = cloud(&u.l, &leg.at).iter().map(|(_, p)| p.z).fold(f64::INFINITY, f64::min);
            if u.on_side {
                own.min(-(u.py + 10.0)) - GAP
            } else if u.feet.is_empty() {
                leg.at.o.z - u.bh + t
            } else {
                (own - GAP).min(leg.at.o.z - u.bh - 12.0)
            }
        };
        if low_carriage {
            let ground = legs.iter().filter(|l| lowers[l.of].on_side).map(&low_of).fold(f64::INFINITY, f64::min).floor();
            for (leg, z) in legs.iter_mut().zip(&lowest).filter(|(l, _)| raised(&lowers[l.of])) {
                let u = &lowers[leg.of];
                let base = u.bh + if u.feet.is_empty() { -t } else { up_to(under_base(&u.l) + GAP, 1.0).max(12.0) };
                leg.at.o.z = (ground + base).min(((z0 - z) - base).floor() + base);
            }
        }
        // the block below the plate of a flat leg must not be too thin
        let riser_of = |leg: &Leg, z0: f64| if lowers[leg.of].on_side { lowers[leg.of].block } else { z0 - leg.at.o.z - lowers[leg.of].ct };
        while legs.iter().any(|l| (0.01..5.99).contains(&riser_of(l, z0))) {
            z0 += 0.5;
        }
        let riser = most(legs.iter().map(|l| riser_of(l, z0)));
        if riser > 200.0 {
            return Err(format!("滑座要墊高 {} mm，太高了；請改用底板墊高 (the riser on the carriage is too high, raise the base instead)", plain(riser, 0)));
        }
        let z1 = z0 + t;
        let zc = if y_side { (z1 + GAP + most(upper_cloud.iter().map(|(_, p)| -p.z)) + lift).ceil() } else { z1 + bh2 };
        let at2 = standing(zc);

        // the connection
        let mut a = Asm::of(tol, s.material);
        a.motion = Motion::Slide;
        let (screw2, layer2) = seat(&upper.links);
        let seats2: Vec<V3> = upper.links.seats.iter().map(|p| at2.point(*p)).collect();
        for leg in &legs {
            let u = &lowers[leg.of];
            let (x_side, half, py, ct1, block, half_x1) = (u.on_side, u.half, u.py, u.ct, u.block, u.half_x);
            let (d1, links, wc, riser) = (&u.l.dims, &u.l.links, u.l.dims.carriage[1], riser_of(leg, z0));
            let own: Vec<V3> = seats2.iter().copied().filter(|p| (p.y - leg.y).abs() < half).collect();
            let e = plate_half(u);
            let x = if y_side { [(back - t - RIB).min(-e), e.max(-back)] } else { [-(0.5 * d2.base_width).max(e), (0.5 * d2.base_width).max(e)] };
            let plate = a.block("連接板", TABLE, V3::Z, v3(x[0], leg.y - half, z0), v3(x[1], leg.y + half, z1), 4.0)?;
            let payload: Vec<V3> = links.payload.iter().map(|p| leg.at.point(*p)).collect();
            // the places on top of the plate that the upright of the upper axis covers
            let mut covered: Vec<[f64; 4]> = Vec::new();
            a.slots = V3::Y;
            if y_side {
                let h = most(own.iter().map(|p| p.z)) + 10.0 - z1;
                let name = "Y 軸直立板";
                let upright = a.block(name, TABLE, V3::X, v3(back - t, leg.y - half, z1), v3(back, leg.y + half, z1 + h), 0.0)?;
                for p in &own {
                    a.bolt(screw2, v3(back - t, p.y, p.z), V3::X, &[Layer::Clear(upright, V3::ZERO), layer2], Head::Flush)?;
                }
                let on_plate = if x_side { vec![] } else { payload.iter().map(|p| (back - t - p.x, leg.y - p.y)).collect() };
                let c = Corner {
                    j: Frame::new(v3(back - t, leg.y, z1), V3::Z, -V3::X),
                    plate,
                    upright,
                    tp: t,
                    t,
                    height: h,
                    half,
                    rib: RIB,
                    on_upright: own.iter().map(|p| (leg.y - p.y, p.z - z1)).collect(),
                    on_plate,
                    free: &|_| true,
                    name: "Y 軸連接",
                };
                let ribs = c.build(&mut a)?;
                covered.push([back - t, back, leg.y - half, leg.y + half]);
                covered.extend(ribs.iter().map(|y| [back - t - RIB, back - t, leg.y - y - 0.5 * t, leg.y - y + 0.5 * t]));
            } else {
                for p in &own {
                    a.bolt(screw2, v3(p.x, p.y, z0), V3::Z, &[Layer::Clear(plate, V3::ZERO), layer2], Head::Flush)?;
                }
            }
            let thread = Layer::Thread(links.payload_depth);
            if x_side {
                let n = leg.n;
                let face = leg.at.o.y + n * (ct1 + t);
                let low = -(py + 10.0);
                let upright = a.block("X 軸直立板", TABLE, V3::Y, v3(-half_x1, face - n * t, low), v3(half_x1, face, z0), 0.0)?;
                let mut layers = vec![Layer::Clear(upright, V3::ZERO)];
                if block > 0.0 {
                    let (h, y) = (v3(0.5 * d1.carriage[0], 0.0, 0.5 * wc), face - n * t);
                    layers.push(Layer::Clear(a.block("墊高塊", PLATE, V3::Y, -h + V3::Y * (y - n * block), h + V3::Y * y, 4.0)?, V3::ZERO));
                }
                layers.push(thread);
                for p in &payload {
                    a.bolt(M5, *p + V3::Y * (n * (block + t)), V3::Y * -n, &layers, Head::Flush)?;
                }
                let free = |p: V3| covered.iter().all(|[x0, x1, y0, y1]| p.x < x0 - 6.0 || p.x > x1 + 6.0 || p.y < y0 - 6.0 || p.y > y1 + 6.0);
                Corner {
                    j: Frame::new(v3(0.0, face, z0), -V3::Z, V3::Y * n),
                    plate,
                    upright,
                    tp: t,
                    t,
                    height: z0 - low,
                    half: half_x1,
                    rib: RIB,
                    on_upright: payload.iter().map(|p| (n * p.x, z0 - p.z)).collect(),
                    on_plate: if y_side { vec![] } else { own.iter().map(|p| (n * (p.y - face), n * p.x)).collect() },
                    free: &free,
                    name: "X 軸連接",
                }
                .build(&mut a)?;
            } else if riser > SOLID {
                let low = leg.at.o.z + ct1;
                stand(&mut a, plate, [d1.carriage[0], wc], leg.y, [low, z0, z1], t, &payload, thread, &covered)?;
            } else {
                let mut layers = vec![Layer::Clear(plate, V3::ZERO)];
                if riser > 0.01 {
                    let h = v3(0.5 * d1.carriage[0], 0.5 * wc, 0.0);
                    let c = v3(0.0, leg.y, 0.0);
                    layers.push(Layer::Clear(a.block("墊高塊", PLATE, V3::Z, (c - h).with_z(leg.at.o.z + ct1), (c + h).with_z(z0), 4.0)?, V3::ZERO));
                }
                layers.push(thread);
                for p in &payload {
                    a.bolt(M5, p.with_z(z1), -V3::Z, &layers, Head::Flush)?;
                }
            }
        }
        let mut ground = legs.iter().filter(|l| lowers[l.of].feet.is_empty()).map(|l| l.at.o.z - lowers[l.of].bh).fold(f64::INFINITY, f64::min);
        if lowers.iter().any(|u| !u.feet.is_empty()) {
            a.motion = Motion::Fixed;
            a.slots = V3::X;
            let floor = (legs.iter().map(&low_of).fold(f64::INFINITY, f64::min) + 1e-6).floor();
            ground = ground.min(floor - t);
            for leg in &legs {
                let u = &lowers[leg.of];
                let (n, l, ct1, bh1) = (leg.n, &u.l, u.ct, u.bh);
                let (screw1, layer1) = seat(&l.links);
                if !u.on_side {
                    raise(&mut a, u, leg, [floor, t], (screw1, layer1))?;
                    continue;
                }
                let behind = leg.at.o.y - n * (bh1 + t);
                for c in u.feet.iter().copied() {
                    let own: Vec<V3> = l.links.seats.iter().map(|p| leg.at.point(*p)).filter(|p| (p.x - c).abs() < FOOT).collect();
                    let top = most(own.iter().map(|p| p.z)) + 10.0;
                    let front = leg.at.o.y + n * (ct1 + t + 26.0);
                    let plate = a.block("腳座底板", SILVER, V3::Z, v3(c - FOOT, behind - n * RIB, floor - t), v3(c + FOOT, front, floor), 4.0)?;
                    let upright = a.block("腳座直立板", SILVER, V3::Y, v3(c - FOOT, behind, floor), v3(c + FOOT, behind + n * t, top), 0.0)?;
                    for p in &own {
                        a.bolt(screw1, v3(p.x, behind, p.z), V3::Y * n, &[Layer::Clear(upright, V3::ZERO), layer1], Head::Flush)?;
                    }
                    let mut on_plate = Vec::new();
                    for (x, y) in [(24.0, behind - n * 24.0), (24.0, front - n * 11.0)] {
                        for side in [-1.0, 1.0] {
                            a.drill(plate, v3(c + side * x, y, floor), -V3::Z, &[(round(0.5 * M8.clear), 0.0)], true)?;
                            on_plate.push((n * (behind - y), n * side * x));
                        }
                    }
                    Corner {
                        j: Frame::new(v3(c, behind, floor), V3::Z, V3::Y * -n),
                        plate,
                        upright,
                        tp: t,
                        t,
                        height: top - floor,
                        half: FOOT,
                        rib: RIB,
                        on_upright: own.iter().map(|p| (n * (p.x - c), p.z - floor)).collect(),
                        on_plate,
                        free: &|_| true,
                        name: "腳座",
                    }
                    .build(&mut a)?;
                }
            }
        }

        let (mut parts, mut items) = (Vec::new(), Vec::new());
        let mut first = 0;
        for leg in &legs {
            if s.kind == TableKind::H && leg.of == 0 && leg.y > 0.0 {
                // the second flat leg has the same parts
                let shift = v3(0.0, 2.0 * leg.y, 0.0);
                let more: Vec<Item> = items.iter().map(|i: &Item| Item { place: Placement { y: i.place.y + shift.y, ..i.place }, ..i.clone() }).collect();
                items.extend(more);
            } else {
                first = parts.len();
                join(&mut parts, &mut items, &lowers[leg.of].l, &leg.at, Of::X, "X 軸 ");
            }
        }
        if lowers.len() > 1 {
            share(&mut parts, &mut items, first);
        }
        if let Some(l) = &link_parts {
            join(&mut parts, &mut items, l, &Frame::new(V3::ZERO, V3::Z, V3::X), Of::X, "");
        }
        join(&mut parts, &mut items, &upper, &at2, Of::Y, "Y 軸 ");
        let (own_parts, own_items) = a.finish(false)?;
        let first_joint = items.len();
        let joint = Layout { parts: own_parts, items: own_items, dims: Dims::default(), notes: vec![], motor: upper.motor, links: upper.links.clone() };
        join(&mut parts, &mut items, &joint, &Frame::new(V3::ZERO, V3::Z, V3::X), Of::X, "");

        let (mut lo, mut hi) = (V3::ZERO, V3::ZERO);
        for (k, i) in items.iter().enumerate() {
            let to = i.place.mover();
            for p in parts[i.part].mesh.faces.iter().flat_map(|f| &f.pts).map(|p| to(*p)) {
                if k == 0 && lo == hi {
                    (lo, hi) = (p, p);
                }
                lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
                hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
            }
        }
        let dims = TableDims {
            size: [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z],
            plate: t,
            riser,
            half: lowers[0].half,
            legs: if s.kind == TableKind::H { 2.0 * legs[1].y } else { 0.0 },
            face: if y_side { zc } else { at2.point(v3(0.0, 0.0, ct2)).z } - lo.z,
            pads: legs.iter().map(|l| l.y).collect(),
            lower: legs.iter().map(|l| l.at).collect(),
            upper: at2,
            link: link_dims,
            ground,
        };
        let top = top(&Stage { parts: &parts, items: &items, y: &upper, at: at2, ground })?;

        let mut notes = Vec::new();
        if s.kind == TableKind::Cross && middles[0] != 0.0 {
            notes.push(format!("為了避開 Y 軸底座下方的馬達，Y 軸的中點往 Y {} mm，不在 X 軸正上方", plain(-middles[0], 0)));
        }
        if belt_link.is_some() && s.leg_distance > 0.0 && (dims.legs - s.leg_distance).abs() > 0.05 {
            notes.push(format!("長皮帶的齒數必須是整數，兩腳間距從 {} mm 調整為 {} mm", plain(s.leg_distance, 2), plain(dims.legs, 2)));
        }
        let below = |n: &String| n.contains("低於底座底面");
        for (k, u) in lowers.iter().enumerate().take(if linked { 1 } else { 2 }) {
            let name = if k == 1 { "X2 軸" } else { "X 軸" };
            let all: Vec<String> = u.l.notes.iter().filter(|n| u.feet.is_empty() || !below(n)).map(|n| format!("{name}：{n}")).collect();
            let known = |n: &String| k == 1 && lowers[0].l.notes.iter().any(|v| n.ends_with(v.as_str()));
            notes.extend(all.into_iter().filter(|n| !known(n)));
        }
        if linked && s.x2.is_some_and(|q| q != Second::of(&s.x, s.x_pose)) {
            notes.push("連動時兩支 X 軸的擺法和馬達端必須相同，X2 的單獨設定沒有作用".into());
        } else if two && !linked && (other.motor.side != axis.motor.side || other.drive.belt_plane != axis.drive.belt_plane || mixed) {
            notes.push("兩支 X 軸的馬達位置或擺法不同，兩顆馬達的轉向可能相反；接線後先低速試轉，方向不對就在控制器反向".into());
        }
        notes.extend(upper.notes.iter().filter(|n| !below(n)).map(|n| format!("Y 軸：{n}")));
        let lower = (0..legs.len()).map(|k| under(k).l.dims.clone()).collect();
        // the motor of a linked axis moves the other leg as well
        let twin = link_parts.as_ref().map(|l| {
            let other = &lowers[1].l;
            let own = other.items.iter().map(|i| other.parts[i.part].mass() * i.motion.follow()).sum();
            Twin { mass: own, turning: turning(&other.parts, &other.items) + turning(&l.parts, &l.items), efficiency: if s.link == Link::Belt { 0.95 } else { 1.0 } }
        });
        let second = lowers.get(1).map_or(0.0, |u| turning(&u.l.parts, &u.l.items));
        // an axis with its motor at another place is calculated on its own
        let apart = (!linked && lowers.len() > 1 && other != axis).then(|| Arc::new(lowers.remove(1).l));
        let layouts = [Arc::new(lowers.swap_remove(0).l), Arc::new(upper)];
        Ok(Table::settled(s.clone(), layouts, apart, Arc::new(parts), Arc::new(items), dims, notes, Fixed { first_joint, lower, twin, second, top }))
    }

    /// Everything that depends on the loads.
    #[allow(clippy::too_many_arguments)]
    fn settled(s: TableSpec, [lower, upper]: [Arc<Layout>; 2], apart: Option<Arc<Layout>>, parts: Arc<Vec<Part>>, items: Arc<Vec<Item>>, dims: TableDims, notes: Vec<String>, fixed: Fixed) -> Table {
        let loads = loads(&s, &parts, &items, fixed.first_joint, &dims, &fixed.lower.iter().collect::<Vec<_>>(), &upper, fixed.top.as_ref());
        let mut x = s.lower();
        let twin = fixed.twin.as_ref().map(|t| Twin { mass: t.mass + loads.upper + loads.joint + loads.load - loads.carried + x.load.mass, ..t.clone() });
        x.load.mass += loads.carried;
        let second = apart.map(|l| {
            let mut x = s.second().0;
            x.load.mass += loads.carried;
            Model::of(x, l)
        });
        let x = Model::with_twin(x, lower, twin.as_ref());
        let mut y = s.y.clone();
        y.load.mass = loads.load;
        let link = dims.link.as_ref().map(|d| link_calc(&s, d, &x, fixed.second));
        Table { axes: [x, Model::of(y, upper)], spec: s, second, parts, items, dims, loads, link, notes, fixed, clashes: OnceLock::new(), capacity: OnceLock::new(), failures: OnceLock::new() }
    }

    /// The same parts with other loads. `s` may differ only in them; `top`: what the Y carriage carries besides.
    pub(crate) fn loaded(&self, s: TableSpec, top: Option<Top>) -> Table {
        let layouts = [&self.axes[0], &self.axes[1]].map(|m| m.layout.clone());
        let apart = self.second.as_ref().map(|m| m.layout.clone());
        Table::settled(s, layouts, apart, self.parts.clone(), self.items.clone(), self.dims.clone(), self.notes.clone(), Fixed { top, ..self.fixed.clone() })
    }

    /// How far the carriages move from the middle to both sides.
    pub fn reach(&self) -> Spot {
        [self.axes[0].half(), self.axes[1].half(), 0.0]
    }

    /// Parts that take up the same space. The first call has to look for them.
    pub fn clashes(&self) -> &[Clash] {
        let [a, b] = [&self.axes[0], &self.axes[1]].map(|m| m.half() + m.spec.overrun() - 0.2);
        self.clashes.get_or_init(|| clashes(&self.parts, &self.items, [a, b, 0.0]))
    }

    pub fn known_clashes(&self) -> Option<&[Clash]> {
        self.clashes.get().map(|c| c.as_slice())
    }

    pub fn rows(&self) -> Vec<Row> {
        rows(&self.parts, &self.items)
    }

    pub fn mass(&self) -> f64 {
        mass(&self.parts, &self.items)
    }
}

/// Second moments of the cross-section of a base about its own axes [mm⁴]: bending of the flat axis, and of the one on its side.
pub fn section(s: &AxisSpec, d: &Dims) -> [f64; 2] {
    if s.base.kind == BaseKind::Plate {
        let (w, h) = (d.base_width, d.base_height);
        return [w * h.powi(3) / 12.0, h * w.powi(3) / 12.0];
    }
    let series = s.base.series;
    // one or two profiles, which do not support each other
    let count = d.profiles as f64;
    if let Some(k) = crate::catalog::catalog_section(series, d.cells, s.base.high) {
        return k.inertia.map(|i| count * i);
    }
    let (outer, inner) = crate::parts::profile_path(series, d.cells, s.base.high);
    let sums = |p: &Path| {
        let p = p.polyline(0.05);
        let mut out = [0.0; 5];
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let c = a.x * b.y - b.x * a.y;
            let part = [0.5 * c, (a.x + b.x) * c / 6.0, (a.y + b.y) * c / 6.0, (a.y * a.y + a.y * b.y + b.y * b.y) * c / 12.0, (a.x * a.x + a.x * b.x + b.x * b.x) * c / 12.0];
            (0..5).for_each(|k| out[k] += part[k]);
        }
        let sign = out[0].signum();
        out.map(|v| v * sign)
    };
    let mut all = sums(&outer);
    for p in &inner {
        let hole = sums(p);
        (0..5).for_each(|k| all[k] -= hole[k]);
    }
    let [area, x, y, xx, yy] = all;
    [count * (xx - y * y / area), count * (yy - x * x / area)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Motors below a flat axis, or behind one on its side.
    #[test]
    fn table_motors_below() {
        for (coupling, plane, side) in [(Coupling::Belt, BeltPlane::Vertical, Side::Left), (Coupling::Gear, BeltPlane::Horizontal, Side::Right)] {
            problems(both(&format!("below {coupling:?}"), |s| (s.motor.coupling, s.motor.offset, s.motor.side, s.drive.belt_plane) = (coupling, Offset::Below, side, plane)));
        }
    }
    #[test]
    fn table_belt_motors_below() {
        problems(both("belt below", |s| (s.drive.kind, s.motor.coupling, s.motor.offset) = (DriveKind::Belt, Coupling::Gear, Offset::Below)));
    }

    fn problems(specs: Vec<(String, TableSpec)>) {
        let mut bad = Vec::new();
        for (name, s) in &specs {
            let t = match Table::build(s, 0.1) {
                Ok(t) => t,
                Err(e) => {
                    bad.push(format!("{name}: REFUSED {e}"));
                    continue;
                }
            };
            for p in t.parts.iter() {
                if p.mesh.open_edges() != 0 || p.mesh.volume() <= 0.0 {
                    bad.push(format!("{name}: {} {} is not closed", p.name, p.spec));
                }
            }
            bad.extend(t.clashes().iter().map(|c| format!("{name}: {} × {} at {:.1?} pos {:.0?}", c.parts[0], c.parts[1], (c.at.x, c.at.y, c.at.z), c.pos)));
        }
        assert!(bad.is_empty(), "{} problems in {} tables\n{}", bad.len(), specs.len(), bad.join("\n"));
    }

    /// Every way to put two axes together, with one kind of both axes.
    fn ways(name: &str, x: &AxisSpec, y: &AxisSpec) -> Vec<(String, TableSpec)> {
        let mut out = Vec::new();
        for kind in TableKind::ALL {
            for x_pose in Pose::ALL {
                for y_pose in Pose::ALL {
                    let (x, mut y) = (x.clone(), y.clone());
                    if *kind == TableKind::H {
                        y.travel = y.travel.max(450.0);
                    }
                    out.push((format!("{kind:?} {x_pose:?} {y_pose:?} {name}"), TableSpec { kind: *kind, x_pose: *x_pose, y_pose: *y_pose, x, y, ..TableSpec::default() }));
                }
            }
        }
        out
    }

    fn both(name: &str, change: impl Fn(&mut AxisSpec)) -> Vec<(String, TableSpec)> {
        let mut x = AxisSpec { travel: 200.0, ..AxisSpec::default() };
        change(&mut x);
        let y = AxisSpec { travel: 150.0, ..x.clone() };
        ways(name, &x, &y)
    }

    /// The travel of the example of a cross is enough for two legs as well.
    #[test]
    fn table_h_with_short_beams() {
        problems(ways("short", &AxisSpec::default(), &AxisSpec { travel: 200.0, ..AxisSpec::default() }).into_iter().map(|(n, s)| (n, TableSpec { y: AxisSpec { travel: 200.0, ..s.y.clone() }, ..s })).collect());
        let t = TableSpec { kind: TableKind::H, y: AxisSpec { travel: 60.0, ..AxisSpec::default() }, ..TableSpec::default() };
        let e = Table::build(&t, 0.1).err().unwrap();
        assert!(e.contains("Y 軸行程至少要再加"), "{e}");
    }

    /// Parts that both standing X axes have in common are counted together.
    #[test]
    fn standing_legs_share_their_parts() {
        let t = Table::build(&TableExample::HOnSide.spec(), 0.1).unwrap();
        let count = |name: &str| t.rows().iter().filter(|r| r.name == name).map(|r| r.count).collect::<Vec<_>>();
        assert_eq!((count("X 軸 馬達板"), count("X 軸 滑塊墊塊")), (vec![2], vec![8]));
        assert_eq!([count("X1 軸 滑台板"), count("X2 軸 滑台板"), count("X 軸 滑台板")], [vec![1], vec![1], vec![]]);
        // the table weighs as much as what moves and what stands still
        let one: f64 = t.items.iter().map(|i| t.parts[i.part].mass()).sum();
        assert!((one - t.mass()).abs() < 1e-9);
    }

    #[test]
    fn table_bases_and_guides() {
        problems(both("plate shaft", |s| s.guide.kind = GuideKind::Shaft));
        problems(both("plate belt", |s| s.drive.kind = DriveKind::Belt));
    }

    #[test]
    fn racks_on_tables() {
        for teeth in RackTeeth::ALL {
            problems(both(&format!("{teeth:?}"), |s| {
                (s.drive.kind, s.drive.rack, s.drive.rack_teeth) = (DriveKind::Rack, RackModel::Srfk1, *teeth);
                s.suit_rack();
                s.support_rack();
            }));
        }
        problems(both("supported", |s| (s.guide.kind, s.guide.shaft_mount, s.guide.shaft_diameter) = (GuideKind::Shaft, ShaftMount::Supported, 16.0)));
    }
    #[test]
    fn table_extrusions() {
        for series in [Series::S20, Series::S30, Series::S40, Series::J30] {
            problems(both(&format!("{series:?}"), |s| (s.base.kind, s.base.series) = (BaseKind::Extrusion, series)));
        }
    }
    #[test]
    fn table_large_extrusions() {
        for series in [Series::S40B, Series::S45, Series::S45H] {
            problems(both(&format!("{series:?}"), |s| (s.base.kind, s.base.series) = (BaseKind::Extrusion, series)));
        }
    }
    #[test]
    fn table_japanese_extrusions() {
        for series in [Series::J20, Series::J40, Series::J50] {
            problems(both(&format!("{series:?}"), |s| (s.base.kind, s.base.series) = (BaseKind::Extrusion, series)));
        }
    }

    /// The motor beside a sideways axis stands out farther than the carriage, which is longer than the upright on it.
    #[test]
    fn table_long_carriage_beside_a_motor() {
        let mut t = TableSpec { kind: TableKind::H, x_pose: Pose::OnSide, ..TableSpec::default() };
        let x = &mut t.x;
        (x.travel, x.guide.kind, x.guide.shaft_diameter, x.guide.blocks, x.drive.kind) = (400.0, GuideKind::Shaft, 12.0, 6, DriveKind::Screw);
        (x.motor.model, x.motor.coupling, x.motor.offset) = (MotorModel::Ecma0604, Coupling::Gear, Offset::Beside);
        t.y.travel = 650.0;
        problems([Side::Left, Side::Right].map(|side| { let mut t = t.clone(); t.x.motor.side = side; (format!("{side:?}"), t) }).into());
    }
    #[test]
    fn table_stops() {
        for (kind, shape, drive) in [(StopKind::Urethane, StopShape::Round, DriveKind::Belt), (StopKind::Nylon, StopShape::Square, DriveKind::Screw)] {
            problems(both(&format!("{kind:?}"), |s| (s.stops.kind, s.stops.shape, s.drive.kind) = (kind, shape, drive)));
        }
    }
    #[test]
    fn table_numbers_of_blocks() {
        for n in [3, 5, 8] {
            problems(both(&format!("{n} blocks"), |s| s.guide.blocks = n));
        }
    }

    /// Steel is heavier and bends less; the profile bends as its catalog says.
    #[test]
    fn materials_count() {
        let made = |change: &dyn Fn(&mut TableSpec)| {
            let mut s = TableExample::CrossFlat.spec();
            change(&mut s);
            Table::build(&s, 0.1).unwrap()
        };
        let plain = made(&|_| ());
        let steel = made(&|s| s.y.base.material = Stock::S45c);
        assert!(steel.mass() > plain.mass() + 1.0);
        // the same plate, 7.84 / 2.70 times as heavy
        let base = |t: &Table| t.parts.iter().find(|p| p.name.contains("Y 軸") && p.name.contains("底板") || p.name == "Y 軸 底板").unwrap().mass();
        assert!((base(&steel) / base(&plain) - 7.84 / 2.70).abs() < 1e-6);
        let hard = made(&|s| (s.material, s.y.carriage.material, s.y.plates) = (Stock::A7075, Stock::A7075, Stock::A7075));
        let ratio = hard.loads.carried / plain.loads.carried;
        assert!(ratio > 1.0 && ratio < 2.80 / 2.70, "{ratio}");
        let beam = made(&|s| (s.y.base.kind, s.y.base.series, s.y.base.wide, s.y.base.count) = (BaseKind::Extrusion, Series::J40, 2, 2));
        // two NM4080, each 22.78 and 79.27 cm⁴
        assert_eq!([beam.loads.section, beam.loads.section_other], [455_600.0, 1_585_400.0]);
        let part = beam.parts.iter().find(|p| p.name.contains("鋁擠型底座")).unwrap();
        assert!((part.mass() - 3.5e-3 * beam.axes[1].layout.dims.base_length).abs() < 1e-9 && part.spec.contains("NM4080"));
    }
    #[test]
    fn table_pairs_of_profiles() {
        problems(both("two", |s| (s.base.kind, s.base.count, s.base.high, s.drive.kind) = (BaseKind::Extrusion, 2, 2, DriveKind::Belt)));
        problems(both("shaft", |s| (s.base.kind, s.guide.kind, s.limits.kind) = (BaseKind::Extrusion, GuideKind::Shaft, SwitchKind::Inductive)));
    }
    #[test]
    fn table_offset_motors() {
        for (coupling, face, side) in [(Coupling::Belt, Face::Back, Side::Left), (Coupling::Gear, Face::Front, Side::Right)] {
            problems(both(&format!("{coupling:?}"), |s| (s.motor.coupling, s.motor.face, s.motor.ratio, s.motor.side) = (coupling, face, 2.0, side)));
        }
    }
    #[test]
    fn table_belts_with_other_motors() {
        problems(both("flat belt", |s| (s.drive.kind, s.drive.belt_plane) = (DriveKind::Belt, BeltPlane::Horizontal)));
        problems(both("servo", |s| (s.motor.model, s.motor.side) = (MotorModel::Ecma0604, Side::Left)));
    }
    #[test]
    fn table_large_axes() {
        problems(both("large", |s| {
            (s.guide.rail, s.drive.screw, s.motor.model) = (RailModel::Hgh20ca, ScrewModel::Sfu2005, MotorModel::Mk23h2a8430);
            (s.base.thickness, s.guide.blocks) = (20.0, 1);
        }));
        problems(both("small", |s| (s.guide.rail, s.guide.blocks) = (RailModel::Mgn9h, 1)));
    }

    fn linked(link: Link, x_pose: Pose, y_pose: Pose, change: impl Fn(&mut AxisSpec)) -> TableSpec {
        let mut x = AxisSpec { travel: 200.0, ..AxisSpec::default() };
        x.drive.kind = DriveKind::Belt;
        change(&mut x);
        TableSpec { kind: TableKind::H, link, x_pose, y_pose, x, y: AxisSpec { travel: 550.0, ..AxisSpec::default() }, ..TableSpec::default() }
    }

    fn all_links(name: &str, change: impl Fn(&mut AxisSpec)) -> Vec<(String, TableSpec)> {
        let mut out = Vec::new();
        for link in [Link::Belt, Link::Shaft] {
            for x in Pose::ALL {
                for y in Pose::ALL {
                    let s = linked(link, *x, *y, &change);
                    if link == Link::Belt || s.x.drive.kind == DriveKind::Belt {
                        out.push((format!("{link:?} {x:?} {y:?} {name}"), s));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn table_links_of_belt_axes() {
        // the motor above a flat axis would be in the way of a beam on its side
        problems(all_links("low", |s| (s.motor.level, s.motor.side) = (Level::Below, Side::Left)));
        problems(all_links("plain", |_| ()).into_iter().filter(|(_, s)| s.link == Link::Shaft || s.x_pose == Pose::OnSide).collect());
    }
    #[test]
    fn split_guide_linked_upright_axes() {
        let mut s = TableExample::HLongBelt.spec();
        for axis in [&mut s.x, &mut s.y] {
            (axis.guide.low_load, axis.guide.split) = (true, true);
            axis.motor.mount = MotorMount::OnePiece;
            axis.motor.bracket.flange = true;
        }
        problems(vec![("upright axes with offset screws".into(), s)]);
    }

    #[test]
    fn table_links_of_screw_axes() {
        problems(all_links("screw", |s| s.drive.kind = DriveKind::Screw));
        problems(all_links("offset", |s| (s.drive.kind, s.drive.screw, s.motor.coupling, s.motor.side) = (DriveKind::Screw, ScrewModel::Sfu1605, Coupling::Belt, Side::Left)));
    }
    /// The pulley of the long belt sits outside of the support unit.
    #[test]
    fn table_links_of_screws_in_support_units() {
        for screw in [ScrewModel::Sfu1204, ScrewModel::Sfu2505] {
            problems(all_links("units", |s| (s.drive.kind, s.drive.screw, s.drive.ends) = (DriveKind::Screw, screw, ScrewEnds::Units)));
        }
    }
    /// The nuts of a wide slot below the ends of the beam once reached into its end plates.
    #[test]
    fn table_slot_nuts_near_the_end_plates() {
        let mut s = linked(Link::Belt, Pose::OnSide, Pose::Flat, |s| {
            (s.travel, s.guide.rail, s.guide.blocks, s.motor.model) = (250.0, RailModel::Hgh15ca, 1, MotorModel::Ecma0604);
            (s.base.kind, s.base.series) = (BaseKind::Extrusion, Series::J30);
            (s.limits.left.face, s.limits.right.face) = (Face::Back, Face::Back);
        });
        s.link_belt = BeltModel::Gt5x15;
        (s.y.base.kind, s.y.base.series, s.y.travel, s.y.guide.blocks) = (BaseKind::Extrusion, Series::S45B, 900.0, 4);
        (s.y.guide.kind, s.y.guide.rail, s.y.drive.screw, s.y.motor.model) = (GuideKind::Rail, RailModel::Mgn12h, ScrewModel::Tr16x4, MotorModel::Ecma0604);
        let t = Table::build(&s, 0.1).unwrap();
        let half = 0.5 * t.axes[1].layout.dims.base_length;
        for p in &t.axes[1].layout.links.seats {
            assert!(p.x.abs() + 0.5 * profile(Series::S45B).nut[0] < half, "{p:?} {half}");
        }
    }
    #[test]
    fn table_long_shafts_with_offset_motors() {
        for coupling in [Coupling::Belt, Coupling::Gear] {
            problems(all_links("offset", |s| s.motor.coupling = coupling).into_iter().filter(|(_, s)| s.link == Link::Shaft).collect());
        }
    }

    /// Both carriages go the same way: every wheel of both axes, the long shaft and the pulleys of the long belt turn as the belts ask for.
    #[test]
    fn linked_axes_run_the_same_way() {
        for (name, s) in all_links("screw", |s| s.drive.kind = DriveKind::Screw).into_iter().chain(all_links("belt", |s| s.motor.level = Level::Below)) {
            let t = Table::build(&s, 0.1).unwrap_or_else(|e| panic!("{name}: {e}"));
            // what turns with the link has its axis
            let axis = match (s.link, s.x.drive.kind) {
                (Link::Shaft, _) => V3::Y,
                (_, DriveKind::Screw) => V3::X,
                _ => V3::Z,
            };
            let wheels = |name: &str| t.items.iter().filter(|i| i.of == Of::X && t.parts[i.part].name == name).filter_map(|i| if let Motion::Spin(v) = i.motion { Some((i.place.apply(V3::ZERO), i.place.apply_dir(V3::Z) * v)) } else { None }).collect::<Vec<_>>();
            let turns = wheels("同步帶輪");
            assert!(turns.len() >= 2 && turns.iter().all(|(_, w)| (*w - turns[0].1).norm() < 1e-9 && w.cross(axis).norm() < 1e-9), "{name}: {turns:?}");
            if s.link == Link::Shaft {
                let long = wheels("長軸（連動）");
                assert!(long.len() == 1 && (long[0].1 - turns[0].1).norm() < 1e-9, "{name}");
            }
            if s.x.drive.kind == DriveKind::Belt {
                // the strand that the clamp holds moves with the carriage: speed = turn × distance from the pulley
                for (k, i) in t.items.iter().enumerate().filter(|(_, i)| i.of == Of::X && t.parts[i.part].name.ends_with("皮帶夾座")) {
                    let seat = i.place.apply(t.parts[i.part].mesh.center());
                    let wheel = turns.iter().min_by(|a, b| (a.0.y - seat.y).abs().total_cmp(&(b.0.y - seat.y).abs())).unwrap();
                    let v = wheel.1.cross(seat - wheel.0);
                    assert!(v.x > 0.0, "{name}: clamp {k} moves against its belt, {v:?}");
                }
            }
            // one motor for X, one for Y
            let motors = t.items.iter().filter(|i| t.parts[i.part].name.ends_with("馬達")).count();
            assert_eq!(motors, 2, "{name}");
        }
    }

    /// The motor of a linked axis moves everything, a leg carries only its share.
    #[test]
    fn one_motor_moves_both_axes() {
        for link in [Link::Belt, Link::Shaft] {
            let mut s = linked(link, Pose::OnSide, Pose::Flat, |_| ());
            (s.y.load.mass, s.x.load.mass) = (7.0, 0.5);
            let t = Table::build(&s, 0.1).unwrap();
            let c = &t.axes[0].calc;
            let all: f64 = t.items.iter().filter(|i| i.of == Of::Y || i.motion == Motion::Slide).map(|i| t.parts[i.part].mass()).sum::<f64>() + 7.0 + 2.0 * 0.5;
            assert!((c.moving_mass + c.twin_mass - all).abs() < 1e-6, "{link:?}: {} + {} is not {all}", c.moving_mass, c.twin_mass);
            let a = 1e-3 * s.x.load.acceleration;
            let want = all * a + 0.01 * all * 9.81 + 2.0 * 2.0 * 2.0 * s.x.guide.blocks as f64;
            assert!((c.motor_force - want).abs() < 1e-6, "{link:?}: {} is not {want}", c.motor_force);
            assert!(c.force < c.motor_force && c.force > 0.4 * c.motor_force);
            let l = t.link.as_ref().unwrap();
            assert!(l.torque > 0.0 && l.torque < 1e-3 * c.motor_force * l.per_turn / std::f64::consts::TAU / 0.9);
        }
    }

    #[test]
    fn long_belts_have_whole_teeth() {
        let mut s = linked(Link::Belt, Pose::Flat, Pose::Flat, |s| s.drive.kind = DriveKind::Screw);
        let t = Table::build(&s, 0.1).unwrap();
        let d = t.dims.link.clone().unwrap();
        assert!(d.stock, "{d:?}");
        // two straight parts and one turn around a pulley
        assert!((2.0 * (d.distance + SLACK) + d.teeth as f64 * 3.0 - d.belt_teeth as f64 * 3.0).abs() < 1e-6, "{d:?}");
        s.leg_distance = 351.0;
        let t = Table::build(&s, 0.1).unwrap();
        assert!((t.dims.legs - 351.0).abs() <= 0.76 && t.notes.iter().any(|n| n.contains("兩腳間距從 351 mm")), "{} {:?}", t.dims.legs, t.notes);
    }

    #[test]
    fn long_shafts_get_strong_enough() {
        let mut s = linked(Link::Shaft, Pose::Flat, Pose::Flat, |s| (s.load.speed, s.load.acceleration, s.motor.model) = (800.0, 8000.0, MotorModel::Mk23h2a8430));
        s.y.travel = 1200.0;
        s.y.load.mass = 10.0;
        let t = Table::build(&s, 0.1).unwrap();
        let (d, l) = (t.dims.link.as_ref().unwrap(), t.link.as_ref().unwrap());
        assert!(d.shaft > 10.0 && l.rpm <= l.critical_rpm && l.lag <= crate::tablecalc::LAG, "{d:?} {l:?}");
        // Ø10 over 500 mm with 1 N·m turns by 1000 · 500 / (79300 · 981.7) rad
        s.link_shaft = 10.0;
        let t = Table::build(&s, 0.1).unwrap();
        let (l, angle) = (t.link.as_ref().unwrap(), |t: f64, free: f64| 1e3 * t * free / (79_300.0 * 981.748));
        assert!((l.lag / (angle(l.torque, l.free) * l.per_turn / std::f64::consts::TAU) - 1.0).abs() < 1e-5, "{l:?}");
        assert!(crate::tablecalc::table_warnings(&t).iter().any(|w| w.contains("長軸")));
    }

    /// The base of a standing axis has no corner below the beam, but the motor of the beam must not touch it or its feet.
    #[test]
    fn a_motor_below_the_beam_clears_long_bases() {
        let mut s = linked(Link::Shaft, Pose::OnSide, Pose::Flat, |s| (s.travel, s.guide.rail, s.motor.model) = (400.0, RailModel::Hgh20ca, MotorModel::Ecma0604));
        s.y = AxisSpec { travel: 500.0, ..AxisSpec::default() };
        s.y.guide.rail = RailModel::Hgh20ca;
        (s.y.motor.coupling, s.y.motor.offset, s.y.motor.model) = (Coupling::Gear, Offset::Below, MotorModel::Mk23h2a8430);
        problems(vec![("below".into(), s)]);
    }

    /// Two lower axes that differ; `up`: whether their motors stand upright.
    fn differing(poses: [Pose; 2], sides: [Side; 2], up: [bool; 2], raise: Raise, y_pose: Pose, kind: DriveKind) -> TableSpec {
        let mut s = linked(Link::Motors, poses[0], y_pose, |s| s.drive.kind = kind);
        let mut q = Second { side: sides[1], ..Second::of(&s.x, poses[1]) };
        s.x.motor.side = sides[0];
        if kind == DriveKind::Belt {
            set_upright(&mut s.x.drive.belt_plane, poses[0], up[0]);
            set_upright(&mut q.belt_plane, poses[1], up[1]);
        }
        (s.x2, s.raise) = (Some(q), raise);
        s
    }

    #[test]
    fn each_lower_axis_has_its_own_motor_and_pose() {
        let (l, r) = (Side::Left, Side::Right);
        let mut specs = Vec::new();
        for p in Pose::ALL {
            for q in Pose::ALL {
                for (sides, up) in [([l, r], [false, true]), ([r, l], [false, false]), ([r, r], [true, false]), ([l, l], [true, true])] {
                    let raise = if sides[0] == sides[1] { Raise::Base } else { Raise::Carriage };
                    specs.push((p, q, sides, up, differing([*p, *q], sides, up, raise, Pose::Flat, DriveKind::Belt)));
                }
            }
        }
        let bad: Vec<String> = specs
            .iter()
            .filter_map(|(p, q, sides, up, s)| {
                let name = format!("{p:?} {q:?} {sides:?} {up:?}");
                let t = match Table::build(s, 0.1) {
                    Ok(t) => t,
                    Err(e) => return Some(format!("{name}: {e}")),
                };
                let motors: Vec<&Item> = t.items.iter().filter(|i| i.of == Of::X && t.parts[i.part].name.ends_with("步進馬達")).collect();
                if motors.len() != 2 {
                    return Some(format!("{name}: {} motors", motors.len()));
                }
                for m in motors {
                    let at = m.place.apply(t.parts[m.part].mesh.center());
                    let k = (at.y > 0.0) as usize;
                    let axis = m.place.apply(V3::Z) - m.place.apply(V3::ZERO);
                    if (at.x > 0.0) != (sides[k] == Side::Right) || (axis.z.abs() > 0.9) != up[k] {
                        return Some(format!("{name}: motor {k} at {at:?} along {axis:?}"));
                    }
                }
                None
            })
            .collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn a_flat_axis_beside_a_standing_one_is_raised() {
        let mut specs = Vec::new();
        for raise in [Raise::Base, Raise::Carriage] {
            for poses in [[Pose::Flat, Pose::OnSide], [Pose::OnSide, Pose::Flat]] {
                for y in Pose::ALL {
                    for kind in [DriveKind::Screw, DriveKind::Belt] {
                        specs.push((format!("{raise:?} {poses:?} {y:?} {kind:?}"), differing(poses, [Side::Left, Side::Right], [false, true], raise, *y, kind)));
                    }
                }
            }
        }
        for (name, s) in &specs {
            let t = Table::build(s, 0.1).unwrap_or_else(|e| panic!("{name}: {e}"));
            let has = |n: &str| t.parts.iter().any(|p| p.name == n);
            assert_eq!(has("墊高座"), s.raise == Raise::Base, "{name}");
            // the motor of a belt beside a standing axis reaches above its carriage, so that the beam has to be higher
            let below = s.y_pose == Pose::OnSide && s.x.drive.kind == DriveKind::Belt && s.x_pose == Pose::OnSide;
            assert_eq!(has("滑座墊高側板"), s.raise == Raise::Carriage || below, "{name}");
        }
        problems(specs);
    }

    #[test]
    fn links_that_cannot_be() {
        let e = |s: &TableSpec| Table::build(s, 0.1).err().unwrap();
        assert!(e(&linked(Link::Shaft, Pose::Flat, Pose::Flat, |s| s.drive.kind = DriveKind::Screw)).contains("傘齒輪"));
        assert!(e(&linked(Link::Belt, Pose::Flat, Pose::Flat, |s| s.motor.coupling = Coupling::Gear)).contains("直結"));
        // a cross has nothing to link
        let s = TableSpec { kind: TableKind::Cross, link: Link::Shaft, ..TableSpec::default() };
        assert!(Table::build(&s, 0.1).unwrap().dims.link.is_none());
    }

    /// `CNC_PICTURES=<folder>`: pictures of the examples.
    #[test]
    fn table_examples() {
        if let Some(dir) = std::env::var_os("CNC_PICTURES") {
            use crate::render::{View, render_png};
            for e in TableExample::ALL {
                let t = Table::build(&e.spec(), 0.05).unwrap_or_else(|m| panic!("{e:?}: {m}"));
                println!("{e:?}: {:?}\n{:?}\n{:?} {:?}", t.dims, t.loads, t.notes, crate::tablecalc::table_warnings(&t));
                let half = t.reach();
                for (view, name) in [(View::Iso, "iso"), (View::IsoBack, "back"), (View::Right, "right"), (View::Front, "front")] {
                    let png = render_png(&t.parts, &t.items, half, view, (1500, 1000), [0.3 * half[0], 0.4 * half[1], 0.0]).unwrap();
                    std::fs::write(std::path::Path::new(&dir).join(format!("table_{e:?}_{name}.png")), png).unwrap();
                }
            }
        }
        problems(TableExample::ALL.iter().map(|e| (format!("{e:?}"), e.spec())).collect());
    }
}
