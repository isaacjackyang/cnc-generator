//! What the two axes of a table do to each other: carried masses, loads on the bearing blocks from off-center weights, and bending of
//! the upper axis. Also the calculation as a document.

use crate::asm::{Item, Of, Part, Source};
use crate::book::{Check, Rows, axis_blocks, checks, formulas, km, pairs, row, summary};
use crate::calc::*;
use crate::geom::*;
use crate::layout::{Dims, Layout};
use crate::office::{Block, Tone, document};
use crate::params::*;
use crate::solids::Frame;
use crate::catalog::{Belt, belt, couplers, screw};
use crate::model::Model;
use crate::parts;
use crate::table::{LINK_SHAFTS, LinkDims, Table, TableDims, Top, section};
use std::f64::consts::{PI, TAU};

/// Modulus of elasticity of aluminium [N/mm²].
pub(crate) fn young(s: &AxisSpec) -> f64 {
    if s.base.kind == BaseKind::Plate { crate::catalog::stock(s.base.material).young } else { crate::catalog::E_PROFILE }
}
/// A single block bears a moment as if it had this share of its length as a lever. From the static ratings C0 and M0 of common blocks.
const SINGLE: f64 = 0.1;

/// Largest lag of the second axis from the twist of the long shaft [mm].
pub const LAG: f64 = 0.1;
/// Belts that are joined to a ring carry this share of what a belt without a joint does.
pub const JOINT: f64 = 0.5;

/// What the link between the two lower axes has to carry.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct LinkCalc {
    /// Speed of the link [rpm] and torque that it hands to the second axis at the worst place of the Y carriage [N·m].
    pub rpm: f64,
    pub torque: f64,
    /// Movement of the carriage per turn of the link [mm].
    pub per_turn: f64,
    /// Long belt: its pull, and what is allowed [N].
    pub pull: f64,
    pub pull_allowed: f64,
    /// Long shaft: highest speed with a safety factor of 0.8 [rpm], and how far the second carriage lags behind while it accelerates [mm].
    pub critical_rpm: f64,
    pub lag: f64,
    /// Length between the shafts that the couplings connect [mm].
    pub free: f64,
}

/// Highest speed of a shaft on two supports, with a safety factor of 0.8 [rpm].
fn whirl(d: f64, free: f64) -> f64 {
    9.7e7 * d / (free * free)
}

/// How far the second carriage lags behind [mm].
fn lag(d: f64, free: f64, torque: f64, per_turn: f64) -> f64 {
    1e3 * torque * free / (G_STEEL * PI / 32.0 * d.powi(4)) * per_turn / TAU
}

fn link_belt(s: &TableSpec) -> Belt {
    belt(s.link_belt)
}

/// `second`: the inertia of the turning parts of the second axis, see `calc::turning`.
pub(crate) fn link_calc(s: &TableSpec, d: &LinkDims, x: &Model, second: f64) -> LinkCalc {
    let (c, dims) = (&x.calc, &x.layout.dims);
    let mut l = LinkCalc { rpm: c.driven_rpm, per_turn: c.per_turn * dims.ratio, free: d.distance, ..Default::default() };
    let own = if s.x.drive.kind == DriveKind::Screw { screw(s.x.drive.screw).efficiency } else { 0.95 };
    // the turning parts as a force at the carriage
    let turning = 1e2 * second * 1e-3 * s.x.load.acceleration;
    l.torque = 1e-3 * (c.force / own + turning) * l.per_turn / TAU;
    if d.kind == Link::Belt {
        let b = link_belt(s);
        l.pull = 1e3 * l.torque / parts::pulley_radii(&b, d.teeth)[0];
        l.pull_allowed = b.pull * if d.stock { 1.0 } else { JOINT };
    } else {
        l.critical_rpm = whirl(d.shaft, l.free);
        l.lag = lag(d.shaft, l.free, l.torque, l.per_turn);
    }
    l
}

/// Diameter and torque of the couplings that a long shaft needs, if it has less. `now`: what was asked for the last time.
pub(crate) fn link_needs(t: &Table, now: [f64; 2]) -> Option<[f64; 2]> {
    let (d, l) = (t.dims.link.as_ref()?, t.link.as_ref()?);
    if d.kind != Link::Shaft {
        return None;
    }
    let kind = t.axes[0].spec.motor.coupler.kind;
    let largest = couplers(kind).iter().map(|c| c.bore).fold(0.0, f64::max);
    let mut shaft = d.shaft;
    if t.spec.link_shaft == 0.0 {
        let good = |v: &f64| *v >= d.shaft && whirl(*v, l.free) >= l.rpm && lag(*v, l.free, l.torque, l.per_turn) <= LAG;
        let all = || LINK_SHAFTS.iter().copied().filter(|v| *v <= largest);
        shaft = all().find(good).or(all().last()).unwrap_or(d.shaft).max(d.shaft);
    }
    let weak = l.torque > d.coupler[2] && now[1] < l.torque;
    (shaft > d.shaft || weak).then(|| [shaft, now[1].max(if weak { 1.05 * l.torque } else { l.torque })])
}

/// Load on the bearing blocks of one axis.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Bearing {
    /// Weight on this carriage [kg].
    pub mass: f64,
    /// Center of gravity from the middle of the guides: along the travel, across it, and up [mm].
    pub lever: [f64; 3],
    /// Moments about the travel, about the direction across the guides, and about the direction away from the base [N·m].
    pub moment: [f64; 3],
    /// Maximum absolute roll over the evaluated assembly positions [N·m].
    /// This need not occur at the position with the greatest direct load.
    pub peak_roll_nm: f64,
    /// Straight share, share of the moments, and the largest load on one block with the factor for shocks [N].
    pub direct: f64,
    pub tilting: f64,
    pub load: f64,
    /// [km]
    pub life: f64,
}

impl Bearing {
    pub(crate) fn worst(self, other: Self) -> Self {
        let peak_roll_nm = self.peak_roll_nm.max(other.peak_roll_nm);
        let mut b = if other.load > self.load { other } else { self };
        b.peak_roll_nm = peak_roll_nm;
        b
    }

    pub(crate) fn roll_check(&self, name: &str, s: &AxisSpec) -> Option<Check> {
        let limit = s.load.engineering.roll_limit_nm;
        if !s.low_load() || limit == 0.0 { return None; }
        let roll = SHOCK * self.peak_roll_nm / s.block_count() as f64;
        Some(Check {
            name: format!("{name} 軸整機偏載每顆滑塊滾轉力矩"),
            value: format!("{} N·m", plain(roll, 5)),
            limit: format!("≤ {} N·m", plain(limit, 5)),
            margin: limit / roll.max(1e-12), ok: roll <= limit,
        })
    }

    pub(crate) fn roll_warning(&self, name: &str, s: &AxisSpec) -> Option<String> {
        self.roll_check(name, s).filter(|c| !c.ok).map(|c| format!("{} {} 超過容許值 {}", c.name, c.value, c.limit))
    }

    pub(crate) fn life_check(&self, name: &str, s: &AxisSpec) -> Check {
        let scope = if s.low_load() { "未計滾轉" } else { "含偏心" };
        Check { name: format!("{name} 軸滑塊壽命（{scope}）"), value: km(self.life), limit: format!("≥ {LIFE:.0} km"), margin: self.life.min(1e9) / LIFE, ok: self.life >= LIFE }
    }

    pub(crate) fn life_warning(&self, name: &str, s: &AxisSpec) -> Option<String> {
        (self.life < LIFE).then(|| if s.low_load() {
            format!("{name} 軸單軌滑塊壽命估計只有約 {:.0} km，尚未計入滾轉力矩。請減輕負載或改用雙軌。", self.life)
        } else {
            format!("{name} 軸滑塊含偏心力矩的壽命只有約 {:.0} km；請加大導軌間距、增加每軌滑塊數或換大一號的導軌", self.life)
        })
    }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Loads {
    /// Mass of the Y axis, of its moving parts with their load, and of the connection [kg].
    pub upper: f64,
    pub upper_moving: f64,
    pub joint: f64,
    /// What the Y carriage carries: its load, and perhaps a Z axis [kg].
    pub load: f64,
    /// What one X axis has to move of all that, with the Y carriage at the worst end [kg].
    pub carried: f64,
    /// Share of the weight on that leg; 1 for a cross.
    pub share: f64,
    pub bearings: [Bearing; 2],
    /// Second moment of the base of the Y axis in the direction of the weight, and the other one for comparison [mm⁴].
    pub section: f64,
    pub section_other: f64,
    /// Free length that bends [mm], load on it [kg] and its own mass per mm [kg/mm].
    pub span: f64,
    pub point: f64,
    pub line: f64,
    /// Bending of the Y axis under its load [mm].
    pub bending: f64,
}

/// Pitch and yaw lever [mm] for the outermost block: Σx²/xmax per rail, summed over the rails.
/// A single block on a rail bears its share of the moment itself.
pub(crate) fn arm(n: u32, rails: u32, d: &Dims) -> f64 {
    let k = n as f64;
    if n > 1 { rails as f64 * d.block_shift * k * (k + 1.0) / (3.0 * (k - 1.0)) } else { rails as f64 * SINGLE * d.block_length }
}

/// Bearing blocks under a weight at `c`, while the carriage accelerates. All in the world but the result.
pub(crate) fn bearing(s: &AxisSpec, d: &Dims, at: &Frame, guide: V3, mass: f64, c: V3) -> Bearing {
    let force = -V3::Z * (mass * G) - at.x * (mass * 1e-3 * s.load.acceleration);
    let own = |v: V3| v3(v.dot(at.x), v.dot(at.y), v.dot(at.z));
    // The assembly supplies the centre plane. The screw offset already includes the motor-side turn.
    let mut lever = c - guide;
    if s.low_load() {
        let rail_to_screw = if s.motor.side == Side::Left { -d.spacing } else { d.spacing };
        lever += at.y * (rail_to_screw - d.screw_y);
    }
    let (f, m, l) = (own(force), own(lever.cross(force)), own(lever));
    let direct = (f.z.abs() + f.y.abs()) / s.block_count() as f64;
    // The screw is not a second lateral support. Report single-rail roll moment without inferring a force rating.
    let roll = if s.low_load() { 0.0 } else { m.x.abs() / (s.guide.blocks as f64 * d.spacing) };
    let along = arm(s.guide.blocks, s.guide_count(), d);
    // the push of a rack beside the middle
    let drag = crate::engineering::cover_drag(s).iter().sum::<f64>();
    let push = crate::calc::rack_tilt(s, d, mass * (1e-3 * s.load.acceleration + crate::calc::FRICTION * G) + s.load.force + drag);
    let tilting = roll + (m.y.abs() + m.z.abs()) / along + push;
    let load = SHOCK * (direct + tilting);
    let life = if load > 0.0 { 50.0 * (1e3 * rating(s) / load).powi(3) } else { f64::INFINITY };
    Bearing { mass, lever: [l.x, l.y, l.z], moment: [m.x, m.y, m.z].map(|v| 1e-3 * v), peak_roll_nm: 1e-3 * m.x.abs(), direct, tilting, load, life }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn loads(s: &TableSpec, parts: &[Part], items: &[Item], first_joint: usize, d: &TableDims, lower: &[&Dims], upper: &Layout, top: Option<&Top>) -> Loads {
    let own = &upper.dims;
    let mass = s.y.load.mass;
    let load = d.upper.point(v3(0.0, 0.0, own.carriage_z + own.carriage[2] + s.load_height));
    let one = |mass: f64, c: V3| loads_of(s, parts, items, first_joint, d, lower, upper, (mass, c));
    let Some(top) = top else { return one(mass, load) };
    // the worst of all places of what the Y carriage carries
    let total = mass + top.mass;
    let mut all = top.centers.iter().map(|c| one(total, (load * mass + *c * top.mass) * (1.0 / total)));
    let mut out = all.next().unwrap_or_default();
    for l in all {
        for (a, b) in out.bearings.iter_mut().zip(l.bearings) {
            *a = std::mem::take(a).worst(b);
        }
    }
    out
}

/// The same for one load of the Y carriage: its mass and its center of gravity in the world.
#[allow(clippy::too_many_arguments)]
fn loads_of(s: &TableSpec, parts: &[Part], items: &[Item], first_joint: usize, d: &TableDims, lower: &[&Dims], upper: &Layout, (load, at): (f64, V3)) -> Loads {
    let own = &upper.dims;
    let mut l = Loads { load, ..Loads::default() };
    let half = 0.5 * own.usable_travel;
    // everything that X carries, with the way of the Y carriage
    let mut carried: Vec<(f64, V3, f64)> = Vec::new();
    for (k, i) in items.iter().enumerate() {
        let p = &parts[i.part];
        let slides = i.motion.rides();
        if i.of == Of::Y || k >= first_joint && slides {
            let m = p.mass();
            carried.push((m, i.place.apply(p.mesh.center()), if i.of == Of::Y { i.motion.follow() } else { 0.0 }));
            *(if i.of == Of::Y { &mut l.upper } else { &mut l.joint }) += m;
        }
    }
    let face = own.carriage_z + own.carriage[2];
    carried.push((load, at, 1.0));
    l.upper_moving = carried.iter().map(|c| c.0 * c.2).sum();

    // the lower carriages are on the blocks as well
    let sliding: f64 = items[..first_joint].iter().filter(|i| i.of == Of::X).map(|i| parts[i.part].mass() * i.motion.follow()).sum::<f64>() / d.pads.len() as f64;
    let guide = |k: usize| d.lower[k].point(v3(0.0, 0.0, 0.5 * lower[k].carriage_z));
    let total: f64 = carried.iter().map(|c| c.0).sum();
    let center = |pos: f64| carried.iter().fold(V3::ZERO, |sum, (m, c, moves)| sum + (*c + V3::Y * (pos * moves)) * (m / total));
    l.share = 1.0;
    let mut worst: Option<Bearing> = None;
    let second = (!s.linked() && s.x2.is_some()).then(|| s.second().0);
    for pos in [-half, half] {
        let c = center(pos);
        for (k, pad) in d.pads.iter().enumerate() {
            let (mass, c) = if d.legs > 0.0 {
                // a beam on two supports: each leg takes its share in the middle of its connection
                let share = 0.5 + c.y * pad.signum() / d.legs;
                (total * share, v3(c.x, *pad, c.z))
            } else {
                (total, c)
            };
            // what lies on the X carriage itself is in the middle of its connection
            let all = mass + s.x.load.mass + sliding;
            let low = d.lower[k].point(V3::Z * (lower[k].carriage_z + 0.5 * lower[k].carriage[2]));
            let axis = if k == 1 { second.as_ref().unwrap_or(&s.x) } else { &s.x };
            let b = bearing(axis, lower[k], &d.lower[k], guide(k), all, (c * mass + v3(0.0, *pad, c.z) * s.x.load.mass + low * sliding) * (1.0 / all));
            if mass > l.carried {
                (l.carried, l.share) = (mass, mass / total);
            }
            worst = Some(match worst { Some(w) => w.worst(b), None => b });
        }
    }
    let mut y = bearing(&s.y, own, &d.upper, d.upper.point(v3(0.0, 0.0, 0.5 * own.carriage_z)), l.upper_moving, {
        let own_mass = l.upper_moving - load;
        let middle = d.upper.point(v3(0.0, 0.0, face - 0.5 * own.carriage[2]));
        (middle * own_mass + at * load) * (1.0 / l.upper_moving)
    });
    y.mass = l.upper_moving;
    l.bearings = [worst.unwrap_or_default(), y];

    // the base alone carries: rails and carriage make it stiffer
    let [flat, side] = section(&s.y, own);
    (l.section, l.section_other) = if s.y_pose == Pose::OnSide { (side, flat) } else { (flat, side) };
    let still: f64 = upper.items.iter().filter(|i| upper.parts[i.part].source != Source::Screw).map(|i| upper.parts[i.part].mass() * (1.0 - i.motion.follow())).sum();
    l.line = still / own.base_length;
    l.point = l.upper_moving;
    let (p, q, ei) = (l.point * G, l.line * G, young(&s.y) * l.section);
    if d.legs > 0.0 {
        l.span = d.legs;
        l.bending = p * l.span.powi(3) / (48.0 * ei) + 5.0 * q * l.span.powi(4) / (384.0 * ei);
    } else {
        // the end that sticks out, with the carriage at the end of its travel
        let far = d.pads[0].abs() - d.half;
        l.span = (half + far).max(0.0);
        // The carriage moves about the working midpoint, while the base can
        // overhang a different distance on each side of the support.
        let free = (0.5 * own.base_length + (d.pads[0] + own.travel_center).abs() - d.half).max(0.0);
        l.bending = p * l.span.powi(3) / (3.0 * ei) + q * free.powi(4) / (8.0 * ei);
    }
    l
}

/// Checks of the table, and those of both axes.
pub fn table_checks(t: &Table) -> Vec<Check> {
    let mut all = Vec::new();
    for ((name, s), b) in [("X", &t.spec.x), ("Y", &t.spec.y)].into_iter().zip(&t.loads.bearings) {
        all.push(b.life_check(name, s));
        all.extend(b.roll_check(name, s));
    }
    let v = t.loads.bending;
    let what = if t.dims.legs > 0.0 { "橫樑下垂" } else { "Y 軸懸臂下垂" };
    all.push(Check { name: what.into(), value: format!("{} mm", plain(v, 3)), limit: format!("≤ {BENDING} mm"), margin: BENDING / v.max(1e-6), ok: v <= BENDING });
    if let (Some(d), Some(l)) = (&t.dims.link, &t.link) {
        let mut add = |name: &str, value: String, limit: String, margin: f64| all.push(Check { name: name.into(), value, limit, margin, ok: margin >= 1.0 });
        if d.kind == Link::Belt {
            add("長皮帶拉力", format!("{:.1} N", l.pull), format!("≤ {:.0} N", l.pull_allowed), l.pull_allowed / l.pull);
            let least = link_belt(&t.spec).advised;
            add("長皮帶帶輪齒數", format!("{} 齒", d.teeth), format!("≥ {least} 齒"), d.teeth as f64 / least as f64);
        } else {
            add("長軸臨界轉速", format!("{:.0} rpm", l.rpm), format!("≤ {:.0} rpm", l.critical_rpm), l.critical_rpm / l.rpm);
            add("長軸扭轉造成的落後", format!("{} mm", plain(l.lag, 3)), format!("≤ {LAG} mm"), LAG / l.lag.max(1e-9));
            add("長軸聯軸器扭矩", format!("{} N·m", plain(l.torque, 3)), format!("≤ {} N·m", plain(d.coupler[2], 3)), d.coupler[2] / l.torque);
        }
    }
    for (name, m) in t.named() {
        all.extend(checks(m).into_iter().filter(|c| !c.name.starts_with("滑塊壽命")).map(|c| Check { name: format!("{name} 軸{}", c.name), ..c }));
    }
    if let Some(found) = t.known_clashes() {
        all.push(Check { name: "零件干涉".into(), value: format!("{} 處", found.len()), limit: "0 處".into(), margin: 0.0, ok: found.is_empty() });
    }
    all
}

/// What is wrong and what helps, for the table and for both axes.
pub fn table_warnings(t: &Table) -> Vec<String> {
    let mut out = Vec::new();
    for ((name, s), b) in [("X", &t.spec.x), ("Y", &t.spec.y)].into_iter().zip(&t.loads.bearings) {
        out.extend(b.life_warning(name, s));
        out.extend(b.roll_warning(name, s));
    }
    if t.loads.bending > BENDING {
        let how = if t.spec.y_pose == Pose::Flat && t.loads.section_other > 1.5 * t.loads.section { "把 Y 軸改成立著" } else { "加高底座" };
        out.push(format!("Y 軸底座下垂約 {} mm（建議 {BENDING} mm 以內）；請{how}、縮短 Y 軸行程或減輕負載", plain(t.loads.bending, 2)));
    }
    if let (Some(d), Some(l)) = (&t.dims.link, &t.link) {
        if l.pull > l.pull_allowed {
            let how = if d.stock { "" } else { "（接合的皮帶只算一半）" };
            out.push(format!("長皮帶拉力 {:.0} N 超過容許的 {:.0} N{how}；請增加連動帶輪齒數、換寬一點的皮帶或降低 X 加速度", l.pull, l.pull_allowed));
        }
        if d.kind == Link::Belt && d.teeth < link_belt(&t.spec).advised {
            out.push(format!("連動帶輪只有 {} 齒，這種皮帶建議至少 {} 齒", d.teeth, link_belt(&t.spec).advised));
        }
        if d.kind == Link::Shaft && l.rpm > l.critical_rpm {
            out.push(format!("長軸轉速 {:.0} rpm 超過臨界轉速 {:.0} rpm，會甩動；請加粗長軸、縮短兩腳間距或降低速度", l.rpm, l.critical_rpm));
        }
        if l.lag > LAG {
            out.push(format!("加速時長軸扭轉，讓沒有馬達的那一邊落後約 {} mm（建議 {LAG} mm 以內）；請加粗長軸或降低加速度", plain(l.lag, 2)));
        }
        if d.kind == Link::Shaft && l.torque > d.coupler[2] {
            out.push(format!("長軸傳遞 {} N·m，超過聯軸器額定的 {} N·m；請換聯軸器型式或降低加速度", plain(l.torque, 2), plain(d.coupler[2], 2)));
        }
    }
    for (name, m) in t.named() {
        out.extend(m.calc.warnings.iter().filter(|w| !w.starts_with("滑塊壽命")).map(|w| format!("{name} 軸：{w}")));
    }
    out
}

/// How an axis lies and where its motor is.
fn placed(s: &AxisSpec, pose: Pose) -> String {
    let up = if upright(s, pose) { "直立" } else { "橫躺" };
    format!("{}，馬達在{}、{up}", pose.label_zh(), if s.motor.side == Side::Left { "左端" } else { "右端" })
}

/// In which order the table is put together.
fn steps(t: &Table) -> Vec<String> {
    let mixed = t.spec.mixed();
    let (x, y) = (t.spec.x_pose == Pose::OnSide || mixed, t.spec.y_pose == Pose::OnSide);
    let flat = !x || mixed;
    let high = t.dims.riser > crate::table::SOLID;
    let mut out = Vec::new();
    if x {
        out.push("把腳座的直立板與肋板鎖到腳座底板，再從背面鎖到 X 軸底座；腳座底板用 M8 螺絲鎖到機台。");
    }
    if t.parts.iter().any(|p| p.name == "墊高座") {
        out.push("把墊高座從下方鎖到橫著的 X 軸底座，再鎖上墊高座底板；底板用 M8 螺絲鎖到機台。");
    }
    if high {
        out.push("把滑座墊高的兩片側板從下方鎖到它的底板，再從上方鎖到 X 軸滑台。");
    }
    if y {
        out.push("把 Y 軸直立板與肋板從下方鎖到連接板。");
    }
    if x {
        out.push("把 X 軸直立板與肋板從上方鎖到連接板。");
    }
    if flat && (y || mixed) {
        out.push(if high { "把連接板從上方鎖到滑座墊高的側板。" } else { "把連接板從上方鎖到橫著的 X 軸滑台。" });
    }
    out.push(if y { "把 Y 軸底座從直立板背面鎖上。" } else { "把 Y 軸底座從連接板下方鎖上。" });
    if !x && !y {
        // the screws of the carriage lie below the Y axis
        out.insert(out.len() - 1, if high { "把連接板從上方鎖到滑座墊高的側板（螺絲頭會被 Y 軸蓋住，要先鎖）。" } else { "把連接板從上方鎖到 X 軸滑台（螺絲頭會被 Y 軸蓋住，要先鎖）。" });
    }
    if x {
        out.push(if mixed { "把整組從正面鎖到立著的 X 軸滑台。" } else { "把整組從正面鎖到 X 軸滑台。" });
    }
    if t.spec.kind == TableKind::H && t.items_differ() {
        out.insert(0, "零件名稱中 X1 是前面 (−Y) 的 X 軸，X2 是後面 (+Y) 的；只寫 X 的兩支共用。");
    }
    if t.spec.kind == TableKind::H {
        out.push("兩支 X 軸先不要鎖死，讓橫樑來回走一趟把兩邊拉平行，再鎖緊。");
        match t.spec.link {
            Link::Motors => {}
            Link::Belt => out.push("先鬆開一邊的連動帶輪，把長皮帶和帶輪一起套上兩支 X 軸；把兩個 X 滑台推到同一端對齊，再鎖緊帶輪，最後推張緊輪壓緊皮帶。"),
            Link::Shaft => out.push("先把聯軸器套在長軸兩端再放進兩支 X 軸之間；把兩個 X 滑台推到同一端對齊，再鎖緊兩個聯軸器。"),
        }
    }
    out.iter().map(|s| s.to_string()).collect()
}

pub fn table_blocks(t: &Table, picture: Option<(Vec<u8>, (usize, usize))>) -> Vec<Block> {
    part_blocks(t, picture, true)
}

/// `alone`: there is no Z axis.
pub(crate) fn part_blocks(t: &Table, picture: Option<(Vec<u8>, (usize, usize))>, alone: bool) -> Vec<Block> {
    let (s, d, l) = (&t.spec, &t.dims, &t.loads);
    let p = plain;
    let h = s.kind == TableKind::H;
    let mut out = vec![Block::Title("雙軸平台 設計計算書".into())];
    let blank = |t: &str| vec![(t.to_string(), Tone::Plain), (String::new(), Tone::Plain)];
    out.push(Block::Table { widths: vec![10, 23, 10, 23, 10, 24], head: vec![], rows: vec![[blank("設計"), blank("審核"), blank("日期")].concat()] });
    if let Some((png, size)) = picture {
        out.push(Block::Picture(png, size));
    }
    out.push(Block::Heading("1. 檢核總表".into()));
    out.extend(summary(&table_checks(t), "，見下表與第 5 節"));
    if alone {
        out.extend(crate::capacity::capacity_blocks(t.capacity.get_or_init(|| crate::capacity::of_table(t))));
    }

    out.push(Block::Heading("2. 平台配置".into()));
    let mut list = vec![
        ("型式", format!("{}{}", s.kind.label_zh(), if !h { "" } else if s.linked() { "（一顆馬達帶動兩支 X 軸）" } else { "（兩支 X 軸各有一顆馬達，同步運轉）" })),
        ("可用行程 X × Y", format!("{} × {} mm", p(s.x.usable_travel(), 1), p(s.y.usable_travel(), 1))),
        ("X 軸（下）", if h { format!("前 {}；後 {}", placed(&s.x, s.x_pose), placed(&s.second().0, s.second().1)) } else { placed(&s.x, s.x_pose) }),
        ("Y 軸（上）", placed(&s.y, s.y_pose).replace("左端", "前端").replace("右端", "後端")),
        ("外形 X × Y × Z", d.size.map(|v| p(v, 0)).join(" × ") + " mm"),
        ("Y 滑台面高度", format!("{} mm", p(d.face, 1))),
        ("連接板厚度", format!("{} mm，{}", p(d.plate, 1), s.material.label_zh())),
        ("負載／重心離滑台面", format!("{} kg／{} mm", p(s.y.load.mass, 2), p(s.load_height, 1))),
    ];
    if h {
        list.push(("兩腳間距", format!("{} mm", p(d.legs, 1))));
    }
    if s.mixed() {
        list.push(("橫著那支的墊高方式", s.raise.label_zh().into()));
    }
    if let Some(k) = &d.link {
        let how = if k.kind == Link::Belt {
            format!("長皮帶 {} {} 齒（{}），帶輪 {} 齒", link_belt(s).name, k.belt_teeth, if k.stock { "現成長度" } else { "訂製接合" }, k.teeth)
        } else {
            format!("長軸 Ø{} × {} mm，{}聯軸器 Ø{} × {} mm 兩個", k.shaft, p(k.length, 1), s.x.motor.coupler.kind.label_zh(), p(k.coupler[0], 1), p(k.coupler[1], 1))
        };
        list.push(("X 軸連動", how));
    }
    if d.riser > 0.0 {
        list.push(("滑台上的墊高", format!("{} mm", p(d.riser, 1))));
    }
    list.push(("總重（不含負載）", format!("{} kg", p(t.mass(), 2))));
    out.push(pairs(list));

    out.push(Block::Heading("3. X 軸承載的質量".into()));
    let total = l.upper + l.joint + l.load;
    let mut rows: Rows = vec![row("Y 軸、連接件與負載 Mt", "Mt = MY + M連接 + M負載", format!("{} kg + {} kg + {} kg", p(l.upper, 2), p(l.joint, 2), p(l.load, 2)), format!("{} kg", p(total, 2)))];
    if h {
        rows.push(row("最重一腳的比例 k", "k = 1/2 + yG / D（Y 滑台在行程端點）", format!("D = {} mm", p(d.legs, 1)), format!("{} %", p(100.0 * l.share, 1))));
    }
    rows.push(row("一支 X 軸承載 MX", if h { "MX = k · Mt + X 軸另加負載" } else { "MX = Mt + X 軸另加負載" }, format!("{} kg + {} kg", p(l.carried, 2), p(s.x.load.mass, 2)), format!("{} kg", p(l.carried + s.x.load.mass, 2))));
    out.push(formulas(rows));
    let how = if s.linked() { "MX 是比較重的那支 X 軸的負載。馬達要推動兩支 X 軸，見後面 X 軸部分的馬達總推力。" } else { "X 軸的推力、扭矩與慣量以 MX 當作負載計算，見後面的 X 軸部分。" };
    out.push(Block::Text(how.into()));
    if let (Some(k), Some(c)) = (&d.link, &t.link) {
        let x = &t.axes[0];
        let what = "由沒有馬達的那支軸最重時的推力與旋轉零件算出";
        let mut rows: Rows = vec![
            row("連動件轉速 nL", "nL = 60 · v / Lx", format!("60 s/min × {} mm/s / {} mm", p(s.x.load.speed, 1), p(c.per_turn, 3)), format!("{:.0} rpm", c.rpm)),
            row("連動件傳遞扭矩 TL", "TL = (F / η + Fr) · Lx / 2π", format!("F = {:.1} N；{what}", x.calc.force), format!("{} N·m", p(c.torque, 3))),
        ];
        if k.kind == Link::Belt {
            rows.push(row("長皮帶節線長", "Lb = 2 · D + z · p", format!("2 × {} mm + {} 齒 × {} mm", p(k.distance, 2), k.teeth, link_belt(s).pitch), format!("{} mm", p(k.length, 1))));
            let share = if k.stock { String::new() } else { format!("，接合皮帶以 {JOINT} 倍計") };
            rows.push(row("長皮帶拉力", "TL / r", format!("1000 mm/m × {} N·m / {} mm；容許 {:.0} N{share}", p(c.torque, 3), p(parts::pulley_radii(&link_belt(s), k.teeth)[0], 2), c.pull_allowed), format!("{:.1} N", c.pull)));
        } else {
            rows.push(row("長軸臨界轉速", "nc = 9.7×10⁷ · d / Lf²（兩端支持，已含 0.8）", format!("9.7×10⁷ mm·rpm × {} mm / ({} mm)²", k.shaft, p(c.free, 1)), format!("{:.0} rpm", c.critical_rpm)));
            rows.push(row("長軸扭轉造成的落後", "δ = TL · Lf / (G · Ip) · Lx / 2π", format!("G = {G_STEEL:.0} N/mm²，Ip = π · ({} mm)⁴ / 32", k.shaft), format!("{} mm", p(c.lag, 4))));
        }
        out.push(formulas(rows));
    }

    out.push(Block::Heading("4. 滑塊負荷（含偏心力矩）與下垂".into()));
    let mut rows: Rows = Vec::new();
    for (name, b, a, k) in [("X", &l.bearings[0], &s.x, &t.axes[0]), ("Y", &l.bearings[1], &s.y, &t.axes[1])] {
        let dims = &k.layout.dims;
        let n = a.guide.blocks;
        rows.push(row(
            &format!("{name} 軸力矩 M"),
            "M = r × F，F = 重力 + 加速慣性力；結果依序是滾轉 Mr／俯仰 Mp／偏擺 My",
            format!("r = ({}) mm，{} kg（含滑台）", b.lever.map(|v| p(v, 1)).join(", "), p(b.mass, 2)),
            format!("{} N·m", b.moment.map(|v| p(v.abs(), 2)).join(" / ")),
        ));
        let rails = a.guide_count();
        let arm = if n > 1 { format!("(Mp + My) / {} mm（= {rails}·Σx²／xmax，xmax = {} mm）", p(arm(n, rails, dims), 1), p(dims.block_shift, 1)) } else { format!("(Mp + My) / ({rails} · {SINGLE} · {} mm)", p(dims.block_length, 1)) };
        let arm = if dims.rack.is_some() { format!("{arm} + 齒條在側面推的分量") } else { arm };
        let tilting = if a.low_load() { format!("{arm}（未計滾轉 Mr）") } else { format!("Mr / ({n} · {} mm) + {arm}", p(dims.spacing, 1)) };
        rows.push(row(
            &format!("{name} 軸單一滑塊負荷 P"),
            "P = fw · (F / 滑塊數 + 力矩分量)",
            format!("{SHOCK} × ({:.1} N + {:.1} N)；力矩分量 = {tilting}", b.direct, b.tilting),
            format!("{:.1} N", b.load),
        ));
        rows.push(row(&format!("{name} 軸滑塊壽命"), "Lh = 50 · (C / P)³", format!("50 km × ({:.0} N / {:.1} N)³", 1e3 * rating(a), b.load), km(b.life)));
    }
    let i = format!("I = {:.0} mm⁴", l.section);
    if h {
        rows.push(row("橫樑中央下垂 δ", "δ = P·D³ / (48·E·I) + 5·q·D⁴ / (384·E·I)", format!("P = {:.1} N，q = {} N/mm，D = {} mm，{i}", l.point * G, p(l.line * G, 4), p(l.span, 1)), format!("{} mm", p(l.bending, 4))));
    } else {
        rows.push(row("Y 軸端點下垂 δ", "δ = P·a³ / (3·E·I) + q·b⁴ / (8·E·I)", format!("P = {:.1} N，a = {} mm，q = {} N/mm，{i}", l.point * G, p(l.span, 1), p(l.line * G, 4)), format!("{} mm", p(l.bending, 4))));
    }
    out.push(formulas(rows));
    let (flat, side) = if s.y_pose == Pose::Flat { (l.section, l.section_other) } else { (l.section_other, l.section) };
    out.push(Block::Text(format!("Y 軸底座上下振動的自然頻率約 {:.0} Hz（f ≈ √(g / δ) / 2π，只算底座彎曲；加工時的激振頻率要避開它）。", crate::capacity::hertz(l.bending))));
    out.push(Block::Text(format!("Y 軸底座斷面的慣性矩：橫著 {flat:.0} mm⁴，立著 {side:.0} mm⁴（立著是橫著的 {} 倍）。", p(side / flat, 1))));

    out.push(Block::Heading("5. 警告與注意事項".into()));
    let remarks: Vec<String> = table_warnings(t).into_iter().chain(t.notes.iter().cloned()).collect();
    if remarks.is_empty() {
        out.push(Block::Text("沒有。".into()));
    }
    out.extend(remarks.into_iter().map(Block::Bullet));

    out.push(Block::Heading("6. 組裝順序".into()));
    out.extend(steps(t).into_iter().enumerate().map(|(i, s)| Block::Bullet(format!("（{}）{s}", i + 1))));

    out.push(Block::Heading("7. 平台部分的假設".into()));
    let mut list = vec![
        "本計算書由 cnc-gen 依輸入參數自動產生，用於選型概算；連接板、直立板、肋板、腳座與螺絲只在失效排行裡用手算公式概算，不是強度證明，正式製作前請由設計者覆核。".to_string(),
        format!("下垂只算 Y 軸底座本身（E = {:.0} N/mm²），不計滑軌的補強，也不計連接處與滑塊的變形；兩支鋁擠型視為各自受力。", young(&s.y)),
        format!("每軌只有一個滑塊時，俯仰力矩由滑塊本身承受，力臂以滑塊長度的 {SINGLE} 倍估計。"),
        "每軌有多個滑塊時，假設滑台是剛體、各滑塊等距，力矩依離中心的距離分配。滑台越長越容易撓曲，實際上靠近負載的滑塊會多受力。".into(),
        "各軸設定的切削力只算入推力；要連力矩一起算，請填「失效排行的切削力」，結果在第 1 節的失效排行。".into(),
    ];
    if h {
        list.push("H 型把橫樑當作兩端簡支。".to_string() + match s.link {
            Link::Motors => "兩顆 X 軸馬達必須同步，否則橫樑會歪斜而卡住；同步誤差的影響沒有計算。",
            Link::Belt => "長皮帶本身的伸長與張緊力沒有計算；它會讓沒有馬達的那一邊稍微落後。接合皮帶的容許拉力以一半估計，請以廠商資料為準。",
            Link::Shaft => "長軸的落後量只算長軸本身的扭轉，不計聯軸器的彈性。",
        });
    }
    out.extend(list.into_iter().map(Block::Bullet));

    for (name, m) in t.named() {
        out.push(Block::Title(format!("{name} 軸 計算")));
        for b in axis_blocks(m, None, false).into_iter().skip(2) {
            out.push(match b {
                Block::Heading(t) => Block::Heading(format!("{name}{t}")),
                Block::Text(t) => Block::Text(t.replace("第 11 節", &format!("第 {name}11 節"))),
                Block::Bullet(t) if t.starts_with("本計算書由") => continue,
                b => b,
            });
        }
    }
    out
}

/// The whole document as a Word file.
pub fn table_book(t: &Table, ranking: Vec<Block>) -> Result<Vec<u8>, String> {
    let size = (1600, 1000);
    let png = crate::render::render_png(&t.parts, &t.items, t.reach(), crate::render::View::Iso, size, [0.0; 3])?;
    t.clashes();
    Ok(document(&crate::book::after_first(table_blocks(t, Some((png, size))), ranking), "雙軸平台 設計計算書"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The load on the outermost block, compared with a sum over the blocks.
    #[test]
    fn moments_are_shared_by_the_blocks() {
        let d = Dims { block_shift: 90.0, block_length: 45.0, ..Dims::default() };
        assert!((arm(2, 2, &d) - 360.0).abs() < 1e-9 && (arm(3, 2, &d) - 360.0).abs() < 1e-9);
        for rails in [1, 2] {
            for n in 2..=8 {
                let x: Vec<f64> = (0..n).map(|i| -90.0 + 180.0 * i as f64 / (n - 1) as f64).collect();
                let squares: f64 = rails as f64 * x.iter().map(|x| x * x).sum::<f64>();
                assert!((1.0 / arm(n, rails, &d) - 90.0 / squares).abs() < 1e-12, "{rails} × {n}");
            }
        }
    }

    #[test]
    fn the_screw_is_not_a_second_rail() {
        let mut s = AxisSpec::default();
        s.guide.low_load = true;
        s.load.acceleration = 0.0;
        let at = Frame::new(v3(25.0, 30.0, 100.0), V3::Z, V3::Y);
        for (side, screw_y, offset) in [(Side::Right, 0.0, 30.0), (Side::Left, 0.0, -30.0), (Side::Right, 12.0, 18.0), (Side::Left, -12.0, -18.0)] {
            s.guide.split = screw_y != 0.0;
            s.motor.side = side;
            let d = Dims { spacing: 30.0, screw_y, block_shift: 50.0, ..Dims::default() };
            let b = bearing(&s, &d, &at, at.o, 2.0, at.o + at.x * 10.0);
            assert_eq!(b.lever, [10.0, offset, 0.0]);
            assert!((b.moment[0] + 0.001 * offset * 2.0 * G).abs() < 1e-9);
            assert!((b.direct - G).abs() < 1e-9);
            // A pitch moment of 20·g N·mm across 100 mm. Roll is reported separately.
            assert!((b.tilting - 0.2 * G).abs() < 1e-9);
            assert!((b.load - SHOCK * 1.2 * G).abs() < 1e-9);
        }
    }
}
