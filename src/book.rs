//! The design calculation as a document: inputs, formulas with their numbers, and checks against what the parts allow.

use crate::calc::*;
use crate::catalog::*;
use crate::geom::plain;
use crate::model::Model;
use crate::office::{Block, Tone, document};
use crate::params::*;
use crate::parts;

/// What the base of an axis is made of.
pub fn base_text(s: &AxisSpec, d: &crate::layout::Dims) -> String {
    if s.base.kind == BaseKind::Plate {
        return format!("板材 {}", s.base.material.label_zh());
    }
    let g = crate::catalog::profile(s.base.series).grid;
    let known = match crate::catalog::catalog_section(s.base.series, d.cells, s.base.high) {
        Some(k) => format!("型錄 {}，{} kg/m，I = {}／{} cm⁴", k.name, k.mass, plain(1e-4 * k.inertia[0], 2), plain(1e-4 * k.inertia[1], 2)),
        None => "型錄沒有這個組合，重量與慣性矩依圖形計算".into(),
    };
    format!("鋁擠型 {} {}×{}，{} 支（{known}）", s.base.series.label_zh(), g * s.base.high as f64, g * d.cells as f64, d.profiles)
}

/// Add only integral projections to the plate dimensions, which already allow for any pin holes.
pub(crate) fn plate_thicknesses(s: &AxisSpec, d: &crate::layout::Dims) -> [f64; 2] {
    let stock = |plate, kind, rise| if kind == DatumKind::Rib { plate + rise } else { plate };
    [
        stock(d.base_height, s.base.shoulder_kind, s.rail_shoulder_height()),
        stock(d.carriage[2], s.carriage.shoulder_kind, d.block_datum_drop),
    ]
}

pub(crate) fn plate_sizes(s: &AxisSpec, d: &crate::layout::Dims) -> [String; 2] {
    let [base, carriage] = plate_thicknesses(s, d);
    [plain(base, if s.rail_shoulder_height() > 0.0 { 4 } else { 1 }), plain(carriage, if s.block_shoulder_height() > 0.0 { 4 } else { 1 })]
}

/// Use the actual setbacks in all three report formats, including in automatic mode.
pub(crate) fn rib_span_text(mode: RibMode, k: crate::layout::RibDims) -> String {
    let setting = mode.label_zh();
    let shift = 0.5 * (k.tail - k.motor);
    let center = if shift.abs() < 1e-6 {
        "置中".into()
    } else {
        format!("中心向{}偏移 {} mm", if shift > 0.0 { "馬達端" } else { "尾端" }, plain(shift.abs(), 4))
    };
    format!("{setting}，長 {} mm，{center}，尾端退縮 {} mm，馬達端退縮 {} mm", plain(k.length, 4), plain(k.tail, 4), plain(k.motor, 4))
}

pub(crate) fn rail_relief_height(s: &AxisSpec) -> Option<f64> {
    if s.guide.kind != GuideKind::Rail || s.base.shoulder_kind != DatumKind::Rib || s.rail_shoulder_height() == 0.0 { return None; }
    let height = rail(s.guide.rail).h1 - s.base.shoulder_clearance;
    (height < s.rail_shoulder_height() - 1e-9).then_some(height)
}

pub(crate) fn rail_relief_text(s: &AxisSpec) -> Option<String> {
    if s.guide.kind != GuideKind::Rail { return None; }
    let b = &s.base;
    let cut = if let Some(height) = rail_relief_height(s) {
        format!("避讓面高 {} mm", plain(height, 4))
    } else {
        "間隙足夠，無須降面".into()
    };
    Some(format!("貼軌保留寬 {} mm，滑塊底部間隙至少 {} mm，{cut}", b.shoulder_land, b.shoulder_clearance))
}

pub(crate) fn pin_offsets_text(s: &AxisSpec, d: &crate::layout::Dims, blocks: bool) -> Vec<String> {
    let (positions, tail, motor) = if blocks {
        (&d.block_pin_offsets, s.carriage.pin_tail, s.carriage.pin_motor)
    } else {
        (&d.rail_pin_offsets, s.base.pin_tail, s.base.pin_motor)
    };
    let mode = |input: f64| if input == 0.0 { "自動" } else { "指定" };
    positions.iter().enumerate().map(|(i, [a, b])| {
        let origin = if blocks {
            format!("從尾端起第 {} 個滑塊，從滑塊兩端量至銷心", i + 1)
        } else {
            let row = if s.low_load() { "單軌" } else if i == 0 { "左軌" } else { "右軌" };
            format!("{row}，從底板兩端量至銷心")
        };
        format!("{origin}，尾端 {} mm（{}），馬達端 {} mm（{}）", plain(*a, 4), mode(tail), plain(*b, 4), mode(motor))
    }).collect()
}

pub(crate) fn pin_hole_text(depth: f64, clearance: f64) -> String {
    format!("孔底間隙 {clearance} mm，銷孔深 {} mm", plain(depth + clearance, 4))
}

pub(crate) fn shoulder_rows(s: &AxisSpec, d: &crate::layout::Dims) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    let [base, carriage] = plate_sizes(s, d);
    let pin_spec = |diameter: f64, depth: f64, clearance: f64, projection: f64| {
        let length = plain(depth + projection, 4);
        format!("Ø{diameter} mm，全長 {length} mm，埋入 {depth} mm，{}", pin_hole_text(depth, clearance))
    };
    let rise = s.rail_shoulder_height();
    if rise > 0.0 {
        let side = match (s.low_load(), s.base.shoulder_side) {
            (true, DatumSide::Inward) => "導軌內側（靠螺桿的一側）",
            (true, DatumSide::Outward) => "導軌外側（遠離螺桿的一側）",
            (false, DatumSide::Inward) => "兩支導軌內側",
            (false, DatumSide::Outward) => "兩支導軌外側",
        };
        let (kind, thickness) = match s.base.shoulder_kind {
            DatumKind::Rib => (format!("一體式凸邊 {} 道，寬 {} mm", s.guide_count(), s.base.shoulder_width), format!("底面至導軌安裝面 {} mm，含承靠邊總厚 {base} mm", plain(d.base_height, 4))),
            DatumKind::Pin => (format!("定位銷（PIN），每軌 2 支，共 {} 支", s.guide_count() * 2), format!("底板厚 {base} mm")),
        };
        rows.push(("導軌承靠邊", format!("{side}，{kind}，凸高 {rise} mm，{thickness}")));
        if let Some(span) = d.rail_rib {
            rows.push(("底板凸邊長度", rib_span_text(s.base.rib.mode, span)));
            if let Some(text) = rail_relief_text(s) {
                rows.push(("底板凸邊避讓", text));
            }
        } else if s.base.shoulder_kind == DatumKind::Pin {
            rows.push(("導軌定位銷", pin_spec(s.base.pin_diameter, s.base.pin_depth, s.base.pin_clearance, rise)));
            rows.extend(pin_offsets_text(s, d, false).into_iter().map(|text| ("導軌銷位置", text)));
        }
    }
    let contact = s.block_shoulder_height();
    if contact > 0.0 {
        let row = s.block_datum_rail();
        let rail = row.label_zh();
        let face = row.contact_side(s.carriage.shoulder_side).label_zh();
        let side = if s.carriage.shoulder_side == DatumSide::Inward { "內側" } else { "外側" };
        let kind = match s.carriage.shoulder_kind {
            DatumKind::Rib => format!("一體式凸邊，寬 {} mm", s.carriage.shoulder_width),
            DatumKind::Pin => format!("定位銷（PIN），每個滑塊 2 支，共 {} 支", s.guide.blocks * 2),
        };
        let drop = plain(d.block_datum_drop, 4);
        let spacer = plain((d.block_datum_drop - contact).max(0.0), 4);
        rows.push(("滑塊承靠邊", format!("從 +X 端看，僅{rail}一排 {} 個滑塊{side}（接觸滑塊{face}），{kind}，有效凸高 {contact} mm，墊塊厚 {spacer} mm，向下總凸高 {drop} mm，滑台板總厚 {carriage} mm", s.guide.blocks)));
        if let Some(span) = d.block_rib {
            rows.push(("滑台凸邊長度", rib_span_text(s.carriage.rib.mode, span)));
        } else if s.carriage.shoulder_kind == DatumKind::Pin {
            rows.push(("滑塊定位銷", pin_spec(s.carriage.pin_diameter, s.carriage.pin_depth, s.carriage.pin_clearance, d.block_datum_drop)));
            rows.extend(pin_offsets_text(s, d, true).into_iter().map(|text| ("滑塊銷位置", text)));
        }
    }
    rows
}

fn cover_count(c: &Cover, i: usize, count: u32) -> String {
    let (unit, input) = if c.steel(i) { ("節", c.sections_at(i)) } else { ("褶", c.folds_at(i)) };
    let mode = if input == 0 { "自動計算" } else { "手動輸入" };
    format!("{count} {unit}（{mode}）")
}

fn separate_cover_specs(c: &Cover) -> bool {
    if !c.enabled(0) || !c.enabled(1) { return false; }
    if c.mixed() { return true; }
    if c.steel(0) {
        c.sections_at(0) != c.sections_at(1)
            || c.thickness_at(0) != c.thickness_at(1)
            || c.overlap_at(0) != c.overlap_at(1)
            || c.section_clearance_at(0) != c.section_clearance_at(1)
            || c.scissors_at(0) != c.scissors_at(1)
            || (c.installed_kind(0) == CoverKind::Roof && c.rise_at(0) != c.rise_at(1))
    } else {
        let packed = |i| c.uses_packed_pitch(i).then(|| c.packed_pitch_at(i));
        c.pitch_at(0) != c.pitch_at(1) || c.folds_at(0) != c.folds_at(1) || packed(0) != packed(1)
            || c.skin_at(0) != c.skin_at(1) || c.depth_at(0) != c.depth_at(1)
    }
}

fn cover_detail(c: &Cover, i: usize) -> String {
    if c.installed_kind(i) == CoverKind::Bellows {
        let mut detail = format!("每褶最大展開節距 {} mm", c.pitch_at(i));
        if c.uses_packed_pitch(i) {
            detail += &format!("，每褶收合厚度 {} mm", c.packed_pitch_at(i));
        }
        let mode = if c.depth_at(i) == 0.0 { "自動計算" } else { "手動輸入" };
        detail += &format!("，膜厚 {} mm，褶深 {} mm（{mode}）", c.skin_at(i), c.resolved_depth(i));
        return detail;
    }
    let mut detail = format!("板厚 {} mm，搭接 {} mm", c.thickness_at(i), c.overlap_at(i));
    if c.installed_kind(i) == CoverKind::Roof {
        detail += &format!("，屋脊高 {} mm", c.rise_at(i));
    }
    detail += &format!("，節間間隙 {} mm（側邊水平、頂部垂直）", c.section_clearance_at(i));
    detail
}

pub(crate) fn shared_cover_detail(c: &Cover) -> Option<String> {
    if separate_cover_specs(c) { return None; }
    (0..2).find(|&i| c.enabled(i)).map(|i| cover_detail(c, i))
}

fn cover_mode(s: &AxisSpec, i: usize) -> &'static str {
    if s.cover.closed_at(i) > 0.0 { "手動輸入" } else { "自動計算" }
}

/// Use a shared specification only when the two installed covers agree.
pub(crate) fn cover_summary(s: &AxisSpec, d: &crate::layout::Dims) -> Option<[String; 3]> {
    let k = d.cover.as_ref()?;
    let primary = s.cover.installed_kind(if s.cover.enabled(0) { 0 } else { 1 });
    let mut kind = primary.label_zh().to_string();
    let lengths = if s.cover.enabled(0) && s.cover.enabled(1) {
        if !separate_cover_specs(&s.cover) && k.counts[0] == k.counts[1] && k.closed_lengths[0] == k.closed_lengths[1] && k.openings[0] == k.openings[1] && cover_mode(s, 0) == cover_mode(s, 1) {
            kind += &format!("，兩端各 {}", cover_count(&s.cover, 0, k.count));
            format!("單側收合 {} mm（{}），展開 {} mm", plain(k.closed, 2), cover_mode(s, 0), plain(k.open, 2))
        } else {
            if s.cover.mixed() {
                kind = format!("尾端{}，馬達端{}", primary.label_zh(), s.cover.installed_kind(1).label_zh());
            } else {
                kind += "，兩端分別設定";
            }
            format!("最大收合長 {} mm，最大所需展開 {} mm", plain(k.closed, 2), plain(k.open, 2))
        }
    } else {
        let (i, side) = if s.cover.enabled(0) { (0, "尾端") } else { (1, "馬達端") };
        kind += &format!("，僅安裝於{side}，{}", cover_count(&s.cover, i, k.counts[i]));
        format!("收合 {} mm（{}），所需展開 {} mm", plain(k.closed_lengths[i], 2), cover_mode(s, i), plain(k.openings[i], 2))
    };
    if s.cover.economy {
        kind += "，節省模式";
    }
    Some([kind, lengths, format!("最大外寬 {} mm，最大外高 {} mm", plain(k.width, 6), plain(k.height, 6))])
}

fn cover_dimension(input: f64, actual: f64) -> String {
    if input == 0.0 {
        format!("{} mm（自動計算）", plain(actual, 6))
    } else {
        format!("{actual} mm（手動輸入）")
    }
}

/// A and B are the two tabs on each connection, in the order used by the axis model.
pub(crate) const COVER_HOLE_IDS: [&str; 4] = ["A1", "A2", "B1", "B2"];

/// Keep the same hole IDs in the drawings summary and the machine-readable report.
pub(crate) fn cover_holes(k: &crate::layout::CoverDims, i: usize, compact: bool) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    let fixed = if k.extension[i] > 0.0 { "延伸支架" } else { "端板" };
    for (j, label, spacing, target) in [
        (0, ["尾端固定孔", "馬達端固定孔"][i], ["尾端固定孔距", "馬達端固定孔距"][i], fixed),
        (1, ["尾端隨動孔", "馬達端隨動孔"][i], ["尾端隨動孔距", "馬達端隨動孔距"][i], "滑台板"),
    ] {
        let holes = &k.mounts[i][j];
        let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
        for (id, hole) in COVER_HOLE_IDS.into_iter().zip(holes) {
            let Some(b) = hole else { continue };
            let mut text = format!("Ø{} mm 通孔配 M{}", plain(b.clearance, 3), b.diameter);
            if !compact {
                let depth = if b.through { "貫穿".into() } else { format!("底孔深 {} mm", plain(b.depth, 3)) };
                text += &format!(" 牙孔（{depth}），螺絲 M{}×{} mm", b.diameter, plain(b.length, 3));
            }
            if let Some((_, ids)) = groups.iter_mut().find(|(spec, _)| *spec == text) {
                ids.push(id);
            } else {
                groups.push((text, vec![id]));
            }
        }
        let count = holes.iter().flatten().count();
        let detail = match groups.as_slice() {
            [] => continue,
            [(spec, _)] => spec.clone(),
            _ => groups.iter().map(|(spec, ids)| format!("{} {spec}", ids.join("、"))).collect::<Vec<_>>().join("，"),
        };
        rows.push((label, format!("鎖入{target}，共 {count} 孔，{detail}")));
        if !compact && let [Some(a1), Some(a2), Some(b1), Some(b2)] = holes {
            let distance = |a: &crate::layout::CoverBolt, b: &crate::layout::CoverBolt| plain((b.at - a.at).norm(), 3);
            rows.push((spacing, format!(
                "孔口中心距，同片 A1–A2 {} mm、B1–B2 {} mm，跨片 A1–B1 {} mm、A2–B2 {} mm",
                distance(a1, a2), distance(b1, b2), distance(a1, b1), distance(a2, b2)
            )));
        }
    }
    rows
}

/// Report physical ends independently of the motor's left/right orientation.
pub(crate) fn cover_mounts(s: &AxisSpec, d: &crate::layout::Dims) -> Vec<(&'static str, String)> {
    let Some(k) = d.cover.as_ref() else { return Vec::new() };
    let separate = separate_cover_specs(&s.cover);
    let show_lengths = s.cover.economy || separate || !s.cover.enabled(0) || !s.cover.enabled(1) || s.cover.closed_at(0) != s.cover.closed_at(1);
    let mut rows = Vec::new();
    for (i, label, detail, shape, clearance, input) in [
        (0, "尾端護罩", "尾端護罩規格", "尾端護罩外形", "尾端護罩間隙", s.cover.extension_tail),
        (1, "馬達端護罩", "馬達端護罩規格", "馬達端護罩外形", "馬達端護罩間隙", s.cover.extension_motor),
    ] {
        let kind = s.cover.installed_kind(i);
        if kind == CoverKind::None {
            rows.push((label, "未安裝".into()));
            continue;
        }
        let width = cover_dimension(s.cover.width_at(i), k.widths[i]);
        let height = cover_dimension(s.cover.height_at(i), k.heights[i]);
        rows.push((shape, format!("外寬 {width}，外高 {height}")));
        let side = s.cover.side_clearance_at(i);
        let top = s.cover.top_clearance_at(i);
        let bottom = s.cover.bottom_clearance_at(i);
        rows.push((clearance, format!("側邊間隙要求左右各至少 {side} mm，上方間隙要求至少 {top} mm，底部間隙 {bottom} mm（裙邊下緣至底座頂面）")));
        if s.cover.steel(i) && s.cover.scissors_at(i) {
            let label = if i == 0 { "尾端剪刀機構" } else { "馬達端剪刀機構" };
            rows.push((label, format!("單支連桿兩端孔中心距 {} mm", plain(k.scissors_length[i], 4))));
        }
        rows.extend(cover_holes(k, i, false));
        if !show_lengths { continue; }
        let mount = if s.cover.economy {
            let mode = match input {
                None if k.extension[i] == 0.0 => "自動，無支架",
                None => "自動",
                Some(0.0) => "無支架",
                Some(_) => "手動",
            };
            format!("外移 {} mm（{mode}），底座內補回 {} mm", plain(k.extension[i], 2), plain(k.extra[i], 2))
        } else {
            format!("底座內預留 {} mm", plain(k.extra[i], 2))
        };
        let lengths = format!(
            "{}，收合 {} mm（{}），{mount}，所需展開 {} mm",
            cover_count(&s.cover, i, k.counts[i]), plain(k.closed_lengths[i], 2), cover_mode(s, i), plain(k.openings[i], 2)
        );
        if separate {
            rows.push((label, format!("{}，{lengths}", kind.label_zh())));
            rows.push((detail, cover_detail(&s.cover, i)));
        } else {
            rows.push((label, lengths));
        }
    }
    if !show_lengths { return rows; }
    let center = if d.travel_center == 0.0 {
        "與底座中心重合".into()
    } else {
        let side = if d.travel_center < 0.0 { "左" } else { "右" };
        format!("相對底座中心向{side}偏移 {} mm", plain(d.travel_center.abs(), 2))
    };
    rows.push(("可用行程中心", center));
    rows
}

/// Something that must not go beyond a limit.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Check {
    pub name: String,
    pub value: String,
    pub limit: String,
    /// How many times the limit is larger than the value; 0 if this says nothing.
    pub margin: f64,
    pub ok: bool,
}

/// A life in km; beyond a million its digits say nothing.
pub(crate) fn km(life: f64) -> String {
    if life > 1e6 { "> 1000000 km".into() } else { format!("{life:.0} km") }
}

/// All checks of the calculation, and the search for clashes if it has been done.
pub fn checks(m: &Model) -> Vec<Check> {
    let (s, c, d, k) = (&m.spec, &m.calc, &m.layout.dims, &m.layout.motor);
    let mut all = Vec::new();
    let mut add = |name: &str, value: String, limit: String, margin: f64, ok| all.push(Check { name: name.into(), value, limit, margin, ok });
    let nm = |v: f64| format!("{} N·m", plain(v, 3));
    let guess = if c.estimated { "（估計）" } else { "" };
    let short = c.torque_available / c.torque.max(1e-9);
    add("馬達瞬間扭矩", nm(c.torque), format!("{}{guess}，餘裕 ≥ {SAFETY} 倍", nm(c.torque_available)), short, short >= SAFETY);
    if !k.stepper() {
        let lasting = c.torque_lasting / c.torque_rms.max(1e-9);
        add("馬達均方根扭矩", nm(c.torque_rms), format!("{}，餘裕 ≥ {SAFETY} 倍", nm(c.torque_lasting)), lasting, lasting >= SAFETY);
        let ratio = c.inertia_ratio();
        add("負載慣量比", format!("{} 倍", plain(ratio, 2)), format!("≤ {INERTIA_RATIO} 倍"), INERTIA_RATIO / ratio, ratio <= INERTIA_RATIO);
    }
    add("馬達轉速", format!("{:.0} rpm", c.motor_rpm), format!("≤ {:.0} rpm", k.max_rpm), k.max_rpm / c.motor_rpm, c.motor_rpm <= k.max_rpm);
    let force = |v: f64| format!("{v:.1} N");
    let most = |v: f64| format!("≤ {v:.0} N");
    if s.drive.kind == DriveKind::Screw {
        add("螺桿臨界轉速", format!("{:.0} rpm", c.driven_rpm), format!("≤ {:.0} rpm", c.critical_rpm), c.critical_rpm / c.driven_rpm, c.driven_rpm <= c.critical_rpm);
        add("螺桿挫曲", force(c.force), most(c.buckling), c.buckling / c.force, c.force <= c.buckling);
        if let Some((u, _)) = s.drive.units() {
            add("支撐座軸向負荷", force(c.force), format!("{}（{}）", most(u.load), u.name), u.load / c.force, c.force <= u.load);
            add("支撐座轉速", format!("{:.0} rpm", c.driven_rpm), format!("≤ {:.0} rpm", u.rpm), u.rpm / c.driven_rpm, c.driven_rpm <= u.rpm);
        }
        if c.ball_rpm > 0.0 {
            add("滾珠螺桿轉速上限", format!("{:.0} rpm", c.driven_rpm), format!("≤ {:.0} rpm", c.ball_rpm), c.ball_rpm / c.driven_rpm, c.driven_rpm <= c.ball_rpm);
            add("滾珠螺桿壽命", km(c.screw_life), format!("≥ {LIFE:.0} km"), c.screw_life / LIFE, c.screw_life >= LIFE);
        } else {
            let p = c.thread_pressure;
            add("螺帽牙面壓力", format!("{} N/mm²", plain(p, 2)), format!("≤ {THREAD_PRESSURE} N/mm²"), THREAD_PRESSURE / p, p <= THREAD_PRESSURE);
        }
    } else if d.rack.is_some() {
        for (most_force, name) in c.rack_limits.into_iter().zip(RACK_LIMITS) {
            add(name, force(c.force), most(most_force), most_force / c.force, c.force <= most_force);
        }
    } else {
        add("主皮帶拉力", force(c.force), most(c.belt_pull), c.belt_pull / c.force, c.force <= c.belt_pull);
    }
    if c.offset_pull > 0.0 {
        add("偏置皮帶拉力", force(c.offset_force), most(c.offset_pull), c.offset_pull / c.offset_force, c.offset_force <= c.offset_pull);
    }
    let [z, least] = c.pulley_teeth;
    if z > 0 {
        add("最小帶輪齒數", format!("{z} 齒"), format!("≥ {least} 齒"), z as f64 / least as f64, z >= least);
    }
    if d.coupler[2] > 0.0 {
        let t = coupler_torque(s, k, c);
        add("聯軸器扭矩", nm(t), format!("≤ {}", nm(d.coupler[2])), d.coupler[2] / t, t <= d.coupler[2]);
    }
    if c.block_load > 0.0 {
        let life = if s.low_load() { "滑塊壽命（滾轉另計）" } else { "滑塊壽命" };
        add(life, km(c.block_life), format!("≥ {LIFE:.0} km"), c.block_life / LIFE, c.block_life >= LIFE);
    }
    if c.deflection > 0.0 {
        add("光軸下垂", format!("{} mm", plain(c.deflection, 3)), format!("≤ {BENDING} mm"), BENDING / c.deflection, c.deflection <= BENDING);
    }
    if c.stop_way > 0.0 {
        let most = s.stops.most();
        add("擋塊壓縮量", format!("{} %", plain(100.0 * c.stop_strain, 2)), format!("≤ {} %", plain(100.0 * most, 0)), most / c.stop_strain, c.stop_strain <= most);
    }
    if s.load.mounting == Mounting::Vertical {
        let (how, ok) = holding(s, k);
        add("斷電防墜", how.into(), "自鎖螺桿或煞車".into(), 0.0, ok);
    }
    if let Some(all) = m.known_clashes() {
        add("零件干涉", format!("{} 處", all.len()), "0 處".into(), 0.0, all.is_empty());
    }
    all.extend(c.engineering.checks());
    all
}

pub(crate) type Rows = Vec<Vec<(String, Tone)>>;

/// Quantity, formula, the formula with its numbers, and the result.
pub(crate) fn row(name: &str, formula: &str, numbers: String, result: String) -> Vec<(String, Tone)> {
    vec![(name.into(), Tone::Plain), (formula.into(), Tone::Plain), (numbers, Tone::Plain), (result, Tone::Strong)]
}

pub(crate) fn formulas(rows: Rows) -> Block {
    Block::Table { widths: vec![22, 30, 32, 16], head: ["項目", "公式", "代入", "結果"].map(String::from).into(), rows }
}

pub(crate) fn pairs(list: Vec<(&str, String)>) -> Block {
    // two pairs in a line
    let cells: Vec<[(String, Tone); 2]> = list.into_iter().map(|(a, b)| [(a.to_string(), Tone::Plain), (b, Tone::Strong)]).collect();
    let rows = cells
        .chunks(2)
        .map(|c| {
            let mut line = c.concat();
            line.resize(4, (String::new(), Tone::Plain));
            line
        })
        .collect();
    Block::Table { widths: vec![18, 32, 18, 32], head: vec![], rows }
}

fn source(m: MotorSeries) -> &'static str {
    match m {
        MotorSeries::MotionKing => "MotionKing 型錄 MK1301 Rev.05（17H2A、23H2A）與 34H2A 資料表",
        MotorSeries::StepperOnline => "StepperOnline 圖面 A0842",
        MotorSeries::Leadshine => "Leadshine CS 系列閉迴路步進型錄",
        MotorSeries::Delta => "台達 ASDA-A2R 系列型錄（ECMA 馬達）",
        MotorSeries::Yaskawa => "安川 Σ-7 旋轉型伺服馬達產品手冊（SGM7J）",
    }
}

/// Sentence and table with all checks. `hint`: where more is said about those that failed.
pub(crate) fn summary(all: &[Check], hint: &str) -> [Block; 2] {
    let bad = all.iter().filter(|c| !c.ok).count();
    let text = if bad == 0 { format!("{} 項檢核全部通過。", all.len()) } else { format!("{} 項檢核中有 {bad} 項不通過{hint}。", all.len()) };
    let rows = all.iter().map(|c| {
        let margin = if c.margin > 0.0 && c.margin < 1000.0 { format!("{} 倍", plain(c.margin, 2)) } else if c.margin > 0.0 { "> 1000 倍".into() } else { "—".into() };
        let verdict = if c.ok { ("通過".to_string(), Tone::Good) } else { ("不通過".to_string(), Tone::Bad) };
        vec![(c.name.to_string(), Tone::Plain), (c.value.clone(), Tone::Strong), (c.limit.clone(), Tone::Plain), (margin, Tone::Plain), verdict]
    });
    [Block::Text(text), Block::Table { widths: vec![20, 20, 32, 14, 14], head: ["檢核項目", "計算值", "容許值", "餘裕", "判定"].map(String::from).into(), rows: rows.collect() }]
}

/// Rack and pinion in words.
fn rack_text(s: &AxisSpec, d: &crate::layout::Dims) -> String {
    let Some(r) = &d.rack else { return String::new() };
    let hard = if s.drive.pinion_hard { "（齒面淬硬）" } else { "" };
    format!("齒條 {}，共 {} mm；小齒輪 {}{hard}，模數 {}，{} 齒{}", r.bars.join(" + "), plain(r.length, 2), r.pinion, r.module, r.teeth, if r.helix > 0.0 { format!("，{}，螺旋角 {}°", r.tooth.label_zh(), plain(r.helix, 2)) } else { String::new() })
}

/// The document as a list of blocks. `picture`: PNG file and its size.
pub fn blocks(m: &Model, picture: Option<(Vec<u8>, (usize, usize))>) -> Vec<Block> {
    axis_blocks(m, picture, true)
}

/// `alone`: the axis is a machine of its own, not a part of a table.
pub(crate) fn axis_blocks(m: &Model, picture: Option<(Vec<u8>, (usize, usize))>, alone: bool) -> Vec<Block> {
    let (s, c, d, k) = (&m.spec, &m.calc, &m.layout.dims, &m.layout.motor);
    let p = plain;
    let screw_model = (s.drive.kind == DriveKind::Screw).then(|| screw(s.drive.screw));
    let main = belt(s.drive.belt);
    let direct = s.motor.coupling == Coupling::Direct;
    let vertical = s.load.mounting == Mounting::Vertical;
    let mut out = vec![Block::Title("單軸致動器 設計計算書".into())];
    let blank = |t: &str| vec![(t.to_string(), Tone::Plain), (String::new(), Tone::Plain)];
    out.push(Block::Table { widths: vec![10, 23, 10, 23, 10, 24], head: vec![], rows: vec![[blank("設計"), blank("審核"), blank("日期")].concat()] });
    if let Some((png, size)) = picture {
        out.push(Block::Picture(png, size));
    }

    // the result comes first
    out.push(Block::Heading("1. 檢核總表".into()));
    out.extend(summary(&checks(m), "，見下表與第 11 節"));
    if alone {
        out.extend(crate::capacity::capacity_blocks(m.capacity.get_or_init(|| crate::capacity::of_axis(m))));
    }
    out.push(Block::Heading("2. 設計條件".into()));
    out.push(pairs(vec![
        ("行程輸入", format!("{} {} mm", s.travel_mode.label_zh(), p(s.travel, 2))),
        ("安裝方向", s.load.mounting.label_zh().into()),
        ("單端預留", format!("{} mm（不含護罩）", p(s.room(), 2))),
        ("護罩預留", format!("底座內兩端合計 {} mm", p(d.cover_extra, 2))),
        ("負載質量", format!("{} kg", p(s.load.mass, 2))),
        ("加工推力 Fe", format!("{} N", p(c.force_work, 1))),
        ("護罩阻力 Fc", format!("{} N", p(c.force_cover, 2))),
        ("最高速度 v", format!("{} mm/s", p(s.load.speed, 1))),
        ("加速度 a", format!("{} mm/s²", p(s.load.acceleration, 1))),
    ]));
    let usable = p(d.usable_travel, 2);
    let mechanical = p(d.mechanical_travel, 2);
    out.push(formulas(vec![
        row("機械行程", "兩端板內距 − 滑台長度", format!("{} mm − {} mm", p(d.base_length, 2), p(d.carriage[0], 2)), format!("{mechanical} mm")),
        row("可用行程 S", "機械行程 − 2 × 單端預留 − 護罩預留", format!("{mechanical} mm − 2 × {} mm − {} mm", p(s.room(), 2), p(d.cover_extra, 2)), format!("{usable} mm")),
    ]));

    out.push(Block::Heading("3. 機構規格".into()));
    let guide = format!("{} × {} 支，每軌 {} 個滑塊", s.guide.label_zh(), s.guide_count(), s.guide.blocks);
    let drive = match &screw_model {
        Some(k) => format!("{}（{}），導程 {} mm", k.name, k.code, p(k.lead, 2)),
        None if d.rack.is_some() => rack_text(s, d),
        None => format!("{}，帶輪 {} 齒，皮帶{}", main.name, d.pulley_teeth, s.drive.belt_plane.label_zh()),
    };
    let ends = match (s.drive.units(), &screw_model) {
        (Some((a, b)), _) => format!("固定側 {}，支撐側 {}", a.name, b.name),
        (None, Some(k)) => format!("端板內裝 {} 軸承", k.bearing.name),
        _ => "—".into(),
    };
    let [base_stock, carriage_stock] = plate_sizes(s, d);
    let mut list = vec![
        ("底座材料", base_text(s, d)),
        ("滑台／其他板件", format!("{}／{}", s.carriage.material.label_zh(), s.plates.label_zh())),
        ("底座", format!("{} {} × {} × {base_stock} mm", s.base.kind.label_zh(), p(d.base_length, 1), p(d.base_width, 1))),
        ("滑台", format!("{} × {} × {carriage_stock} mm", p(d.carriage[0], 1), p(d.carriage[1], 1))),
        ("導軌", guide),
        ("傳動", drive),
        ("螺桿兩端", ends),
        ("馬達", format!("{} {}（{}）{}", if k.stepper() { "步進" } else { "伺服" }, k.name, k.frame, if s.motor.brake && !k.stepper() { "，附煞車" } else { "" })),
        ("馬達連接", if direct { if d.coupler[0] > 0.0 { format!("直結，{}聯軸器 Ø{} × {} mm", s.motor.coupler.kind.label_zh(), p(d.coupler[0], 1), p(d.coupler[1], 1)) } else if d.rack.is_some() { "直結，小齒輪裝在馬達軸，跟著滑台移動".into() } else { "直結，帶輪裝在馬達軸".into() } } else { format!("{} {} 齒 → {} 齒，軸距 {} mm", s.motor.coupling.label_zh(), d.offset_teeth[0], d.offset_teeth[1], p(d.offset_distance, 2)) }),
        (if k.stepper() { "保持扭矩" } else { "額定／峰值扭矩" }, if k.stepper() { format!("{} N·m", p(k.torque, 3)) } else { format!("{}／{} N·m", p(k.torque, 3), p(k.peak, 3)) }),
        ("馬達電流", format!("{} A", p(k.current, 2))),
    ];
    list.extend(shoulder_rows(s, d));
    if s.low_load() {
        let placement = if s.split_guide() {
            format!("分置兩側，螺桿偏{} {} mm", if d.screw_y < 0.0 { "前" } else { "後" }, p(d.screw_y.abs(), 2))
        } else {
            "螺桿置中".into()
        };
        list.push(("低負載模式", format!("單軌配單螺桿（{placement}），軌心至螺桿中心 {} mm", p(d.spacing, 2))));
    }
    if d.coupler[0] > 0.0 {
        list.push(("馬達座", s.motor.mount.label_zh().into()));
        if let Some(b) = d.bracket {
            list.push(("馬達座尺寸", b.description()));
        }
        list.push(("馬達座鎖固螺絲", format!("M5×{} mm（4 顆）", p(d.mount_bolt, 1))));
    }
    if d.belt_length > 0.0 {
        list.push(("主皮帶節線長", format!("{} mm", p(d.belt_length, 1))));
    }
    if let Some([kind, lengths, envelope]) = cover_summary(s, d) {
        list.push(("伸縮護罩", kind));
        if let Some(detail) = shared_cover_detail(&s.cover) {
            list.push(("護罩規格", detail));
        }
        list.extend([("護罩長度", lengths), ("護罩外形", envelope)]);
        list.extend(cover_mounts(s, d));
    }
    list.push(("總重（不含負載）", format!("{} kg", p(m.mass(), 2))));
    out.push(pairs(list));

    out.push(Block::Heading("4. 速度與時間".into()));
    let mut rows: Rows = Vec::new();
    let i = p(d.ratio, 4);
    match &screw_model {
        Some(k) => rows.push(row("馬達每轉移動 L", "L = Ph / i", format!("{} mm / {i}", p(k.lead, 3)), format!("{} mm", p(c.per_turn, 4)))),
        None if d.rack.is_some() => {
            let r = d.rack.as_ref().expect("checked");
            rows.push(row("馬達每轉移動 L", if r.helix > 0.0 { "L = π · m · z / (cos β · i)" } else { "L = π · m · z / i" }, if r.helix > 0.0 { format!("π × {} mm × {} 齒 / (cos {}° × {i})", r.module, r.teeth, p(r.helix, 2)) } else { format!("π × {} mm × {} 齒 / {i}", r.module, r.teeth) }, format!("{} mm", p(c.per_turn, 4))));
        }
        None => rows.push(row("馬達每轉移動 L", "L = z · p / i", format!("{} 齒 × {} mm / {i}", d.pulley_teeth, p(main.pitch, 2)), format!("{} mm", p(c.per_turn, 4)))),
    }
    rows.push(row("馬達轉速 n", "n = 60 · v / L", format!("60 s/min × {} mm/s / {} mm", p(s.load.speed, 1), p(c.per_turn, 4)), format!("{:.1} rpm", c.motor_rpm)));
    rows.push(row("從動軸轉速 n2", "n2 = n / i", format!("{:.1} rpm / {i}", c.motor_rpm), format!("{:.1} rpm", c.driven_rpm)));
    if c.steps_per_mm > 0.0 {
        rows.push(row("每 mm 脈波數", "200 × 16 / L", format!("3200 脈波 / {} mm", p(c.per_turn, 4)), format!("{} 脈波/mm", p(c.steps_per_mm, 3))));
    }
    // a short way ends before the full speed is reached
    let short = c.steady_time == 0.0 && s.load.speed * s.load.speed / s.load.acceleration > d.usable_travel;
    let ramp = if short { ("ta = √(S / a)", format!("√({usable} mm / ({} mm/s²))", p(s.load.acceleration, 1))) } else { ("ta = v / a", format!("{} mm/s / ({} mm/s²)", p(s.load.speed, 1), p(s.load.acceleration, 1))) };
    rows.push(row("加速時間 ta", ramp.0, ramp.1, format!("{} s", p(c.ramp_time, 3))));
    rows.push(row("等速時間 tc", "tc = S / v − v / a（不小於 0）", format!("{usable} mm / ({0} mm/s) − {0} mm/s / ({1} mm/s²)", p(s.load.speed, 1), p(s.load.acceleration, 1)), format!("{} s", p(c.steady_time, 3))));
    rows.push(row("單程時間 T", "T = 2 · ta + tc", format!("2 × {} s + {} s", p(c.ramp_time, 3), p(c.steady_time, 3)), format!("{} s", p(c.travel_time, 3))));
    out.push(formulas(rows));

    out.push(Block::Heading("5. 推力".into()));
    let mass = p(c.moving_mass, 3);
    let seals = s.block_count() as f64;
    let mut rows: Rows = vec![
        row("移動質量 M", "M = 滑台組件 + 負載", format!("{} kg + {} kg", p(c.own_mass, 3), p(s.load.mass, 2)), format!("{mass} kg")),
        row("加速力 Fa", "Fa = M · a", format!("{mass} kg × {} m/s²", p(1e-3 * s.load.acceleration, 4)), format!("{:.2} N", c.force_inertia)),
    ];
    rows.push(if vertical {
        row("摩擦力 Ff", "Ff = 滑塊數 · fs", format!("{seals} 個 × {SEAL} N"), format!("{:.2} N", c.force_friction))
    } else {
        row("摩擦力 Ff", "Ff = μ · M · g + 滑塊數 · fs", format!("{FRICTION} × {mass} kg × {G} m/s² + {seals} 個 × {SEAL} N"), format!("{:.2} N", c.force_friction))
    });
    if vertical {
        rows.push(row("重力 Fg", "Fg = M · g", format!("{mass} kg × {G} m/s²"), format!("{:.2} N", c.force_weight)));
    }
    rows.push(row("加速時總推力 F", "F = Fa + Ff + Fg + Fe + Fc", format!("{:.2} N + {:.2} N + {:.2} N + {:.2} N + {:.2} N", c.force_inertia, c.force_friction, c.force_weight, c.force_work, c.force_cover), format!("{:.2} N", c.force)));
    let twin = c.twin_mass > 0.0;
    let both = p(c.moving_mass + c.twin_mass, 3);
    if twin {
        let m2 = p(c.twin_mass, 3);
        rows.push(row(
            "馬達總推力 FΣ",
            "FΣ = F + M2 · a + μ · M2 · g + 滑塊數 · fs + Fc",
            format!("{:.2} N + {m2} kg × {} m/s² + {FRICTION} × {m2} kg × {G} m/s² + {seals} 個 × {SEAL} N + {:.2} N（M2 是另一支 X 軸推動的質量）", c.force, p(1e-3 * s.load.acceleration, 4), c.force_cover),
            format!("{:.2} N", c.motor_force),
        ));
        rows.push(row("其中加速力 FΣa", "FΣa = (M + M2) · a", format!("{both} kg × {} m/s²", p(1e-3 * s.load.acceleration, 4)), format!("{:.2} N", c.motor_inertia_force)));
    }
    out.push(formulas(rows));

    out.push(Block::Heading("6. 慣量（換算到馬達軸）".into()));
    let moving = if twin { "Jm = (M + M2) · (L / 2π)²" } else { "Jm = M · (L / 2π)²" };
    let mut rows: Rows = vec![
        row("移動質量慣量 Jm", moving, format!("{both} kg × ({} mm / 2π)²", p(c.per_turn, 4)), format!("{} kg·cm²", p(c.inertia_moving, 4))),
        row("旋轉零件慣量 Jr", "Jr = Σ J · (n零件 / n)²", "由各零件的實體積分".into(), format!("{} kg·cm²", p(c.inertia_turning, 4))),
        row("馬達轉子慣量 J0", "型錄值", k.name.into(), format!("{} kg·cm²", p(c.inertia_rotor, 4))),
    ];
    rows.push(row("負載慣量比", "(Jm + Jr) / J0", format!("({} + {}) kg·cm² / {} kg·cm²", p(c.inertia_moving, 4), p(c.inertia_turning, 4), p(c.inertia_rotor, 4)), format!("{} 倍", p(c.inertia_ratio(), 2))));
    out.push(formulas(rows));

    out.push(Block::Heading("7. 馬達扭矩".into()));
    let (l, eta) = (p(1e-3 * c.per_turn, 6), p(c.efficiency, 3));
    let steady = c.motor_force - c.motor_inertia_force;
    let mut rows: Rows = vec![
        row("等速扭矩 Tc", if twin { "Tc = (FΣ − FΣa) · L / (2π · η)" } else { "Tc = (F − Fa) · L / (2π · η)" }, format!("{steady:.2} N × {l} m / (2π × {eta})"), format!("{} N·m", p(c.torque_steady, 4))),
        row("角加速度 α", "α = 2π · a / L", format!("2π × {} mm/s² / {} mm", p(s.load.acceleration, 1), p(c.per_turn, 4)), format!("{:.1} rad/s²", c.alpha)),
        row(
            "加速扭矩 Ta",
            if twin { "Ta = Tc + FΣa · L / (2π · η) + (J0 + Jr) · α" } else { "Ta = Tc + Fa · L / (2π · η) + (J0 + Jr) · α" },
            format!("{} N·m + {:.2} N × {l} m / (2π × {eta}) + ({} + {})×10⁻⁴ kg·m² × {:.1} rad/s²", p(c.torque_steady, 4), c.motor_inertia_force, p(c.inertia_rotor, 4), p(c.inertia_turning, 4), c.alpha),
            format!("{} N·m", p(c.torque, 4)),
        ),
        row("減速扭矩 Td", "Td = 2 · Tc − Ta", format!("2 × {} N·m − {} N·m", p(c.torque_steady, 4), p(c.torque, 4)), format!("{} N·m", p(c.torque_braking, 4))),
        row(
            "均方根扭矩 Trms",
            "√((Ta²·ta + Tc²·tc + Td²·ta) / T)",
            "來回連續運轉、中間不停頓".into(),
            format!("{} N·m", p(c.torque_rms, 4)),
        ),
    ];
    if k.stepper() {
        let how = if c.estimated { format!("0.7 · T保持 · (1 − 0.6 · n / {:.0} rpm)", k.rpm) } else { "型錄轉速－扭矩曲線".into() };
        rows.push(row("該轉速可用扭矩", &how, format!("T保持 = {} N·m，n = {:.0} rpm", p(k.torque, 3), c.motor_rpm), format!("{} N·m", p(c.torque_available, 3))));
    } else {
        rows.push(row("該轉速峰值扭矩", "型錄轉速－扭矩曲線", format!("n = {:.0} rpm", c.motor_rpm), format!("{} N·m", p(c.torque_available, 3))));
        rows.push(row("該轉速連續扭矩", "額定值；超過額定轉速按等功率下降", format!("n = {:.0} rpm，額定 {:.0} rpm", c.motor_rpm, k.rpm), format!("{} N·m", p(c.torque_lasting, 3))));
    }
    rows.push(row("扭矩餘裕", if k.stepper() { "可用扭矩 / Ta" } else { "min(峰值 / Ta，連續 / Trms)" }, if k.stepper() { format!("{} N·m / {} N·m", p(c.torque_available, 3), p(c.torque, 4)) } else { format!("{} N·m / {} N·m，{} N·m / {} N·m", p(c.torque_available, 3), p(c.torque, 4), p(c.torque_lasting, 3), p(c.torque_rms, 4)) }, format!("{} 倍", p(c.safety(), 2))));
    out.push(formulas(rows));

    out.push(Block::Heading("8. 傳動件".into()));
    let mut rows: Rows = Vec::new();
    let free = p(d.free_length, 1);
    if let Some(k) = &screw_model {
        rows.push(row("螺桿容許轉速 nc", "nc = 15.1×10⁷ · d1 / Lf²（已含安全係數 0.8）", format!("15.1×10⁷ mm·rpm × {} mm / ({free} mm)²", p(k.root, 3)), format!("{:.0} rpm", c.critical_rpm)));
        rows.push(row("螺桿容許推力 Pk", "Pk = 0.5 · 2 · π² · E · I / Lf²，I = π · d1⁴ / 64", format!("E = {E_STEEL:.0} N/mm²，d1 = {} mm，Lf = {free} mm", p(k.root, 3)), format!("{:.0} N", c.buckling)));
        if k.ball {
            rows.push(row("滾珠螺桿轉速上限", "d · n ≤ 50000（滾製螺桿）", format!("50000 mm·rpm / {} mm", p(k.d, 1)), format!("{:.0} rpm", c.ball_rpm)));
            rows.push(row("滾珠螺桿壽命 Ls", "Ls = Ph · (Ca / (fw · F))³ · 10⁶ 轉", format!("{} mm × ({:.0} N / ({SHOCK} × {:.1} N))³ × 10⁶", p(k.lead, 1), k.rating, c.force), km(c.screw_life)));
        } else {
            rows.push(row("螺帽牙面壓力 p", "p = F / At，At = 螺紋接觸面積", format!("{:.1} N / {:.0} mm²", c.force, k.rating / crate::catalog::THREAD_PRESSURE), format!("{} N/mm²", p(c.thread_pressure, 2))));
        }
    } else if let Some(r) = &d.rack {
        let k = crate::catalog::rack_of(&s.drive);
        let limits = c.rack_limits.map(|v| format!("{v:.0} N"));
        let kind = if s.drive.pinion_hard { "齒面淬硬" } else { "未淬硬" };
        rows.push(row("齒輪切線力 Ft", "= F", format!("{} M{} {} 齒，節圓半徑 r = {} mm", r.pinion, r.module, r.teeth, p(r.radius, 3)), format!("{:.1} N", c.force)));
        rows.push(row("齒條齒根彎曲容許力", if k.custom { "估計：同模數直齒型錄值 × 0.98" } else { "型錄值" }, format!("{}，S45C", k.name), limits[0].clone()));
        rows.push(row("齒條齒面容許力", "型錄值 × z / 30（型錄以 30 齒小齒輪計）", format!("{} N × {} / 30", k.surface, r.teeth), limits[1].clone()));
        if let Some(q) = crate::catalog::pinions_of(&s.drive).1.iter().find(|q| q.teeth == r.teeth) {
            let from = if k.custom { "估計容許扭矩" } else { "型錄容許扭矩" };
            let surface = if s.drive.pinion_hard { q.hard } else { q.surface };
            let mate = if q.mate == 30 { "型錄以配 30 齒齒輪計" } else { "型錄以配同齒數齒輪計" };
            rows.push(row("小齒輪齒根彎曲容許力", &format!("{from} / r"), format!("1000 mm/m × {} N·m / {} mm", p(q.bending, 2), p(r.radius, 3)), limits[2].clone()));
            rows.push(row("小齒輪齒面容許力", &format!("{from} × (1 + z / z2) / r（{mate}，換算成配齒條）"), format!("1000 mm/m × {} N·m × (1 + {} / {}) / {} mm，{kind}", p(surface, 2), q.teeth, q.mate, p(r.radius, 3)), limits[3].clone()));
        }
        rows.push(row("馬達軸端的徑向負荷", if r.helix > 0.0 { "F / cos αt，tan αt = tan 20° / cos β" } else { "F / cos 20°" }, format!("{:.1} N / cos {}°；請對照馬達型錄的容許徑向負荷", c.force, p(r.pressure.to_degrees(), 2)), format!("{:.1} N", c.shaft_load)));
        if c.shaft_push > 0.0 {
            rows.push(row("馬達軸的軸向負荷", "F · tan β", format!("{:.1} N × tan {}°；請對照馬達型錄的容許軸向負荷", c.force, p(r.helix, 2)), format!("{:.1} N", c.shaft_push)));
        } else if r.helix > 0.0 {
            rows.push(row("馬達軸的軸向負荷", "兩半齒的軸向力互相抵消", "馬達軸要能前後微調，讓兩半齒平均受力".into(), "0 N".into()));
        }
        rows.push(row("齒條與小齒輪的背隙", if k.custom { "同模數直齒的型錄值，實際以訂製規格為準" } else { "型錄標示值；裝配時以馬達板的長孔調整" }, if k.custom { "訂製".into() } else { k.name.into() }, format!("{} ~ {} mm", k.backlash[0], k.backlash[1])));
    } else {
        rows.push(row("主皮帶拉力", "= F", format!("容許 {:.0} N（{}）", c.belt_pull, main.name), format!("{:.1} N", c.force)));
    }
    if !direct {
        let gears = s.motor.coupling == Coupling::Gear;
        let z = d.offset_teeth[0];
        let r = if gears { 0.5 * d.module * z as f64 } else { parts::pulley_radii(&belt(k.belt), z)[0] };
        rows.push(row(if gears { "齒輪切線力" } else { "偏置皮帶拉力" }, "Ft = Ta / r1", format!("1000 mm/m × {} N·m / {} mm", p(c.torque, 4), p(r, 3)), format!("{:.1} N", c.offset_force)));
    }
    if d.coupler[2] > 0.0 {
        let most = if k.stepper() { "保持扭矩" } else { "額定扭矩與峰值一半取大者" };
        rows.push(row("聯軸器負荷", most, format!("額定 {} N·m", p(d.coupler[2], 2)), format!("{} N·m", p(coupler_torque(s, k, c), 3))));
    }
    if c.stop_way > 0.0 {
        let [size, long, area] = d.stop;
        let shape = size / (4.0 * long);
        let e = crate::calc::stop_modulus(s.stops.kind, shape);
        let count = (c.stop_stiffness * long / (e * area)).round();
        rows.push(row("撞上擋塊的等效質量", "m = M + ΣJ / (Lx / 2π)²", "直線移動加上馬達、螺桿或帶輪的轉動慣量".into(), format!("{} kg", p(c.stop_mass, 2))));
        rows.push(row("一端擋塊的剛性 k", "k = E · n · A / t", format!("E = {} N/mm²（形狀係數 {}），n = {count} 顆，A = {} mm²，t = {} mm", p(e, 0), p(shape, 2), p(area, 0), p(long, 1)), format!("{:.0} N/mm", c.stop_stiffness)));
        rows.push(row("擋塊壓縮量 x", "½ · m · v² = ½ · k · x²", format!("以工作速度 {} mm/s 撞上，馬達已斷電", p(s.load.speed, 1)), format!("{} mm（{} %）", p(c.stop_way, 3), p(100.0 * c.stop_strain, 2))));
        rows.push(row("最大衝擊力", "F = k · x", format!("{:.0} N/mm × {} mm", c.stop_stiffness, p(c.stop_way, 3)), format!("{:.0} N", c.stop_force)));
    }
    out.push(formulas(rows));

    out.push(Block::Heading("9. 導軌".into()));
    if c.block_load > 0.0 {
        let rating = rating(s);
        let first = row("單一滑塊負荷 P", "P = fw · max(滑塊橫向與法向負荷絕對值之和 + 局部力矩與傳動分量)",
            format!("{SHOCK} × {:.3} N，含齒條分量 {:.2} N", c.block_load / SHOCK, c.rack_tilt), format!("{:.1} N", c.block_load));
        let mut rows: Rows = vec![
            first,
            row("額定壽命 Lh", "Lh = 50 · (C / P)³", format!("50 km × ({:.0} N / {:.1} N)³", 1e3 * rating, c.block_load), km(c.block_life)),
        ];
        if c.deflection > 0.0 {
            let dia = s.guide.shaft_diameter;
            let press = c.engineering.worst_rail(s);
            rows.push(row("光軸中央下垂 δ", "δ = Wmax · Lf³ / (48 · E · I)，I = π · D⁴ / 64", format!("單軌最大合計 Wmax = {press:.1} N，D = {dia} mm，Lf = {free} mm"), format!("{} mm", p(c.deflection, 4))));
        }
        out.push(formulas(rows));
        let note = if s.low_load() {
            "單軌可能產生滾轉力矩。另以每顆滑塊的容許力矩檢核，未折算為壽命負荷。單支圓軸仍需獨立防轉。"
        } else {
            "滑台視為剛體。假設滑塊剛性相同，依各滑塊與中心距離分配偏心力矩，取每顆最不利負荷。"
        };
        out.push(Block::Text(note.into()));
    } else {
        out.push(Block::Text("依目前的重心與作用力，滑塊等效負荷為零，未推估壽命。".into()));
    }
    out.push(pairs(crate::engineering::summary(m)));
    out.push(Block::Table {
        widths: vec![16, 28, 28, 28],
        head: ["此軸滑塊", "X (mm)", "Y (mm)", "峰值負荷 (N)"].map(String::from).into(),
        rows: c.engineering.blocks.iter().enumerate().map(|(i, b)| {
            vec![(format!("{}", i+1), Tone::Plain), (p(b.x_mm, 3), Tone::Plain),
                (p(b.y_mm, 3), Tone::Plain), (p(b.equivalent_n, 3), Tone::Strong)]
        }).collect(),
    });
    if !alone { out.push(Block::Text("各軸局部值僅供對照。裝配後的滑塊壽命請參照整機檢核。".into())); }

    out.push(Block::Heading("10. 可用推力與變形".into()));
    let extra = steady - (c.force - c.force_inertia);
    let torque = if k.stepper() { c.torque_available } else { c.torque_available.min(c.torque_lasting) };
    let mut rows: Rows = vec![
        row(
            "馬達可推的力 Fm",
            if twin { "Fm = T · 2π · η / (1.5 · L) − 另一支 X 軸等速所需的力" } else { "Fm = T · 2π · η / (1.5 · L)" },
            format!("{} N·m × 2π × {eta} / (1.5 × {l} m){}", p(torque, 3), if twin { format!(" − {extra:.1} N") } else { String::new() }),
            format!("{:.0} N", c.thrust_motor),
        ),
        row("傳動件容許的力 Fd", "各傳動件容許值中最小的", c.thrust_part.into(), format!("{:.0} N", c.thrust_drive)),
        row("等速時可用於加工的推力", "min(Fm, Fd) − Ff − Fg − Fc", format!("{:.1} N − {:.1} N − {:.1} N − {:.1} N", c.thrust_motor.min(c.thrust_drive), c.force_friction, c.force_weight, c.force_cover), format!("{:.0} N", c.thrust_free)),
    ];
    if let Some(k) = &screw_model {
        rows.push(row("螺桿伸縮量 δs", "δs = F · Lf / (E · A)，A = π · d1² / 4", format!("{:.1} N × {free} mm / ({E_STEEL:.0} N/mm² × π × ({} mm)² / 4)", c.force, p(k.root, 3)), format!("{} mm", p(c.screw_stretch, 4))));
        rows.push(row("螺桿扭轉造成的落後 δt", "δt = (F · Ph / (2π · η)) · Lf / (G · Ip) · Ph / 2π", format!("G = {:.0} N/mm²，Ip = π · d1⁴ / 32", crate::calc::G_STEEL), format!("{} mm", p(c.screw_twist, 4))));
        rows.push(row("螺桿剛性", "F / (δs + δt)", "滑台在離固定端最遠處".into(), format!("{} N/µm", p(c.screw_stiffness, 2))));
    }
    if let Some(b) = crate::capacity::bridge(m).filter(|_| alone) {
        let of = format!("P = {:.1} N，q = {} N/mm，L = {} mm，E = {:.0} N/mm²，I = {:.0} mm⁴", b.force, p(b.line, 4), p(b.span, 1), b.young, b.section);
        rows.push(row("底座只固定兩端時的下垂", "δ = P·L³ / (48·E·I) + 5·q·L⁴ / (384·E·I)", of, format!("{} mm", p(b.sag, 4))));
        rows.push(row("同上，底座彎曲應力", "σ = (P·L / 4 + q·L² / 8) · (h / 2) / I", format!("h = {} mm", p(b.height, 1)), format!("{} N/mm²", p(b.stress, 2))));
        rows.push(row("同上，上下振動的自然頻率", "f ≈ √(g / δ) / 2π（δ 只計重量）", format!("g = {} mm/s²", 1e3 * G), format!("約 {:.0} Hz", b.hertz)));
    }
    out.push(formulas(rows));
    let mut text = "以上不含螺帽、軸承、支撐座、聯軸器、滑塊、皮帶與螺絲接合處的變形，實際變形會比較大。".to_string();
    if alone && !vertical {
        text += "底座整支貼著平整的機台鎖固時，不會有上列的底座下垂。";
    }
    out.push(Block::Text(text));
    if c.engineering.position_error_mm.is_some() {
        out.push(Block::Text("精度另以輸入剛性串聯。1/K = Σ(1/Ki)，彈性位移為 F/K。定位誤差估計為彈性位移、按可用行程等比換算的導程誤差、熱伸長絕對值、背隙及實測重複定位偏差的總和。未輸入項目略過，可能低估誤差。".into()));
    }

    out.push(Block::Heading("11. 警告與注意事項".into()));
    let remarks: Vec<&String> = c.warnings.iter().chain(&m.layout.notes).collect();
    if remarks.is_empty() {
        out.push(Block::Text("沒有。".into()));
    }
    out.extend(remarks.into_iter().map(|t| Block::Bullet(t.clone())));

    out.push(Block::Heading("12. 假設與資料來源".into()));
    let mut list = vec![
        "本計算書由 cnc-gen 依輸入參數自動產生，用於選型概算；不含疲勞、焊接、地震等強度證明，正式製作前請由設計者覆核。".to_string(),
        format!("摩擦係數 μ = {FRICTION}，每個滑塊的密封阻力 fs = {SEAL} N，衝擊係數 fw = {SHOCK}，傳動效率 η = {}。", p(c.efficiency, 3)),
        format!("馬達尺寸與規格：{}。", source(k.series)),
    ];
    if screw_model.is_some() {
        list.push("螺桿以一端固定、一端支撐計算。".into());
    }
    if d.cover.is_some() {
        list.push("護罩的固定端與隨動端各有兩片鎖片（A、B），每片鑽兩個通孔。固定端鎖入端板或延伸支架，隨動端鎖入滑台板。孔口中心距量自指定兩個螺牙孔的入口中心，底孔深為攻牙前的鑽孔深度。裝配前請核對廠商孔位及螺絲長度。".into());
        list.push("伸縮護罩為外購件。各端收合長為該端護罩完全收合的尺寸。所需展開長包含過衝及擋塊容許壓縮量。護罩依各節移動比例估算移動質量，風琴罩取一半。推力計入已安裝端的輸入阻力，未填時按 0 N 計。固定件、阻力與導引機構請向供應商核對。".into());
        list.push("底部間隙是護罩裙邊下緣至基準底座頂面的垂直距離。調整底部間隙時，自動外高會隨之改變，保持上緣位置。手動外高維持指定高度，整組護罩隨裙邊升降。".into());
        if (0..2).any(|i| s.cover.steel(i)) {
            list.push("硬式護罩的節間間隙是相鄰兩節在側邊水平方向與頂部垂直方向各自的預留量。調整間隙會改變所需外寬與外高，軸向搭接長度維持原設定。".into());
        }
        if s.cover.has(CoverKind::Bellows) {
            list.push("風琴罩各端的褶數乘以每褶最大展開節距，須達到該端所需展開長度。".into());
            list.push("風琴罩的膜厚與褶深用於建立外形，不改變收合長度或行程。自動褶深取該端每褶最大展開節距的 40%，下限 4 mm，上限 12 mm。".into());
            if (0..2).any(|i| s.cover.uses_packed_pitch(i)) {
                list.push("自動計算風琴罩收合長度時，若手動指定褶數，收合長度按褶數乘以該端每褶收合厚度估算。若褶數也由程式自動計算，則預留褶數進位的空間。".into());
            }
        }
        if s.cover.economy {
            list.push("節省模式從端板內面量至護罩固定面。自動外移量已扣除擋塊壓縮後占用的長度。外移不足時，底座內須補回差額。固定可用行程時，機械行程增加兩端差額合計。固定機械行程時，可用行程減少同樣長度。".into());
            list.push("外移量為零的端部不裝延伸支架。其餘支架全長為外移量加 8 mm 端耳，至少等於端板厚度。請依模型確認支架和護罩的外側空間。".into());
        }
    }
    match s.guide.active_mount() {
        Some(ShaftMount::Ends) => list.push("光軸以兩端簡支、負載在中央計算。".into()),
        Some(ShaftMount::Supported) => list.push("SBR 導軌由鋁座全長支撐，未另計光軸下垂。".into()),
        None => {}
    }
    if !k.curve.is_empty() {
        list.push("馬達轉速－扭矩曲線由型錄圖面讀取，誤差約 5 %；步進馬達的曲線與驅動器電壓有關。".into());
    }
    if c.estimated {
        list.push("這顆步進馬達的型錄沒有轉速－扭矩曲線，可用扭矩是估計值；餘裕接近 1.5 倍時請向廠商索取曲線確認。".into());
    }
    if s.motor.torque > 0.0 {
        list.push(format!("馬達扭矩由使用者指定為 {} N·m，曲線按比例換算。", p(s.motor.torque, 3)));
    }
    match &screw_model {
        Some(k) if k.ball => list.push("滾珠螺桿尺寸、額定動負荷、臨界轉速與挫曲公式：TBI Motion 滾珠螺桿型錄（轉造級 SFU／SFB）。牙底徑以鋼珠節圓 d + 0.4 mm 減鋼珠直徑估計。".into()),
        Some(k) => {
            if k.kind == ThreadKind::Square {
                list.push("方形螺桿的外徑、螺距與牙底徑：IS 4694 尺寸表（取自 Dajin Precision 網頁，未對照標準原文）。方牙沒有找到附法蘭螺帽的型錄，螺帽外形沿用同級梯形螺帽，要訂製；方牙的牙側是直的，效率以牙角 0° 計算。".into());
            } else if k.bronze {
                list.push(format!("青銅螺帽尺寸與螺紋接觸面積：Automotion Components L1331（{}）；牙底徑：DIN 103。", k.code));
            }
            list.push(k.kind.label_zh().to_string() + "以乾摩擦係數 0.2 計算效率；自鎖以潤滑後的 0.1 判斷。有振動時仍可能下滑。容許牙面壓力 5 N/mm²；螺帽在高速連續運轉時的發熱沒有計算。");
        }
        None => {}
    }
    if s.drive.units().is_some() {
        list.push("支撐座尺寸、軸端加工尺寸、靜軸向負荷與轉速：TBI Motion FK／FF（Anaheim Automation 型錄頁）。軸承壽命沒有計算；鎖緊螺帽外徑是估計值。".into());
    }
    if d.rack.is_some() {
        list.push("齒條與小齒輪的尺寸、容許力與容許扭矩：KHK 型錄 SRFK／SRFD 固定孔齒條、SS 正齒輪（S45C，JGMA 401-01／402-01，100 rpm、10⁷ 次以上、雙向負荷，齒根安全係數 1.2、齒面 1.15）。轉速較高時的動載荷、磨耗與潤滑沒有計算。".into());
        let k = crate::catalog::rack_of(&s.drive);
        if k.custom {
            list.push(format!("{}齒條與小齒輪查不到帶固定孔的現成型錄品，要訂製。寬度、高度與孔徑沿用同模數的直齒型錄品；齒根容許力取直齒的 0.98 倍（KHK 模數 2 斜齒與直齒齒條單位寬度的比值），齒面容許力與直齒相同，都是估計值，下單前請由齒輪廠核算。", k.teeth.label_zh()));
        } else if k.teeth == RackTeeth::Helical {
            list.push("斜齒用 KHK SRHFD 右旋齒條配 SH 左旋小齒輪（法向模數，螺旋角 15°）。小齒輪配齒條的齒面容許力，是由型錄中配同齒數齒輪的容許扭矩換算。".into());
        }
        list.push("齒條接續時，接縫處要用另一段齒條反扣定位，齒距才會連續。齒輪齒條不會自鎖，也有背隙；需要高定位精度時，請改用滾珠螺桿。".into());
    }
    if s.drive.kind == DriveKind::Belt || s.motor.coupling == Coupling::Belt {
        list.push("皮帶容許張力：GT3、HTD 取自 Gates PowerGrip 設計手冊（玻纖芯開口皮帶，依寬度），GT2 2M 取自 SDP/SI 手冊，S3M／S5M 取 MISUMI 值再依其說明乘 1/2、2/3。不同芯線與廠牌差異很大，請以實際採購的皮帶為準。".into());
    }
    if d.coupler[2] > 0.0 && s.motor.coupler.kind != CouplerKind::Jaw {
        list.push("這種聯軸器的額定扭矩是市售品的一般值，下單前請與供應商確認。".into());
    }
    out.extend(list.into_iter().map(Block::Bullet));
    out
}

/// The whole document as a Word file.
/// Puts something behind the first chapter.
/// What the symbols of the formulas mean, and their units.
const SYMBOLS: &[(&str, &str, &str)] = &[
    ("S", "可用行程", "mm"),
    ("v、a", "最高速度、加速度", "mm/s、mm/s²（算力時換成 m/s²）"),
    ("ta、tc、T", "加速時間、等速時間、單程時間；扭矩公式裡的 T 是馬達在該轉速可用的扭矩", "s（扭矩 N·m）"),
    ("L、Lx", "馬達每轉一圈，滑台移動的距離（Lx：X 軸）", "mm（算扭矩時換成 m）"),
    ("Ph", "螺桿導程：螺桿轉一圈，螺帽移動的距離", "mm"),
    ("z、p", "帶輪齒數、皮帶齒距", "齒、mm"),
    ("i", "減速比：馬達轉幾圈，螺桿或帶輪轉一圈", "倍（無單位）"),
    ("n、n2、nL", "馬達、從動軸、連動件的轉速", "rpm（每分鐘轉數）"),
    ("nc", "臨界轉速：超過會甩動", "rpm"),
    ("M、M2", "移動質量；另一支 X 軸推動的質量", "kg"),
    ("MX、MY、MZ、Mt", "各軸承載或本身的質量，以及 Y 軸、連接件與負載的總和", "kg"),
    ("g", "重力加速度", "9.81 m/s²"),
    ("μ", "滑塊或光軸的摩擦係數", "無單位"),
    ("fs", "每個滑塊的密封阻力", "N"),
    ("fw", "衝擊係數：把負荷放大，涵蓋振動與衝擊", "無單位"),
    ("F、FΣ", "加速時總推力；一顆馬達推兩支軸時的總推力", "N"),
    ("Fa、FΣa", "推力裡用來加速的部分", "N"),
    ("Ff、Fg、Fe", "摩擦力、重力、額外推力（例如切削力）", "N"),
    ("Fm、Fd", "馬達可推的力、傳動件容許的力", "N"),
    ("Fr", "連動件本身加速所需的力", "N"),
    ("Ft、r1", "偏置皮帶或齒輪的切線力、馬達端的節圓半徑", "N、mm"),
    ("m、r", "齒條的模數（齒距 = π · m，斜齒與人字齒再除以 cos β）、小齒輪的節圓半徑", "mm"),
    ("Jm、Jr、J0", "移動質量、旋轉零件、馬達轉子的慣量（換算到馬達軸）", "kg·cm²"),
    ("α", "馬達角加速度", "rad/s²"),
    ("η", "傳動效率：1 表示沒有損失", "無單位"),
    ("Tc、Ta、Td", "等速、加速、減速時馬達要出的扭矩", "N·m"),
    ("Trms", "均方根扭矩：整個循環的平均發熱程度", "N·m"),
    ("T保持", "步進馬達通電靜止時的保持扭矩", "N·m"),
    ("TL", "長皮帶或長軸傳遞的扭矩", "N·m"),
    ("d、d1、D", "螺桿或長軸外徑、螺桿牙底徑、光軸直徑", "mm"),
    ("Lf", "兩個支點之間沒有支撐的長度", "mm"),
    ("E、G", "材料的彈性模數、剪力模數：越大越不容易變形", "N/mm²"),
    ("I、Ip", "斷面慣性矩、極慣性矩：越大越不容易彎、越不容易扭", "mm⁴"),
    ("A、At", "受力面積、螺帽的螺紋接觸面積", "mm²"),
    ("Pk", "螺桿容許推力（挫曲：細長桿受壓突然彎掉）", "N"),
    ("Ca、C", "滾珠螺桿、滑塊的基本額定動負荷", "N"),
    ("P", "單一滑塊負荷；變形公式裡是集中負荷", "N"),
    ("q", "樑本身每單位長度的重量", "N/mm"),
    ("Lh、Ls", "滑塊、滾珠螺桿的額定壽命（走完多少距離）", "km"),
    ("r、M", "重心離滑塊中心的位置、它造成的力矩", "mm、N·m"),
    ("Mr、Mp、My", "繞行程方向的滾轉、低頭抬頭的俯仰、左右轉的偏擺力矩", "N·m"),
    ("δ、δs、δt、w", "變形量：下垂、螺桿伸縮、扭轉造成的落後、下沉", "mm"),
    ("yG、a、b、H", "Y 滑台重心離中央的距離、懸臂的兩段長度、立柱高度", "mm"),
    ("θ", "傾斜角", "mrad（千分之一弧度，每公尺偏 1 mm）"),
    ("σ、h", "彎曲應力、斷面高度", "N/mm²、mm"),
    ("f", "上下振動的自然頻率：越高越不容易晃", "Hz（每秒次數）"),
    ("k、x", "擋塊剛性、壓縮量；雙軸平台的 k 是最重一腳分到的比例", "N/mm、mm；%"),
    ("餘裕", "容許值是計算值的幾倍，1 倍以上才夠", "倍"),
    ("安全係數", "負荷再放大幾倍才會失效（轉速類是轉速的倍數，壽命類已由三次方換算成負荷的倍數）", "倍"),
];

/// The last chapter of every document.
pub(crate) fn symbols() -> Vec<Block> {
    let rows = SYMBOLS.iter().map(|(a, b, c)| vec![(a.to_string(), Tone::Strong), (b.to_string(), Tone::Plain), (c.to_string(), Tone::Plain)]).collect();
    vec![Block::Heading("符號與單位".into()), Block::Table { widths: vec![18, 52, 30], head: ["符號", "意義", "單位"].map(String::from).into(), rows }]
}

pub(crate) fn after_first(mut all: Vec<Block>, more: Vec<Block>) -> Vec<Block> {
    let n = all.iter().enumerate().filter(|(_, b)| matches!(b, Block::Heading(_))).nth(1).map_or(all.len(), |b| b.0);
    all.splice(n..n, more);
    all.extend(symbols());
    all
}

pub fn book(m: &Model, ranking: Vec<Block>) -> Result<Vec<u8>, String> {
    let size = (1600, 800);
    let png = crate::render::render_png(&m.layout.parts, &m.layout.items, m.reach(), crate::render::View::Iso, size, [0.0; 3])?;
    // the check for clashes belongs into the table
    m.clashes();
    Ok(document(&after_first(blocks(m, Some((png, size))), ranking), "單軸致動器 設計計算書"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(s: &AxisSpec) -> Model {
        Model::build(s, 0.1).unwrap()
    }

    #[test]
    fn checks_and_warnings_agree() {
        let mut specs: Vec<AxisSpec> = Example::ALL.iter().map(|e| e.spec()).collect();
        for e in Example::ALL {
            // too fast, too heavy, too weak, standing upright
            for (speed, mass, acceleration, mounting) in [(900.0, 3.0, 500.0, Mounting::Horizontal), (50.0, 150.0, 3000.0, Mounting::Horizontal), (50.0, 5.0, 500.0, Mounting::Vertical)] {
                for model in [MotorModel::Csm21704, MotorModel::Ecma0401] {
                    let mut s = e.spec();
                    (s.load.speed, s.load.mass, s.load.acceleration, s.load.mounting, s.motor.model) = (speed, mass, acceleration, mounting, model);
                    specs.push(s);
                }
            }
        }
        let mut bad = 0;
        for s in &specs {
            let m = model(s);
            let failed: Vec<Check> = checks(&m).into_iter().filter(|c| !c.ok).collect();
            assert_eq!(failed.is_empty(), m.calc.warnings.is_empty(), "{failed:?} {:?}", m.calc.warnings);
            bad += failed.len();
        }
        assert!(bad > 20, "{bad}");
    }

    #[test]
    fn the_document_shows_the_numbers() {
        let mut s = Example::HeavyBallScrew.spec();
        s.motor.model = MotorModel::Ecma0604;
        let m = model(&s);
        let text = format!("{:?}", blocks(&m, None));
        for part in ["ECMA-C△0604□S", "均方根扭矩", "SFU1605", "偏置皮帶拉力", "台達", "L = Ph / i"] {
            assert!(text.contains(part), "{part}");
        }
        // no result and no numbers put into a formula without units
        let units = ["mm", "kg", "km", "N", "rpm", " s", "倍", "%", "Hz", "rad", "脈波"];
        for b in blocks(&m, None) {
            let Block::Table { head, rows, .. } = b else { continue };
            for r in rows.iter().filter(|_| head.first().is_some_and(|h| h == "項目")) {
                for (cell, _) in &r[2..] {
                    let bare = cell.contains(|c: char| c.is_ascii_digit()) && !units.iter().any(|u| cell.contains(u));
                    assert!(!bare || cell == m.layout.motor.name, "{}: {cell}", r[0].0);
                }
            }
        }
        assert!(text.contains(&format!("{} N·m", plain(m.calc.torque, 4))) && !text.contains("NaN") && !text.contains("inf"));
        let doc = book(&m, Vec::new()).unwrap();
        assert!(doc.starts_with(b"PK") && doc.len() > 50_000);
        // the clashes were looked for
        assert!(checks(&m).iter().any(|c| c.name == "零件干涉" && c.ok), "{:?}", m.clashes());
    }
}
