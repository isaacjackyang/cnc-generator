//! A machine with three axes: a table for X and Y, and a Z axis that stands upright.
//!
//! Z is on the carriage of Y, which X carries; or it is on a stand of its own while the table moves the workpiece below it; or X alone
//! moves the workpiece, and Y stands behind it and carries Z on an arm; or Y alone moves the workpiece below a portal with X and Z, which is
//! put together as if X were below and then turned by 90°, see `Bed`.
//! Its base stands still against what carries it, and its carriage travels upwards. The left end of the axis is the lower one.

use crate::asm::*;
use crate::catalog::*;
use crate::capacity::Capacity;
use crate::failure::Weak;
use crate::clash::{Clash, clashes};
use crate::geom::*;
use crate::layout::{Dims, Layout, Pad, layout_on, rack_hint, up_to};
use crate::model::{Model, Row, mass, rows};
use crate::params::*;
use crate::parts;
use crate::solids::*;
use crate::table::{Corner, GAP, RIB, SOLID, Table, Top, clear_of, cloud, down, edges, between, hanging, join, most, seat, under_base};
use crate::tablecalc::Bearing;
use crate::xyzcalc::{ZLoads, split_loads, z_loads};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, OnceLock};

/// Between the columns and what moves beside them.
const BESIDE: f64 = 10.0;
/// How far the foot of a column stands out, for the screws to the machine.
const TOE: f64 = 30.0;
/// Height below the base of an independent Z axis for the workpiece, if nothing else is wanted.
const WORK: f64 = 50.0;

/// Stand of an independent Z axis, or of Y with Z [mm].
#[derive(Clone, Debug)]
pub struct StandDims {
    /// Cross-section of the profiles along X and in height.
    pub section: [f64; 2],
    /// Length of the beam; 0 if the base of Y lies on the columns.
    pub beam: f64,
    pub post: f64,
    pub foot: f64,
    /// Column: from its middle to the middle of the machine. Portal: between the middles of both columns.
    pub span: f64,
    /// Middle of the beam or of the base of Y above the ground.
    pub height: f64,
    /// Free width between the columns, or from the middle of the machine to the column.
    pub throat: f64,
    /// Mass of the profile [kg/mm].
    pub line: f64,
    /// What holds Z in front of a Y axis that stands behind X.
    pub frame: Option<FrameDims>,
}

/// Triangular frame between the Y carriage and Z. All places are along Y and in height, with the carriages in the middle.
#[derive(Clone, Debug)]
pub struct FrameDims {
    /// Grid cells of both profiles along X, and of the upright along Y.
    pub wide: u32,
    pub deep: u32,
    /// Length [mm] and mass [kg].
    pub beam: [f64; 2],
    pub upright: [f64; 2],
    /// Where the middle lines of beam and upright meet.
    pub corner: [f64; 2],
    /// Z with its load: mass, center of gravity along Y, and height of the middle of its connection.
    pub z: [f64; 3],
    pub brace: Option<BraceDims>,
    /// Lower edge of the frame above the X carriage, and the front of the upright along Y when Y is at the front.
    pub under: f64,
    pub front: f64,
}

/// Two flat bars: ends of their middle line, width and thickness.
#[derive(Clone, Copy, Debug)]
pub struct BraceDims {
    pub head: [f64; 2],
    pub foot: [f64; 2],
    pub section: [f64; 2],
}

impl BraceDims {
    pub fn long(&self) -> f64 {
        (self.foot[0] - self.head[0]).hypot(self.head[1] - self.foot[1])
    }
}

/// Main dimensions [mm].
#[derive(Clone, Debug)]
pub struct XyzDims {
    /// Everything together, with the carriages in the middle.
    pub size: [f64; 3],
    pub plate: f64,
    /// Block between the Y carriage and the plate of the Z axis; 0 if there is none.
    pub riser: f64,
    /// Where the Z axis is, with its carriage in the middle.
    pub at: Frame,
    /// What `room` counts from: the ground, or the carriage below Z; above the ground.
    pub level: f64,
    /// Lower edge of the Z carriage in its lowest and in its highest place, and the lowest point of what stands still of the Z axis, all
    /// above that level.
    pub room: [f64; 2],
    pub base: f64,
    /// Z on another axis: from the middle of the carriage of that one to the face of the Z carriage, across its travel.
    pub reach: f64,
    pub stand: Option<StandDims>,
}

pub struct Xyz {
    pub spec: XyzSpec,
    /// X and Y, if X carries Y. The loads of both contain the Z axis if they carry it.
    pub table: Option<Table>,
    /// X and Y, if one of them is independent; the load of the other one contains the Z axis.
    pub apart: Option<[Model; 2]>,
    pub z: Model,
    pub parts: Arc<Vec<Part>>,
    pub items: Arc<Vec<Item>>,
    pub dims: XyzDims,
    pub loads: ZLoads,
    pub notes: Vec<String>,
    halves: Option<Halves>,
    clashes: OnceLock<Vec<Clash>>,
    pub(crate) capacity: OnceLock<Vec<Capacity>>,
    pub(crate) failures: OnceLock<Vec<Weak>>,
}

/// What `split_loads` needs, for calculating a machine with an independent axis again: see `Bed`.
#[derive(Clone)]
struct Halves {
    at: Frame,
    stand: StandDims,
    pads: Vec<f64>,
    /// The Z axis with its load and its connection.
    top: Top,
    beam: AxisSpec,
    /// Y is the independent one.
    other: bool,
    turn: Frame,
}

/// What has to be known of the Z axis before its place is chosen, in its own frame: X is up, Z the way its carriage looks.
struct Probe {
    dims: Dims,
    /// Lowest point with the carriage at its mechanical end.
    low: f64,
    /// How far it reaches to the front, and to both sides.
    front: f64,
    side: f64,
    /// How low what moves with the carriage reaches above the base, beside that base. Infinite if the carriage is no wider than the base.
    beside: f64,
    /// What stands out behind the base: where along the axis, and how far.
    things: Vec<[f64; 2]>,
    behind: f64,
    /// Lower edge of the carriage in its lowest place that can be used.
    edge: f64,
}

impl Probe {
    fn new(z: &AxisSpec, tol: f64) -> Result<Probe, String> {
        let l = layout_on(z, tol, &|_| Ok(Vec::new()), None).map_err(of_z)?;
        let way = 0.5 * l.dims.usable_travel + z.crash();
        let all = cloud(&l, &Frame::new(V3::ZERO, V3::Z, V3::X));
        let low = -most(all.iter().map(|(slides, p)| if *slides { way - p.x } else { -p.x }));
        let (front, side) = (most(all.iter().map(|(_, p)| p.z)), most(all.iter().map(|(_, p)| p.y.abs())));
        let edge = -0.5 * l.dims.usable_travel - 0.5 * l.dims.carriage[0];
        let beside = all.iter().filter(|(slides, p)| *slides && p.y.abs() > 0.5 * l.dims.base_width + GAP).map(|(_, p)| p.z).fold(f64::INFINITY, f64::min);
        Ok(Probe { low, front, side, beside, things: hanging(&l), behind: under_base(&l), edge, dims: l.dims })
    }

    /// Where the connection is on the base: as high as allowed, which brings the axis down. `most`: its highest place. `free`: how far below and
    /// above it nothing may stand out behind the base; `keep`: half of the length that has to lie on the base.
    fn place(&self, most: f64, free: [f64; 2], keep: f64) -> Result<f64, String> {
        let end = 0.5 * self.dims.centered_span() - keep;
        if end < 0.0 {
            return Err(format!("Z 軸底座只有 {} mm，比連接板短；請把 Z 行程至少加長 {} mm (z.travel is too short for its connection)", plain(self.dims.base_length, 1), plain((-2.0 * end).ceil(), 0)));
        }
        let from = most.min(end);
        let found = (0..).map(|i| from - i as f64).take_while(|c| *c >= -end - 1e-9).find(|c| clear_of(c + 0.5 * (free[1] - free[0]), 0.5 * (free[0] + free[1]), &self.things));
        found.ok_or_else(|| if self.things.is_empty() { BLOCKED.to_string() } else { "Z 軸底座背面的馬達擋住連接板的位置；請把 Z 馬達改成直結或改到旁邊，或把 Z 行程加長 (the motor behind the Z axis is in the way of its connection)".into() })
    }
}

const BLOCKED: &str = "Z 軸下端會撞到 X 軸或連接件，抬到最高也過不去；請把 X 馬達改成直結或橫躺，或把 Z 行程加長 (parts of the table are in the way of the Z axis)";

fn of_z(e: String) -> String {
    format!("Z 軸：{}", e.replace("左極限", "下極限").replace("右極限", "上極限"))
}

/// Boxes around parts over the whole way of the carriages, seen from something that moves by `own` while they move by `way`.
fn swept(parts: &[Part], items: &[Item], way: Spot, own: V3, which: impl Fn(&Item) -> bool) -> Vec<(V3, V3)> {
    let around = |i: &Item| {
        if let Some(bounds) = i.scissor_sweep(&parts[i.part].mesh, way, own) {
            return bounds;
        }
        let to = i.place.mover();
        let (mut lo, mut hi) = (V3::X * 1e9 + V3::Y * 1e9 + V3::Z * 1e9, V3::X * -1e9 - V3::Y * 1e9 - V3::Z * 1e9);
        for p in parts[i.part].mesh.faces.iter().flat_map(|f| &f.pts).map(|p| to(*p)) {
            lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        let d = i.shift(way) - own;
        let expand = i.growth(way);
        let abs = |v: V3| v3(v.x.abs(), v.y.abs(), v.z.abs());
        (lo - abs(d - expand), hi + abs(d + expand))
    };
    items.iter().filter(|i| which(i)).map(around).collect()
}

/// Highest point of the boxes in a range of X and Y; far below everything if there is none.
fn top_in(boxes: &[(V3, V3)], x: [f64; 2], y: [f64; 2]) -> f64 {
    most(boxes.iter().filter(|(lo, hi)| hi.x > x[0] - GAP && lo.x < x[1] + GAP && hi.y > y[0] - GAP && lo.y < y[1] + GAP).map(|(_, hi)| hi.z)).max(-1e6)
}

fn sorted(a: f64, b: f64) -> [f64; 2] {
    [a.min(b), a.max(b)]
}

/// The Z axis with its connection.
struct Hung {
    l: Layout,
    at: Frame,
    parts: Vec<Part>,
    items: Vec<Item>,
    plate: f64,
    riser: f64,
    /// From the middle of the axis that carries Z to the face of the Z carriage, across the travel of that axis.
    reach: f64,
}

/// The Y axis on which Z is hung.
struct Host<'a> {
    y: &'a Layout,
    at: Frame,
    /// Boxes around what is below, seen from the Y carriage.
    others: Vec<(V3, V3)>,
    /// What `room` counts from, and the least height of whatever does not move with the Z carriage.
    level: f64,
    least: f64,
    /// Half of the width along X that is taken up below a flat Y axis.
    below: f64,
    /// Whether Y can be put higher.
    lifts: bool,
}

/// How far the carriage of an axis goes until it touches something.
fn way(s: &AxisSpec) -> f64 {
    0.5 * s.usable_travel() + s.crash()
}

/// What stands between the face of the Y carriage and the plate on it, so that this plate passes all that stands still of the Y axis.
/// `half`: half of the length of the plate along Y. `wide`: the same for the carriage of Z if it is wider, and how far that is in front of the plate.
fn riser(st: &Host, half: f64, wide: Option<[f64; 2]>) -> Result<f64, String> {
    let own = edges(st.y, &Frame::new(V3::ZERO, V3::Z, V3::X));
    let still = |half: f64| {
        // The portal may have lengthened this beam to clear its columns.
        // Use the assembled stroke including the extra distance to the stops.
        let pass = st.y.dims.reach + half;
        most(own.iter().filter(|e| !e.0).filter_map(|e| between(e.1, V3::X, [-pass, pass])).flatten().map(|p| p.z))
    };
    let fixed = wide.map_or(f64::NEG_INFINITY, |[half, front]| still(half) - front).max(still(half));
    let sliding = most(own.iter().filter(|e| e.0).flat_map(|e| e.1).map(|p| p.z));
    let face = st.y.dims.carriage_z + st.y.dims.carriage[2];
    let more = (fixed + GAP).max(sliding) - face;
    let r = if more > 0.01 { up_to(more, 1.0).max(6.0) } else { 0.0 };
    if r > SOLID {
        return Err(format!("Y 軸的馬達或帶輪比滑台高 {} mm，Z 軸的連接板過不去；請把 Y 馬達改到下方或直結 (parts of the Y axis are in the way of the Z axis)", plain(r, 0)));
    }
    Ok(r)
}

/// Place of the middle of the connection on the Z axis, if that connection is at the height `z`. `floor`: what the axis has to stay above.
fn wanted(s: &XyzSpec, p: &Probe, z: f64, level: f64, floor: f64) -> Result<f64, String> {
    let lowest = z + p.low - floor;
    if s.room == 0.0 {
        return Ok(lowest);
    }
    let c = z + p.edge - level - s.room;
    if c > lowest + 1e-6 { Err(narrow(s, z + p.edge - level - lowest)) } else { Ok(c) }
}

fn narrow(s: &XyzSpec, least: f64) -> String {
    let least = plain(least.ceil(), 0);
    format!("Z 滑台下方淨空 {} mm 太小，Z 軸下端會撞到下面的零件；至少要 {least} mm (room must be at least {least})", plain(s.room, 1))
}

/// By how much Y is too low if Z is as high on it as it can be. `z`: height of the connection, `end`: how far that can be from the middle of
/// the base of Z.
fn too_low(s: &XyzSpec, p: &Probe, z: f64, end: f64, level: f64, floor: f64) -> f64 {
    let highest = z + end.max(0.0);
    let own = floor - (highest + p.low);
    if s.room > 0.0 { own.max(level + s.room - (highest + p.edge)) } else { own }
}

/// Flat bars on both sides of the frame of Z: from the upper end of its upright down to the rear end of its beam.
struct Brace {
    /// Where the middle line is on the upright and on the beam: along Y, and in height.
    head: [f64; 2],
    foot: [f64; 2],
    wide: f64,
}

impl Brace {
    /// How far it goes back and down, and the length of its middle line.
    fn slope(&self) -> [f64; 3] {
        let (run, rise) = (self.foot[0] - self.head[0], self.head[1] - self.foot[1]);
        [run, rise, run.hypot(rise)]
    }

    /// How far a point is above the middle line.
    fn above(&self, y: f64, z: f64) -> f64 {
        let [run, rise, l] = self.slope();
        ((z - self.head[1]) * run + (y - self.head[0]) * rise) / l
    }

    /// Its outline within the frame, whose edges are `y` and `z`: upright at the upper end and level at the lower one.
    fn outline(&self, y: [f64; 2], z: [f64; 2]) -> Vec<V3> {
        let [run, rise, l] = self.slope();
        let (u, n) = (v2(run / l, -rise / l), v2(rise / l, run / l) * (0.5 * self.wide));
        let (a, b) = (v2(self.head[0], self.head[1]) - u * (3.0 * self.wide), v2(self.foot[0], self.foot[1]) + u * (3.0 * self.wide));
        let mut all = vec![a - n, b - n, b + n, a + n];
        for (dir, most) in [(-V3::X, -y[0]), (V3::X, y[1]), (-V3::Y, -z[0]), (V3::Y, z[1])] {
            let mut out: Vec<V3> = Vec::new();
            for i in 0..all.len() {
                let (p, q) = (all[i], all[(i + 1) % all.len()]);
                let (u, v) = (p.dot(dir) - most, q.dot(dir) - most);
                if u <= 0.0 {
                    out.push(p);
                }
                if u.min(v) < -1e-9 && u.max(v) > 1e-9 {
                    out.push(p + (q - p) * (u / (u - v)));
                }
            }
            all = out;
        }
        all
    }
}

/// Lays out the Z axis with the screws of its connection at `c`.
fn lay(s: &XyzSpec, tol: f64, c: f64, a: Vec<f64>) -> Result<Layout, String> {
    let pads = |d: &Dims| Ok(vec![Pad { c, a: a.clone(), b: [8.0, 0.5 * d.base_width - 9.0] }]);
    layout_on(&s.z, tol, &pads, None).map_err(of_z)
}

/// With a wanted height the axis has to be there, and not only near it.
fn exact(s: &XyzSpec, wanted: f64, c: f64) -> Result<(), String> {
    if s.room > 0.0 && (wanted - c).abs() > 1e-6 {
        let how = if c < wanted { "再加大" } else { "再縮小" };
        return Err(format!("Z 滑台下方淨空 {} mm 時，連接板的位置落在 Z 底座端部或馬達上；請把淨空{how}約 {} mm，或填 0 自動決定 (room does not fit, use 0 for automatic)", plain(s.room, 1), plain((wanted - c).abs().ceil(), 0)));
    }
    Ok(())
}

/// Y on its side: a plate on its carriage, and the base of Z on that plate. Returns by how much the Y axis is too low if it is.
fn on_side(s: &XyzSpec, tol: f64, t: f64, p: &Probe, st: &Host) -> Result<Result<Hung, f64>, String> {
    let (d, face) = (&st.y.dims, st.at.o.x + st.y.dims.carriage_z + st.y.dims.carriage[2]);
    let Some(first) = st.y.links.payload.first() else { return Err(NO_PAYLOAD.into()) };
    let (wide, high) = ((first.x.abs() + 10.0).max(0.5 * p.dims.base_width), 0.5 * d.carriage[1] + 24.0);
    let r = riser(st, wide, Some([p.side, t + p.dims.base_height + p.beside]).filter(|v| v[1].is_finite()))?;
    let back = face + r;
    let zc = st.at.o.z;
    // what the Z axis passes over
    let reach = p.side.max(wide);
    let floor = (top_in(&st.others, [face, back + t + p.dims.base_height + p.front], [-reach, reach]) + GAP).max(st.least);
    // a motor behind the base has to stay above or below the Y axis
    let body = most(cloud(st.y, &Frame::new(V3::ZERO, V3::Z, V3::X)).iter().map(|(_, q)| q.y.abs())) + GAP;
    let end = 0.5 * p.dims.centered_span() - high;
    let missing = (floor - (zc - high)).max(too_low(s, p, zc, end, st.level, floor));
    if missing > 1e-6 {
        return Ok(Err(missing));
    }
    let want = wanted(s, p, zc, st.level, floor)?;
    let c = p.place(want, [high.max(body); 2], high)?;
    exact(s, want, c)?;
    // a motor behind the base and below the Y axis reaches back to what carries that axis
    let low = p.things.iter().map(|v| v[0]).fold(f64::INFINITY, f64::min);
    if low < c && top_in(&st.others, [back + t - p.behind, back + t], [-reach, reach]) + GAP > zc - c + low {
        return Err("往 Z 軸底座背後伸的馬達會撞到 Y 軸下面的零件；請把 Z 馬達改到上端、改成直結或改到旁邊 (the motor behind the Z axis hits what is below the Y axis)".into());
    }
    let l = lay(s, tol, c, down(high - 10.0, 0.5 * d.carriage[1] + 7.5, 1.0))?;
    let at = Frame::new(v3(back + t + p.dims.base_height, 0.0, zc - c), V3::X, V3::Z);
    // the brackets beside the base of Z pass the motor of Y at their own height only
    let still = |l: &Layout, at: &Frame, along: f64| -> Vec<(V3, V3)> {
        l.items.iter().filter(|i| !i.motion.rides()).map(|i| {
            let to = i.place.mover();
            let pts = l.parts[i.part].mesh.faces.iter().flat_map(|f| &f.pts).map(|q| at.point(to(*q)));
            let (lo, hi) = pts.fold((V3::X * 1e9 + V3::Y * 1e9 + V3::Z * 1e9, V3::X * -1e9 + V3::Y * -1e9 + V3::Z * -1e9), |(a, b), q| {
                (v3(a.x.min(q.x), a.y.min(q.y), a.z.min(q.z)), v3(b.x.max(q.x), b.y.max(q.y), b.z.max(q.z)))
            });
            (lo - V3::Y * along, hi + V3::Y * along)
        }).collect()
    };
    let own = still(st.y, &st.at, st.y.dims.reach);
    let meets = |a: &(V3, V3), b: &(V3, V3)| a.0.x < b.1.x && b.0.x < a.1.x && a.0.y < b.1.y && b.0.y < a.1.y && a.0.z < b.1.z && b.0.z < a.1.z;
    if still(&l, &at, 0.0).iter().any(|q| own.iter().any(|o| meets(q, o))) {
        return Err("Y 軸走到底時，Z 軸底座旁的極限開關座會撞到 Y 軸的馬達；請把 Z 的極限開關換到另一面，或把 Y 馬達改到另一端 (the limit switches of Z hit the motor of Y: change the face of the switches or the side of the motor)".into());
    }

    let mut a = Asm::of(tol, s.material);
    a.motion = Motion::Slide;
    let plate = a.block("Z 軸安裝板", TABLE, V3::X, v3(back, -wide, zc - high), v3(back + t, wide, zc + high), 4.0)?;
    let mut layers = vec![Layer::Clear(plate, V3::ZERO)];
    if r > 0.0 {
        let h = v3(0.0, 0.5 * d.carriage[0], 0.5 * d.carriage[1]);
        layers.push(Layer::Clear(a.block("墊高塊", PLATE, V3::X, v3(face, -h.y, zc - h.z), v3(back, h.y, zc + h.z), 4.0)?, V3::ZERO));
    }
    layers.push(Layer::Thread(st.y.links.payload_depth));
    for q in st.y.links.payload.iter().map(|q| st.at.point(*q)) {
        a.bolt(M5, v3(back + t, q.y, q.z), -V3::X, &layers, Head::Flush)?;
    }
    a.slots = V3::Z;
    let (screw, layer) = seat(&l.links);
    for q in l.links.seats.iter().map(|q| at.point(*q)) {
        a.bolt(screw, v3(back, q.y, q.z), V3::X, &[Layer::Clear(plate, V3::ZERO), layer], Head::Flush)?;
    }
    let (parts, items) = a.finish(false)?;
    Ok(Ok(Hung { reach: at.point(V3::Z * (p.dims.carriage_z + p.dims.carriage[2])).x - st.at.o.x, l, at, parts, items, plate: t, riser: r }))
}

const NO_PAYLOAD: &str = "Y 軸的滑台上沒有空位鎖 Z 軸，請把 Y 滑台加長或加寬 (no room for the Z axis on the Y carriage)";

/// Y lying flat: a plate on its carriage with an upright beside the Y axis, and the base of Z on that upright. Returns by how much the Y
/// axis is too low if it is.
fn on_flat(s: &XyzSpec, tol: f64, t: f64, p: &Probe, st: &Host) -> Result<Result<Hung, f64>, String> {
    let (d, n, ox) = (&st.y.dims, s.way(), st.at.o.x);
    let Some(first) = st.y.links.payload.first() else { return Err(NO_PAYLOAD.into()) };
    if t < 12.0 {
        return Err(format!("Z 連接板 {} mm 太薄，直立板的螺絲頭放不下；至少要 12 mm (plate must be at least 12 for a Z axis on a flat axis)", plain(t, 1)));
    }
    let half = (first.x.abs() + 10.0).max(0.5 * p.dims.base_width).max(40.0);
    let r = riser(st, half, None)?;
    let face = st.at.o.z + d.carriage_z + d.carriage[2];
    let (z0, z1) = (face + r, face + r + t);
    let rows = down((0.18 * p.dims.base_length).clamp(25.0, 60.0).floor(), 18.0, 1.0);
    // beside everything of the Y axis, also with a motor behind the base
    let body = most(cloud(st.y, &st.at).iter().map(|(_, q)| n * (q.x - ox))).max(0.5 * d.carriage[1]).max(first.y.abs() + 18.0 + t).max(st.below);
    // the middle of the connection for an upright that is higher by `up`
    let middle = |up: f64| z1 + 11.0 + rows[0] + up;
    let place = |out: f64, up: f64| -> Result<Result<f64, f64>, String> {
        let zc = middle(up);
        let reach = p.side.max(half);
        let x = |v: f64| ox + n * v;
        let floor = (top_in(&st.others, sorted(x(out - p.behind), x(out + p.dims.base_height + p.front)), [-reach, reach]) + GAP).max(st.least);
        let over = top_in(&st.others, sorted(x(-0.5 * d.carriage[1]), x(out)), [-half, half]) + GAP;
        // the base has to cover the upright
        let keep = rows[0] + 11.0;
        if over > z0 && !st.lifts {
            return Err(BLOCKED.into());
        }
        let missing = (over - z0).max(too_low(s, p, zc, 0.5 * p.dims.centered_span() - keep, st.level, floor));
        if missing > 1e-6 {
            return Ok(Err(missing));
        }
        let want = wanted(s, p, zc, st.level, floor)?;
        let c = p.place(want, [keep + up + r + t + 2.0, keep + 1.0], keep)?;
        exact(s, want, c)?;
        Ok(Ok(c))
    };
    // the upright gets higher only if Y cannot
    let mut up = 0.0;
    let mut found = |out: f64| -> Result<Result<f64, f64>, String> {
        loop {
            match place(out, up)? {
                Err(missing) if !st.lifts && up + missing < 200.0 => up += missing.ceil(),
                done => return Ok(done),
            }
        }
    };
    let mut out = (body + GAP).ceil();
    let mut c = match found(out)? {
        Ok(c) => c,
        Err(missing) => return Ok(Err(missing)),
    };
    if p.things.iter().any(|v| v[0] < c) {
        out = (body + GAP + p.behind).ceil();
        c = match found(out)? {
            Ok(c) => c,
            Err(missing) => return Ok(Err(missing)),
        };
    }
    let zc = middle(up);
    let l = lay(s, tol, c, rows)?;
    let x = |v: f64| ox + n * v;
    let at = Frame::new(v3(x(out + p.dims.base_height), 0.0, zc - c), V3::X * n, V3::Z);

    let mut a = Asm::of(tol, s.material);
    a.motion = Motion::Slide;
    let plate = a.block("Z 軸連接板", TABLE, V3::Z, v3(x(-0.5 * d.carriage[1]), -half, z0), v3(x(out), half, z1), 4.0)?;
    let own: Vec<V3> = l.links.seats.iter().map(|q| at.point(*q)).collect();
    let h = most(own.iter().map(|q| q.z)) + 10.0 - z1;
    let upright = a.block("Z 軸直立板", TABLE, V3::X, v3(x(out - t), -half, z1), v3(x(out), half, z1 + h), 0.0)?;
    a.slots = V3::Z;
    let (screw, layer) = seat(&l.links);
    for q in &own {
        a.bolt(screw, v3(x(out - t), q.y, q.z), V3::X * n, &[Layer::Clear(upright, V3::ZERO), layer], Head::Flush)?;
    }
    let payload: Vec<V3> = st.y.links.payload.iter().map(|q| st.at.point(*q)).collect();
    Corner {
        j: Frame::new(v3(x(out - t), 0.0, z1), V3::Z, V3::X * -n),
        plate,
        upright,
        tp: t,
        t,
        height: h,
        half,
        rib: RIB,
        on_upright: own.iter().map(|q| (-n * q.y, q.z - z1)).collect(),
        on_plate: payload.iter().map(|q| (out - t - n * (q.x - ox), -n * q.y)).collect(),
        free: &|_| true,
        name: "Z 軸連接",
    }
    .build(&mut a)?;
    let mut layers = vec![Layer::Clear(plate, V3::ZERO)];
    if r > 0.0 {
        let (w, y) = (0.5 * d.carriage[1], 0.5 * d.carriage[0]);
        layers.push(Layer::Clear(a.block("墊高塊", PLATE, V3::Z, v3(ox - w, -y, face), v3(ox + w, y, z0), 4.0)?, V3::ZERO));
    }
    layers.push(Layer::Thread(st.y.links.payload_depth));
    for q in &payload {
        a.bolt(M5, q.with_z(z1), -V3::Z, &layers, Head::Flush)?;
    }
    let (parts, items) = a.finish(false)?;
    Ok(Ok(Hung { reach: n * (out + p.dims.base_height + p.dims.carriage_z + p.dims.carriage[2]), l, at, parts, items, plate: t, riser: r }))
}

/// The profiles of a stand.
struct Bars {
    q: Stand,
    slot: Slot,
    /// Cross-section along X, and along Y or in height.
    w: f64,
    h: f64,
    path: Path,
    holes: Vec<Path>,
    /// Thickness of the feet.
    foot: f64,
    tol: f64,
}

impl Bars {
    fn new(q: &Stand, t: f64, tol: f64) -> Bars {
        let slot = profile(q.series);
        let [w, h] = [q.wide, q.high].map(|k| slot.grid * k as f64);
        let (path, holes) = parts::profile_path(q.series, q.wide, q.high);
        Bars { q: q.clone(), foot: t.max(if slot.screw.d >= 12.0 { 20.0 } else { 15.0 }), slot, w, h, path, holes, tol }
    }

    /// Sides of the machine where columns stand; 1 is +Y.
    fn sides(&self) -> &'static [f64] {
        match (self.q.kind, self.q.place) {
            (StandKind::Portal, _) => &[-1.0, 1.0],
            (StandKind::Column, Face::Back) => &[1.0],
            (StandKind::Column, Face::Front) => &[-1.0],
        }
    }

    /// A profile along an axis. `to`: where the middle of the upper edge of its outline is, in the frame `across` this axis.
    fn bar(&self, a: &mut Asm, title: &str, axis: V3, to: V3, along: [f64; 2]) -> Result<usize, String> {
        let q = &self.q;
        let name = catalog_section(q.series, q.wide.max(q.high), q.wide.min(q.high)).map_or(String::new(), |k| format!("（{}）", k.name));
        let body = Body::new(axis, self.path.clone().moved(to), self.holes.iter().map(|p| p.clone().moved(to)).collect(), along, self.tol)?;
        let spec = format!("{} {}×{}{name} L={}", q.series.label_zh(), self.w.min(self.h), self.w.max(self.h), plain(along[1] - along[0], 1));
        Ok(a.made(title, spec, PROFILE, body))
    }

    /// Core holes at the ends of a column: along X from its middle, and along Y from its inner side.
    fn cores(&self) -> Vec<(f64, f64)> {
        let g = self.slot.grid;
        (0..self.q.wide).flat_map(|i| (0..self.q.high).map(move |k| (g * (i as f64 + 0.5) - 0.5 * self.w, g * (k as f64 + 0.5)))).collect()
    }

    /// A column with its foot. `inner`: its side towards the machine; it stands on the ground and ends at `top`.
    fn column(&self, a: &mut Asm, xm: f64, side: f64, inner: f64, ground: f64, top: f64) -> Result<(), String> {
        let (w, h, bottom) = (self.w, self.h, ground + self.foot);
        let y = |v: f64| side * (inner + v);
        self.bar(a, "機架立柱", V3::Z, v2(xm, y(0.0).max(y(h))), [bottom, top])?;
        let plate = a.block("機架腳板", SILVER, V3::Z, v3(xm - 0.5 * w - TOE, y(0.0), ground), v3(xm + 0.5 * w + TOE, y(h + TOE), bottom), 0.0)?;
        for x in [-1.0, 1.0] {
            for v in [14.0, h + TOE - 14.0] {
                a.drill(plate, v3(xm + x * 0.5 * (w + TOE), y(v), bottom), -V3::Z, &[(round(0.5 * M8.clear), 0.0)], true)?;
            }
        }
        for (x, v) in self.cores() {
            a.bolt(self.slot.screw, v3(xm + x, y(v), ground), V3::Z, &[Layer::Clear(plate, V3::ZERO), Layer::Thread(2.5 * self.slot.screw.d)], Head::Flush)?;
        }
        Ok(())
    }
}

/// How far boxes reach to one side along Y.
fn beside(boxes: &[(V3, V3)], side: f64, x: [f64; 2]) -> f64 {
    let near = boxes.iter().filter(|(lo, hi)| hi.x > x[0] - BESIDE && lo.x < x[1] + BESIDE);
    most(near.map(|(lo, hi)| if side > 0.0 { hi.y } else { -lo.y })).max(0.0)
}

/// A Z axis on its own stand above the table.
fn apart(s: &XyzSpec, tol: f64, t: f64, p: &Probe, table: &Table) -> Result<(Hung, StandDims, f64), String> {
    let (q, n, d) = (&s.stand, s.way(), &p.dims);
    let bars = Bars::new(q, t, tol);
    let (g, w, h) = (bars.slot.grid, bars.w, bars.h);
    // the point below the load of Z is the middle of the table
    let front = d.carriage_z + d.carriage[2];
    let x0 = -n * (front + s.load_height);
    // the front of the beam and its back
    let (xf, xb) = (x0 - n * (d.base_height + t), x0 - n * (d.base_height + t + w));
    let ways = [way(&s.table.x), way(&s.table.y), 0.0];
    let boxes = swept(&table.parts, &table.items, ways, V3::ZERO, |_| true);
    let y_dims = &table.axes[1].layout.dims;
    let at_y = table.dims.upper;
    let level = if s.table.y_pose == Pose::Flat { at_y.point(V3::Z * (y_dims.carriage_z + y_dims.carriage[2])).z } else { at_y.o.z + 0.5 * y_dims.carriage[1] };

    // height of the axis
    let wide = (0.5 * d.base_width).max(40.0);
    let reach = p.side.max(wide);
    let below = top_in(&boxes, sorted(x0 - n * (d.base_height + p.behind), x0 + n * p.front), [-reach, reach]);
    let lowest = (below + GAP - p.low).ceil();
    let z0 = if s.room == 0.0 {
        lowest.max((level + WORK - p.low).ceil()) + s.stand.raise
    } else {
        let z = level + s.room - p.edge;
        if z < lowest - 1.0 {
            return Err(narrow(s, lowest + p.edge - level));
        }
        z
    };

    // where the columns can stand, and the lowest place for the beam
    let toes = [xf.min(xb) - TOE, xf.max(xb) + TOE.max(t)];
    let sides = bars.sides();
    let inner: Vec<f64> = sides.iter().map(|side| (beside(&boxes, *side, toes) + BESIDE).max(reach + 30.0).ceil()).collect();
    let far = most(inner.iter().copied()) + h;
    let under = top_in(&boxes, [xf.min(xb) - t, xf.max(xb) + t], [-far, far]) + GAP;

    // the beam behind the axis, as near to the middle of the base as possible
    let half = 0.5 * h + 24.0;
    let end = 0.5 * d.centered_span() - half;
    if end < 0.0 {
        return Err(format!("Z 軸底座只有 {} mm，蓋不住 {} mm 高的橫樑；請把 Z 行程加長 {} mm，或把機架的高度格數改小 (z.travel is too short for the beam)", plain(d.base_length, 1), plain(h, 0), plain((-2.0 * end).ceil(), 0)));
    }
    let tries = (0..=(end as i64)).flat_map(|v| [v as f64, -v as f64]);
    let c = tries.into_iter().find(|c| clear_of(*c, half, &p.things) && z0 + c - 0.5 * h >= under);
    let c = c.ok_or("Z 軸底座背面的馬達擋住橫樑的位置，或橫樑會撞到平台；請把 Z 馬達改成直結或改到旁邊，或加大 Z 滑台下方淨空 (no place for the beam behind the Z axis)")?;
    let l = lay(s, tol, c, down(half - 10.0, 0.5 * h + 7.5, 1.0))?;
    let at = Frame::new(v3(x0, 0.0, z0), V3::X * n, V3::Z);
    let zb = z0 + c;

    let mut a = Asm::of(tol, s.material);
    let xm = 0.5 * (xf + xb);
    let (low, high) = (zb - 0.5 * h, zb + 0.5 * h);
    let ends = match q.kind {
        StandKind::Portal => [-(inner[0] + h), inner[1] + h],
        StandKind::Column => {
            let free = -sides[0] * (wide + 5.0).ceil();
            sorted(free, sides[0] * (inner[0] + h))
        }
    };
    bars.bar(&mut a, "機架橫樑", V3::Y, v2(xm, high), ends)?;

    // the axis on the beam
    let nut = bars.slot.nut[0];
    let row = |i: u32| low + g * (i as f64 + 0.5);
    let to_slot = seat_of(q.series);
    let plate = a.block("Z 軸安裝板", TABLE, V3::X, v3(xf, -wide, zb - half), v3(xf + n * t, wide, zb + half), 4.0)?;
    a.slots = V3::Y;
    for z in [row(0), row(q.high - 1)] {
        for y in [-(wide - 12.0), wide - 12.0] {
            a.bolt(to_slot, v3(xf + n * t, y, z), V3::X * -n, &[Layer::Clear(plate, V3::ZERO), Layer::SlotNut(q.series)], Head::Flush)?;
        }
    }
    a.slots = V3::Z;
    let (screw, layer) = seat(&l.links);
    for p in l.links.seats.iter().map(|q| at.point(*q)) {
        a.bolt(screw, v3(xf, p.y, p.z), V3::X * n, &[Layer::Clear(plate, V3::ZERO), layer], Head::Flush)?;
    }

    // the columns with their feet, and the plates that hold the beam on them
    let ground = table.dims.ground;
    let bottom = ground + bars.foot;
    let drop = h.clamp(60.0, 120.0);
    if low - bottom < drop + 20.0 {
        return Err("機架的立柱太短，放不下角板；請加大 Z 滑台下方淨空 (the columns of the stand are too short)".into());
    }
    for (side, inner) in sides.iter().copied().zip(&inner) {
        let y = |v: f64| side * (inner + v);
        bars.column(&mut a, xm, side, *inner, ground, low)?;
        // inwards as far as the Z axis and what moves below the beam leave room
        let near: Vec<(V3, V3)> = boxes.iter().copied().filter(|b| b.1.z > low - drop - GAP).collect();
        let free = inner - reach.max(beside(&near, side, toes)) - GAP;
        let ext = free.min(h).floor();
        let ext = if ext < 30.0 { 0.0 } else { ext };
        let outline = if ext > 0.0 { vec![(h, high), (-ext, high), (-ext, low), (0.0, low - drop), (h, low - drop)] } else { vec![(h, high), (0.0, high), (0.0, low - drop), (h, low - drop)] };
        for (x, out) in [(xf, n), (xb, -n)] {
            let f = across(V3::X);
            let mut flat: Vec<V3> = outline.iter().map(|(v, z)| v3(0.0, y(*v), *z)).map(|p| v2(p.dot(f.x), p.dot(f.y))).collect();
            let area: f64 = (0..flat.len()).map(|i| flat[i].cross(flat[(i + 1) % flat.len()]).z).sum();
            if area < 0.0 {
                flat.reverse();
            }
            let body = Body::new(V3::X, Path::polygon(&flat), vec![], sorted(x, x + out * t), tol)?;
            let mut sizes = [h + ext, h + drop];
            sizes.sort_by(|a, b| b.total_cmp(a));
            let spec = format!("{} {}×{}×{}", a.plate_name(), plain(sizes[0], 1), plain(sizes[1], 1), plain(t, 1));
            let corner = a.made("機架角板", spec, SILVER, body);
            let layers = [Layer::Clear(corner, V3::ZERO), Layer::SlotNut(q.series)];
            let mut count = [0; 2];
            a.slots = V3::Y;
            let inwards = if ext > 0.0 { 14.0 - ext } else { 14.0 };
            for v in [h - 14.0, inwards].into_iter().take(if h - 14.0 - inwards > nut + 2.0 { 2 } else { 1 }) {
                for k in [0, q.high - 1] {
                    count[0] += a.bolt_first(to_slot, &[v3(x + out * t, y(v), row(k))], V3::X * -out, &layers, Head::Flush)?.is_some() as u32;
                }
            }
            a.slots = V3::Z;
            for k in [0, q.high - 1] {
                for z in [low - 14.0, low - drop + 14.0] {
                    count[1] += a.bolt_first(to_slot, &[v3(x + out * t, y(g * (k as f64 + 0.5)), z)], V3::X * -out, &layers, Head::Flush)?.is_some() as u32;
                }
            }
            if count[0] < 2 || count[1] < 2 {
                return Err("機架的角板沒有空位鎖螺絲，請換大一號的機架鋁擠型 (no room for the screws of the stand)".into());
            }
        }
    }
    let (parts, items) = a.finish(false)?;
    let span = if q.kind == StandKind::Portal { inner[0] + inner[1] + h } else { inner[0] + 0.5 * h };
    let throat = if q.kind == StandKind::Portal { inner[0] + inner[1] } else { inner[0] };
    let stand = StandDims { section: [w, h], beam: ends[1] - ends[0], post: low - bottom, foot: bars.foot, span, height: zb - ground, throat, line: line_of(&parts, low - bottom), frame: None };
    Ok((Hung { l, at, parts, items, plate: t, riser: 0.0, reach: 0.0 }, stand, level))
}

/// X on the ground, Y on a stand, and Z on Y. If it is Y that is on the ground, `x` is that Y axis and `y` is the X axis; both
/// are placed here along X and Y nevertheless, and `turn` puts everything in its real place.
struct Bed {
    x: Layout,
    y: Layout,
    at: Frame,
    hung: Hung,
    parts: Vec<Part>,
    items: Vec<Item>,
    stand: StandDims,
    level: f64,
    ground: f64,
    /// From the middle to the middles of the columns along Y.
    pads: Vec<f64>,
    /// Where the lower axis is.
    low: Frame,
    /// The axis that carries Z as it is built, and by how much its base is longer at both ends than it would be alone.
    beam: AxisSpec,
    longer: f64,
}

/// A frame seen from another one.
fn within(f: &Frame, g: &Frame) -> Frame {
    Frame { o: f.point(g.o), x: f.dir(g.x), y: f.dir(g.y), z: f.dir(g.z) }
}

/// A text about X and Y with both exchanged.
fn exchanged(text: &str) -> String {
    let mut out = text.to_string();
    for (a, b) in [("X 軸", "Y 軸"), ("X 馬達", "Y 馬達"), ("X 底座", "Y 底座"), ("X 滑台", "Y 滑台"), ("X 行程", "Y 行程"), ("the X", "the Y"), ("table.x", "table.y"), ("between X", "between Y")] {
        out = out.replace(a, "\u{1}").replace(b, a).replace('\u{1}', b);
    }
    out
}

/// An independent Y below a portal with X and Z, built as if it were X that is below.
fn bed(s: &XyzSpec, tol: f64, t: f64, p: &Probe) -> Result<Bed, String> {
    let none = |_: &Dims| Ok(Vec::new());
    let named = |name: &'static str| move |e: String| format!("{name} 軸：{e}");
    let (bed, (beam, pose)) = (s.bed(), s.beam());
    let x = layout_on(bed, tol, &none, None).map_err(named("X"))?;
    let (ground, level) = (-x.dims.base_height, x.dims.carriage_z + x.dims.carriage[2]);
    // it travels to +Y in the end, and is turned round here
    let below = Frame::new(V3::ZERO, V3::Z, -V3::X);
    let (mut low_parts, mut low_items) = (Vec::new(), Vec::new());
    join(&mut low_parts, &mut low_items, &x, &below, Of::X, "");
    let boxes = swept(&low_parts, &low_items, [way(bed), 0.0, 0.0], V3::ZERO, |_| true);
    let bars = Bars::new(&s.stand, t, tol);
    let (g, w, h) = (bars.slot.grid, bars.w, bars.h);
    let (side_on, n) = (pose == Pose::OnSide, s.way());

    // the columns stand below or behind the base of Y, and beside X
    let half = 0.5 * h + 24.0;
    let least: f64 = bars.sides().iter().map(|side| beside(&boxes, *side, [-1e6, 1e6])).fold(0.0, f64::max);
    let least = (least + BESIDE + 0.5 * h).ceil();
    let mut beam = beam.clone();
    let before = beam.margin;
    // a short axis gets a longer base, so that its columns fit beside X
    let v = loop {
        let first = layout_on(&beam, tol, &none, None).map_err(named("Y"))?;
        let things = hanging(&first);
        let far = (0.5 * first.dims.centered_span() - half - 1.0).floor();
        let clear = |v: &f64| bars.sides().iter().all(|side| clear_of(side * v, half, &things));
        // a portal as wide as Y allows, but a column as near to the middle as possible
        let places = if far < least { vec![] } else { down(far, least, 1.0) };
        let found = if s.stand.kind == StandKind::Portal { places.iter().copied().find(clear) } else { places.iter().rev().copied().find(clear) };
        if let Some(v) = found {
            break v;
        }
        let more = if far < least { least - far } else { 10.0 };
        if beam.travel_mode == TravelMode::Mechanical || beam.margin.max(beam.room()) + more > *limits::MARGIN.end() {
            return Err(if far < least {
                format!("Y 軸只有 {} mm，立柱放不到 X 軸兩旁；請把 Y 行程加長 (table.y.travel is too short for the columns)", plain(first.dims.base_length, 1))
            } else {
                "Y 軸底座背面的馬達擋住立柱的位置；請把 Y 馬達改成直結或改到旁邊，或把 Y 行程加長 (the motor behind the Y axis is in the way of the columns)".to_string() + rack_hint(&beam)
            });
        }
        beam.margin = beam.margin.max(beam.room()) + more;
    };
    let pads: Vec<f64> = bars.sides().iter().map(|side| side * v).collect();
    let on_y = |d: &Dims| Ok(pads.iter().map(|c| Pad { c: *c, a: down(half - 10.0, 0.5 * h + 7.5, 1.0), b: [8.0, 0.5 * d.base_width - 9.0] }).collect());
    let y = layout_on(&beam, tol, &on_y, None).map_err(named("Y"))?;
    let (bw, bh) = (y.dims.base_width, y.dims.base_height);

    // height of Y, and its place along X so that the load of Z is above the middle of X
    let under = if s.room > 0.0 { (s.room + p.low - p.edge).max(0.0) } else { WORK };
    let frame = |x: f64, z: f64| if side_on { Frame::new(v3(x, 0.0, z), V3::X, V3::Y) } else { Frame::new(v3(x, 0.0, z), V3::Z, V3::Y) };
    let own = cloud(&y, &frame(0.0, 0.0));
    let cap = t.max(bars.foot);
    let low = most(own.iter().map(|(_, q)| -q.z)).max(if side_on { 0.5 * bw } else { bh + cap });
    let (back, front) = (most(own.iter().map(|(_, q)| -q.x)).max(bh + t + w).max(0.5 * w), most(own.iter().map(|(_, q)| q.x)).max(0.5 * w));
    let long = most(own.iter().map(|(_, q)| q.y.abs()));
    let raise = if s.room > 0.0 { 0.0 } else { s.stand.raise };
    let (mut ox, mut lift) = (0.0, raise);
    let mut done = None;
    for _ in 0..10 {
        let z = (top_in(&boxes, [ox - back, ox + front], [-long, long]) + GAP).max(level + under) + low;
        let at = frame(ox, z.ceil() + lift);
        let others = swept(&low_parts, &low_items, [way(bed), 0.0, 0.0], V3::Y * way(&beam), |_| true);
        let host = Host { y: &y, at, others, level, least: level + under + raise, below: 0.5 * w + GAP, lifts: true };
        match if side_on { on_side(s, tol, t, p, &host)? } else { on_flat(s, tol, t, p, &host)? } {
            Err(missing) => lift += missing.ceil(),
            Ok(hung) => {
                let to = -(hung.reach + n * s.load_height);
                if (to - ox).abs() < 1e-6 {
                    done = Some((at, hung));
                    break;
                }
                ox = to;
            }
        }
    }
    let (at, hung) = done.ok_or(BLOCKED)?;

    let mut a = Asm::of(tol, s.material);
    let (screw, layer) = seat(&y.links);
    let seats: Vec<V3> = y.links.seats.iter().map(|q| at.point(*q)).collect();
    let mut post = 0.0;
    for (side, c) in bars.sides().iter().zip(&pads) {
        let inner = v - 0.5 * h;
        let own: Vec<V3> = seats.iter().copied().filter(|q| (q.y - c).abs() < half).collect();
        if side_on {
            // a plate on the front of the column, and the base of Y on that plate
            let (x0, zc) = (at.o.x - bh - t, at.o.z);
            let plate = a.block("Y 軸安裝板", TABLE, V3::X, v3(x0, c - half, zc - 0.5 * bw), v3(x0 + t, c + half, zc + 0.5 * bw), 4.0)?;
            bars.column(&mut a, x0 - 0.5 * w, *side, inner, ground, zc + 0.5 * bw)?;
            post = zc + 0.5 * bw - ground - bars.foot;
            a.slots = V3::Z;
            let mut count = 0;
            for k in [0, s.stand.high - 1] {
                for (from, step) in [(0.5 * bw - 12.0, -2.0), (12.0 - 0.5 * bw, 2.0)] {
                    let q = v3(x0 + t, c + g * (k as f64 + 0.5) - 0.5 * h, 0.0);
                    let points: Vec<V3> = (0..6).map(|i| q.with_z(zc + from + step * i as f64)).collect();
                    count += a.bolt_first(seat_of(s.stand.series), &points, -V3::X, &[Layer::Clear(plate, V3::ZERO), Layer::SlotNut(s.stand.series)], Head::Flush)?.is_some() as u32;
                }
            }
            if count < 4 {
                return Err("Y 軸安裝板沒有空位鎖到立柱上，請把 Y 底座加寬 (no room for the screws between Y and the columns)".into());
            }
            a.slots = V3::Y;
            for q in &own {
                a.bolt(screw, v3(x0, q.y, q.z), V3::X, &[Layer::Clear(plate, V3::ZERO), layer], Head::Flush)?;
            }
        } else {
            // a plate on the upper end of the column, and the base of Y on it
            let z = at.o.z - bh;
            let wide = 0.5 * bw.max(w);
            let plate = a.block("Y 軸安裝板", TABLE, V3::Z, v3(at.o.x - wide, c - half, z - cap), v3(at.o.x + wide, c + half, z), 4.0)?;
            bars.column(&mut a, at.o.x, *side, inner, ground, z - cap)?;
            post = z - cap - ground - bars.foot;
            for (x, v) in bars.cores() {
                a.bolt(bars.slot.screw, v3(at.o.x + x, side * (inner + v), z), -V3::Z, &[Layer::Clear(plate, V3::ZERO), Layer::Thread(2.5 * bars.slot.screw.d)], Head::Flush)?;
            }
            a.slots = V3::Y;
            for q in &own {
                a.bolt(screw, q.with_z(z - cap), V3::Z, &[Layer::Clear(plate, V3::ZERO), layer], Head::Flush)?;
            }
        }
    }
    let (parts, items) = a.finish(false)?;
    let portal = s.stand.kind == StandKind::Portal;
    let height = if side_on { at.o.z } else { at.o.z - 0.5 * bh } - ground;
    let stand = StandDims { section: [w, h], beam: 0.0, post, foot: bars.foot, span: if portal { 2.0 * v } else { v }, height, throat: if portal { 2.0 * v - h } else { v - 0.5 * h }, line: line_of(&parts, post), frame: None };
    Ok(Bed { x, y, at, hung, parts, items, stand, level, ground, pads, low: below, longer: beam.margin - before, beam })
}

/// X on the ground, and Y with Z behind it: the base of Y lies flat on the machine or on columns that all stand behind X. A frame moves with
/// the Y carriage: a beam lies low on the carriage, an upright behind Z stands at its front end, and braces go from the top of the upright to
/// the rear end of the beam. Nothing that stands still is above X.
fn behind(s: &XyzSpec, tol: f64, t: f64, p: &Probe) -> Result<Bed, String> {
    let none = |_: &Dims| Ok(Vec::new());
    let named = |name: &'static str| move |e: String| format!("{name} 軸：{e}");
    let own = Frame::new(V3::ZERO, V3::Z, V3::X);
    let x = layout_on(&s.table.x, tol, &none, None).map_err(named("X"))?;
    let (ground, level) = (-x.dims.base_height, x.dims.carriage_z + x.dims.carriage[2]);
    let (mut low_parts, mut low_items) = (Vec::new(), Vec::new());
    join(&mut low_parts, &mut low_items, &x, &own, Of::X, "");
    let boxes = swept(&low_parts, &low_items, [way(&s.table.x), 0.0, 0.0], V3::ZERO, |_| true);

    // the columns below the base of Y; its left end is the front one
    let bars = Bars::new(&s.stand, t, tol);
    let (g, w, h, cap) = (bars.slot.grid, bars.w, bars.h, t.max(bars.foot));
    let half = 0.5 * h + 24.0;
    let mut beam = s.table.y.clone();
    let before = beam.margin;
    let floor = s.on_floor();
    let pads: Vec<f64> = loop {
        if floor {
            break vec![];
        }
        let first = layout_on(&beam, tol, &none, None).map_err(named("Y"))?;
        let things = hanging(&first);
        let far = (0.5 * first.dims.centered_span() - half - 1.0).floor();
        let clear = |v: &f64| clear_of(*v, half, &things);
        if s.stand.kind == StandKind::Column {
            if let Some(v) = (0..=(far.max(-1.0) as i64)).flat_map(|v| [v as f64, -v as f64]).find(clear) {
                break vec![v];
            }
        } else {
            let places = down(far, -far, 1.0);
            let (front, back) = (places.iter().rev().copied().find(clear), places.iter().copied().find(clear));
            if let Some((a, b)) = front.zip(back).filter(|(a, b)| b - a >= (2.0 * half).max(h + TOE) + 2.0) {
                break vec![a, b];
            }
        }
        if beam.travel_mode == TravelMode::Mechanical || beam.margin.max(beam.room()) + 10.0 > *limits::MARGIN.end() {
            return Err("Y 軸太短或底座背面的馬達擋住，立柱放不下；請把 Y 行程加長、把 Y 馬達改成直結，或改用單柱 (no room for the columns below the Y axis)".into());
        }
        beam.margin = beam.margin.max(beam.room()) + 10.0;
    };
    let on_y = |d: &Dims| Ok(pads.iter().map(|c| Pad { c: *c, a: down(half - 10.0, 0.5 * h + 7.5, 1.0), b: [8.0, 0.5 * d.base_width - 9.0] }).collect());
    let y = layout_on(&beam, tol, &on_y, None).map_err(named("Y"))?;
    let (d, reach_y) = (&y.dims, way(&beam));

    // the beam lies on a plate on the Y carriage, between the screws of that plate
    let Some(first) = y.links.payload.first().copied() else { return Err(NO_PAYLOAD.into()) };
    let widest = (1..=s.stand.wide).rev().find(|k| 0.5 * g * *k as f64 + 6.0 <= first.y.abs());
    let widest = widest.ok_or("Y 滑台太窄，放不下 Z 三角架的橫樑；請把 Y 滑台或導軌間距加寬，或把機架鋁擠型改小一號 (the Y carriage is too narrow for the frame of Z)")?;
    let (long, wide_y) = ((first.x.abs() + 9.0).max(0.5 * d.carriage[0]), (first.y.abs() + 9.0).max(0.5 * d.carriage[1]));
    let face = d.carriage_z + d.carriage[2];
    let all = edges(&y, &own);
    let still = |from: f64, to: f64| most(all.iter().filter(|e| !e.0).filter_map(|e| between(e.1, V3::X, [from, to])).flatten().map(|q| q.z));
    let sliding = most(all.iter().filter(|e| e.0).flat_map(|e| e.1).map(|q| q.z));
    let front_top = still(-1e6, reach_y);
    // what has to be between the carriage and the plate if the beam ends this far behind the plate
    let need = |rear: f64| (still(-reach_y - long, reach_y + long) + GAP).max(sliding).max(still(-1e6, reach_y + long + rear) + GAP - t) - face;
    let rear = down(120.0, 0.0, 10.0).into_iter().find(|v| need(*v) <= need(0.0).max(0.0) + 0.01).unwrap_or(0.0);
    let block = |more: f64| if more > 0.01 { up_to(more, 1.0).max(6.0) } else { 0.0 };
    let mut r = block(need(rear));
    if r > SOLID {
        return Err(format!("Y 軸的馬達或帶輪比滑台高 {} mm，Z 三角架的橫樑過不去；請把 Y 馬達改到後端、下方或直結 (parts of the Y axis are in the way of the frame of Z)", plain(r, 0)));
    }

    // along Y: the load of Z is above the middle of X
    let z_front = p.dims.carriage_z + p.dims.carriage[2];
    let y_z = z_front + s.load_height;
    let (yb, yf) = (y_z + p.dims.base_height, y_z + p.dims.base_height + t);
    let deep_most = 2.0 * g;

    // height: Z as low as wanted, the beam low on Y, and columns that are long enough for their screws
    let reach = p.side.max((0.5 * p.dims.base_width).max(40.0)).max(0.5 * w + t.max(12.0) + 4.0);
    let below = top_in(&boxes, [-reach, reach], [y_z - p.front - reach_y, yf.max(yb + p.behind) + deep_most + reach_y]);
    let lowest = (below + GAP - p.low).ceil();
    let over = top_in(&boxes, [-reach.max(wide_y), reach.max(wide_y)], [yb - reach_y, 1e6]) + GAP;
    let points = cloud(&y, &own);
    let deep = most(points.iter().map(|(_, q)| -q.z));
    if floor && deep > d.base_height + 0.05 {
        return Err("Y 軸不墊高時，底座下面不能有馬達或皮帶；請把 Y 馬達改成直結、改到旁邊或上方，或改用立柱墊高 (nothing may hang below the base of Y when it lies on the machine)".into());
    }
    if floor {
        r = r.max(block(over - (ground + d.base_height + face + t)));
        if r > SOLID {
            return Err(format!("Y 不墊高時，Z 三角架要比 Y 滑台高 {} mm 才過得了 X 軸；請改用立柱墊高，或把 X 馬達改成直結 (the frame of Z does not pass over X, use columns)", plain(r, 0)));
        }
    }
    let least_y = if floor { ground + d.base_height } else { ground + (bars.foot + 5.0 * bars.slot.screw.d + 10.0 + cap + d.base_height).max(deep + GAP) };
    // lower edge of the beam for a height of Z
    let beam_at = |z: f64| if floor { least_y + face + r + t } else { (least_y + face + r + t).max(over).max(z + p.low).ceil() };
    let ends = 0.5 * p.dims.centered_span() - 1.0;
    // upper end of the upright: that of the base of Z, or below a motor behind it
    let top_at = |z: f64| -> Option<f64> {
        let (low, mut high) = (beam_at(z), z + ends);
        for [a, b] in &p.things {
            if z + b + GAP > low {
                high = high.min(z + a - GAP);
            }
        }
        (high - low >= (h + 50.0).max(110.0) && high - low.max(z - ends) >= 80.0).then_some(high)
    };
    let able = (0..600).map(|i| lowest + i as f64).find(|z| top_at(*z).is_some());
    let able = able.ok_or(if p.things.is_empty() { "Z 軸底座太短，Z 三角架的直樑鎖不上去；請把 Z 行程加長，或把機架的高度格數改小 (z.travel is too short for the frame of Z)" } else { "Z 軸底座背面的馬達擋住三角架的直樑；請把 Z 馬達改成直結或改到旁邊，或把 Z 行程加長 (the motor behind the Z axis is in the way of its frame)" })?;
    let start_z = if s.room == 0.0 { able.max((level + WORK - p.low).ceil()) } else { level + s.room - p.edge };
    if start_z < able - 1e-6 {
        return Err(narrow(s, able + p.edge - level));
    }
    let top_z = top_at(start_z).ok_or(BLOCKED)?;
    let raise = if s.room == 0.0 { s.stand.raise } else { 0.0 };
    // without columns only Z and its upright get higher
    let (z0, zt, bottom) = (start_z + raise, top_z + raise, beam_at(start_z) + if floor { 0.0 } else { raise });
    let top = bottom + h;

    // Z on a plate, with its screws between or outside of the profiles; those are as wide as possible
    let edge = 0.5 * p.dims.base_width - 9.0;
    let tw = t.max(12.0);
    let (low, high) = (bottom.max(z0 - ends) - z0, zt - z0);
    let (c, far) = (0.5 * (low + high), 0.5 * (high - low) - 10.0);
    let apart = if s.z.base.kind == BaseKind::Extrusion { profile(s.z.base.series).nut[0] + 3.0 } else { 14.0 };
    let mut found = None;
    'all: for cells in (1..=widest).rev() {
        let bx = [0.5 * g * cells as f64, 0.5 * g * cells as f64 + tw];
        for b in [[8.0, edge.min(bx[0] - 7.0)], [bx[1] + 7.0, edge]] {
            for two in [true, false] {
                if b[1] < b[0] || two && far < 25.0 + apart {
                    continue;
                }
                let pads = |_: &Dims| {
                    let mut all = vec![Pad { c, a: down(far, 0.6 * far, 1.0), b }];
                    if two {
                        all.push(Pad { c, a: down(0.5 * far, 0.5 * apart, 1.0).into_iter().filter(|a| *a <= 0.6 * far - apart).collect(), b });
                    }
                    Ok(all)
                };
                let clear = |l: &Layout| l.links.seats.iter().all(|q| q.y.abs() < bx[0] - 6.0 || q.y.abs() > bx[1] + 6.0);
                if let Some(l) = layout_on(&s.z, tol, &pads, None).ok().filter(clear) {
                    found = Some((l, cells, bx));
                    break 'all;
                }
            }
        }
    }
    let (l, cells, bx) = found.ok_or("Z 軸底座背面沒有空位鎖安裝板（螺絲要避開三角架的側板）；請把 Z 底座改成板材或換一種寬度，或把機架寬度格數改掉 (no room below the Z base for the screws of its frame)")?;
    let deep_cells = if cells == 1 { 2 } else { 1 };
    let upright = Bars::new(&Stand { wide: cells, high: deep_cells, ..s.stand.clone() }, t, tol);
    let beam_bars = Bars::new(&Stand { wide: cells, ..s.stand.clone() }, t, tol);
    let ym = yf + 0.5 * upright.h;
    let yr = yf + upright.h;

    // Y begins behind X, and behind Z in its last place unless Z passes above it
    let ahead = most(points.iter().filter(|q| !q.0).map(|(_, q)| -q.x));
    let beside_y = most(points.iter().map(|(_, q)| q.y.abs())).max(0.5 * w + TOE);
    let zy = bottom - t - r - face;
    let passes = z0 + p.low >= zy + front_top + GAP;
    let mut start = beside(&boxes, 1.0, [-beside_y, beside_y]) + BESIDE;
    if !passes {
        start = start.max(yr.max(yb + p.behind) + reach_y + GAP);
    }
    let y0 = yr + ((start + ahead).max(yr + long + 2.0) - yr).ceil();
    let end = y0 + long + rear;
    let length = end - yr;
    let at = Frame::new(v3(0.0, y0, zy), V3::Z, V3::Y);

    // braces from the top of the upright to the rear end of the beam, and plates in the corner below them
    let wide_b = (1.25 * g).clamp(32.0, 50.0);
    let mut brace = None;
    // the upright goes on above the base of Z, beside its motor, until the braces are steep enough
    let steep = bottom + 0.5 * h + 0.6 * (end - ym);
    let above = p.things.iter().filter(|q| z0 + q[1] + GAP > zt).map(|q| z0 + q[0] - GAP).fold(z0 + ends + 120.0, f64::min);
    let head = if s.stand.brace { steep.min(above).floor().max(zt) } else { zt };
    if s.stand.brace {
        let mut b = Brace { head: [ym, head - 0.6 * wide_b], foot: [end - 0.6 * wide_b, bottom + 0.5 * h], wide: wide_b };
        let [run, rise, l] = b.slope();
        // the upper corner of its end is at the top of the upright
        b.head[1] = head - 0.5 * wide_b * l / run.max(1.0) * 0.8;
        if run >= 80.0 && rise >= 50.0 {
            brace = Some(b);
        }
    }
    let corner = |b: Option<&Brace>| -> Option<[f64; 2]> {
        let free = |y: f64, z: f64| b.is_none_or(|b| b.above(y, z) <= -0.5 * b.wide - 3.0);
        let along = down(90.0_f64.min(length - 2.0), 34.0, 1.0).into_iter().find(|v| free(yr + v, top))?;
        let wanted = (h + 60.0).max(z0 - ends + 90.0 - bottom).min(zt - bottom);
        let up = down(wanted.floor(), h + 24.0, 1.0).into_iter().find(|v| free(yr, bottom + v))?;
        Some([along, up])
    };
    let mut sizes = corner(brace.as_ref());
    if sizes.is_none() {
        (brace, sizes) = (None, corner(None));
    }
    let head = if brace.is_some() { head } else { zt };
    let [along, up] = sizes.ok_or("Z 三角架的轉角沒有空位放連接板；請把 Y 滑台或 Z 行程加長 (no room for the plates in the corner of the frame)")?;

    let at_z = Frame::new(v3(0.0, y_z, z0), -V3::Y, V3::Z);
    let mut a = Asm::of(tol, s.material);
    a.motion = Motion::Slide;
    upright.bar(&mut a, "Z 軸直樑", V3::Z, v2(0.0, yr), [bottom, head])?;
    beam_bars.bar(&mut a, "Z 軸橫樑", V3::Y, v2(0.0, top), [yr, end])?;
    let plate = a.block("橫樑底板", TABLE, V3::Z, v3(-wide_y, y0 - long, bottom - t), v3(wide_y, y0 + long, bottom), 4.0)?;
    let nut = seat_of(s.stand.series);
    a.slots = V3::Y;
    let mut count = 0;
    for k in [0, cells - 1].into_iter().take(cells.min(2) as usize) {
        let xs = g * (k as f64 + 0.5) - bx[0];
        for side in [-1.0, 1.0] {
            let points: Vec<V3> = down(long - 12.0, 8.0, 2.0).into_iter().map(|v| v3(xs, y0 + side * v, bottom - t)).collect();
            count += a.bolt_first(nut, &points, V3::Z, &[Layer::Clear(plate, V3::ZERO), Layer::SlotNut(s.stand.series)], Head::Flush)?.is_some() as u32;
        }
    }
    if count < 2 {
        return Err("橫樑底板沒有空位鎖橫樑，請把 Y 滑台加長 (no room for the screws of the beam)".into());
    }
    let mut layers = vec![Layer::Clear(plate, V3::ZERO)];
    if r > 0.0 {
        let (q, z) = (v3(0.5 * d.carriage[1], 0.5 * d.carriage[0], 0.0), zy + face);
        layers.push(Layer::Clear(a.block("墊高塊", PLATE, V3::Z, v3(-q.x, y0 - q.y, z), v3(q.x, y0 + q.y, z + r), 4.0)?, V3::ZERO));
    }
    layers.push(Layer::Thread(y.links.payload_depth));
    for q in y.links.payload.iter().map(|q| at.point(*q)) {
        a.bolt(M5, q.with_z(bottom), -V3::Z, &layers, Head::Flush)?;
    }

    let wide = (0.5 * p.dims.base_width).max(40.0).max(bx[1] + 4.0);
    let front = a.block("Z 軸安裝板", TABLE, V3::Y, v3(-wide, yb, bottom), v3(wide, yf, zt), 4.0)?;
    // a plate beside the frame, from its outline in Y and Z
    let f = across(V3::X);
    let beside_frame = |a: &mut Asm, name: &str, side: f64, outline: &[V3]| -> Result<usize, String> {
        let mut q: Vec<V3> = outline.iter().map(|p| v3(0.0, p.x, p.y)).map(|p| v2(p.dot(f.x), p.dot(f.y))).collect();
        let area: f64 = (0..q.len()).map(|i| q[i].cross(q[(i + 1) % q.len()]).z).sum();
        if area < 0.0 {
            q.reverse();
        }
        let size = |k: fn(&V3) -> f64| most(outline.iter().map(k)) + most(outline.iter().map(|p| -k(p)));
        let mut sizes = [size(|p| p.x), size(|p| p.y)];
        sizes.sort_by(|a, b| b.total_cmp(a));
        let spec = format!("{} {}×{}×{}", a.plate_name(), plain(sizes[0], 1), plain(sizes[1], 1), plain(tw, 1));
        let body = Body::new(V3::X, Path::polygon(&q), vec![], sorted(side * bx[0], side * bx[1]), tol)?;
        Ok(a.made(name, spec, TABLE, body))
    };
    let from = |p: f64, step: f64| (0..10).map(move |i| p + step * i as f64);
    let slots_y: Vec<f64> = (0..deep_cells).map(|k| yf + g * (k as f64 + 0.5)).collect();
    let rows = [bottom + 0.5 * g, top - 0.5 * g];
    // nuts in the same slot need their length
    let pitch = profile(s.stand.series).nut[0] + 2.0;
    for side in [-1.0, 1.0] {
        let mut used: Vec<V3> = Vec::new();
        let free = |used: &[V3], points: Vec<V3>| -> Vec<V3> {
            points.into_iter().filter(|p| used.iter().all(|u| (p.y - u.y).abs() > 1.0 && (p.z - u.z).abs() > 1.0 || (*p - *u).norm() >= pitch)).collect()
        };
        let outline = [v2(yf, bottom), v2(yr + along, bottom), v2(yr + along, top), v2(yr, bottom + up), v2(yf, bottom + up)];
        let gusset = beside_frame(&mut a, "三角架角板", side, &outline)?;
        let layers = [Layer::Clear(gusset, V3::ZERO), Layer::SlotNut(s.stand.series)];
        let u = side * 0.5 * (bx[0] + bx[1]);
        let mut count = [0; 3];
        for (z, step) in [(bottom + 12.0, 1.0), (bottom + up - 12.0, -1.0), (bottom + 0.5 * up, 1.0)] {
            let points: Vec<V3> = from(z, step).map(|z| v3(u, yb, z)).collect();
            count[0] += a.bolt_first(M5, &points, V3::Y, &[Layer::Clear(front, V3::ZERO), Layer::Tap(gusset, 12.0)], Head::Flush)?.is_some() as u32;
        }
        a.slots = V3::Z;
        for y in &slots_y {
            for (z, step) in [(bottom + up - 13.0, -2.0), (bottom + 14.0, 2.0)] {
                let points: Vec<V3> = from(z, step).map(|z| v3(side * bx[1], *y, z)).collect();
                if let Some(p) = a.bolt_first(nut, &free(&used, points), V3::X * -side, &layers, Head::Flush)? {
                    used.push(p);
                    count[1] += 1;
                }
            }
        }
        a.slots = V3::Y;
        for z in rows {
            for (y, step) in [(yr + along - 12.0, -2.0), (yr + 12.0, 2.0)].into_iter().take(if along >= 50.0 { 2 } else { 1 }) {
                let points: Vec<V3> = from(y, step).map(|y| v3(side * bx[1], y, z)).collect();
                if let Some(p) = a.bolt_first(nut, &free(&used, points), V3::X * -side, &layers, Head::Flush)? {
                    used.push(p);
                    count[2] += 1;
                }
            }
        }
        if count.iter().any(|n| *n < 2) {
            return Err("三角架的角板沒有空位鎖螺絲；請把 Z 行程加長，或換大一號的機架鋁擠型 (no room for the screws in the corner of the frame)".into());
        }
        let Some(b) = &brace else { continue };
        let bar = beside_frame(&mut a, "Z 軸斜撐", side, &b.outline([yf, end], [bottom, head]))?;
        let layers = [Layer::Clear(bar, V3::ZERO), Layer::SlotNut(s.stand.series)];
        let [run, rise, l] = b.slope();
        let mut count = [0; 2];
        a.slots = V3::Z;
        for y in &slots_y {
            let (z, ext) = (b.head[1] - (y - b.head[0]) * rise / run, 0.5 * b.wide * l / run - 10.0);
            for (z, step) in [((z + ext).min(head - 10.0), -1.0), (z - ext, 1.0)] {
                let points: Vec<V3> = from(z, step).map(|z| v3(side * bx[1], *y, z)).collect();
                if let Some(p) = a.bolt_first(nut, &free(&used, points), V3::X * -side, &layers, Head::Flush)? {
                    used.push(p);
                    count[0] += 1;
                }
            }
        }
        a.slots = V3::Y;
        for z in rows {
            let (y, ext) = (b.foot[0] + (b.foot[1] - z) * run / rise, 0.5 * b.wide * l / rise - 10.0);
            for (y, step) in [((y + ext).min(end - 12.0), -2.0), (y - ext, 2.0)] {
                let points: Vec<V3> = from(y, step).map(|y| v3(side * bx[1], y, z)).filter(|q| q.y <= end - 11.0).collect();
                if let Some(p) = a.bolt_first(nut, &free(&used, points), V3::X * -side, &layers, Head::Flush)? {
                    used.push(p);
                    count[1] += 1;
                }
            }
        }
        if count[0] < 1 || count[1] < 1 {
            return Err("Z 斜撐沒有空位鎖螺絲；請把 Z 行程加長、換大一號的機架鋁擠型，或關閉斜撐 (no room for the screws of the braces)".into());
        }
    }
    a.slots = V3::Z;
    let (screw, layer) = seat(&l.links);
    for q in l.links.seats.iter().map(|q| at_z.point(*q)) {
        a.bolt(screw, v3(q.x, yf, q.z), -V3::Y, &[Layer::Clear(front, V3::ZERO), layer], Head::Flush)?;
    }
    let (parts, items) = a.finish(false)?;
    let mass_of = |name: &str| parts.iter().find(|p| p.name == name).map_or(0.0, |p| p.mass());
    let bare = Hung { reach: 0.0, l, at: at_z, parts: vec![], items: vec![], plate: t, riser: r };
    let z_top = bare.top(s);
    let frame = FrameDims {
        wide: cells,
        deep: deep_cells,
        beam: [length, mass_of("Z 軸橫樑")],
        upright: [head - bottom, mass_of("Z 軸直樑")],
        corner: [ym, bottom + 0.5 * h],
        z: [z_top.mass, z_top.centers.iter().map(|c| c.y).fold(f64::INFINITY, f64::min), 0.5 * (bottom.max(z0 - ends) + zt)],
        brace: brace.map(|b| BraceDims { head: b.head, foot: b.foot, section: [b.wide, tw] }),
        under: bottom - level,
        front: yf - 0.5 * beam.usable_travel(),
    };
    let hung = Hung { reach: y0 - s.load_height, parts, items, ..bare };

    // Y on its columns
    let mut a = Asm::of(tol, s.material);
    let (screw, layer) = seat(&y.links);
    let under = at.o.z - d.base_height;
    let across_y = 0.5 * d.base_width.max(w);
    for c in &pads {
        let yc = y0 + c;
        let plate = a.block("Y 軸安裝板", TABLE, V3::Z, v3(-across_y, yc - half, under - cap), v3(across_y, yc + half, under), 4.0)?;
        bars.column(&mut a, 0.0, 1.0, yc - 0.5 * h, ground, under - cap)?;
        for (u, v) in bars.cores() {
            a.bolt(bars.slot.screw, v3(u, yc - 0.5 * h + v, under), -V3::Z, &[Layer::Clear(plate, V3::ZERO), Layer::Thread(2.5 * bars.slot.screw.d)], Head::Flush)?;
        }
        a.slots = V3::Y;
        for q in y.links.seats.iter().map(|q| at.point(*q)).filter(|q| (q.y - yc).abs() < half) {
            a.bolt(screw, q.with_z(under - cap), V3::Z, &[Layer::Clear(plate, V3::ZERO), layer], Head::Flush)?;
        }
    }
    let (parts, items) = a.finish(false)?;
    let post = if floor { 0.0 } else { under - cap - ground - bars.foot };
    let span = if pads.len() > 1 { pads[1] - pads[0] } else { 0.0 };
    let stand = StandDims {
        section: [w, h],
        beam: 0.0,
        post,
        foot: if floor { 0.0 } else { bars.foot },
        span,
        height: at.o.z - 0.5 * d.base_height - ground,
        throat: if pads.len() > 1 { span - h } else { pads.first().map_or(0.0, |c| y0 + c - 0.5 * h) },
        line: if floor { 0.0 } else { line_of(&parts, post) },
        frame: Some(frame),
    };
    Ok(Bed { x, y, at, hung, parts, items, stand, level, ground, pads, low: own, longer: beam.margin - before, beam })
}

/// Mass of the profile of the columns per length.
fn line_of(parts: &[Part], long: f64) -> f64 {
    parts.iter().find(|p| p.name == "機架立柱").map_or(0.0, |p| p.mass() / long)
}

/// Screw into the slot nuts of a profile.
fn seat_of(series: Series) -> Metric {
    match series {
        Series::J20 => M4,
        Series::S20 => M5,
        _ => M6,
    }
}

/// Adds parts that have their places already. `like`: any axis.
fn add(parts: &mut Vec<Part>, items: &mut Vec<Item>, more: &[Part], places: &[Item], of: Of, like: &Layout, turn: &Frame) {
    let own = Layout { parts: more.to_vec(), items: places.to_vec(), dims: Dims::default(), notes: vec![], motor: like.motor, links: like.links.clone() };
    join(parts, items, &own, turn, of, "");
}

impl Hung {
    /// Adds the axis and its connection to the parts of a machine. `of`: Z, and what its connection belongs to.
    fn join(&self, parts: &mut Vec<Part>, items: &mut Vec<Item>, of: [Of; 2], turn: &Frame) {
        join(parts, items, &self.l, &within(turn, &self.at), of[0], "Z 軸 ");
        add(parts, items, &self.parts, &self.items, of[1], &self.l, turn);
    }

    /// Mass and center of gravity with the load of Z, in the lowest and in the highest place of its carriage.
    fn top(&self, s: &XyzSpec) -> Top {
        let mut all: Vec<(f64, V3, f64)> = self.items.iter().map(|i| {
            let p = &self.parts[i.part];
            (p.mass(), i.place.apply(p.mesh.center()), 0.0)
        }).collect();
        all.extend(self.l.items.iter().map(|i| {
            let p = &self.l.parts[i.part];
            (p.mass(), self.at.point(i.place.apply(p.mesh.center())), i.motion.follow())
        }));
        let d = &self.l.dims;
        all.push((s.z.load.mass, self.at.point(V3::Z * (d.carriage_z + d.carriage[2] + s.load_height)), 1.0));
        let mass: f64 = all.iter().map(|a| a.0).sum();
        let center = |z: f64| all.iter().fold(V3::ZERO, |sum, (m, c, up)| sum + (*c + V3::Z * (z * up)) * (m / mass));
        Top { mass, centers: [-0.5, 0.5].map(|k| center(k * d.usable_travel)).into() }
    }
}

impl Xyz {
    pub fn build(s: &XyzSpec, tol: f64) -> Result<Xyz, String> {
        s.check()?;
        let p = Probe::new(&s.z, tol)?;
        let t = if s.plate > 0.0 { s.plate } else if p.dims.carriage[2] <= 12.0 { 12.0 } else { 15.0 };
        let world = Frame::new(V3::ZERO, V3::Z, V3::X);
        let (mut parts, mut items) = (Vec::new(), Vec::new());
        let mut notes = Vec::new();
        let below = |n: &&String| !n.contains("低於底座底面");
        let (mut two, mut table) = (None, None);
        let (hung, stand, level, ground) = match s.mount {
            ZMount::YzApart | ZMount::XzApart => {
                let other = s.mount == ZMount::XzApart;
                let named = |text: &str| if other { exchanged(text) } else { text.to_string() };
                let mut b = if other { bed(s, tol, t, &p) } else { behind(s, tol, t, &p) }.map_err(|e| named(&e))?;
                b.parts.iter_mut().for_each(|p| p.name = named(&p.name));
                let turn = if other { Frame::new(V3::ZERO, V3::Z, -V3::Y) } else { world };
                let (low, high, z) = if other { (Of::YAlone, Of::X, Of::ZOnX) } else { (Of::X, Of::YAlone, Of::ZOnYAlone) };
                join(&mut parts, &mut items, &b.x, &within(&turn, &b.low), low, &named("X 軸 "));
                join(&mut parts, &mut items, &b.y, &within(&turn, &b.at), high, &named("Y 軸 "));
                b.hung.join(&mut parts, &mut items, [z, high], &turn);
                add(&mut parts, &mut items, &b.parts, &b.items, Of::X, &b.x, &turn);
                notes.extend(b.x.notes.iter().map(|n| format!("{}：{n}", named("X 軸"))));
                notes.extend(b.y.notes.iter().filter(below).map(|n| format!("{}：{n}", named("Y 軸"))));
                let top = b.hung.top(s);
                let (mut all, sag) = split_loads(s, &b.x, &b.y, &b.at, &top, &b.stand, &b.pads);
                if b.longer > 0.0 {
                    notes.push(format!("{}底座兩端各加長 {} mm，讓立柱放得下", named("Y 軸"), plain(b.longer, 1)));
                }
                let mut beam = b.beam.clone();
                beam.load.mass += top.mass;
                let mut axes = [Model::of(s.bed().clone(), b.x), Model::of(beam, b.y)];
                if other {
                    axes.reverse();
                    all.bearings.reverse();
                }
                if let Some(f) = &b.stand.frame {
                    if s.stand.brace && f.brace.is_none() {
                        notes.push("斜撐放不下（直樑或橫樑太短），這台沒有斜撐；把 Z 行程加長就放得下".into());
                    }
                    let low = b.hung.at.o.z + p.low - b.level;
                    if f.under < low - 1.0 {
                        notes.push(format!("Y 走到最前面時，三角架會伸到 X 滑台上方，下緣離滑台面 {} mm；比這個高的工件，後緣不要超過 X 滑台中心線{} {} mm（要更高的空間請改用立柱墊高 Y）", plain(f.under, 1), if f.front >= 0.0 { "後方" } else { "前方" }, plain(f.front.abs(), 0)));
                    }
                }
                b.hung.at = within(&turn, &b.hung.at);
                two = Some((all, sag, axes, Halves { at: b.at, stand: b.stand.clone(), pads: b.pads, top, beam: b.beam, other, turn }));
                (b.hung, Some(b.stand), b.level, b.ground)
            }
            ZMount::Apart => {
                let xy = Table::build(&s.table, tol)?;
                let (hung, stand, level) = apart(s, tol, t, &p, &xy)?;
                (parts, items) = (xy.parts.to_vec(), xy.items.to_vec());
                hung.join(&mut parts, &mut items, [Of::Z, Of::Z], &world);
                let ground = xy.dims.ground;
                table = Some(xy);
                (hung, Some(stand), level, ground)
            }
            ZMount::OnY => {
                let (xy, hung) = Xyz::on_table(s, tol, t, &p)?;
                (parts, items) = (xy.parts.to_vec(), xy.items.to_vec());
                hung.join(&mut parts, &mut items, [Of::ZOnY, Of::Y], &world);
                let ground = xy.dims.ground;
                table = Some(xy);
                (hung, None, ground, ground)
            }
        };
        if let Some(t) = &table {
            notes.extend(t.notes.iter().cloned());
        }

        let boxes = swept(&parts, &items, [0.0; 3], V3::ZERO, |_| true);
        let extent = |k: fn(&V3) -> f64| most(boxes.iter().map(|b| k(&b.1))) + most(boxes.iter().map(|b| -k(&b.0)));
        let edge = hung.at.o.z + p.edge - level;
        let dims = XyzDims {
            size: [extent(|p| p.x), extent(|p| p.y), extent(|p| p.z)],
            plate: hung.plate,
            riser: hung.riser,
            at: hung.at,
            level: level - ground,
            room: [edge, edge + hung.l.dims.usable_travel],
            base: hung.at.o.z + p.low - level,
            reach: hung.reach.abs(),
            stand,
        };
        if s.mount != ZMount::OnY && s.room > 0.0 && s.stand.raise > 0.0 {
            notes.push("已經指定 Z 滑台下方淨空，立柱高度由它決定；「立柱加高」沒有作用".into());
        }
        if s.mount != ZMount::OnY && dims.base < 5.0 {
            notes.push("Z 軸下端離下面的滑台面不到 5 mm，工件會撞到；請加大 Z 滑台下方淨空".into());
        }
        if s.mount != ZMount::Apart && s.look == Side::Left && s.beam().1 == Pose::OnSide {
            let (name, to) = if s.mount == ZMount::XzApart { ("X", "前 (−Y)") } else { ("Y", "右 (+X)") };
            notes.push(format!("{name} 軸立著時，Z 軸只能裝在它的滑台面上，固定朝{to}"));
        }
        notes.extend(hung.l.notes.iter().filter(below).map(|n| format!("Z 軸：{n}")));
        let total = hung.top(s).mass;
        let mut loads = z_loads(s, &hung.l, &hung.at, dims.stand.as_ref(), total);
        let (apart, halves) = two.map(|(all, sag, axes, halves)| {
            (loads.below, loads.sag) = (Some(all), Some(sag));
            (axes, halves)
        }).unzip();
        let z = Model::of(s.z.clone(), hung.l);
        Ok(Xyz { spec: s.clone(), table, apart, z, parts: Arc::new(parts), items: Arc::new(items), dims, loads, notes, halves, clashes: OnceLock::new(), capacity: OnceLock::new(), failures: OnceLock::new() })
    }

    /// The same parts with other loads. `s` may differ only in them.
    pub(crate) fn loaded(&self, s: XyzSpec) -> Xyz {
        let more = s.z.load.mass - self.spec.z.load.mass;
        let d = &self.z.layout.dims;
        // the load of Z in the lowest and in the highest place, like `Hung::top`
        let places = |at: &Frame| [-0.5, 0.5].map(|k| at.point(V3::Z * (d.carriage_z + d.carriage[2] + s.load_height)) + V3::Z * (k * d.usable_travel));
        let mut dims = self.dims.clone();
        let mut below = None;
        let mut halves = self.halves.clone();
        let apart = self.apart.as_ref().zip(halves.as_mut()).map(|(axes, h)| {
            // the place of Z before the machine is turned
            let own = |v: V3| v3(v.dot(h.turn.x), v.dot(h.turn.y), v.dot(h.turn.z));
            h.top = h.top.plus(more, &places(&dims.at).map(|p| own(p - h.turn.o)));
            if let Some(f) = &mut h.stand.frame {
                // the load itself is at Y = 0
                let mass = f.z[0] + more;
                (f.z[1], f.z[0]) = (f.z[1] * f.z[0] / mass, mass);
            }
            dims.stand = Some(h.stand.clone());
            let [low, high] = if h.other { [&axes[1], &axes[0]] } else { [&axes[0], &axes[1]] };
            let (mut all, sag) = split_loads(&s, &low.layout, &high.layout, &h.at, &h.top, &h.stand, &h.pads);
            h.beam.load = s.beam().0.load.clone();
            let mut beam = h.beam.clone();
            beam.load.mass += h.top.mass;
            let mut axes = [low.loaded(s.bed().clone()), high.loaded(beam)];
            if h.other {
                axes.reverse();
                all.bearings.reverse();
            }
            below = Some((all, sag));
            axes
        });
        let table = self.table.as_ref().map(|t| t.loaded(s.table.clone(), t.fixed.top.as_ref().map(|q| q.plus(more, &places(&dims.at)))));
        let mut loads = z_loads(&s, &self.z.layout, &dims.at, dims.stand.as_ref(), self.loads.total + more);
        if let Some((all, sag)) = below {
            (loads.below, loads.sag) = (Some(all), Some(sag));
        }
        let z = self.z.loaded(s.z.clone());
        Xyz { spec: s, table, apart, z, parts: self.parts.clone(), items: self.items.clone(), dims, loads, notes: self.notes.clone(), halves, clashes: OnceLock::new(), capacity: OnceLock::new(), failures: OnceLock::new() }
    }

    /// Z on the Y axis of a table. A Y axis on its side is raised until Z passes over what is below.
    fn on_table(s: &XyzSpec, tol: f64, t: f64, p: &Probe) -> Result<(Table, Hung), String> {
        let side = s.table.y_pose == Pose::OnSide;
        let mut lift = 0.0;
        for _ in 0..6 {
            let made: RefCell<Option<Hung>> = RefCell::new(None);
            let missing = Cell::new(0.0);
            let table = Table::carrying(&s.table, tol, lift, &mut |st| {
                let ways = [way(&s.table.x), way(&s.table.y), 0.0];
                let others = swept(st.parts, st.items, ways, v3(ways[0], ways[1], 0.0), |i| i.of != Of::Y);
                let host = Host { y: st.y, at: st.at, others, level: st.ground, least: st.ground, below: 0.0, lifts: side };
                match if side { on_side(s, tol, t, p, &host)? } else { on_flat(s, tol, t, p, &host)? } {
                    Ok(hung) => {
                        let top = hung.top(s);
                        *made.borrow_mut() = Some(hung);
                        Ok(Some(top))
                    }
                    Err(more) => {
                        missing.set(more);
                        Err(BLOCKED.into())
                    }
                }
            });
            match table {
                Ok(t) => return Ok((t, made.into_inner().ok_or("Z 軸沒有做出來 (internal error)")?)),
                Err(_) if side && missing.get() > 0.0 && lift + missing.get() < 200.0 => lift += missing.get().ceil(),
                Err(e) => return Err(e),
            }
        }
        Err(BLOCKED.into())
    }

    /// The axes with their names.
    pub fn named(&self) -> Vec<(&'static str, &Model)> {
        let mut all = match (&self.table, &self.apart) {
            (Some(t), _) => t.named(),
            (_, Some([x, y])) => vec![("X", x), ("Y", y)],
            _ => vec![],
        };
        all.push(("Z", &self.z));
        all
    }

    /// See `Machine::nth`.
    pub fn nth(&self, k: usize) -> Option<&Model> {
        match (k, &self.table, &self.apart) {
            (3, _, _) => Some(&self.z),
            (_, Some(t), _) => t.axes.iter().chain(&t.second).nth(k),
            (_, _, Some(two)) => two.get(k),
            _ => None,
        }
    }

    /// Load on the bearing blocks of X, Y and Z.
    pub fn bearings(&self) -> [&Bearing; 3] {
        let below = match (&self.table, &self.loads.below) {
            (Some(t), _) => &t.loads.bearings,
            (_, Some(b)) => &b.bearings,
            _ => return [&self.loads.bearing; 3],
        };
        [&below[0], &below[1], &self.loads.bearing]
    }

    /// How far the carriages move from the middle to both sides.
    pub fn reach(&self) -> Spot {
        [&self.spec.table.x, &self.spec.table.y, &self.spec.z].map(|s| 0.5 * s.usable_travel())
    }

    /// Parts that take up the same space. The first call has to look for them.
    pub fn clashes(&self) -> &[Clash] {
        let ends = [0, 1, 3].map(|k| {
            let s = &self.nth(k).expect("assembled XYZ axis").spec;
            0.5 * s.usable_travel() + (s.overrun() - 0.2).max(0.0)
        });
        self.clashes.get_or_init(|| clashes(&self.parts, &self.items, ends))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xyzcalc::xyz_checks;

    /// Builds machines side by side and reports all that fail or clash.
    fn problems(all: Vec<(String, XyzSpec)>) {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let bad = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    while let Some((name, s)) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let found = match Xyz::build(s, 0.1) {
                            Err(e) => format!("{name}: REFUSED {e}"),
                            Ok(m) if m.clashes().is_empty() => continue,
                            Ok(m) => format!("{name}: {:?}", &m.clashes()[..m.clashes().len().min(3)]),
                        };
                        bad.lock().unwrap().push(found);
                    }
                });
            }
        });
        let bad = bad.into_inner().unwrap();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    fn each(what: &str, change: impl Fn(&mut XyzSpec)) -> Vec<(String, XyzSpec)> {
        let made = |e: &XyzExample| {
            let mut s = e.spec();
            change(&mut s);
            (format!("{e:?} {what}"), s)
        };
        XyzExample::ALL.iter().map(made).collect()
    }

    fn build(s: &XyzSpec) -> Xyz {
        Xyz::build(s, 0.1).unwrap()
    }

    #[test]
    fn xyz_examples_are_sound() {
        problems(each("", |_| ()));
        for e in XyzExample::ALL {
            let m = build(&e.spec());
            let bad: Vec<String> = xyz_checks(&m).into_iter().filter(|c| !c.ok).map(|c| format!("{}: {} {}", c.name, c.value, c.limit)).collect();
            assert!(bad.is_empty(), "{e:?} {bad:?}");
        }
    }

    #[test]
    fn xyz_looks_and_stands() {
        let mut all = each("left", |s| s.look = Side::Left);
        all.extend(each("other stand", |s| {
            s.stand.kind = if s.stand.kind == StandKind::Column { StandKind::Portal } else { StandKind::Column };
            s.stand.place = Face::Front;
        }));
        all.extend(each("other profile", |s| (s.stand.series, s.stand.wide, s.stand.high) = (Series::J30, 1, 3)));
        problems(all);
    }

    #[test]
    fn xyz_poses() {
        // Y behind X only lies flat
        let turn = |p: &mut Pose| *p = if *p == Pose::Flat { Pose::OnSide } else { Pose::Flat };
        let free = |e: &(String, XyzSpec)| e.1.mount != ZMount::YzApart;
        let mut all = each("other pose", |s| if s.mount == ZMount::XzApart { turn(&mut s.table.x_pose) } else { turn(&mut s.table.y_pose) });
        all.extend(each("other pose, left", |s| {
            if s.mount == ZMount::XzApart { turn(&mut s.table.x_pose) } else { turn(&mut s.table.y_pose) }
            s.look = Side::Left;
        }));
        all.retain(free);
        problems(all);
    }

    #[test]
    fn xyz_motors_and_drives() {
        let mut all = each("motors on the other ends", |s| {
            for a in [&mut s.table.x, &mut s.table.y, &mut s.z] {
                a.motor.side = if a.motor.side == Side::Left { Side::Right } else { Side::Left };
            }
        });
        all.extend(each("belt beside Z", |s| (s.z.motor.coupling, s.z.motor.offset) = (Coupling::Belt, Offset::Beside)));
        all.extend(each("Z with a belt", |s| (s.z.drive.kind, s.z.guide.blocks) = (DriveKind::Belt, 1)));
        problems(all);
    }

    #[test]
    fn xyz_with_racks() {
        let suited = |s: &mut AxisSpec, m, teeth| {
            (s.drive.kind, s.drive.rack, s.drive.rack_teeth) = (DriveKind::Rack, m, teeth);
            s.suit_rack();
            s.support_rack();
        };
        // the smallest rack that keeps the motor above the bottom of the base
        let fitting = |s: &mut XyzSpec, change: &dyn Fn(&mut XyzSpec, RackModel)| {
            let made = |m: &RackModel| {
                let mut t = s.clone();
                change(&mut t, *m);
                t
            };
            // or with the motor on the other face of Z, and its switches opposite to it
            let turned = |mut t: XyzSpec| {
                t.z.motor.face = if t.z.motor.face == Face::Front { Face::Back } else { Face::Front };
                t.z.suit_rack();
                t
            };
            // or with the motor of Y below it, as the message says
            let below = |mut t: XyzSpec| {
                t.table.y.motor.level = Level::Below;
                t
            };
            let good = RackModel::ALL.iter().flat_map(|m| [made(m), turned(made(m)), below(made(m))]).find(|t| Xyz::build(t, 0.5).is_ok());
            *s = good.unwrap_or_else(|| made(&RackModel::Srfk1));
        };
        let mut all = each("racks on X and Y", |s| {
            fitting(s, &|s, m| {
                suited(&mut s.table.x, m, RackTeeth::Helical);
                suited(&mut s.table.y, m, RackTeeth::Straight);
            })
        });
        all.extend(each("rack on Z", |s| fitting(s, &|s, m| suited(&mut s.z, m, RackTeeth::Herringbone))));
        problems(all);
    }

    #[test]
    fn xyz_arrangements_of_all_examples() {
        let mounts = [ZMount::OnY, ZMount::Apart, ZMount::YzApart, ZMount::XzApart];
        problems(mounts.into_iter().flat_map(|m| each(&format!("{m:?}"), |s| s.arrange(m))).collect());
    }

    /// Which axes move the carriage and the base of Z, and the workpiece.
    #[test]
    fn everything_moves_with_the_right_axes() {
        let of = |e: XyzExample| {
            let m = build(&e.spec());
            let shift = |axis: &str, slides: bool| {
                let i = m.items.iter().find(|i| m.parts[i.part].name.starts_with(axis) && (i.motion == Motion::Slide) == slides).unwrap();
                let d = i.shift([1.0, 2.0, 4.0]);
                [d.x, d.y, d.z]
            };
            [shift("Z 軸 ", true), shift("Z 軸 ", false), shift("X 軸 ", true), shift("X 軸 ", false), shift("Y 軸 ", true), shift("Y 軸 ", false)]
        };
        let still = [0.0; 3];
        assert_eq!(of(XyzExample::CrossOnY), [[1.0, 2.0, 4.0], [1.0, 2.0, 0.0], [1.0, 0.0, 0.0], still, [1.0, 2.0, 0.0], [1.0, 0.0, 0.0]]);
        assert_eq!(of(XyzExample::TableColumn), [[0.0, 0.0, 4.0], still, [1.0, 0.0, 0.0], still, [1.0, 2.0, 0.0], [1.0, 0.0, 0.0]]);
        assert_eq!(of(XyzExample::BedPortal), [[0.0, 2.0, 4.0], [0.0, 2.0, 0.0], [1.0, 0.0, 0.0], still, [0.0, 2.0, 0.0], still]);
        assert_eq!(of(XyzExample::XzPortal), [[1.0, 0.0, 4.0], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0], still, [0.0, 2.0, 0.0], still]);
    }

    /// The load of Z is above the middle of the workpiece if X does not carry everything.
    #[test]
    fn the_tool_is_above_the_middle() {
        for e in [XyzExample::TableColumn, XyzExample::TablePortal, XyzExample::BedPortal, XyzExample::BedColumn, XyzExample::XzPortal, XyzExample::XzPortalFlat] {
            for look in [Side::Left, Side::Right] {
                let m = build(&XyzSpec { look, load_height: 47.0, ..e.spec() });
                let d = &m.z.layout.dims;
                let p = m.dims.at.point(V3::Z * (d.carriage_z + d.carriage[2] + 47.0));
                assert!(p.x.abs() < 1e-6 && p.y.abs() < 1e-6, "{e:?} {look:?} {p:?}");
            }
        }
    }

    #[test]
    fn the_free_height_can_be_chosen() {
        for e in XyzExample::ALL {
            let auto = build(&e.spec());
            let low = &auto.dims;
            // the lower edge of the carriage, from its real place
            let edge = low.at.o.z - 0.5 * auto.spec.z.travel - 0.5 * auto.z.layout.dims.carriage[0];
            assert!((edge - (auto.dims.level + ground(&auto)) - low.room[0]).abs() < 1e-6, "{e:?}");
            let want = low.room[0].ceil() + 15.0;
            match Xyz::build(&XyzSpec { room: want, ..e.spec() }, 0.1) {
                Ok(m) => assert!((m.dims.room[0] - want).abs() < 1e-6 && m.clashes().is_empty(), "{e:?} {:?}", m.dims.room),
                Err(e2) => panic!("{e:?}: {e2}"),
            }
            // the least height that is named can be built
            if let Err(text) = Xyz::build(&XyzSpec { room: 1.0, ..e.spec() }, 0.1) {
                let least: f64 = text.rsplit("at least ").next().unwrap().trim_end_matches(')').parse().unwrap_or_else(|_| panic!("{e:?} {text}"));
                let m = build(&XyzSpec { room: least, ..e.spec() });
                assert!((m.dims.room[0] - least).abs() < 1e-6 && m.clashes().is_empty(), "{e:?}");
            }
        }
    }

    fn ground(m: &Xyz) -> f64 {
        match (&m.table, &m.apart) {
            (Some(t), _) => t.dims.ground,
            (_, Some(two)) => -two[if m.spec.mount == ZMount::XzApart { 1 } else { 0 }].layout.dims.base_height,
            _ => unreachable!(),
        }
    }

    #[test]
    fn columns_can_be_raised() {
        for e in [XyzExample::TableColumn, XyzExample::TablePortal, XyzExample::BedPortal, XyzExample::BedColumn, XyzExample::XzPortal, XyzExample::XzPortalFlat] {
            let of = |raise: f64| {
                let mut s = e.spec();
                s.stand.raise = raise;
                let m = build(&s);
                assert!(m.clashes().is_empty(), "{e:?} {raise}");
                (m.dims.stand.unwrap().post, m.dims.room[0], m.dims.base)
            };
            let (a, b) = (of(0.0), of(120.0));
            assert_eq!([b.0 - a.0, b.1 - a.1, b.2 - a.2].map(|v| (v * 1e6).round() * 1e-6), [120.0; 3], "{e:?}");
        }
    }

    /// Without columns the base of Y lies on the machine like that of X.
    #[test]
    fn y_can_lie_on_the_machine() {
        let m = build(&XyzExample::BedFloor.spec());
        let low = |axis: &str| {
            let own = swept(&m.parts, &m.items, [0.0; 3], V3::ZERO, |i| m.parts[i.part].name.starts_with(axis) && i.motion == Motion::Fixed && i.of != Of::ZOnYAlone);
            -most(own.iter().map(|b| -b.0.z))
        };
        assert!((low("X 軸") - low("Y 軸")).abs() < 1e-6);
        // Z gets higher on a longer upright
        let mut s = XyzExample::BedFloor.spec();
        s.stand.raise = 50.0;
        let higher = build(&s);
        let long = |m: &Xyz| m.dims.stand.as_ref().unwrap().frame.as_ref().unwrap().upright[0];
        assert!(higher.clashes().is_empty());
        assert!((higher.dims.room[0] - m.dims.room[0] - 50.0).abs() < 1e-6 && (long(&higher) - long(&m) - 50.0).abs() < 1e-6);
        let mut s = XyzExample::BedFloor.spec();
        (s.table.y.motor.coupling, s.table.y.motor.offset) = (Coupling::Belt, Offset::Below);
        assert!(Xyz::build(&s, 0.1).err().unwrap().contains("底座下面不能有馬達"));
    }

    /// The braces go from the top of the upright to the rear end of the beam, and the beam lies low.
    #[test]
    fn z_stands_on_a_triangular_frame() {
        for e in [XyzExample::BedPortal, XyzExample::BedColumn, XyzExample::BedFloor] {
            let mut s = e.spec();
            let boxes = |m: &Xyz, name: &str| swept(&m.parts, &m.items, [0.0; 3], V3::ZERO, |i| m.parts[i.part].name == name);
            let with = build(&s);
            let (braces, upright, beam) = (boxes(&with, "Z 軸斜撐"), boxes(&with, "Z 軸直樑")[0], boxes(&with, "Z 軸橫樑")[0]);
            assert_eq!(braces.len(), 2);
            for b in &braces {
                assert!((b.1.z - upright.1.z).abs() < 1e-6 && (b.0.y - upright.0.y).abs() < 1e-6, "{e:?} {b:?} {upright:?}");
                assert!(b.1.y > beam.1.y - 25.0 && b.0.z < beam.1.z - 10.0, "{e:?} {b:?} {beam:?}");
            }
            assert!((upright.0.z - beam.0.z).abs() < 1e-6 && (upright.1.y - beam.0.y).abs() < 1e-6 && with.dims.riser < 15.0);
            s.stand.brace = false;
            let without = build(&s);
            assert!(boxes(&without, "Z 軸斜撐").is_empty() && without.clashes().is_empty() && without.mass() < with.mass());
            assert_eq!(with.dims.room, without.dims.room);
            let sag = |m: &Xyz| m.loads.sag.as_ref().unwrap().beam;
            assert!(sag(&with) < sag(&without), "{e:?} {} {}", sag(&with), sag(&without));
        }
    }

    /// With an independent X nothing of Y, Z and their stand that stands still is above X, and Z reaches the whole workpiece.
    #[test]
    fn y_and_z_stay_behind_x() {
        for e in [XyzExample::BedPortal, XyzExample::BedColumn, XyzExample::BedFloor] {
            for change in [0, 1, 2] {
                let mut s = e.spec();
                match change {
                    1 => (s.table.y.motor.side, s.table.y.travel) = (Side::Left, 350.0),
                    2 => (s.stand.wide, s.stand.high, s.table.load_height, s.load_height) = (1, 3, 0.0, 80.0),
                    _ => {}
                }
                let m = build(&s);
                // the parts of X come first
                let (own, rest) = m.items.split_at(m.apart.as_ref().unwrap()[0].layout.items.len());
                let low = swept(&m.parts, own, [way(&s.table.x), 0.0, 0.0], V3::ZERO, |_| true);
                let edge = most(low.iter().map(|b| b.1.y));
                let still = swept(&m.parts, rest, [0.0; 3], V3::ZERO, |i| i.shift([1.0, 1.0, 1.0]) == V3::ZERO);
                assert!(still.len() > 10);
                assert_eq!(m.parts.iter().any(|p| p.name == "機架立柱"), e != XyzExample::BedFloor);
                assert!(still.iter().all(|b| b.0.y > edge), "{e:?} {change}");
                assert!(m.clashes().is_empty(), "{e:?} {change} {:?}", m.clashes());
            }
        }
    }

    #[test]
    fn short_axes_get_longer_bases() {
        for mount in [ZMount::YzApart, ZMount::XzApart] {
            let mut s = XyzExample::BedPortal.spec();
            s.arrange(mount);
            (s.table.x.travel, s.table.y.travel) = if mount == ZMount::XzApart { (180.0, 180.0) } else { (180.0, 40.0) };
            s.stand.high = if mount == ZMount::XzApart { 2 } else { 3 };
            let m = build(&s);
            assert!(m.notes.iter().any(|n| n.contains("加長") && n.starts_with(if mount == ZMount::XzApart { "X" } else { "Y" })), "{:?}", m.notes);
            assert!(m.clashes().is_empty());
        }
    }

    #[test]
    fn wrong_arrangements_are_refused() {
        let refused = |change: &dyn Fn(&mut XyzSpec), e: XyzExample| {
            let mut s = e.spec();
            change(&mut s);
            Xyz::build(&s, 0.1).err().unwrap()
        };
        assert!(refused(&|s| s.z.load.mounting = Mounting::Horizontal, XyzExample::CrossOnY).contains("垂直"));
        assert!(refused(&|s| s.table.x_pose = Pose::OnSide, XyzExample::BedPortal).contains("X 軸獨立"));
        assert!(refused(&|s| s.table.y_pose = Pose::OnSide, XyzExample::BedPortal).contains("只能橫著"));
        assert!(refused(&|s| s.table.y_pose = Pose::OnSide, XyzExample::XzPortal).contains("Y 軸獨立"));
        assert!(refused(&|s| s.table.kind = TableKind::H, XyzExample::XzPortal).contains("Y 軸獨立"));
    }
}
