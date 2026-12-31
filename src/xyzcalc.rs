//! Loads on the axes of a machine with three of them, bending of its stand, checks, and the calculation as a document.

use crate::book::{Check, Rows, axis_blocks, checks, formulas, km, pairs, row, summary};
use crate::calc::*;
use crate::catalog::E_PROFILE;
use crate::geom::*;
use crate::layout::{Dims, Layout};
use crate::office::{Block, Tone, document};
use crate::params::*;
use crate::solids::Frame;
use crate::table::{Top, most, section};
use crate::tablecalc::{Bearing, bearing, part_blocks, table_checks, table_warnings, young};
use crate::xyz::{FrameDims, StandDims, Xyz};

/// Bending of a stand under the weight that it carries.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Sag {
    /// Weight [kg], and that of the beam per mm [kg/mm].
    pub mass: f64,
    pub line: f64,
    /// Second moments of what bends, and of the column [mm⁴].
    pub section: f64,
    pub column: f64,
    /// Free length [mm] and modulus of elasticity [N/mm²] of what bends.
    pub span: f64,
    pub young: f64,
    /// Bending of the beam, and how much a single column adds because it leans [mm].
    pub beam: f64,
    pub lean: f64,
    /// Independent X: what bends is the triangular frame that holds Z, and `lean` comes from the Y axis below it.
    pub frame: Option<FrameSag>,
    pub tilt: Option<Tilt>,
}

/// What a triangular frame below Z is made of: second moment of its upright [mm⁴], and its two braces together.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct FrameSag {
    pub upright: f64,
    /// Section [mm²], length [mm] and pull [N]; all 0 without braces.
    pub area: f64,
    pub long: f64,
    pub pull: f64,
}

/// How a Y axis behind X gives way under the frame of Z: `lean` = its sinking + `angle` · `lever`, where that is worst.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Tilt {
    /// Weight on the Y carriage [N], its moment about the middle of that carriage [N·mm], and the distance from there to the tool [mm].
    pub force: f64,
    pub moment: f64,
    pub lever: f64,
    /// Second moment [mm⁴] and modulus of the base of Y, and the distance between its columns, 0 if there is only one [mm].
    pub section: f64,
    pub young: f64,
    pub span: f64,
    /// Turn of the carriage [rad].
    pub angle: f64,
}

impl Sag {
    pub fn total(&self) -> f64 {
        self.beam + self.lean
    }
}

/// X and Y if one of them is independent.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Split {
    /// X, then Y.
    pub bearings: [Bearing; 2],
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct ZLoads {
    /// The whole Z axis with its load and its connection, and what its motor lifts [kg].
    pub total: f64,
    pub moving: f64,
    pub bearing: Bearing,
    pub below: Option<Split>,
    /// Bending of the stand, if there is one.
    pub sag: Option<Sag>,
}

/// Mass of what moves with the carriage of an axis [kg].
fn sliding(l: &Layout) -> f64 {
    l.items.iter().map(|i| l.parts[i.part].mass() * i.motion.follow()).sum()
}

fn face(d: &Dims) -> f64 {
    d.carriage_z + d.carriage[2]
}

/// Blocks under the own moving parts of an axis and other masses.
fn blocks_of(s: &AxisSpec, l: &Layout, at: &Frame, more: &[(f64, V3)]) -> Bearing {
    let d = &l.dims;
    let own = (sliding(l), at.point(V3::Z * (face(d) - 0.5 * d.carriage[2])));
    let mass = own.0 + more.iter().map(|m| m.0).sum::<f64>();
    let c = more.iter().fold(own.1 * own.0, |sum, (m, c)| sum + *c * *m) * (1.0 / mass);
    bearing(s, d, at, at.point(V3::Z * (0.5 * d.carriage_z)), mass, c)
}

/// Second moment of the profile of a stand if it bends about its short side [mm⁴].
fn profile_section(q: &Stand) -> f64 {
    let s = AxisSpec { base: Base { kind: BaseKind::Extrusion, series: q.series, high: q.wide, ..Base::default() }, ..AxisSpec::default() };
    section(&s, &Dims { cells: q.high, profiles: 1, ..Dims::default() })[1]
}

/// `total`: mass of the Z axis with its load and its connection.
pub(crate) fn z_loads(s: &XyzSpec, l: &Layout, at: &Frame, stand: Option<&StandDims>, total: f64) -> ZLoads {
    let load = at.point(V3::Z * (face(&l.dims) + s.load_height));
    let bearing = blocks_of(&s.z, l, at, &[(s.z.load.mass, load)]);
    let sag = stand.filter(|_| s.mount == ZMount::Apart).map(|d| {
        let i = profile_section(&s.stand);
        sag(&s.stand, d, Sag { mass: total, line: d.line, section: i, column: i, span: d.span, young: E_PROFILE, ..Sag::default() }, d.span)
    });
    ZLoads { total, moving: bearing.mass, bearing, below: None, sag }
}

/// Bending of a beam with the weight at its worst place. `far`: from that place to the middle of the column.
fn sag(q: &Stand, d: &StandDims, mut l: Sag, far: f64) -> Sag {
    let (p, w, a, ei) = (l.mass * G, l.line * G, l.span, l.young * l.section);
    if q.kind == StandKind::Portal {
        l.beam = p * a.powi(3) / (48.0 * ei) + 5.0 * w * a.powi(4) / (384.0 * ei);
    } else {
        l.beam = p * a.powi(3) / (3.0 * ei) + w * a.powi(4) / (8.0 * ei);
        l.lean = (p * far + 0.5 * w * far * far) * d.post / (E_PROFILE * l.column) * far;
    }
    l
}

/// How much a carriage on a base on two supports, or on a column, sinks and turns to the front: [mm] and [rad]. `x`: how far it is behind the
/// front support, or behind the column. `ei`: stiffness of the base; `column`: length and stiffness of a single column.
fn give(l: f64, x: f64, w: f64, m: f64, ei: f64, column: Option<(f64, f64)>) -> (f64, f64) {
    // beyond a support: `e` is how far, `s` 1 to the front and -1 to the back, `root` the turn at the support
    let beyond = |e: f64, s: f64, root: f64| {
        let turn = root + (m * e + s * 0.5 * w * e * e) / ei;
        (s * root * e + (s * 0.5 * m * e * e + w * e.powi(3) / 3.0) / ei, turn)
    };
    if let Some((high, stiff)) = column {
        let (e, s) = (x.abs(), if x < 0.0 { 1.0 } else { -1.0 });
        return beyond(e, s, (m + s * w * e) * high / stiff);
    }
    if x < 0.0 {
        return beyond(-x, 1.0, (m - w * x) * l / (3.0 * ei));
    }
    if x > l {
        return beyond(x - l, -1.0, (m - w * (x - l)) * l / (3.0 * ei));
    }
    let (a, b) = (x, l - x);
    let sink = m * a * b * (a - b) / (3.0 * ei * l) + w * a * a * b * b / (3.0 * ei * l);
    let turn = m * (a.powi(3) + b.powi(3)) / (3.0 * ei * l * l) - w * a * b * (b - a) / (3.0 * ei * l);
    (sink, turn)
}

/// A flat frame of bars that are rigidly joined, along Y and in height. `bars`: both nodes, E·A and E·I; those without E·I only take pull
/// and push. `loads` on every node: along Y, upwards, and turning from Y to Z. Node 0 is held. Gives the movements in the same order.
fn flat_frame(nodes: &[[f64; 2]], bars: &[([usize; 2], f64, f64)], loads: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let n = 3 * nodes.len();
    let mut k = vec![vec![0.0; n + 1]; n];
    for (i, f) in loads.iter().flatten().enumerate() {
        k[i][n] = *f;
    }
    for ([a, b], ea, ei) in bars {
        let (dy, dz) = (nodes[*b][0] - nodes[*a][0], nodes[*b][1] - nodes[*a][1]);
        let l = dy.hypot(dz);
        let (c, s) = (dy / l, dz / l);
        // lengthening, and the turns of both ends against the line between them
        let long = [-c, -s, 0.0, c, s, 0.0];
        let ends = [[-s / l, c / l, 1.0, s / l, -c / l, 0.0], [-s / l, c / l, 0.0, s / l, -c / l, 1.0]];
        let at = |i: usize| if i < 3 { 3 * a + i } else { 3 * b + i - 3 };
        for i in 0..6 {
            for j in 0..6 {
                let bend = 4.0 * (ends[0][i] * ends[0][j] + ends[1][i] * ends[1][j]) + 2.0 * (ends[0][i] * ends[1][j] + ends[1][i] * ends[0][j]);
                k[at(i)][at(j)] += ea / l * long[i] * long[j] + ei / l * bend;
            }
        }
    }
    for i in 0..3 {
        k[i] = vec![0.0; n + 1];
        k[i][i] = 1.0;
    }
    for i in 0..n {
        let p = (i..n).max_by(|a, b| k[*a][i].abs().total_cmp(&k[*b][i].abs())).unwrap_or(i);
        k.swap(i, p);
        let row = k[i].clone();
        for (j, other) in k.iter_mut().enumerate().filter(|(j, _)| *j != i) {
            let q = other[i] / row[i];
            if q != 0.0 && j < n {
                other.iter_mut().zip(&row).for_each(|(v, r)| *v -= q * r);
            }
        }
    }
    (0..nodes.len()).map(|p| [0, 1, 2].map(|i| k[3 * p + i][n] / k[3 * p + i][3 * p + i])).collect()
}

/// Sinking of a tool at Y = 0 on the triangular frame in front of a carriage at `lever`, and the pull in its braces. `ei`: beam, then upright;
/// `ea` likewise, then the braces.
fn frame_sag(f: &FrameDims, lever: f64, ei: [f64; 2], ea: [f64; 3]) -> (f64, f64) {
    let [ym, zm] = f.corner;
    let foot = f.brace.map_or(ym + f.beam[0], |b| b.foot[0]).max(lever + 1.0);
    let mut nodes = vec![[lever, zm], [ym, zm], [ym, f.z[2]], [foot, zm]];
    let mut bars = vec![([0, 1], ea[0], ei[0]), ([0, 3], ea[0], ei[0])];
    if let Some(b) = &f.brace {
        nodes.push([ym, b.head[1]]);
        bars.push(([4, 3], ea[2], 0.0));
    }
    // the upright from below to above
    let mut up: Vec<usize> = (1..nodes.len()).filter(|i| *i != 3).collect();
    up.sort_by(|a, b| nodes[*a][1].total_cmp(&nodes[*b][1]));
    bars.extend(up.windows(2).filter(|w| nodes[w[1]][1] - nodes[w[0]][1] > 1e-6).map(|w| ([w[0], w[1]], ea[1], ei[1])));
    let mut loads = vec![[0.0; 3]; nodes.len()];
    let w = f.z[0] * G;
    loads[2] = [0.0, -w, w * (ym - f.z[1])];
    // own weight: the upright on the corner, the beam on its bars
    loads[1][1] -= f.upright[1] * G;
    let q = f.beam[1] / f.beam[0] * G;
    for (end, l, turn) in [(1, lever - ym, 1.0), (3, foot - lever, -1.0)] {
        loads[end][1] -= 0.5 * q * l;
        loads[end][2] -= turn * q * l * l / 12.0;
    }
    let moved = flat_frame(&nodes, &bars, &loads);
    let pull = f.brace.map_or(0.0, |_| {
        let (a, b) = (nodes[4], nodes[3]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        ea[2] / l * ((moved[3][0] - moved[4][0]) * (b[0] - a[0]) + (moved[3][1] - moved[4][1]) * (b[1] - a[1])) / l
    });
    (-(moved[2][1] - moved[2][2] * ym), pull)
}

/// Sinking of a tool on the triangular frame in front of a Y axis that stands behind X: the frame bends, and the Y axis below it gives way.
#[allow(clippy::too_many_arguments)]
fn sag_in_front(s: &XyzSpec, y: &Layout, at: &Frame, top: &Top, stand: &StandDims, f: &FrameDims, pads: &[f64], high: &Bearing) -> Sag {
    let beam = s.beam().0;
    let lever = at.o.y;
    let i = [s.stand.high, f.deep].map(|high| profile_section(&Stand { wide: f.wide, high, ..s.stand.clone() }));
    // sections of the profiles from their masses
    let a = [f.beam, f.upright].map(|[l, m]| m / l / 2.7e-6);
    let bars = f.brace.map_or(0.0, |b| 2.0 * b.section[0] * b.section[1]);
    let (bend, pull) = frame_sag(f, lever, i.map(|i| E_PROFILE * i), [a[0], a[1], bars].map(|a| E_PROFILE * a));
    let frame = FrameSag { upright: i[1], area: bars, long: f.brace.map_or(0.0, |b| b.long()), pull };
    let mut l = Sag { mass: f.z[0], line: f.beam[1] / f.beam[0], section: i[0], column: profile_section(&s.stand), span: lever - f.corner[0], young: E_PROFILE, beam: bend, frame: Some(frame), ..Sag::default() };
    if pads.is_empty() {
        return l;
    }
    let (force, moment) = (high.mass * G, top.mass * G * most(top.centers.iter().map(|c| lever - c.y)));
    let (section, e) = (section(beam, &y.dims)[0], young(beam));
    let column = (pads.len() == 1).then_some((stand.post, E_PROFILE * l.column));
    let mut tilt = Tilt { force, moment, lever, section, young: e, span: stand.span, angle: 0.0 };
    l.lean = f64::NEG_INFINITY;
    for i in 0..=40 {
        let x = (i as f64 / 40.0 - 0.5) * y.dims.usable_travel - pads[0];
        let (sink, turn) = give(stand.span, x, force, moment, e * section, column);
        if sink + turn * lever > l.lean {
            (l.lean, tilt.angle) = (sink + turn * lever, turn);
        }
    }
    l.tilt = Some(tilt);
    l
}

/// An independent axis below (`x`), and one on a stand (`y`) that carries Z, both as they are laid out: the lower one along X. `pads`: middles
/// of the columns. The lower axis comes first in the result.
pub(crate) fn split_loads(s: &XyzSpec, x: &Layout, y: &Layout, at: &Frame, top: &Top, stand: &StandDims, pads: &[f64]) -> (Split, Sag) {
    let (bed, (beam, pose)) = (s.bed(), s.beam());
    let world = Frame::new(V3::ZERO, V3::Z, V3::X);
    let work = world.point(V3::Z * (face(&x.dims) + s.table.load_height));
    let low = blocks_of(bed, x, &world, &[(bed.load.mass, work)]);
    let own = (beam.load.mass, at.point(V3::Z * face(&y.dims)));
    let all = top.centers.iter().map(|c| blocks_of(beam, y, at, &[own, (top.mass, *c)]));
    let high = all.reduce(Bearing::worst).unwrap_or_default();

    if let Some(f) = &stand.frame {
        let sag = sag_in_front(s, y, at, top, stand, f, pads, &high);
        return (Split { bearings: [low, high] }, sag);
    }
    // the base of the upper axis is the beam
    let [flat, side] = section(beam, &y.dims);
    let still: f64 = y.items.iter().map(|i| y.parts[i.part].mass() * (1.0 - i.motion.follow())).sum();
    let half = 0.5 * y.dims.usable_travel;
    let (span, far) = if s.stand.kind == StandKind::Portal { (stand.span, 0.0) } else { (half + pads[0].abs() - 0.5 * stand.section[1], half + pads[0].abs()) };
    let l = Sag { mass: high.mass, line: still / y.dims.base_length, section: if pose == Pose::OnSide { side } else { flat }, column: profile_section(&s.stand), span, young: young(beam), ..Sag::default() };
    (Split { bearings: [low, high] }, sag(&s.stand, stand, l, far))
}

/// What the bending of the stand is called.
fn sag_name(m: &Xyz) -> String {
    let portal = m.spec.stand.kind == StandKind::Portal;
    if m.spec.mount == ZMount::YzApart {
        return "Z 刀具下垂".into();
    }
    let of = match m.spec.mount {
        ZMount::XzApart => "X 軸",
        _ => "機架",
    };
    format!("{of}{}", if portal { "橫樑下垂" } else { "懸臂下垂" })
}

/// How far the triangular frame of Z bends.
fn frame_row(k: &Sag) -> Vec<(String, crate::office::Tone)> {
    let f = k.frame.clone().unwrap_or_default();
    let brace = if f.area > 0.0 { format!("；兩支斜撐 A = {:.0} mm²，長 {} mm，合計拉力 {:.0} N", f.area, plain(f.long, 1), f.pull) } else { "；沒有斜撐".into() };
    let of = format!("P = {:.1} N，q = {} N/mm，L = {} mm，I橫 = {:.0} mm⁴，I直 = {:.0} mm⁴，E = {:.0} N/mm²{brace}", k.mass * G, plain(k.line * G, 4), plain(k.span, 1), k.section, f.upright, k.young);
    row("Z 三角架變形", "δ1：平面剛架，直樑與橫樑受彎、斜撐受拉，在刀具處的下沉", of, format!("{} mm", plain(k.beam, 4)))
}

/// Checks of everything that concerns more than one axis, then those of the axes.
pub fn xyz_checks(m: &Xyz) -> Vec<Check> {
    let mut all = vec![m.loads.bearing.life_check("Z", &m.spec.z)];
    all.extend(m.loads.bearing.roll_check("Z", &m.spec.z));
    if let Some(l) = &m.loads.sag {
        let v = l.total();
        all.push(Check { name: sag_name(m), value: format!("{} mm", plain(v, 3)), limit: format!("≤ {BENDING} mm"), margin: BENDING / v.max(1e-6), ok: v <= BENDING });
    }
    let own = |name: &str, a| checks(a).into_iter().filter(|c| !c.name.starts_with("滑塊壽命")).map(|c| Check { name: format!("{name} 軸{}", c.name), ..c }).collect::<Vec<_>>();
    match &m.table {
        Some(t) => all.extend(table_checks(t)),
        None => {
            let [x, y, _] = m.bearings();
            all.extend([x.life_check("X", &m.spec.table.x), y.life_check("Y", &m.spec.table.y)]);
            all.extend(x.roll_check("X", &m.spec.table.x));
            all.extend(y.roll_check("Y", &m.spec.table.y));
            for (name, a) in m.named().into_iter().filter(|n| n.0 != "Z") {
                all.extend(own(name, a));
            }
        }
    }
    all.extend(own("Z", &m.z));
    if let Some(found) = m.known_clashes() {
        all.push(Check { name: "零件干涉".into(), value: format!("{} 處", found.len()), limit: "0 處".into(), margin: 0.0, ok: found.is_empty() });
    }
    all
}

pub fn xyz_warnings(m: &Xyz) -> Vec<String> {
    let mut out = Vec::new();
    let [x, y, z] = m.bearings();
    if m.table.is_none() {
        out.extend(x.life_warning("X", &m.spec.table.x));
        out.extend(y.life_warning("Y", &m.spec.table.y));
        out.extend(x.roll_warning("X", &m.spec.table.x));
        out.extend(y.roll_warning("Y", &m.spec.table.y));
    }
    out.extend(z.life_warning("Z", &m.spec.z));
    out.extend(z.roll_warning("Z", &m.spec.z));
    if let Some(l) = m.loads.sag.as_ref().filter(|l| l.total() > BENDING) {
        let mut how = Vec::new();
        let behind = m.spec.mount == ZMount::YzApart;
        if m.spec.split() && !behind && m.spec.beam().1 == Pose::Flat {
            how.push("把裝 Z 的那支軸改成立著");
        }
        if m.spec.stand.kind == StandKind::Column && !m.spec.on_floor() {
            how.push(if behind { "改用前後兩柱" } else { "改用龍門" });
        }
        if behind {
            how.push(if l.lean > l.beam { "把 Y 底座改成較厚的鋁擠型" } else { "把機架的高度格數加大" });
            if !m.spec.stand.brace && l.lean <= l.beam {
                how.push("加斜撐");
            }
        }
        how.push(if behind {
            "縮短 Y 行程"
        } else if m.spec.split() { "加高它的底座或縮短行程" } else { "把機架的高度格數加大" });
        out.push(format!("{}約 {} mm（建議 {BENDING} mm 以內）；請{}", sag_name(m), plain(l.total(), 2), how.join("、")));
    }
    let own = |name: &str, a: &crate::model::Model| a.calc.warnings.iter().filter(|w| !w.starts_with("滑塊壽命")).map(|w| format!("{name} 軸：{w}")).collect::<Vec<_>>();
    match &m.table {
        Some(t) => out.extend(table_warnings(t)),
        None => m.named().into_iter().filter(|n| n.0 != "Z").for_each(|(name, a)| out.extend(own(name, a))),
    }
    out.extend(own("Z", &m.z));
    out
}

/// In which order the machine is put together.
fn steps(m: &Xyz) -> Vec<String> {
    let s = &m.spec;
    let mut out: Vec<String> = Vec::new();
    let beam = if s.mount == ZMount::XzApart { "X" } else { "Y" };
    match s.mount {
        ZMount::OnY => out.push("先把 XY 平台裝好（順序見後面 XY 平台部分）。".into()),
        ZMount::Apart => {
            out.push("把 XY 平台裝好並鎖到機台（順序見後面 XY 平台部分）。".into());
            out.push("把腳板從下方鎖到立柱端面的中心孔，再用 M8 螺絲鎖到機台。".into());
            out.push("把橫樑放到立柱頂端，兩面各用角板鎖住；先不要鎖死，用角尺校正垂直後再鎖緊。".into());
            out.push("把 Z 軸安裝板從正面鎖到橫樑（螺絲頭會被 Z 底座蓋住，要先鎖）。".into());
        }
        _ => {
            let low = if beam == "X" { "Y" } else { "X" };
            out.push(format!("把 {low} 軸鎖到機台。"));
            if s.on_floor() {
                out.push("把 Y 軸底座直接鎖到機台，位置在 X 軸後面。".into());
            } else {
                out.push("把腳板從下方鎖到立柱端面的中心孔，再用 M8 螺絲鎖到機台。".into());
                out.push(if s.beam().1 == Pose::OnSide { format!("把 {beam} 軸安裝板從正面鎖到立柱，再把 {beam} 軸底座從安裝板背面鎖上。") } else { format!("把 {beam} 軸安裝板從上方鎖到立柱端面的中心孔，再把 {beam} 軸底座從安裝板下方鎖上。") });
            }
            out.push(format!("用量錶校正 {beam} 軸和 {low} 軸互相垂直，再把{}鎖緊。", if s.on_floor() { "底座" } else { "立柱的腳板" }));
        }
    }
    if s.mount == ZMount::YzApart {
        out.push("把 Z 三角架放在平面上組：直樑和橫樑靠齊，兩側各放一片角板，從側面鎖進溝槽（先不鎖死），用角尺校正垂直後鎖緊。".into());
        if m.parts.iter().any(|p| p.name == "Z 軸斜撐") {
            out.push("兩側各鎖一支斜撐：上端鎖在直樑頂端，下端鎖在橫樑尾端；鎖完再量一次垂直。".into());
        }
        out.push("把橫樑底板從下方鎖到橫樑，再把 Z 軸安裝板從正面鎖到兩片角板（螺絲頭會被 Z 底座蓋住，要先鎖）。".into());
        out.push(format!("把 Z 軸底座從安裝板背面鎖上，再把橫樑底板從上方鎖到 Y 軸滑台{}。", if m.dims.riser > 0.0 { "，中間夾著墊高塊" } else { "" }));
    } else if s.mount != ZMount::Apart {
        if s.beam().1 == Pose::OnSide {
            out.push(format!("把 Z 軸安裝板從正面鎖到 {beam} 軸滑台{}（螺絲頭會被 Z 底座蓋住，要先鎖）。", if m.dims.riser > 0.0 { "，中間夾著墊高塊" } else { "" }));
        } else {
            out.push(format!("把 Z 軸直立板與肋板從下方鎖到 Z 軸連接板，再把連接板從上方鎖到 {beam} 軸滑台。"));
        }
    }
    out.push(if matches!(s.mount, ZMount::OnY | ZMount::XzApart) && s.beam().1 == Pose::Flat { "把 Z 軸底座從直立板背面鎖上。".into() } else { "把 Z 軸底座從安裝板背面鎖上。".to_string() });
    out.push("Z 滑台會因重力下滑：接線、調整或拆馬達前，先把滑台降到最低或用木塊頂住。".into());
    out
}

fn bearing_rows(name: &str, b: &Bearing, a: &AxisSpec) -> Rows {
    let formula = if a.low_load() { "P = fw · (F / 滑塊數 + 俯仰及偏擺分量)，未計滾轉" } else { "P = fw · (F / 滑塊數 + 力矩分量)" };
    vec![
        row(&format!("{name} 軸力矩 M"), "M = r × F，F = 重力 + 加速慣性力；結果依序是滾轉 Mr／俯仰 Mp／偏擺 My", format!("r = ({}) mm，{} kg（含滑台）", b.lever.map(|v| plain(v, 1)).join(", "), plain(b.mass, 2)), format!("{} N·m", b.moment.map(|v| plain(v.abs(), 2)).join(" / "))),
        row(&format!("{name} 軸單一滑塊負荷 P"), formula, format!("{SHOCK} × ({:.1} N + {:.1} N)", b.direct, b.tilting), format!("{:.1} N", b.load)),
        row(&format!("{name} 軸滑塊壽命"), "Lh = 50 · (C / P)³", format!("50 km × ({:.0} N / {:.1} N)³", 1e3 * rating(a), b.load), km(b.life)),
    ]
}

pub fn xyz_blocks(m: &Xyz, picture: Option<(Vec<u8>, (usize, usize))>) -> Vec<Block> {
    let (s, d, l) = (&m.spec, &m.dims, &m.loads);
    let p = plain;
    let mut out = vec![Block::Title("三軸平台 設計計算書".into())];
    let blank = |t: &str| vec![(t.to_string(), Tone::Plain), (String::new(), Tone::Plain)];
    out.push(Block::Table { widths: vec![10, 23, 10, 23, 10, 24], head: vec![], rows: vec![[blank("設計"), blank("審核"), blank("日期")].concat()] });
    if let Some((png, size)) = picture {
        out.push(Block::Picture(png, size));
    }
    out.push(Block::Heading("1. 檢核總表".into()));
    out.extend(summary(&xyz_checks(m), "，見下表與第 4 節"));
    out.extend(crate::capacity::capacity_blocks(m.capacity.get_or_init(|| crate::capacity::of_xyz(m))));

    out.push(Block::Heading("2. 配置".into()));
    let from = match s.mount {
        ZMount::OnY => "離機台面",
        ZMount::Apart => "離 Y 滑台面",
        ZMount::YzApart => "離 X 滑台面",
        ZMount::XzApart => "離 Y 滑台面",
    };
    let mut list = vec![
        ("組合方式", s.mount.label_zh().to_string()),
        ("可用行程 X × Y × Z", format!("{} × {} × {} mm", p(s.table.x.usable_travel(), 1), p(s.table.y.usable_travel(), 1), p(s.z.usable_travel(), 1))),
        ("外形 X × Y × Z", d.size.map(|v| p(v, 0)).join(" × ") + " mm"),
        ("Z 滑台下緣", format!("{from} {} ~ {} mm", p(d.room[0], 1), p(d.room[1], 1))),
        ("Z 軸固定部分最低點", format!("{from} {} mm", p(d.base, 1))),
        ("Z 負載／重心離滑台面", format!("{} kg／{} mm", p(s.z.load.mass, 2), p(s.load_height, 1))),
        ("連接板厚度", format!("{} mm，{}", p(d.plate, 1), s.material.label_zh())),
    ];
    if d.reach > 0.0 {
        list.push(("Z 滑台面伸出量", format!("{} mm", p(d.reach, 1))));
    }
    if let Some(k) = &d.stand {
        list.push(("機架", format!("{}，{} {}×{} mm", s.stand_zh(), s.stand.series.label_zh(), p(k.section[0], 0), p(k.section[1], 0))));
        if let Some(f) = &k.frame {
            let cell = k.section[0] / s.stand.wide as f64;
            let size = |high: u32| format!("{}×{} mm", p(cell * f.wide as f64, 0), p(cell * high as f64, 0));
            if !s.on_floor() {
                list.push(("立柱長度", format!("{} mm，在 X 軸後面{}", p(k.post, 1), if k.span > 0.0 { format!("，前後中心距 {} mm", p(k.span, 1)) } else { String::new() })));
            }
            list.push(("Z 三角架直樑", format!("{} 長 {} mm，{} kg", size(f.deep), p(f.upright[0], 1), p(f.upright[1], 2))));
            list.push(("Z 三角架橫樑", format!("{} 長 {} mm，{} kg", size(s.stand.high), p(f.beam[0], 1), p(f.beam[1], 2))));
            list.push(("Z 斜撐", f.brace.map_or("沒有".into(), |b| format!("兩支 {}×{} mm 板條，中心線長 {} mm", p(b.section[0], 0), p(b.section[1], 0), p(b.long(), 1)))));
            list.push(("三角架下緣離 X 滑台面", format!("{} mm", p(f.under, 1))));
        } else {
            list.push(("立柱長度／柱間淨寬", format!("{} mm／{} mm", p(k.post, 1), if s.stand.kind == StandKind::Portal { p(k.throat, 1) } else { format!("單側 {}", p(k.throat, 1)) })));
        }
    }
    list.push(("總重（不含負載）", format!("{} kg", p(m.mass(), 2))));
    out.push(pairs(list));

    out.push(Block::Heading("3. Z 軸的重量、滑塊負荷與下垂".into()));
    let mut rows: Rows = vec![row("Z 軸總重 MZ", "MZ = 軸 + 連接件 + 負載", format!("其中上下移動 {} kg", p(l.moving, 2)), format!("{} kg", p(l.total, 2)))];
    let bearings = m.bearings();
    if m.table.is_none() {
        rows.extend(bearing_rows("X", bearings[0], &s.table.x));
        rows.extend(bearing_rows("Y", bearings[1], &s.table.y));
    }
    rows.extend(bearing_rows("Z", bearings[2], &s.z));
    if let Some(k) = &l.sag {
        let what = format!("P = {:.1} N，q = {} N/mm，L = {} mm，I = {:.0} mm⁴，E = {:.0} N/mm²", k.mass * G, p(k.line * G, 4), p(k.span, 1), k.section, k.young);
        if let Some(t) = &k.tilt {
            rows.push(frame_row(k));
            let how = if t.span > 0.0 { "θ、w：Y 底座為兩柱間的簡支樑，受 M 與 W" } else { "θ、w：Y 底座與立柱受 M 與 W 彎曲" };
            let of = format!("W = {:.1} N，M = {:.0} N·mm，θ = {} mrad，D = {} mm，I = {:.0} mm⁴，E = {:.0} N/mm²{}", t.force, t.moment, p(1e3 * t.angle, 4), p(t.lever, 1), t.section, t.young, if t.span > 0.0 { format!("，柱距 {} mm", p(t.span, 1)) } else { format!("，I柱 = {:.0} mm⁴", k.column) });
            rows.push(row("Y 軸傾斜造成的下垂", &format!("δ2 = w + θ·D（{how}，取行程中最差的位置）"), of, format!("{} mm", p(k.lean, 4))));
        } else if k.frame.is_some() {
            rows.push(frame_row(k));
        } else if s.stand.kind == StandKind::Portal {
            rows.push(row(&sag_name(m), "δ = P·L³ / (48·E·I) + 5·q·L⁴ / (384·E·I)", what, format!("{} mm", p(k.beam, 4))));
        } else {
            rows.push(row(&sag_name(m), "δ1 = P·L³ / (3·E·I) + q·L⁴ / (8·E·I)", what, format!("{} mm", p(k.beam, 4))));
            rows.push(row("立柱傾斜造成的下垂", "δ2 = (P·a + q·a²/2) · H / (E·I柱) · a", format!("H = {} mm，I柱 = {:.0} mm⁴", p(d.stand.as_ref().map_or(0.0, |d| d.post), 1), k.column), format!("{} mm", p(k.lean, 4))));
        }
    }
    if let Some(k) = &l.sag {
        rows.push(row("機架上下振動的自然頻率", "f ≈ √(g / δ) / 2π", format!("δ = {} mm，只算上列的彎曲", p(k.total(), 4)), format!("約 {:.0} Hz", crate::capacity::hertz(k.total()))));
    }
    out.push(formulas(rows));
    out.push(Block::Text(
        match s.mount {
            ZMount::OnY => "MZ 與它的重心位置已經算入 Y 軸與 X 軸：Z 滑台在最高與最低兩個位置都算，取比較差的。",
            ZMount::Apart => "Z 軸不壓在 XY 平台上，平台只承受自己的負載。",
            _ => "MZ 與它的重心位置已經算入裝 Z 的那支軸：Z 滑台在最高與最低兩個位置都算，取比較差的。另一支軸只承受工件。",
        }
        .into(),
    ));

    out.push(Block::Heading("4. 警告與注意事項".into()));
    let remarks: Vec<String> = xyz_warnings(m).into_iter().chain(m.notes.iter().cloned()).collect();
    if remarks.is_empty() {
        out.push(Block::Text("沒有。".into()));
    }
    out.extend(remarks.into_iter().map(Block::Bullet));

    out.push(Block::Heading("5. 組裝順序".into()));
    out.extend(steps(m).into_iter().enumerate().map(|(i, s)| Block::Bullet(format!("（{}）{s}", i + 1))));

    out.push(Block::Heading("6. 三軸部分的假設".into()));
    let mut list = vec![
        "本計算書由 cnc-gen 依輸入參數自動產生，用於選型概算；安裝板、直立板、肋板、角板、腳板與螺絲只在失效排行裡用手算公式概算，不是強度證明，正式製作前請由設計者覆核。",
        "各軸設定的切削力只算入推力；要連滑塊力矩與機架應力一起算，請填「失效排行的切削力」。切削時的變形與振動沒有計算，要銑削的機台請另外計算剛性。",
        "工件與刀具（或夾爪）的外形不在模型裡，它們和機台之間的干涉沒有檢查。",
        "偏心負荷造成的軸扭轉、滑塊與連接處的變形沒有計算。",
    ];
    if l.sag.is_some() {
        list.push(if s.mount == ZMount::YzApart { "Z 三角架當作在 Y 滑台中央固定，直樑與橫樑剛接，斜撐只受拉力；底板、角板、滑塊、導軌與接頭的變形不計，實際下垂會比較大。" } else if s.stand.kind == StandKind::Portal { "龍門的橫樑當作兩端簡支、重量在中間；立柱的變形不計。" } else { "單柱當作下端完全固定；接頭與腳板的變形不計，實際下垂會比較大。" });
    }
    out.extend(list.into_iter().map(|t| Block::Bullet(t.into())));

    let axis = |out: &mut Vec<Block>, name: &str, a: &crate::model::Model| {
        out.push(Block::Title(format!("{name} 軸 計算")));
        for b in axis_blocks(a, None, false).into_iter().skip(2) {
            out.push(match b {
                Block::Heading(t) => Block::Heading(format!("{name}{t}")),
                Block::Text(t) => Block::Text(t.replace("第 11 節", &format!("第 {name}11 節"))),
                Block::Bullet(t) if t.starts_with("本計算書由") => continue,
                b => b,
            });
        }
    };
    match &m.table {
        Some(t) => {
            out.push(Block::Title("XY 平台 計算".into()));
            // the axes have names of their own already
            let mut axes = false;
            for b in part_blocks(t, None, false).into_iter().skip(2) {
                axes |= matches!(b, Block::Title(_));
                out.push(match b {
                    Block::Heading(t) if !axes => Block::Heading(format!("XY{t}")),
                    Block::Text(t) if !axes => Block::Text(t.replace("第 5 節", "第 XY5 節")),
                    b => b,
                });
            }
        }
        None => m.named().into_iter().filter(|n| n.0 != "Z").for_each(|(name, a)| axis(&mut out, name, a)),
    }
    axis(&mut out, "Z", &m.z);
    out
}

/// The whole document as a Word file.
pub fn xyz_book(m: &Xyz, ranking: Vec<Block>) -> Result<Vec<u8>, String> {
    let size = (1600, 1000);
    let png = crate::render::render_png(&m.parts, &m.items, m.reach(), crate::render::View::Iso, size, [0.0; 3])?;
    m.clashes();
    Ok(document(&crate::book::after_first(xyz_blocks(m, Some((png, size))), ranking), "三軸平台 設計計算書"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::catalog_section;

    fn build(e: XyzExample) -> Xyz {
        Xyz::build(&e.spec(), 0.1).unwrap()
    }

    #[test]
    fn split_guide_lever_follows_the_rail_on_z() {
        let mut s = Example::PlateSplitScrew.spec();
        s.load.mounting = Mounting::Vertical;
        let at = Frame::new(v3(80.0, 15.0, 120.0), V3::X, V3::Z);
        for side in [Side::Right, Side::Left] {
            s.motor.side = side;
            let l = crate::layout::layout(&s, 0.1).unwrap();
            let rail = l.items.iter().find(|i| l.parts[i.part].name == "線性滑軌").unwrap();
            let b = blocks_of(&s, &l, &at, &[(s.load.mass, at.point(V3::Z * face(&l.dims)))]);
            assert!(rail.place.y * l.dims.screw_y < 0.0);
            assert!((b.lever[1] + rail.place.y).abs() < 1e-9);
        }
    }

    /// The masses on the blocks are those that the motors move.
    #[test]
    fn masses_agree() {
        for e in XyzExample::ALL {
            let m = build(*e);
            let b = m.bearings();
            assert!((b[2].mass - m.z.calc.moving_mass).abs() < 0.02 * b[2].mass, "{e:?} Z {} {}", b[2].mass, m.z.calc.moving_mass);
            for k in 0..2 {
                let motor = m.nth(k).unwrap().calc.moving_mass;
                assert!((b[k].mass - motor).abs() < 0.02 * motor, "{e:?} axis {k}: {} {motor}", b[k].mass);
            }
        }
    }

    /// Whoever carries Z has its whole mass, and the others do not.
    #[test]
    fn only_the_carrier_feels_z() {
        let with = |e: XyzExample, mass: f64| {
            let mut s = e.spec();
            s.z.load.mass = mass;
            let m = Xyz::build(&s, 0.1).unwrap();
            m.bearings().map(|b| b.mass)
        };
        for (e, felt) in [(XyzExample::CrossOnY, [1.0, 1.0]), (XyzExample::TableColumn, [0.0, 0.0]), (XyzExample::BedPortal, [0.0, 1.0]), (XyzExample::XzPortal, [1.0, 0.0])] {
            let (a, b) = (with(e, 1.0), with(e, 3.0));
            let more = [0, 1, 2].map(|k| b[k] - a[k]);
            assert!((more[0] - 2.0 * felt[0]).abs() < 1e-9 && (more[1] - 2.0 * felt[1]).abs() < 1e-9 && (more[2] - 2.0).abs() < 1e-9, "{e:?} {more:?}");
        }
    }

    /// Beam on two supports and cantilever, calculated by hand.
    #[test]
    fn stands_bend_as_in_the_textbook() {
        let m = build(XyzExample::TablePortal);
        let (l, d) = (m.loads.sag.as_ref().unwrap(), m.dims.stand.as_ref().unwrap());
        let i = catalog_section(m.spec.stand.series, 2, 2).map_or(l.section, |k| k.inertia[1]);
        assert!((l.section / i - 1.0).abs() < 1e-6, "{} {i}", l.section);
        let (p, q) = (l.mass * 9.80665, l.line * 9.80665);
        let hand = (p * d.span.powi(3) / 48.0 + 5.0 * q * d.span.powi(4) / 384.0) / (E_PROFILE * i);
        assert!((l.total() / hand - 1.0).abs() < 1e-3, "{} {hand}", l.total());
        let m = build(XyzExample::TableColumn);
        let (l, d) = (m.loads.sag.as_ref().unwrap(), m.dims.stand.as_ref().unwrap());
        let (p, q, a) = (l.mass * 9.80665, l.line * 9.80665, d.span);
        // the end sinks by its own bending, and because the column leans under the moment
        let hand = (p * a.powi(3) / 3.0 + q * a.powi(4) / 8.0 + (p * a + 0.5 * q * a * a) * d.post * a) / (E_PROFILE * l.section);
        assert!((l.total() / hand - 1.0).abs() < 1e-3, "{} {hand}", l.total());
    }

    /// The triangular frame without braces against beams calculated by hand, and with braces that cannot give way.
    #[test]
    fn the_frame_below_z_bends_as_calculated() {
        let f = FrameDims {
            wide: 2,
            deep: 1,
            beam: [300.0, 0.0],
            upright: [200.0, 0.0],
            corner: [90.0, 100.0],
            z: [10.0, 20.0, 180.0],
            brace: None,
            under: 0.0,
            front: 0.0,
        };
        let (l, w, e1, e2) = (190.0, 10.0 * G, 3e9, 5e9);
        let m = w * 70.0;
        let turn = (0.5 * w * l * l + m * l) / e1 + m * 80.0 / e2;
        let by_hand = w * l * l * l / (3.0 * e1) + 0.5 * m * l * l / e1 + 90.0 * turn;
        let (sag, pull) = frame_sag(&f, 280.0, [e1, e2], [1e15, 1e15, 0.0]);
        assert!((sag - by_hand).abs() < 1e-6 * by_hand && pull == 0.0, "{sag} {by_hand}");
        // the weight of a beam alone
        let own = FrameDims { beam: [300.0, 3.0], z: [0.0, 90.0, 180.0], ..f.clone() };
        let q = 3.0 / 300.0 * G;
        let by_hand = q * l.powi(4) / (8.0 * e1) + 90.0 * q * l.powi(3) / (6.0 * e1);
        assert!((frame_sag(&own, 280.0, [e1, e2], [1e15, 1e15, 0.0]).0 - by_hand).abs() < 1e-6 * by_hand);
        // braces are pulled, and make it much stiffer
        let brace = crate::xyz::BraceDims { head: [90.0, 280.0], foot: [370.0, 100.0], section: [40.0, 12.0] };
        let braced = FrameDims { brace: Some(brace), ..f.clone() };
        let (less, pull) = frame_sag(&braced, 280.0, [e1, e2], [1e8, 1e8, 7e7]);
        assert!(less < 0.6 * sag && pull > 0.0, "{less} {sag} {pull}");
    }

    /// A base on two supports against a calculation in small steps.
    #[test]
    fn the_base_below_the_arm_gives_way_as_calculated() {
        let (l, w, m, ei) = (260.0, 90.0, 21_000.0, 2.5e9);
        for x in [-40.0, 0.0, 30.0, 130.0, 200.0, 260.0, 300.0] {
            // bending moment along the base, integrated twice; both supports stay where they are
            let (lo, hi) = (f64::min(x, 0.0), f64::max(x, l));
            let n = 200_000;
            let step = (hi - lo) / n as f64;
            // the moment turns the front down: reactions from the balance about the front support
            let back = (w * x - m) / l;
            let front = w - back;
            let (mut slope, mut sink) = (0.0, 0.0);
            let (mut at0, mut at_l, mut at_x, mut turn) = (0.0, 0.0, 0.0, 0.0);
            for i in 0..=n {
                let q = lo + step * i as f64;
                let near = |v: f64| (q - v).abs() <= 0.5 * step;
                if near(0.0) { at0 = sink }
                if near(l) { at_l = sink }
                if near(x) { (at_x, turn) = (sink, slope) }
                let mid = q + 0.5 * step;
                let on = |v: f64| if mid > v { 1.0 } else { 0.0 };
                let bend = front * on(0.0) * mid + back * on(l) * (mid - l) - w * on(x) * (mid - x) - m * on(x);
                sink += slope * step - 0.5 * bend / ei * step * step;
                slope -= bend / ei * step;
            }
            let tilt = (at_l - at0) / l;
            let (sink, front_down) = (at_x - at0 - tilt * x, tilt - turn);
            let (a, b) = give(l, x, w, m, ei, None);
            assert!((a - sink).abs() < 1e-5 && (b - front_down).abs() < 1e-7, "{x}: {a} {sink}, {b} {front_down}");
        }
        // at the top of a column, and on a stiff column in front of and behind it
        assert_eq!(give(0.0, 0.0, w, m, ei, Some((200.0, 1e10))), (0.0, m * 200.0 / 1e10));
        let (a, b) = give(0.0, -50.0, w, m, ei, Some((0.0, 1e10)));
        assert!((a - (0.5 * m * 2500.0 + w * 125_000.0 / 3.0) / ei).abs() < 1e-12 && (b - (m * 50.0 + 0.5 * w * 2500.0) / ei).abs() < 1e-12);
        let (a, b) = give(0.0, 50.0, w, m, ei, Some((0.0, 1e10)));
        assert!((a - (w * 125_000.0 / 3.0 - 0.5 * m * 2500.0) / ei).abs() < 1e-12 && (b - (m * 50.0 - 0.5 * w * 2500.0) / ei).abs() < 1e-12);
    }

    #[test]
    fn heavy_loads_are_reported() {
        let mut s = XyzExample::BedColumn.spec();
        s.z.load.mass = 60.0;
        s.table.y.travel = 500.0;
        let m = Xyz::build(&s, 0.1).unwrap();
        assert!(xyz_checks(&m).iter().any(|c| !c.ok) && !xyz_warnings(&m).is_empty());
    }

    #[test]
    fn the_document_covers_all_axes() {
        for e in XyzExample::ALL {
            let m = build(*e);
            let all = xyz_blocks(&m, None);
            let titles: Vec<&str> = all.iter().filter_map(|b| if let Block::Title(t) = b { Some(t.as_str()) } else { None }).collect();
            assert!(titles.iter().any(|t| t.starts_with("Z 軸")) && titles.iter().any(|t| t.starts_with("Y 軸")) && titles.iter().any(|t| t.starts_with('X')), "{e:?} {titles:?}");
            let headings: Vec<&String> = all.iter().filter_map(|b| if let Block::Heading(t) = b { Some(t) } else { None }).collect();
            let mut once = headings.clone();
            once.sort();
            once.dedup();
            assert_eq!(once.len(), headings.len(), "{e:?} {headings:?}");
        }
    }
}
