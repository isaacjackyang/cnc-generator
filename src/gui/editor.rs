//! Left panel: the choices and dimensions of the axis.

use super::icons::{self, Icon};
use super::{ACCENT, App, Page, WARN};
use crate::catalog;
use crate::geom::plain;
use crate::layout::{Dims, RibDims};
use crate::params::*;
use crate::catalog::shaft_sizes;
use crate::table::TableDims;
use crate::xyz::XyzDims;
use eframe::egui::{self, Align2, Color32, DragValue, FontId, Grid, Response, RichText, Sense, Stroke, Ui, WidgetInfo, WidgetType, vec2};
use std::ops::RangeInclusive;

/// Forces of the tool for the ranking of what fails first.
fn cutting(ui: &mut Ui, c: &mut Cutting, tool: bool) {
    section(ui, "", "失效排行的切削力");
    grid(ui, "cutting", |ui| {
        for (name, v, hint) in [("X 切削力", &mut c.x, "左右"), ("Y 切削力", &mut c.y, "前後"), ("Z 切削力", &mut c.z, "上下")] {
            number_row(ui, name, v, " N", limits::CUTTING, 1.0, &format!("{hint}方向的切削力。正反兩個方向都會算；三個方向同時作用，取最壞的組合"));
        }
        number_row(ui, "切削點高度", &mut c.height, " mm", limits::CUT_AT, 1.0, "切削點離工作台面多高，力臂越長力矩越大");
        if tool {
            number_row(ui, "刀尖伸出", &mut c.tool, " mm", limits::CUT_AT, 1.0, "刀尖比 Z 滑台下緣低多少。刀具離 Z 滑台面多遠用「Z 負載重心」");
        }
    });
}

fn section(ui: &mut Ui, num: &str, title: &str) {
    section_with(ui, num, title, |_| {});
}

fn section_with(ui: &mut Ui, num: &str, title: &str, controls: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if !num.is_empty() {
            ui.label(RichText::new(num).size(16.0).strong().color(ACCENT));
        }
        ui.label(RichText::new(title).size(16.0).strong());
        controls(ui);
    });
    ui.add(egui::Separator::default().spacing(3.0));
}

fn grid(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui)) {
    Grid::new(id).num_columns(2).spacing([10.0, 5.0]).min_col_width(96.0).show(ui, rows);
}

/// Gives an input a name of its own for people who only hear it.
fn named(r: Response, name: &str) -> Response {
    r.ctx.accesskit_node_builder(r.id, |node| node.set_label(name));
    r
}

/// A number. A value from a file that is out of range stays as it is and is reported, instead of being changed silently.
fn number_row(ui: &mut Ui, label: &str, v: &mut f64, unit: &str, range: RangeInclusive<f64>, speed: f64, hint: &str) {
    let l = ui.label(label);
    let input = ui.add(DragValue::new(v).range(range).clamp_existing_to_range(false).speed(speed).max_decimals(3).suffix(unit));
    named(input.labelled_by(l.id), label).on_hover_text(hint);
    ui.end_row();
}

/// A number that is chosen automatically while it is 0. `present`: what it is then.
fn auto_row(ui: &mut Ui, label: &str, v: &mut f64, unit: &str, range: RangeInclusive<f64>, present: Option<f64>, hint: &str) {
    let start = (present.unwrap_or(*range.start()) * 100.0).round() / 100.0;
    let start = start.clamp(*range.start(), *range.end());
    auto_size(ui, label, v, unit, range, (present, Some(start)), hint);
}

/// A manual input may need the exact computed value even when the display rounds it.
/// A missing start means the model has not resolved this dimension yet.
fn auto_size(ui: &mut Ui, label: &str, v: &mut f64, unit: &str, range: RangeInclusive<f64>, (present, start): (Option<f64>, Option<f64>), hint: &str) {
    let mut manual = (*v != 0.0).then_some(*v);
    optional_size(ui, label, &mut manual, unit, range, (present, start), hint);
    *v = manual.unwrap_or(0.0);
}

/// Some dimensions can be set to zero explicitly, e.g. an end without a bracket.
fn optional_size<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, manual: &mut Option<N>, unit: &str, range: RangeInclusive<N>, (present, start): (Option<N>, Option<N>), hint: &str) {
    let l = ui.label(label);
    ui.horizontal(|ui| {
        let mut auto = manual.is_none();
        let check = ui.add_enabled(!auto || start.is_some(), egui::Checkbox::new(&mut auto, "自動"))
            .on_disabled_hover_text("模型完成計算後，即可沿用實際尺寸改為手動");
        if named(check.on_hover_text(hint), &format!("{label} 自動")).changed() {
            *manual = if auto { None } else { start };
        }
        if let Some(v) = manual {
            let decimals = if N::INTEGRAL { 0 } else { 2 };
            let input = ui.add(DragValue::new(v).range(range).clamp_existing_to_range(false).speed(0.5).max_decimals(decimals).suffix(unit));
            named(input.labelled_by(l.id), label);
        } else if start.is_none() {
            ui.weak("待計算");
        } else {
            ui.weak(present.map_or(String::new(), |v| format!("{}{unit}", plain(v.to_f64(), 2))));
        }
    });
    ui.end_row();
}

fn auto_count(ui: &mut Ui, label: &str, v: &mut u32, unit: &str, range: RangeInclusive<u32>, present: Option<u32>, hint: &str) {
    let mut manual = (*v != 0).then_some(*v);
    let start = present.unwrap_or(*range.start()).clamp(*range.start(), *range.end());
    optional_size(ui, label, &mut manual, unit, range, (present, Some(start)), hint);
    *v = manual.unwrap_or(0);
}

/// Drop-down list.
fn list<T: Copy + PartialEq>(ui: &mut Ui, id: &str, label: &str, v: &mut T, all: &[T], text: impl Fn(T) -> String) {
    ui.label(label);
    let selected = text(*v);
    let r = egui::ComboBox::from_id_salt(id).selected_text(&selected).width(190.0).truncate().show_ui(ui, |ui| {
        for x in all {
            ui.selectable_value(v, *x, text(*x));
        }
    });
    r.response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label));
    r.response.on_hover_text(selected);
    ui.end_row();
}

fn models(series: MotorSeries) -> impl Iterator<Item = MotorModel> {
    MotorModel::ALL.iter().copied().filter(move |m| catalog::motor(*m).series == series)
}

fn motor_label(m: MotorModel) -> String {
    let k = catalog::motor(m);
    let power = if k.stepper() { String::new() } else { format!("{:.0} W ", k.power) };
    format!("{}　{} {power}{} N·m", k.name, k.frame, plain(k.torque, 2))
}

/// The motor that fits a condition and is the closest one to another motor in size, then in torque.
fn like(old: MotorModel, fits: impl Fn(&catalog::MotorSize) -> bool) -> MotorModel {
    let was = catalog::motor(old);
    let far = |m: &MotorModel| {
        let k = catalog::motor(*m);
        (k.size - was.size).abs() + (k.torque / was.torque).ln().abs()
    };
    let all = MotorModel::ALL.iter().copied().filter(|m| fits(&catalog::motor(*m)));
    all.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(old)
}

/// Choices side by side, as one switch.
pub(super) fn switch<T: Copy + PartialEq>(ui: &mut Ui, v: &mut T, all: &[(T, &str, &str)]) {
    switch_of(ui, "", v, all);
}

/// `of`: what it belongs to, for people who only hear it.
fn switch_of<T: Copy + PartialEq>(ui: &mut Ui, of: &str, v: &mut T, all: &[(T, &str, &str)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (x, label, hint) in all {
            let on = *v == *x;
            let text = RichText::new(*label).color(if on { Color32::WHITE } else { ui.visuals().text_color() });
            let mut b = egui::Button::new(text).min_size(vec2(62.0, 24.0));
            if on {
                b = b.fill(ACCENT);
            }
            let r = ui.add(b).on_hover_text(*hint);
            r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, format!("{of}{label}")));
            if r.clicked() {
                *v = *x;
            }
        }
    });
}

fn switch_row<T: Copy + PartialEq>(ui: &mut Ui, label: &str, v: &mut T, all: &[(T, &str, &str)]) {
    ui.label(label);
    switch(ui, v, all);
    ui.end_row();
}

/// Material of plates.
fn stock_row(ui: &mut Ui, id: &str, label: &str, v: &mut Stock) {
    list(ui, id, label, v, Stock::ALL, |x| {
        let k = catalog::stock(x);
        format!("{}　{} g/cm³　降伏 {} N/mm²", x.label_zh(), k.density, k.strength)
    });
}

/// Standard and size of a profile.
fn series_rows(ui: &mut Ui, id: &str, v: &mut Series) {
    let mut japanese = v.japanese();
    switch_row(ui, "鋁擠型規格", &mut japanese, &[(false, "歐規", "槽 6／8／10，滑塊螺帽用歐規的"), (true, "日規", "4／6／8 系列，用 M4／M6／M8 螺帽；和歐規的螺帽不通用")]);
    let of = |j: bool| Series::ALL.iter().copied().filter(move |x| x.japanese() == j);
    if japanese != v.japanese() {
        let grid = catalog::profile(*v).grid;
        *v = of(japanese).min_by(|p, q| (catalog::profile(*p).grid - grid).abs().total_cmp(&(catalog::profile(*q).grid - grid).abs())).unwrap_or(*v);
    }
    list(ui, id, "型號", v, &of(japanese).collect::<Vec<_>>(), |x| x.label_zh().into());
}

/// Choices with pictures.
fn cards<T: Copy + PartialEq>(ui: &mut Ui, v: &mut T, all: &[(T, &str, Icon, &str)]) {
    let gap = 6.0;
    // A wide row above may have enlarged the scrollable content. Keep even
    // the last choice inside the viewport without horizontal scrolling.
    let width = ui.available_width().min(ui.clip_rect().width() - 16.0).max(1.0);
    let w = ((width - (all.len() - 1) as f32 * gap) / all.len() as f32).max(1.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (x, label, icon, hint) in all {
            let selected = *v == *x;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 82.0), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, *label));
            let style = ui.visuals();
            let (bg, border, ink) = if selected {
                (Color32::from_rgb(228, 239, 252), Stroke::new(1.8_f32, ACCENT), ACCENT)
            } else if resp.hovered() || resp.has_focus() {
                (style.widgets.hovered.weak_bg_fill, Stroke::new(1.0_f32, ACCENT), style.text_color())
            } else {
                (style.extreme_bg_color, style.widgets.noninteractive.bg_stroke, style.text_color())
            };
            let p = ui.painter_at(rect);
            p.rect(rect.shrink(1.0), 6.0, bg, border, egui::StrokeKind::Middle);
            icons::paint(&p, egui::Rect::from_min_max(rect.min + vec2(8.0, 8.0), rect.max - vec2(8.0, 24.0)), *icon, ink);
            p.text(rect.center_bottom() - vec2(0.0, 12.0), Align2::CENTER_CENTER, *label, FontId::proportional(13.5), ink);
            if resp.on_hover_text(*hint).clicked() {
                *v = *x;
            }
        }
    });
    ui.add_space(4.0);
}

/// What the sides of an axis are called.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// The axis of the first page.
    Alone,
    /// Lower axis, and how it is linked to its twin.
    X(Pose, Link),
    Y(Pose),
    /// Upright axis, and where its carriage looks.
    Z(Ahead),
}

/// Direction in which the carriage of the Z axis looks.
#[derive(Clone, Copy, PartialEq)]
enum Ahead {
    Right,
    Left,
    Front,
    Back,
}

impl Ahead {
    fn of(s: &XyzSpec) -> Ahead {
        match (s.mount == ZMount::XzApart, s.way() > 0.0) {
            (false, true) => Ahead::Right,
            (false, false) => Ahead::Left,
            (true, true) => Ahead::Front,
            (true, false) => Ahead::Back,
        }
    }
}

impl Role {
    fn faces(self) -> [(Face, &'static str, &'static str); 2] {
        match self {
            Role::Alone | Role::X(Pose::Flat, _) => [(Face::Front, "前面", "靠近觀看者的那一面 (−Y)"), (Face::Back, "後面", "離觀看者較遠的那一面 (+Y)")],
            Role::Y(Pose::Flat) => [(Face::Front, "右面", "+X 那一面"), (Face::Back, "左面", "−X 那一面")],
            Role::Z(to) => match to {
                Ahead::Right => [(Face::Front, "後面", "+Y 那一面"), (Face::Back, "前面", "−Y 那一面")],
                Ahead::Left => [(Face::Front, "前面", "−Y 那一面"), (Face::Back, "後面", "+Y 那一面")],
                Ahead::Front => [(Face::Front, "右面", "+X 那一面"), (Face::Back, "左面", "−X 那一面")],
                Ahead::Back => [(Face::Front, "左面", "−X 那一面"), (Face::Back, "右面", "+X 那一面")],
            },
            Role::X(Pose::OnSide, _) | Role::Y(Pose::OnSide) => [(Face::Front, "下面", "朝下的那一面"), (Face::Back, "上面", "朝上的那一面")],
        }
    }
    fn ends(self) -> [(Side, &'static str, &'static str); 2] {
        match self {
            Role::Y(_) => [(Side::Left, "前端", "馬達在 Y 軸的前端 (−Y)"), (Side::Right, "後端", "馬達在 Y 軸的後端 (+Y)")],
            Role::Z(_) => [(Side::Left, "下端", "馬達在 Z 軸的下端，離工件較近"), (Side::Right, "上端", "馬達在 Z 軸的上端")],
            _ => [(Side::Left, "左側", "馬達在軸的左端 (−X)"), (Side::Right, "右側", "馬達在軸的右端 (+X)")],
        }
    }
    fn link(self) -> Link {
        if let Role::X(_, link) = self { link } else { Link::Motors }
    }
    fn on_side(self) -> bool {
        matches!(self, Role::X(Pose::OnSide, _) | Role::Y(Pose::OnSide))
    }
}

/// Name of the load of an axis, and what belongs to it.
type Carried = (&'static str, &'static str);

const LOAD: Carried = ("負載重量", "裝在滑台上的東西，不含滑台本身");
const BESIDES_Y: Carried = ("另加負載", "X 滑台上除了 Y 軸以外還帶著的東西；Y 軸和它的負載會自動算入");
const BESIDES_Z: Carried = ("另加負載", "這個滑台上除了 Z 軸以外還帶著的東西；Z 軸和它的負載會自動算入");
const WORKPIECE: Carried = ("工件重量", "工件、夾具與工作台面，不含滑台本身");

/// Keep the rail offset when spacing switches between rail-to-rail and rail-to-screw.
fn keep_guide_offset(s: &mut AxisSpec, change: impl FnOnce(&mut AxisSpec)) {
    let single = s.low_load();
    change(s);
    if single != s.low_load() && s.guide.spacing != 0.0 {
        s.guide.spacing *= if single { 2.0 } else { 0.5 };
    }
}

/// The guide and the blocks have independent locating features.
fn datum_rows(ui: &mut Ui, plate: &str, kind: &mut DatumKind, side: &mut DatumSide, row: Option<DatumRail>) {
    ui.label("承靠方式");
    switch_of(ui, &format!("{plate}承靠方式 "), kind, &[
        (DatumKind::Rib, "凸邊", "在板件上銑出一體式承靠邊"),
        (DatumKind::Pin, "PIN", "在板件上鑽孔，裝入定位銷作為承靠基準"),
    ]);
    ui.end_row();
    if let Some(row) = row {
        ui.label("滑塊承靠面");
        let inward = (DatumSide::Inward, "靠內", "朝向兩軌之間，單軌時朝向螺桿");
        let outward = (DatumSide::Outward, "靠外", "朝向板件外緣，單軌時背向螺桿");
        let [left, right] = if row.contact_side(DatumSide::Inward) == DatumRail::Left {
            [inward, outward]
        } else {
            [outward, inward]
        };
        switch_of(ui, "滑塊承靠面 ", side, &[
            (left.0, &format!("左面（{}）", left.1), left.2),
            (right.0, &format!("右面（{}）", right.1), right.2),
        ]);
    } else {
        ui.label("承靠方向");
        switch_of(ui, &format!("{plate}承靠方向 "), side, &[
            (DatumSide::Inward, "靠內", "靠近兩軌之間的一側，單軌時靠螺桿側"),
            (DatumSide::Outward, "靠外", "靠近板件外緣的一側，單軌時背向螺桿"),
        ]);
    }
    ui.end_row();
}

fn rib_rows(ui: &mut Ui, plate: &str, width: &mut f64, rib: &mut RibSpan, resolved: Option<RibDims>) {
    number_row(ui, &format!("{plate}凸邊寬度"), width, " mm", limits::SHOULDER_WIDTH, 0.1, "從承靠面沿垂直於導軌的方向量到凸邊另一側");
    let before = rib.mode;
    ui.label("凸邊範圍");
    switch_of(ui, &format!("{plate}凸邊範圍 "), &mut rib.mode, &[
        (RibMode::Auto, "自動", "依底板或滑塊所在範圍決定長度"),
        (RibMode::Length, "指定長度", "設定凸邊長度及中心相對於板件中心的偏移量"),
        (RibMode::Ends, "兩端退縮", "尾端及馬達端分別指定從板端往內退縮的距離"),
    ]);
    ui.end_row();
    if before != rib.mode && let Some(actual) = resolved {
        // Carry over the physical span without rounding or changing inactive settings.
        match rib.mode {
            RibMode::Length => (rib.length, rib.offset) = (actual.length, 0.5 * (actual.tail - actual.motor)),
            RibMode::Ends => (rib.tail, rib.motor) = (actual.tail, actual.motor),
            RibMode::Auto => {}
        }
    }
    match rib.mode {
        RibMode::Auto => {}
        RibMode::Length => {
            number_row(ui, &format!("{plate}凸邊長度"), &mut rib.length, " mm", limits::RIB_LENGTH, 0.5, "沿著導軌量取的凸邊全長");
            number_row(ui, &format!("{plate}中心偏移"), &mut rib.offset, " mm", limits::RIB_OFFSET, 0.1, "凸邊中心相對於板件中心的偏移量，正值往馬達端，負值往尾端");
        }
        RibMode::Ends => {
            for (end, v) in [("尾端", &mut rib.tail), ("馬達端", &mut rib.motor)] {
                number_row(ui, &format!("{plate}{end}退縮"), v, " mm", limits::RIB_END, 0.1, "從該端的板件邊緣往內量到凸邊端面");
            }
        }
    }
}

fn pin_rows(ui: &mut Ui, plate: &str, [diameter, depth, clearance]: [&mut f64; 3], ends: [&mut f64; 2], offsets: &[[f64; 2]]) {
    number_row(ui, &format!("{plate} PIN 直徑"), diameter, " mm", limits::PIN_DIAMETER, 0.1, "定位銷的外徑，調整時銷孔中心會跟著移動，保持貼靠");
    number_row(ui, &format!("{plate} PIN 埋入深度"), depth, " mm", limits::PIN_DEPTH, 0.1, "定位銷埋入板件的深度，不含露出長度及孔底間隙");
    number_row(ui, &format!("{plate} PIN 孔底間隙"), clearance, " mm", limits::PIN_CLEARANCE, 0.1, "銷底與孔底之間的預留量，銷孔深度為埋入深度加上間隙");
    let (default, hint) = if plate == "底板" {
        (18.0, "由底板端面量至定位銷軸心。取消自動會帶入第一軌的端距")
    } else {
        (5.0, "由每個滑塊的端面量至定位銷軸心。取消自動會帶入第一個滑塊的端距")
    };
    for (i, v) in ends.into_iter().enumerate() {
        let end = ["尾端", "馬達端"][i];
        let present = offsets.first().map(|pair| pair[i]);
        let start = present.unwrap_or(default).max(*diameter * 0.5);
        auto_size(ui, &format!("{plate} PIN {end}距"), v, " mm", limits::PIN_OFFSET, (present, Some(start)), hint);
    }
}

const EXTENSION_HINT: &str = "從端板內面量到護罩固定面。自動時會扣除擋塊可共用的空間。手動填 0 mm 時該端不裝延伸支架。";

fn cover_kinds(ui: &mut Ui, c: &mut Cover) {
    let mut separate = c.kind_tail.is_some() || c.kind_motor.is_some();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("伸縮護罩").size(14.5).strong());
        let change = ui.checkbox(&mut separate, "分端選型").on_hover_text("尾端與馬達端可各選一種護罩，例如尾端山形、馬達端風琴罩");
        if change.changed() {
            if separate {
                let kind = if c.kind == CoverKind::None { CoverKind::UShape } else { c.kind };
                (c.kind_tail, c.kind_motor) = (Some(kind), Some(kind));
            } else {
                // A loaded file may omit a cover using a per-end 'none' override.
                // Keep that end bare when returning to a common style.
                if let Some(sides) = c.active_sides() {
                    c.kind = c.installed_kind(usize::from(sides == CoverSides::Motor));
                    c.sides = sides;
                } else {
                    c.kind = CoverKind::None;
                }
                (c.kind_tail, c.kind_motor) = (None, None);
            }
        }
    });
    ui.add_space(2.0);
    let options = [
        (CoverKind::None, "導軌和傳動零件外露"),
        (CoverKind::UShape, "平頂、兩側下折的硬式護罩，各節沿行程方向套疊"),
        (CoverKind::Roof, "中間隆起、兩側傾斜的硬式護罩，可調整屋脊高度"),
        (CoverKind::Bellows, "柔性護罩隨滑台移動逐褶收放，可依最大褶距自動計算褶數或手動指定"),
    ];
    if !separate {
        cards(ui, &mut c.kind, &options.map(|(k, hint)| (k, k.label_zh(), Icon::Cover(k), hint)));
        if c.kind == CoverKind::None { return; }
    }
    grid(ui, "cover_sides", |ui| {
        switch_row(ui, "安裝位置", &mut c.sides, &[
            (CoverSides::Both, "兩端", "尾端與馬達端各裝一組護罩，收合長度可分別設定"),
            (CoverSides::Tail, "僅尾端", "只裝在遠離馬達的一端，保留馬達端設定"),
            (CoverSides::Motor, "僅馬達端", "只裝在馬達所在的一端，保留尾端設定"),
        ]);
        if separate {
            let choices = options.map(|(k, hint)| (k, k.label_zh(), hint));
            for (i, label) in ["尾端型式", "馬達端型式"].into_iter().enumerate() {
                if matches!((c.sides, i), (CoverSides::Tail, 1) | (CoverSides::Motor, 0)) { continue; }
                let mut kind = c.kind_at(i);
                ui.label(label);
                switch_of(ui, &format!("{label} "), &mut kind, &choices[1..]);
                ui.end_row();
                if kind != c.kind_at(i) {
                    let slot = if i == 0 { &mut c.kind_tail } else { &mut c.kind_motor };
                    *slot = Some(kind);
                }
                if kind == CoverKind::None {
                    ui.label("");
                    ui.colored_label(WARN, "此端無護罩，選擇型式即可安裝。");
                    ui.end_row();
                }
            }
        }
    });
    if separate {
        if let Some(sides) = c.active_sides() {
            let i = usize::from(sides == CoverSides::Motor);
            let name = ["尾端", "馬達端"][i];
            ui.weak(format!("取消分端選型會統一使用{name}的{}。", c.installed_kind(i).label_zh()));
        } else {
            ui.weak("取消分端選型會回到無護罩。");
        }
    }
}

/// Only write an override after an edit. In particular, an explicit zero selects
/// automatic sizing even if the legacy common setting is manual.
fn cover_value<T: Copy + PartialEq>(i: usize, current: T, tail: &mut Option<T>, motor: &mut Option<T>, edit: impl FnOnce(&mut T)) {
    let mut value = current;
    edit(&mut value);
    if value != current {
        let slot = if i == 0 { tail } else { motor };
        *slot = Some(value);
    }
}

fn cover_editor(ui: &mut Ui, s: &mut AxisSpec, d: Option<&Dims>) {
    let before = s.cover;
    cover_kinds(ui, &mut s.cover);
    if s.cover.active_sides().is_none() { return; }
    ui.horizontal(|ui| {
        ui.checkbox(&mut s.cover.economy, "節省模式").on_hover_text("由固定延伸支架將收合空間移到端板外側，延伸不足的部分會在端板內補回。");
        ui.weak("用延伸支架減少底座預留長度");
    });
    // Avoid starting a manual length from the previous cover during a rebuild.
    let size = d.filter(|_| before == s.cover).and_then(|d| d.cover).or_else(|| {
        s.check().ok()?;
        crate::cover::CoverDims::plan(s, s.usable_travel())
    });
    // A shorter supplier stack can still fit when automatic sizing exceeds a fixed stroke.
    // Split the remaining space at minimum usable travel among the automatic ends.
    let fallback = if s.travel_mode == TravelMode::Mechanical && !s.cover.economy {
        let mut space = s.travel - limits::TRAVEL.start() - 2.0 * s.room();
        let shared = s.room() - s.crash();
        let mut auto = 0_u32;
        for i in 0..2 {
            if s.cover.enabled(i) {
                let value = s.cover.closed_at(i);
                if value == 0.0 { auto += 1; } else { space -= (value - shared).max(0.0); }
            }
        }
        (space / auto.max(1) as f64 + shared).clamp(*limits::COVER_CLOSED.start(), *limits::COVER_CLOSED.end())
    } else { *limits::COVER_CLOSED.start() };
    let c = &mut s.cover;
    grid(ui, "cover", |ui| {
        for (i, end) in ["尾端", "馬達端"].into_iter().enumerate() {
            if !c.enabled(i) { continue; }
            let closed = size.map(|d| d.closed_lengths[i]);
            cover_value(i, c.closed_at(i), &mut c.closed_tail, &mut c.closed_motor, |value| {
                auto_size(ui, &format!("{end}收合長度"), value, " mm", limits::COVER_CLOSED, (closed, closed.or(Some(fallback))), "取消自動後，填入廠商標示的該端護罩完全收合時的長度");
            });
            if c.economy {
                let present = size.map(|d| d.extension[i]);
                let manual = if i == 0 { &mut c.extension_tail } else { &mut c.extension_motor };
                optional_size(ui, &format!("{end}延伸量"), manual, " mm", limits::COVER_EXTENSION, (present, present.or(Some(0.0))), EXTENSION_HINT);
            }
            // Only the installed model includes the drive, bracket and cover clearances.
            // The quick stroke estimate returns zero for both envelope dimensions.
            let width = size.map(|d| d.widths[i]).filter(|v| *v > 0.0);
            let height = size.map(|d| d.heights[i]).filter(|v| *v > 0.0);
            cover_value(i, c.width_at(i), &mut c.width_tail, &mut c.width_motor, |value| {
                auto_size(ui, &format!("{end}外寬"), value, " mm", limits::COVER_WIDTH, (width, width), "此端護罩最外側的總寬度，手動指定時須容納內部零件與護罩間隙");
            });
            cover_value(i, c.height_at(i), &mut c.height_tail, &mut c.height_motor, |value| {
                auto_size(ui, &format!("{end}外高"), value, " mm", limits::COVER_HEIGHT, (height, height), "從此端護罩底緣到最高點的總高度，包含屋脊或褶峰");
            });
            cover_value(i, c.side_clearance_at(i), &mut c.side_clearance_tail, &mut c.side_clearance_motor, |value| {
                number_row(ui, &format!("{end}側邊間隙"), value, " mm", limits::COVER_CLEARANCE, 0.1, "護罩內側與零件之間，左右各留此距離。自動外寬會納入兩側間隙，手動外寬也須滿足此最小間隙");
            });
            cover_value(i, c.top_clearance_at(i), &mut c.top_clearance_tail, &mut c.top_clearance_motor, |value| {
                number_row(ui, &format!("{end}上方間隙"), value, " mm", limits::COVER_CLEARANCE, 0.1, "零件頂面到護罩內側的最小距離。自動外高會納入此間隙，手動外高也須滿足此最小間隙");
            });
            cover_value(i, c.bottom_clearance_at(i), &mut c.bottom_clearance_tail, &mut c.bottom_clearance_motor, |value| {
                number_row(ui, &format!("{end}底部間隙"), value, " mm", limits::COVER_CLEARANCE, 0.1, "底座頂面到護罩裙邊底緣的垂直距離。調大時，自動外高會縮短裙邊並保持上緣位置，手動外高會讓護罩整體抬高");
            });
            if c.steel(i) {
                cover_value(i, c.sections_at(i), &mut c.sections_tail, &mut c.sections_motor, |value| {
                    auto_count(ui, &format!("{end}節數"), value, " 節", limits::COVER_SECTIONS, size.map(|d| d.counts[i]), "依此端的展開與收合長度自動選擇節數，取消自動後可指定 2 到 12 節");
                });
                cover_value(i, c.thickness_at(i), &mut c.thickness_tail, &mut c.thickness_motor, |value| {
                    number_row(ui, &format!("{end}板厚"), value, " mm", limits::COVER_THICKNESS, 0.05, "此端每節護罩的板材厚度");
                });
                cover_value(i, c.section_clearance_at(i), &mut c.section_clearance_tail, &mut c.section_clearance_motor, |value| {
                    number_row(ui, &format!("{end}節間間隙"), value, " mm", limits::COVER_SECTION_CLEARANCE, 0.05, "相鄰兩節在側邊水平方向及頂部垂直方向各留此距離，會影響外寬與外高。沿行程方向的搭接長度另行設定");
                });
                cover_value(i, c.scissors_at(i), &mut c.scissors_tail, &mut c.scissors_motor, |value| {
                    ui.checkbox(value, format!("{end}剪刀機構")).on_hover_text("在此端護罩內加裝剪刀機構，讓各節連動。自動尺寸會預留機構所需空間與收合長度");
                    ui.weak("預留內部空間與收合長度");
                    ui.end_row();
                });
                cover_value(i, c.overlap_at(i), &mut c.overlap_tail, &mut c.overlap_motor, |value| {
                    number_row(ui, &format!("{end}搭接長度"), value, " mm", limits::COVER_OVERLAP, 0.1, "此端完全展開時，相鄰兩節仍重疊的長度");
                });
                if c.installed_kind(i) == CoverKind::Roof {
                    cover_value(i, c.rise_at(i), &mut c.rise_tail, &mut c.rise_motor, |value| {
                        number_row(ui, &format!("{end}屋脊高度"), value, " mm", limits::COVER_RISE, 0.1, "此端屋脊比兩側簷口高出的距離");
                    });
                }
            } else {
                cover_value(i, c.pitch_at(i), &mut c.pitch_tail, &mut c.pitch_motor, |value| {
                    number_row(ui, &format!("{end}最大褶距"), value, " mm", limits::COVER_PITCH, 0.1, "此端風琴罩完全展開時，每一褶沿行程方向的最大長度");
                });
                if c.uses_packed_pitch(i) {
                    cover_value(i, c.packed_pitch_at(i), &mut c.packed_pitch_tail, &mut c.packed_pitch_motor, |value| {
                        number_row(ui, &format!("{end}每褶收合厚度"), value, " mm", limits::COVER_PACKED_PITCH, 0.05, "完全收合時每一褶沿行程方向的厚度，須小於此端最大褶距。自動估算的收合長度最多為 3400 mm");
                    });
                }
                cover_value(i, c.folds_at(i), &mut c.folds_tail, &mut c.folds_motor, |value| {
                    auto_count(ui, &format!("{end}褶數"), value, " 褶", limits::COVER_FOLDS, size.map(|d| d.counts[i]), "自動時依此端最大褶距計算。手動可指定 2 到 1000 褶，褶數乘以最大褶距須達到所需展開長度");
                });
                cover_value(i, c.skin_at(i), &mut c.skin_tail, &mut c.skin_motor, |value| {
                    number_row(ui, &format!("{end}膜厚"), value, " mm", limits::COVER_SKIN, 0.05, "此端風琴罩單層膜材的厚度。每褶收合厚度另行設定");
                });
                let depth = c.resolved_depth(i);
                cover_value(i, c.depth_at(i), &mut c.depth_tail, &mut c.depth_motor, |value| {
                    auto_size(ui, &format!("{end}褶深"), value, " mm", limits::COVER_DEPTH, (Some(depth), Some(depth)), "從褶谷到褶峰的深度。自動取此端最大褶距的 40%，限制在 4 至 12 mm。手動可指定 1 至 50 mm");
                });
            }
            ui.label(format!("{end}所需展開"));
            let unit = if c.installed_kind(i) == CoverKind::Bellows { "褶" } else { "節" };
            let opening = size.map_or_else(|| "—".into(), |d| format!("{} mm（{} {unit}）", plain(d.openings[i], 3), d.counts[i]));
            ui.strong(opening).on_hover_text("請確認該端護罩的最大展開長度至少達到此值");
            ui.end_row();
        }
    });
    ui.weak("左右各留側邊間隙，手動外寬、外高也須符合間隙設定。");
    ui.weak("底部間隙從底座頂面量到護罩裙邊底緣。");
    if c.steel(0) || c.steel(1) {
        ui.weak("節間間隙是相鄰兩節在側邊和頂部的預留量。");
    }
    if (0..2).any(|i| c.uses_packed_pitch(i) && c.folds_at(i) > 0) {
        ui.weak("手動褶數 × 每褶收合厚度 = 預估收合長度。");
    }
    if c.has(CoverKind::Bellows) {
        ui.weak("手動收合優先採用廠商長度，保留每褶厚度設定。");
    } else {
        ui.weak("收合長度請依各端護罩的廠商規格填寫。");
    }
    if c.economy {
        ui.weak("延伸量從端板內面量到護罩固定面，填 0 不裝支架。");
        if size.is_none_or(|d| d.extension.iter().any(|v| *v > 0.0)) {
            ui.colored_label(WARN, "請在延伸端外側預留支架與護罩的避讓空間。");
        }
    }
}

/// Changing the input convention keeps the geometry of the current design.
fn travel_editor(ui: &mut Ui, s: &mut AxisSpec, d: Option<&Dims>) {
    // The user may switch modes again before the background build finishes.
    let resolved = d.map(|d| (d.usable_travel, d.mechanical_travel, d.cover_extra)).or_else(|| {
        s.check().ok()?;
        let usable = s.usable_travel();
        let mechanical = s.mechanical_for(usable);
        Some((usable, mechanical, (mechanical - usable - 2.0 * s.room()).max(0.0)))
    });
    let before = s.travel_mode;
    let installed = s.cover.active_sides();
    let economy = installed.is_some() && s.cover.economy;
    let usable = "固定滑台可使用的移動距離，兩端餘量與端板內的護罩預留空間另計";
    let mechanical = "固定兩端板內距減去滑台長度。只有端板內的預留空間會扣減可用行程";
    section_with(ui, "①", "行程", |ui| {
        let choices = [(TravelMode::Usable, usable), (TravelMode::Mechanical, mechanical)];
        switch(ui, &mut s.travel_mode, &choices.map(|(m, hint)| (m, m.label_zh(), hint)));
    });
    let value = |mode| resolved.map(|(u, m, _)| if mode == TravelMode::Usable { u } else { m });
    if before != s.travel_mode && let Some(length) = value(s.travel_mode) {
        s.travel = length;
    }
    let (range, hint, other) = match s.travel_mode {
        TravelMode::Usable => (limits::TRAVEL, usable, TravelMode::Mechanical),
        TravelMode::Mechanical => (limits::MECHANICAL_TRAVEL, mechanical, TravelMode::Usable),
    };
    grid(ui, "travel", |ui| {
        number_row(ui, "行程輸入", &mut s.travel, " mm", range, 1.0, hint);
        number_row(ui, "每端餘量", &mut s.margin, " mm", limits::MARGIN, 0.2, "可用行程兩端各自預留的距離，若擋塊需要更多空間會自動增加");
        ui.label("換算結果");
        let mm = |v: Option<f64>| v.map_or_else(|| "—".into(), |v| format!("{} mm", plain(v, 3)));
        let formula = if economy { "機械行程 = 可用行程 ＋ 兩端實際餘量 ＋ 護罩補回合計" } else { "機械行程 = 可用行程 ＋ 兩端實際預留量 ＋ 護罩額外預留" };
        ui.strong(format!("{}　{}", other.label_zh(), mm(value(other)))).on_hover_text(formula);
        ui.end_row();
        if economy {
            let cover = d.and_then(|d| d.cover).or_else(|| resolved.and_then(|(u, _, _)| crate::cover::CoverDims::plan(s, u)));
            for (i, label) in ["尾端護罩", "馬達端護罩"].into_iter().enumerate() {
                if !s.cover.enabled(i) { continue; }
                ui.label(label);
                let text = cover.map_or_else(|| "—".into(), |c| format!("外移 {} mm，補回 {} mm", plain(c.extension[i], 3), plain(c.extra[i], 3)));
                ui.weak(text).on_hover_text(EXTENSION_HINT);
                ui.end_row();
            }
            ui.label("護罩補回合計");
            let effect = match s.travel_mode {
                TravelMode::Usable => "加到機械行程",
                TravelMode::Mechanical => "從可用行程扣除",
            };
            ui.strong(format!("{}（{effect}）", mm(resolved.map(|(_, _, extra)| extra)))).on_hover_text("延伸支架不足以收納護罩時，仍須留在端板內的總長度");
            ui.end_row();
        } else if let Some(sides) = installed {
            ui.label(match sides {
                CoverSides::Both => "護罩兩端合計",
                CoverSides::Tail => "尾端護罩預留",
                CoverSides::Motor => "馬達端護罩預留",
            });
            ui.weak(mm(resolved.map(|(_, _, extra)| extra))).on_hover_text("為收合護罩額外預留的總長度");
            ui.end_row();
        }
    });
}

/// All parameters of one axis. A previous model can still supply hints, but not a new travel input.
fn axis_editor(ui: &mut Ui, s: &mut AxisSpec, d: Option<Dims>, current: bool, role: Role, load: Carried) {
    let faces = role.faces();
    travel_editor(ui, s, d.as_ref().filter(|_| current));
    section(ui, "②", "底座");
    cards(
        ui,
        &mut s.base.kind,
        &[
            (BaseKind::Plate, "板材", Icon::Plate, "一塊板當底座，螺絲直接攻牙在板上"),
            (BaseKind::Extrusion, "鋁擠型", Icon::Extrusion, "歐規或日規鋁擠型當底座，用滑塊螺帽鎖附"),
        ],
    );
    let can_shoulder = s.supports_rail_shoulder();
    let single_guide = s.low_load();
    grid(ui, "base", |ui| {
        let b = &mut s.base;
        if b.kind == BaseKind::Plate {
            stock_row(ui, "base_stock", "底板材質", &mut b.material);
            number_row(ui, "板厚", &mut b.thickness, " mm", limits::THICKNESS, 0.1, "底板厚度");
            auto_row(ui, "板寬", &mut b.width, " mm", limits::WIDTH, d.as_ref().map(|d| d.base_width), "依導軌與傳動零件的位置自動決定");
            ui.label("安裝孔");
            if s.machining.base.grid.replaces_auto() {
                ui.weak("自訂孔陣（⑩ 加工細節）");
            } else {
                ui.checkbox(&mut b.mounting_holes, "M6 沉頭孔").on_hover_text("從上方鎖到機台的孔");
            }
            ui.end_row();
            if can_shoulder {
                ui.label("底板定位");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut b.rail_shoulder, "導軌承靠邊").on_hover_text("底板上的凸邊或定位銷貼靠導軌側面，導軌安裝面高度保持不變");
                    ui.weak(if single_guide { "單軌一側" } else { "兩軌各一側" });
                });
                ui.end_row();
                if b.rail_shoulder {
                    datum_rows(ui, "底板", &mut b.shoulder_kind, &mut b.shoulder_side, None);
                    number_row(ui, "承靠邊凸高", &mut b.shoulder_height, " mm", limits::SHOULDER_HEIGHT, 0.1, "從導軌安裝面向上量到凸邊或定位銷頂面");
                    match b.shoulder_kind {
                        DatumKind::Rib => {
                            rib_rows(ui, "底板", &mut b.shoulder_width, &mut b.rib, d.as_ref().and_then(|d| d.rail_rib));
                            if s.guide.kind == GuideKind::Rail {
                                number_row(ui, "貼軌保留寬", &mut b.shoulder_land, " mm", limits::SHOULDER_LAND, 0.05, "避讓滑塊時，從貼軌面起保留全高的寬度");
                                number_row(ui, "滑塊底部間隙", &mut b.shoulder_clearance, " mm", limits::SHOULDER_CLEARANCE, 0.05, "凸邊避讓面與滑塊底面之間要保留的最小垂直間隙");
                            }
                        }
                        DatumKind::Pin => {
                            let pins = d.as_ref().map_or(&[][..], |d| d.rail_pin_offsets.as_slice());
                            pin_rows(ui, "底板", [&mut b.pin_diameter, &mut b.pin_depth, &mut b.pin_clearance], [&mut b.pin_tail, &mut b.pin_motor], pins);
                            if s.guide.kind == GuideKind::Rail && s.guide.rail == RailModel::Mgn9h {
                                ui.label("");
                                ui.weak("MGN9H 定位銷最高凸出 1.8 mm");
                                ui.end_row();
                            }
                        }
                    }
                }
            }
        } else {
            series_rows(ui, "series", &mut b.series);
            if let Some(d) = d.as_ref() {
                ui.label("型錄");
                match catalog::catalog_section(b.series, d.cells, b.high) {
                    Some(k) => ui.weak(format!("{}　{} kg/m", k.name, k.mass)).on_hover_text(format!("慣性矩：橫著 {}、立著 {} cm⁴", plain(1e-4 * k.inertia[0], 2), plain(1e-4 * k.inertia[1], 2))),
                    None => ui.weak("查過的型錄沒有這個尺寸").on_hover_text("重量與慣性矩改用圖形計算；下單前請先確認買得到"),
                };
                ui.end_row();
            }
            auto_count(ui, "寬度格數", &mut b.wide, " 格", limits::CELLS, None, "例如 2080 平放是 4 格。自動時選剛好放得下滑軌的寬度");
            switch_row(ui, "高度格數", &mut b.high, &[(1, "1 格", "單層"), (2, "2 格", "雙層，剛性較高")]);
            switch_row(ui, "支數", &mut b.count, &[(0, "自動", "放不下時改用兩支"), (1, "單支", "一支寬的"), (2, "兩支", "左右各一支鋁擠型")]);
        }
    });
    section_with(ui, "③", "導軌", |ui| {
        if s.drive.kind == DriveKind::Screw {
            keep_guide_offset(s, |s| {
                switch(ui, &mut s.guide.low_load, &[(false, "雙軌", "兩支導軌分列螺桿兩側"), (true, "單軌（低負載）", "一支導軌搭配一支螺桿，適合輕載且偏心小的場合")]);
            });
        } else {
            ui.weak(if s.drive.kind == DriveKind::Rack { "齒輪齒條使用雙軌" } else { "皮帶傳動使用雙軌" });
        }
    });
    let single = s.low_load();
    let rails = s.guide_count();
    let g = &mut s.guide;
    let mut mount = g.active_mount();
    cards(
        ui,
        &mut mount,
        &[
            (Some(ShaftMount::Ends), "光軸", Icon::Shaft, "光軸兩端固定在端板上，搭配 SCS 直線軸承座"),
            (Some(ShaftMount::Supported), "SBR 導軌", Icon::Sbr, "鋁座全長支撐光軸，搭配開口式滑塊，限用板材底座"),
            (None, "線性滑軌", Icon::Rail, "方形滑軌配滾珠滑塊，剛性與精度較高"),
        ],
    );
    if mount != g.active_mount() {
        if let Some(m) = mount {
            (g.kind, g.shaft_mount) = (GuideKind::Shaft, m);
            let sizes = shaft_sizes(m);
            if !sizes.contains(&g.shaft_diameter) {
                g.shaft_diameter = sizes[0];
            }
        } else {
            g.kind = GuideKind::Rail;
        }
    }
    if mount == Some(ShaftMount::Supported) && s.base.kind == BaseKind::Extrusion {
        ui.horizontal(|ui| {
            ui.label("SBR 導軌需要板材底座");
            if ui.button("改用板材").clicked() {
                s.base.kind = BaseKind::Plate;
            }
        });
    }
    grid(ui, "guide", |ui| {
        match mount {
            None => list(ui, "rail", "型號", &mut g.rail, RailModel::ALL, |x| x.label_zh().into()),
            Some(ShaftMount::Ends) => list(ui, "shaft", "直徑", &mut g.shaft_diameter, shaft_sizes(ShaftMount::Ends), |x| format!("Ø{x} mm")),
            Some(ShaftMount::Supported) => {
                list(ui, "sbr", "SBR 型號", &mut g.shaft_diameter, shaft_sizes(ShaftMount::Supported), |x| format!("SBR{x}　Ø{x} mm"));
                let catalog = catalog::support(g.shaft_diameter);
                if g.shaft_diameter == 25.0 {
                    ui.label("SBR25 橫距快選");
                    ui.horizontal(|ui| {
                        for c in [35.0, 40.0] {
                            if ui.selectable_label(g.sbr_support().c == c, format!("{c} mm")).clicked() {
                                g.sbr_hole_spacing = if c == catalog.c { 0.0 } else { c };
                            }
                        }
                    });
                    ui.end_row();
                }
                auto_row(ui, "SBR 橫向孔距", &mut g.sbr_hole_spacing, " mm", 20.0..=110.0, Some(catalog.c), "支撐座同一截面兩安裝孔的中心距，自動時採型錄值");
                auto_row(ui, "SBR 縱向孔距", &mut g.sbr_hole_pitch, " mm", limits::SBR_PITCH, Some(catalog.pitch), "同一側相鄰安裝孔的中心距，兩端對稱留邊");
                auto_row(ui, "SBR 支撐座寬", &mut g.sbr_width, " mm", limits::SBR_WIDTH, Some(catalog.b), "支撐座最下方外寬，連動底板寬、承靠位置和支撐座斷面");
            }
        }
        let l = ui.label(if single { "滑塊數量" } else { "每軌滑塊" });
        ui.horizontal(|ui| {
            let (least, most) = (*limits::BLOCKS.start(), *limits::BLOCKS.end());
            if named(ui.add_enabled(g.blocks > least, egui::Button::new("−")), "減少滑塊").clicked() {
                g.blocks -= 1;
            }
            ui.add(DragValue::new(&mut g.blocks).range(limits::BLOCKS).speed(0.05).suffix(" 個")).labelled_by(l.id).on_hover_text("1 到 8 個，等距排列。越多壽命越長、抗翻轉越好，但滑台和底座也越長");
            if named(ui.add_enabled(g.blocks < most, egui::Button::new("+")), "增加滑塊").clicked() {
                g.blocks += 1;
            }
            ui.weak(format!("{}共 {} 個", if single { "單軌" } else { "兩軌" }, rails * g.blocks));
        });
        ui.end_row();
        let (label, range, hint) = if single {
            switch_row(
                ui,
                "螺桿配置",
                &mut g.split,
                &[
                    (false, "螺桿置中", "螺桿沿底座中心線安裝，導軌在一側"),
                    (true, "分置兩側", "導軌和螺桿分列底座中心線兩側。自動設定時可縮小底座和滑台寬度，手動指定的寬度會保留"),
                ],
            );
            ("軌心至螺桿", limits::SINGLE_SPACING, "導軌中心線到螺桿中心線的橫向距離")
        } else {
            ("導軌間距", limits::SPACING, "兩支導軌的中心距")
        };
        auto_row(ui, label, &mut g.spacing, " mm", range, d.as_ref().map(|d| d.spacing), hint);
    });
    if s.supports_block_shoulder() {
        let active_rail = s.block_datum_rail();
        grid(ui, "block_datum", |ui| {
            let c = &mut s.carriage;
            ui.label("滑台底面");
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.block_shoulder, "滑塊承靠邊").on_hover_text("只讓一排滑塊貼靠滑台底面的凸邊或定位銷，另一排不設承靠邊");
                if c.block_shoulder {
                    ui.weak("從此軸 +X 端看");
                }
            });
            ui.end_row();
            if c.block_shoulder {
                if !single {
                    ui.label("滑塊承靠排");
                    switch_of(ui, "滑塊承靠排 ", &mut c.datum_rail, &[
                        (DatumRail::Left, "左側", "從本軸 +X 端看，只靠左排滑塊（−Y）。單軸可按預覽的「右」查看"),
                        (DatumRail::Right, "右側", "從本軸 +X 端看，只靠右排滑塊（+Y）。單軸可按預覽的「右」查看"),
                    ]);
                    ui.end_row();
                }
                let row = if single { active_rail } else { c.datum_rail };
                datum_rows(ui, "滑台", &mut c.shoulder_kind, &mut c.shoulder_side, Some(row));
                number_row(ui, "滑塊有效凸高", &mut c.shoulder_height, " mm", limits::SHOULDER_HEIGHT, 0.1, "從滑塊頂面向下量到凸邊或定位銷末端。若有墊塊，總凸高會自動加上墊塊厚度");
                match c.shoulder_kind {
                    DatumKind::Rib => rib_rows(ui, "滑台", &mut c.shoulder_width, &mut c.rib, d.as_ref().and_then(|d| d.block_rib)),
                    DatumKind::Pin => {
                        let pins = d.as_ref().map_or(&[][..], |d| d.block_pin_offsets.as_slice());
                        pin_rows(ui, "滑台", [&mut c.pin_diameter, &mut c.pin_depth, &mut c.pin_clearance], [&mut c.pin_tail, &mut c.pin_motor], pins);
                    }
                }
            }
        });
    }
    section(ui, "④", "傳動");
    keep_guide_offset(s, |s| {
        let now = (s.drive.kind, (s.drive.kind == DriveKind::Screw).then(|| s.drive.screw.kind()));
        let mut kind = now;
        let screw = |k: ThreadKind| (DriveKind::Screw, Some(k));
        cards(
            ui,
            &mut kind,
            &[
                (screw(ThreadKind::Ball), "滾珠螺桿", Icon::Screw(ThreadKind::Ball), "精度與效率高、推力大；不會自鎖，垂直安裝要煞車"),
                (screw(ThreadKind::Trapezoidal), "梯形螺桿", Icon::Screw(ThreadKind::Trapezoidal), "便宜、導程小時會自鎖；效率較低，適合輕載"),
                (screw(ThreadKind::Square), "方形螺桿", Icon::Screw(ThreadKind::Square), "牙側是直的，同樣導程時效率比梯形略高；螺帽多半要訂製"),
            ],
        );
        cards(
            ui,
            &mut kind,
            &[
                ((DriveKind::Belt, None), "皮帶", Icon::Belt, "速度快、行程可以很長"),
                ((DriveKind::Rack, None), "齒輪齒條", Icon::Rack, "齒條接起來行程不受限，推力大；有背隙，不會自鎖。馬達跟著滑台移動"),
            ],
        );
        if kind != now {
            s.drive.kind = kind.0;
            if let Some(k) = kind.1 && s.drive.screw.kind() != k {
                s.drive.screw = s.drive.screw.like(k);
            }
            s.support_rack();
        }
    });
    let mut turned = false;
    if s.drive.kind == DriveKind::Rack {
        ui.label("齒型");
        let before = s.drive.rack_teeth;
        cards(
            ui,
            &mut s.drive.rack_teeth,
            &[
                (RackTeeth::Straight, "正常（直齒）", Icon::Teeth(RackTeeth::Straight), "齒和齒條垂直：現貨最多、最便宜，沒有軸向力；高速時較吵"),
                (RackTeeth::Helical, "斜齒", Icon::Teeth(RackTeeth::Helical), "齒是斜的，咬合平順安靜；會沿馬達軸推。KHK 有模數 2、3 現貨（螺旋角 15°），其他要訂製"),
                (RackTeeth::Herringbone, "人字齒", Icon::Teeth(RackTeeth::Herringbone), "左右兩半斜齒相對，平順而且軸向力互相抵消；沒有現貨，要訂製，小齒輪要對準中線"),
            ],
        );
        turned = before != s.drive.rack_teeth;
        if catalog::rack_of(&s.drive).custom {
            ui.weak(match s.drive.rack_teeth {
                RackTeeth::Helical => "這組斜齒要訂製；模數 2、3 配 15° 有現貨。",
                _ => "人字齒沒有現貨，齒條與小齒輪都要訂製；容許力是估計值。",
            });
        }
    }
    // a link decides where the belt and the motor are
    let link = role.link();
    let fixed = link != Link::Motors && s.drive.kind == DriveKind::Belt;
    if fixed {
        ui.weak(format!("{}：皮帶方向由連動方式決定，帶輪有自己的軸，馬達經聯軸器帶動。", link.label_zh()));
    } else if s.drive.kind == DriveKind::Belt {
        ui.label("皮帶方向");
        cards(
            ui,
            &mut s.drive.belt_plane,
            &[
                (BeltPlane::Vertical, "皮帶垂直", Icon::BeltPlane(BeltPlane::Vertical), "皮帶立著：上下兩股，帶輪軸和馬達軸是水平的"),
                (BeltPlane::Horizontal, "皮帶水平", Icon::BeltPlane(BeltPlane::Horizontal), "皮帶平躺：左右兩股等高，帶輪軸和馬達軸是直立的"),
            ],
        );
    }
    let mut thicker = turned;
    grid(ui, "drive", |ui| {
        let r = &mut s.drive;
        if r.kind == DriveKind::Screw {
            let kind = r.screw.kind();
            let all: Vec<ScrewModel> = ScrewModel::ALL.iter().copied().filter(|m| m.kind() == kind).collect();
            list(ui, "screw", kind.label_zh(), &mut r.screw, &all, |x| {
                let k = catalog::screw(x);
                if k.ball { format!("{}　Ø{} 導程 {} mm，Ca {} kN", k.name, k.d, k.lead, plain(1e-3 * k.rating, 1)) } else { format!("{}　Ø{} 導程 {} mm{}", k.name, k.d, k.lead, if k.holds { "，自鎖" } else { "" }) }
            });
        } else if r.kind == DriveKind::Rack {
            let before = (r.rack, r.rack_teeth, r.helix);
            let of = |x: RackModel, d: &Drive| catalog::rack_of(&Drive { rack: x, ..d.clone() });
            let now = r.clone();
            list(ui, "rack", "齒條", &mut r.rack, RackModel::ALL, |x| {
                let k = of(x, &now);
                let name = if k.custom { "訂製".to_string() } else { format!("KHK {}", k.name) };
                format!("{name}　模數 {} mm，寬 {} mm", k.module, k.width)
            });
            if r.rack_teeth != RackTeeth::Straight {
                auto_row(ui, "螺旋角", &mut r.helix, "°", limits::HELIX, Some(15.0), "齒的傾斜角。自動是 15°，KHK 模數 2、3 的斜齒齒條就是這個角度，改成別的要訂製。角度越大越平順，斜齒的軸向力也越大");
            }
            let pinions = catalog::pinions_of(r).1;
            if turned || before != (r.rack, r.rack_teeth, r.helix) {
                // not every rack has a pinion with these teeth
                if !pinions.iter().any(|p| p.teeth == r.pinion_teeth) {
                    r.pinion_teeth = 0;
                }
                thicker = true;
            }
            let k = catalog::rack_of(r);
            let present = d.as_ref().and_then(|d| d.rack.as_ref()).map(|k| k.teeth);
            let teeth: Vec<u32> = std::iter::once(0).chain(pinions.iter().map(|p| p.teeth)).collect();
            list(ui, "pinion", "小齒輪齒數", &mut r.pinion_teeth, &teeth, |z| match (z, present) {
                (0, Some(z)) => format!("自動（{z} 齒）"),
                (0, None) => "自動".into(),
                (z, _) => format!("{z} 齒　每轉 {} mm", plain(k.pitch() * z as f64, 1)),
            });
            let [soft, hard] = match (k.custom, k.teeth) {
                (true, _) => ["S45C，訂製", "S45C，訂製時指定齒面淬硬；小齒輪齒面的容許力約 5 倍"],
                (_, RackTeeth::Straight) => ["KHK SS 系列，S45C", "KHK SS 系列加 H：齒面高週波淬火，小齒輪齒面的容許力約 5 倍"],
                _ => ["KHK SH 系列，S45C", "KHK SH 系列加 H：齒面淬硬，小齒輪齒面的容許力約 4.5 倍"],
            };
            switch_row(ui, "小齒輪齒面", &mut r.pinion_hard, &[(false, "未淬硬", soft), (true, "淬硬", hard)]);
            ui.label("背隙");
            let hint = if k.custom { "同模數直齒的型錄值，僅供參考，實際以訂製規格為準。馬達板的固定孔是長孔，裝配時可以上下調整" } else { "型錄標示值。馬達板的固定孔是長孔，裝配時可以上下調整" };
            ui.weak(format!("{} ~ {} mm{}", k.backlash[0], k.backlash[1], if k.custom { "（參考）" } else { "" })).on_hover_text(hint);
            ui.end_row();
        } else {
            list(ui, "belt", "皮帶", &mut r.belt, BeltModel::ALL, |x| format!("{}　容許 {} N", x.label_zh(), catalog::belt(x).pull));
            auto_count(ui, "帶輪齒數", &mut r.pulley_teeth, " 齒", limits::TEETH, d.as_ref().map(|d| d.pulley_teeth), "帶動滑台的帶輪");
        }
    });
    if thicker {
        s.support_rack();
    }
    if s.drive.kind == DriveKind::Screw {
        if catalog::units(s.drive.screw).is_some() {
            ui.label("螺桿兩端的軸承");
            cards(
                ui,
                &mut s.drive.ends,
                &[
                    (ScrewEnds::Plates, "端板內裝軸承", Icon::Ends(ScrewEnds::Plates), "軸承直接裝進端板，馬達端用一對角接觸軸承；最省空間"),
                    (ScrewEnds::Units, "FK／FF 支撐座", Icon::Ends(ScrewEnds::Units), "買現成的支撐座鎖在端板外側，軸端照型錄加工"),
                ],
            );
        } else {
            s.drive.ends = ScrewEnds::Plates;
            ui.weak("這支螺桿太細，沒有合用的 FK／FF 支撐座；軸承裝在端板裡。");
        }
    }
    cover_editor(ui, s, d.as_ref().filter(|_| current));
    section(ui, "⑤", "馬達");
    let screw = s.drive.kind == DriveKind::Screw;
    let toothed = s.drive.kind == DriveKind::Rack;
    let flat = s.drive.kind == DriveKind::Belt && s.drive.belt_plane == BeltPlane::Horizontal;
    let m = &mut s.motor;
    if toothed {
        ui.weak("小齒輪直接裝在馬達軸上，馬達鎖在滑台邊緣，跟著滑台移動。");
    } else {
        cards(
        ui,
        &mut m.coupling,
        &[
            (Coupling::Direct, "直結", Icon::Direct, "馬達軸直接帶動螺桿或帶輪"),
            (Coupling::Belt, "皮帶偏置", Icon::BeltOffset, "馬達放在旁邊或下方，用皮帶帶動，可以改變減速比"),
            (Coupling::Gear, "齒輪偏置", Icon::GearOffset, "馬達放在旁邊或下方，用一對齒輪帶動，可以改變減速比"),
        ],
        );
    }
    let stepper = catalog::motor(m.model).stepper();
    let mut kind = stepper;
    cards(ui, &mut kind, &[(true, "步進", Icon::Motor(true), "便宜、低速扭矩大；可選開迴路或附編碼器的閉迴路"), (false, "伺服", Icon::Motor(false), "轉速高、有瞬間峰值扭矩，可以附煞車")]);
    if kind != stepper {
        m.model = like(m.model, |k| k.stepper() == kind);
    }
    grid(ui, "motor", |ui| {
        let series = catalog::motor(m.model).series;
        let mut chosen = series;
        let all: Vec<MotorSeries> = MotorSeries::ALL.iter().copied().filter(|x| models(*x).any(|k| catalog::motor(k).stepper() == kind)).collect();
        list(ui, "motor_series", "廠牌系列", &mut chosen, &all, |x| x.label_zh().into());
        if chosen != series {
            m.model = like(m.model, |k| k.series == chosen);
        }
        list(ui, "model", "型號", &mut m.model, &models(chosen).collect::<Vec<_>>(), motor_label);
        let k = catalog::motor(m.model);
        ui.label("尺寸");
        let holes = if k.stepper() { format!("孔距 {} mm", plain(k.holes, 2)) } else { format!("孔 PCD {} mm", plain(k.holes * std::f64::consts::SQRT_2, 1)) };
        ui.weak(format!("□{} 軸 Ø{}×{} 止口 Ø{} {holes}", k.size, k.shaft[0], k.shaft[1], k.pilot[0])).on_hover_text(format!("單位都是 mm。\n□ 法蘭邊長 {} mm\n軸 直徑 {} × 長 {} mm\n止口（定位凸緣）直徑 {} mm\n{holes}（固定螺絲孔）", k.size, k.shaft[0], k.shaft[1], k.pilot[0]));
        ui.end_row();
        if k.brake[0] > 0.0 {
            switch_row(ui, "煞車", &mut m.brake, &[(false, "無", "一般型"), (true, "附煞車", "斷電時夾住馬達軸；垂直安裝要選這個。馬達會變長")]);
        }
        if !toothed {
            switch_row(ui, match role { Role::Y(_) => "前後端", Role::Z(_) => "上下端", _ => "左右位置" }, &mut m.side, &role.ends());
        }
        let offset = !toothed && m.coupling != Coupling::Direct;
        if offset && (!flat || fixed && !role.on_side()) {
            let hint = if screw { "馬達折回，放在底座旁邊" } else { "馬達在端部外側" };
            switch_row(ui, "偏置方向", &mut m.offset, &if role.on_side() { [(Offset::Beside, "上下", "馬達在底座的上面或下面"), (Offset::Below, "背面", "馬達在底座背後")] } else { [(Offset::Beside, "水平（旁邊）", hint), (Offset::Below, "垂直（下方）", "馬達在底座下面，底座要墊高")] });
        }
        if !screw && !toothed && !offset && !fixed {
            let own = "帶輪有自己的軸和兩顆軸承，馬達只承受扭矩，不承受皮帶拉力";
            switch_row(ui, "帶輪", &mut m.pulley, &[(PulleyDrive::MotorShaft, "裝在馬達軸", "最簡單，皮帶拉力由馬達軸承受"), (PulleyDrive::Coupler, "經聯軸器", own)]);
        }
        if flat && !fixed || fixed && link == Link::Belt && !role.on_side() {
            let hang = "馬達朝下吊在端部，底座要墊高或讓那一端懸空";
            switch_row(ui, "上下位置", &mut m.level, &[(Level::Above, "上方", "馬達直立在端部上方"), (Level::Below, "下方", hang)]);
        }
        if !screw && !flat && !fixed || fixed && link == Link::Belt && role.on_side() || screw && offset && m.offset == Offset::Beside {
            switch_row(ui, "放在哪一面", &mut m.face, &faces);
        }
        if offset {
            ui.label("減速比");
            ui.horizontal(|ui| {
                ui.add(DragValue::new(&mut m.ratio).range(limits::RATIO).clamp_existing_to_range(false).speed(0.01).max_decimals(3).suffix(" : 1"))
                    .on_hover_text("馬達轉幾圈，螺桿或帶輪轉一圈。大於 1 是減速");
                for r in [1.0, 1.5, 2.0, 3.0] {
                    if ui.small_button(format!("{r}")).on_hover_text(format!("減速比 {r} : 1")).clicked() {
                        m.ratio = r;
                    }
                }
            });
            ui.end_row();
            let z = d.as_ref().map(|d| d.offset_teeth).filter(|z| z[0] > 0);
            auto_count(ui, "馬達端齒數", &mut m.motor_teeth, " 齒", limits::TEETH, z.map(|z| z[0]), "自動時依減速比和軸距決定");
            auto_count(ui, "從動端齒數", &mut m.driven_teeth, " 齒", limits::TEETH, z.map(|z| z[1]), "兩端都指定時，減速比由齒數決定");
            if m.coupling == Coupling::Gear {
                auto_row(ui, "模數", &mut m.module, " mm", limits::MODULE, d.as_ref().map(|d| d.module).filter(|v| *v > 0.0), "齒輪模數：節圓直徑 ÷ 齒數。兩個齒輪要相同");
            }
        }
        auto_row(ui, "馬達長度", &mut m.length, " mm", limits::MOTOR_LENGTH, Some(if m.brake && catalog::motor(m.model).brake[0] > 0.0 { catalog::motor(m.model).brake[0] } else { catalog::motor(m.model).length }), "馬達本體長度，依型錄填寫");
    });
    if m.coupled(s.drive.kind) || fixed {
        if m.coupling == Coupling::Direct {
            ui.add_space(4.0);
            ui.label(RichText::new("馬達座").size(14.5).strong());
            ui.add_space(2.0);
            cards(
                ui,
                &mut m.mount,
                &[
                    (MotorMount::Spacers, "支柱＋馬達板", Icon::MotorMount(MotorMount::Spacers), "用四根鋁間隔柱支撐獨立的馬達板，柱長依聯軸器尺寸調整"),
                    (MotorMount::OnePiece, "一體式馬達座", Icon::MotorMount(MotorMount::OnePiece), "整塊材料加工成 U 形馬達座，兩側開窗，方便安裝與調整聯軸器"),
                ],
            );
            if m.mount == MotorMount::OnePiece {
                let b = &mut m.bracket;
                let size = d.as_ref().and_then(|d| d.bracket);
                grid(ui, "motor_bracket", |ui| {
                    switch_row(ui, "鎖固法蘭", &mut b.flange, &[(false, "無法蘭", "用 M5 長螺絲貫穿側壁鎖固"), (true, "有法蘭", "法蘭向兩側外伸，可用 M5 短螺絲鎖固")]);
                    auto_row(ui, "側壁厚度", &mut b.wall, " mm", limits::BRACKET_WALL, size.map(|b| b.wall), "馬達座兩側的壁厚，兩側同步調整");
                    auto_row(ui, "馬達端厚度", &mut b.web, " mm", limits::BRACKET_WEB, size.map(|b| b.web), "固定馬達的端面厚度");
                    auto_row(ui, "開窗寬度", &mut b.window_width, " mm", limits::BRACKET_WINDOW, size.map(|b| b.window_width), "沿馬達軸方向的開口尺寸");
                    auto_row(ui, "開窗高度", &mut b.window_height, " mm", limits::BRACKET_WINDOW, size.map(|b| b.window_height), "垂直馬達軸方向的開口尺寸");
                });
                ui.weak("兩側開窗同步調整，窗寬沿馬達軸，窗高垂直於馬達軸。");
            }
        }
        ui.add_space(4.0);
        ui.label(RichText::new("聯軸器").size(14.5).strong());
        ui.add_space(2.0);
        let c = &mut m.coupler;
        let hints = [
            "一體式，沒有撓性。兩軸必須非常準地對齊",
            "一體式鋁件切出細槽，無背隙，適合小扭矩的步進馬達",
            "兩個輪轂夾著彈性梅花墊，能吸收衝擊，容許些微偏心",
            "兩個輪轂夾著薄鋼片，剛性高、無背隙，適合伺服馬達",
        ];
        let all: Vec<_> = CouplerKind::ALL.iter().zip(hints).map(|(k, hint)| (*k, k.label_zh(), Icon::Coupler(*k), hint)).collect();
        cards(ui, &mut c.kind, &all);
        grid(ui, "coupler", |ui| {
            let size = d.as_ref().map(|d| d.coupler).filter(|c| c[0] > 0.0);
            auto_row(ui, "外徑", &mut c.diameter, " mm", limits::COUPLER_DIAMETER, size.map(|c| c[0]), "自動時選裝得下兩支軸、扭矩也足夠的最小尺寸");
            auto_row(ui, "長度", &mut c.length, " mm", limits::COUPLER_LENGTH, size.map(|c| c[1]), "聯軸器全長");
        });
    }
    // the motor on the carriage passes along its whole side
    s.suit_rack();
    section(ui, "⑥", "極限開關");
    if toothed {
        ui.weak("齒條和馬達佔了一面，極限開關裝在另一面。");
    }
    grid(ui, "limits", |ui| {
        let l = &mut s.limits;
        let ends = match role {
            Role::Y(_) => ["前極限", "後極限"],
            Role::Z(_) => ["下極限", "上極限"],
            _ => ["左極限", "右極限"],
        };
        switch_row(
            ui,
            "種類",
            &mut l.kind,
            &[(SwitchKind::Microswitch, "滾輪微動", "SS-5GL2 滾輪臂微動開關"), (SwitchKind::Inductive, "M8 近接", "M8 電感式近接開關，不接觸")],
        );
        for (one, label) in [(&mut l.left, ends[0]), (&mut l.right, ends[1])] {
            ui.horizontal(|ui| {
                named(ui.checkbox(&mut one.enabled, label), label);
            });
            ui.add_enabled_ui(one.enabled && !toothed, |ui| switch(ui, &mut one.face, &faces));
            ui.end_row();
        }
        number_row(ui, "觸發位置", &mut l.overtravel, " mm", limits::OVERTRAVEL, 0.1, "超出可用行程多少時觸發");
    });
    section(ui, "⑦", "行程兩端擋塊");
    grid(ui, "stops", |ui| {
        let t = &mut s.stops;
        switch_row(
            ui,
            "材質",
            &mut t.kind,
            &[(StopKind::None, "不裝", "只靠極限開關"), (StopKind::Urethane, "優力膠", "PU 90A，會壓縮、吸收撞擊"), (StopKind::Nylon, "尼龍", "PA6，硬、定位明確，但幾乎不吸震")],
        );
        if t.kind != StopKind::None {
            switch_row(ui, "形狀", &mut t.shape, &[(StopShape::Round, "圓形", "圓柱，沿軸向受壓"), (StopShape::Square, "方形", "方塊")]);
            let now = d.as_ref().map(|d| d.stop).filter(|v| v[0] > 0.0);
            auto_row(ui, if t.shape == StopShape::Round { "直徑" } else { "邊長" }, &mut t.size, " mm", limits::STOP_SIZE, now.map(|v| v[0]), "每端兩顆，左右對稱");
            auto_row(ui, "擋塊長度", &mut t.length, " mm", limits::STOP_LENGTH, now.map(|v| v[1]), "沿軸向；不能大於直徑或邊長。底座會自動加長，讓極限開關先觸發");
        }
    });
    section(ui, "⑧", "負載");
    grid(ui, "load", |ui| {
        let l = &mut s.load;
        number_row(ui, load.0, &mut l.mass, " kg", 0.0..=1000.0, 0.1, load.1);
        number_row(ui, "速度", &mut l.speed, " mm/s", 1.0..=5000.0, 1.0, "要跑多快");
        number_row(ui, "加速度", &mut l.acceleration, " mm/s²", 1.0..=50000.0, 10.0, "加減速的快慢");
        number_row(ui, "切削力", &mut l.force, " N", 0.0..=50000.0, 1.0, "與移動方向相反的外力，例如切削力");
        if role == Role::Alone {
            ui.label("安裝方向");
            switch(ui, &mut l.mounting, &[(Mounting::Horizontal, "水平", "平放"), (Mounting::Vertical, "垂直", "直立；馬達要撐住全部重量")]);
            ui.end_row();
        }
    });
    if role == Role::Alone {
        cutting(ui, &mut s.cutting, false);
    }
    crate::engineering::editor(ui, s, role == Role::Alone);
    section(ui, "⑨", "滑台");
    grid(ui, "carriage", |ui| {
        let size = d.as_ref().map(|d| d.carriage);
        let c = &mut s.carriage;
        auto_row(ui, "長度", &mut c.length, " mm", limits::CARRIAGE, size.map(|s| s[0]), "沿著行程方向");
        auto_row(ui, "寬度", &mut c.width, " mm", limits::CARRIAGE, size.map(|s| s[1]), "垂直於行程方向");
        auto_row(ui, "厚度", &mut c.thickness, " mm", limits::CARRIAGE_THICKNESS, size.map(|s| s[2]), "依滑塊螺絲大小決定");
        stock_row(ui, "carriage_stock", "滑台材質", &mut c.material);
        stock_row(ui, "plates_stock", "其他板件材質", &mut s.plates);
    });
    crate::machining::editor(ui, s);
}

impl App {
    pub(super) fn editor_panel(&mut self, ui: &mut Ui) {
        egui::ScrollArea::both().id_salt(("editor", self.page as usize)).auto_shrink([false, false]).show(ui, |ui| {
            // keep the content clear of the floating scroll bar
            ui.set_max_width(ui.available_width() - 8.0);
            let shown = self.shown().cloned();
            let current = self.machine().is_some();
            let dims = |k: usize| shown.as_ref().and_then(|m| m.nth(k)).map(|m| m.layout.dims.clone());
            match self.page {
                Page::Axis => axis_editor(ui, &mut self.axis, dims(0), current, Role::Alone, LOAD),
                Page::Table => {
                    table_editor(ui, &mut self.table, shown.as_ref().and_then(|m| m.table()).map(|t| &t.dims));
                    axes_editor(ui, &mut self.chosen, &mut self.table, None, &dims, current);
                }
                Page::Xyz => {
                    let xyz = shown.as_ref().and_then(|m| m.xyz());
                    let s = &mut self.xyz;
                    xyz_editor(ui, s, xyz.map(|t| &t.dims));
                    if !s.split() {
                        table_editor(ui, &mut s.table, xyz.and_then(|t| t.table.as_ref()).map(|t| &t.dims));
                    }
                    let (mount, to) = (s.mount, Ahead::of(s));
                    axes_editor(ui, &mut self.chosen, &mut s.table, Some((&mut s.z, mount, to)), &dims, current);
                }
            }
            ui.add_space(10.0);
        });
    }
}

/// The parameters of one of the axes. `z`: the third one, how they carry each other, and where it looks.
fn axes_editor(ui: &mut Ui, chosen: &mut usize, t: &mut TableSpec, z: Option<(&mut AxisSpec, ZMount, Ahead)>, dims: &dyn Fn(usize) -> Option<Dims>, current: bool) {
    ui.add_space(8.0);
    let mount = z.as_ref().map(|z| z.1);
    let two = t.kind == TableKind::H && !t.linked();
    if *chosen == 2 && !two || *chosen == 3 && z.is_none() {
        *chosen = 0;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("單軸設定").size(16.0).strong());
        let mut all = match mount {
            Some(ZMount::YzApart) => vec![(0, "X 軸", "下面單獨移動工件的軸")],
            Some(ZMount::XzApart) => vec![(0, "X 軸", "架在龍門上、裝著 Z 的軸")],
            _ if two => vec![(0, "X1（前）", "下面前面的軸"), (2, "X2（後）", "下面後面的軸；馬達的位置可以和 X1 不同，其他零件相同")],
            _ => vec![(0, "X 軸（下）", if t.linked() { "下面的兩支軸，兩支相同" } else { "下面的軸" })],
        };
        all.push(match mount {
            None => (1, "Y 軸（上）", "上面的軸，負載裝在它的滑台上"),
            Some(ZMount::OnY) => (1, "Y 軸（上）", "上面的軸，Z 軸裝在它的滑台上"),
            Some(ZMount::Apart) => (1, "Y 軸（上）", "上面的軸，工件在它的滑台上"),
            Some(ZMount::YzApart) => (1, "Y 軸", "在 X 後面、裝著 Z 的軸"),
            Some(ZMount::XzApart) => (1, "Y 軸", "下面單獨移動工件的軸"),
        });
        if z.is_some() {
            all.push((3, "Z 軸", "上下移動的軸"));
        }
        switch(ui, chosen, &all);
    });
    if *chosen != 3 {
        let copy = ui.button(match *chosen { 2 => "把 X2 軸的機構套用到 Y 軸", 1 => "把 Y 軸的機構套用到 X 軸", _ => "把 X 軸的機構套用到 Y 軸" }).on_hover_text("套用底座、導軌、傳動、伸縮護罩、馬達、極限開關、擋塊與滑台。保留目標軸的行程輸入模式、行程值與負載").clicked();
        if copy {
            let from = match *chosen { 2 => t.second().0, 1 => t.y.clone(), _ => t.x.clone() };
            let to = if *chosen == 1 { &mut t.x } else { &mut t.y };
            *to = AxisSpec { travel_mode: to.travel_mode, travel: to.travel, load: to.load.clone(), ..from };
        }
    }
    let [x_load, y_load] = match mount {
        None => [BESIDES_Y, LOAD],
        Some(ZMount::OnY) => [BESIDES_Y, BESIDES_Z],
        Some(ZMount::Apart) => [BESIDES_Y, WORKPIECE],
        Some(ZMount::YzApart) => [WORKPIECE, BESIDES_Z],
        Some(ZMount::XzApart) => [BESIDES_Z, WORKPIECE],
    };
    let link = if t.linked() { t.link } else { Link::Motors };
    let d = dims(*chosen).or_else(|| dims(0));
    ui.push_id(*chosen, |ui| match (*chosen, z) {
        (3, Some((z, _, to))) => axis_editor(ui, z, d, current, Role::Z(to), ("負載重量", "裝在 Z 滑台上的東西：主軸、夾爪、點膠頭等，不含滑台本身")),
        (1, _) => axis_editor(ui, &mut t.y, d, current, Role::Y(t.y_pose), y_load),
        (2, _) => {
            // where the motor is belongs to X2, everything else to both
            let (mut s, pose) = t.second();
            ui.weak("馬達的左右、放在哪一面、偏置方向與皮帶方向只屬於 X2，其他和 X1 共用。");
            axis_editor(ui, &mut s, d, current, Role::X(pose, link), x_load);
            let q = Second::of(&s, pose);
            let own = Second::of(&t.x, t.x_pose);
            if q != t.x2.unwrap_or(own) {
                t.x2 = Some(q);
            }
            (s.motor.side, s.motor.face, s.motor.offset, s.motor.level, s.drive.belt_plane) = (own.side, own.face, own.offset, own.level, own.belt_plane);
            s.suit_rack();
            t.x = s;
        }
        _ => keep_second(t, |t| axis_editor(ui, &mut t.x, d, current, Role::X(t.x_pose, link), x_load)),
    });
}

/// How the three axes are put together, without what belongs to a table of X and Y.
fn xyz_editor(ui: &mut Ui, s: &mut XyzSpec, d: Option<&XyzDims>) {
    section(ui, "", "三軸的組合方式");
    let mut mount = s.mount;
    let all = [
        (ZMount::OnY, "Z 搭在 Y 上", Icon::Mount(ZMount::OnY), "X 帶著 Y、Y 帶著 Z，工件不動"),
        (ZMount::Apart, "Z 獨立於 XY", Icon::Mount(ZMount::Apart), "XY 平台移動工件，Z 軸裝在自己的機架上"),
        (ZMount::YzApart, "X 獨立、YZ 一起", Icon::Mount(ZMount::YzApart), "X 軸單獨移動工件；Y 軸在 X 後面，用三角架帶著 Z，不跨過 X"),
        (ZMount::XzApart, "Y 獨立、XZ 一起", Icon::Mount(ZMount::XzApart), "龍門型：Y 軸單獨移動工件；X 軸固定在加高的立柱上，帶著 Z"),
    ];
    for row in all.chunks(2) {
        cards(ui, &mut mount, row);
    }
    if mount != s.mount {
        if matches!(mount, ZMount::XzApart | ZMount::YzApart) {
            s.stand.kind = StandKind::Portal;
        }
        s.arrange(mount);
        s.stiffen();
    }
    let split = s.split();
    let xz = s.mount == ZMount::XzApart;
    let behind = s.mount == ZMount::YzApart;
    if split {
        let mut place = |ui: &mut Ui, x: bool, low: bool, only: Option<Pose>| {
            let t = &mut s.table;
            let (name, a, pose) = if x { ("X", &mut t.x, &mut t.x_pose) } else { ("Y", &mut t.y, &mut t.y_pose) };
            let title = if low { format!("{name} 軸（下，單獨移動工件）") } else if behind { format!("{name} 軸（在 X 後面，裝著 Z）") } else { format!("{name} 軸（架在上面，裝著 Z）") };
            let mut q = Second::of(a, *pose);
            placing(ui, name, &title, a, &mut q, Link::Motors, only);
            *pose = q.pose;
            put(a, q);
        };
        place(ui, !xz, true, Some(Pose::Flat));
        place(ui, xz, false, behind.then_some(Pose::Flat));
    }
    ui.label(RichText::new("Z 軸").strong());
    ui.horizontal(|ui| {
        ui.label("馬達");
        switch_of(ui, "Z 馬達", &mut s.z.motor.side, &[(Side::Right, "在上端", "馬達在 Z 軸的上端"), (Side::Left, "在下端", "馬達在 Z 軸的下端，離工件較近")]);
    });
    let (free, carrier) = (s.mount == ZMount::Apart || !behind && s.beam().1 == Pose::Flat, if xz { "X" } else { "Y" });
    grid(ui, "xyz", |ui| {
        if free {
            let both = if xz { [(Side::Right, "朝前", "Z 滑台面朝 −Y"), (Side::Left, "朝後", "Z 滑台面朝 +Y")] } else { [(Side::Left, "朝左", "Z 滑台面朝 −X"), (Side::Right, "朝右", "Z 滑台面朝 +X")] };
            switch_row(ui, "Z 滑台面", &mut s.look, &both);
        } else {
            ui.label("Z 滑台面");
            let why = if behind { "Z 在 Y 軸的前端，固定朝前".to_string() } else { format!("{carrier} 軸立著時，Z 軸裝在它的滑台面上，方向相同") };
            ui.weak(if xz || behind { "朝前 (−Y)" } else { "朝右 (+X)" }).on_hover_text(why);
            ui.end_row();
        }
        let hint = match s.mount {
            ZMount::OnY => "Z 滑台在最低點時，它的下緣離機台面多高。自動時盡量往下掛",
            ZMount::YzApart => "Z 滑台在最低點時，它的下緣離 X 滑台面多高。自動時 Z 軸固定部分下面留 50 mm",
            _ => "Z 滑台在最低點時，它的下緣離 Y 滑台面多高。自動時 Z 軸固定部分下面留 50 mm",
        };
        auto_row(ui, "Z 下方淨空", &mut s.room, " mm", limits::ROOM, d.map(|d| d.room[0]), hint);
        number_row(ui, "Z 負載重心", &mut s.load_height, " mm", limits::LOAD_HEIGHT, 1.0, "Z 負載的重心離 Z 滑台面多遠，用來計算滑塊的偏心負荷；主軸或夾爪的中心就在這裡");
        if split {
            number_row(ui, "工件重心", &mut s.table.load_height, " mm", limits::LOAD_HEIGHT, 1.0, "工件的重心離下面那支軸的滑台面多高");
        }
        auto_row(ui, "Z 連接板厚度", &mut s.plate, " mm", limits::PLATE, d.map(|d| d.plate), "安裝板、連接板、直立板與肋板共用的板厚");
        stock_row(ui, "xyz_stock", "Z 連接件材質", &mut s.material);
    });
    cutting(ui, &mut s.cutting, true);
    if s.mount == ZMount::OnY {
        return;
    }
    section(ui, "", match s.mount {
        ZMount::Apart => "Z 軸的機架",
        ZMount::XzApart => "X 軸的機架",
        _ => "Y 軸的墊高（在 X 後面）",
    });
    let k = &mut s.stand;
    if behind {
        let mut chosen = (!k.on_floor).then_some(k.kind);
        let kinds = [
            (None, "不墊高", Icon::Behind(None), "Y 底座直接鎖在機台面，最穩；三角架的直樑比較長"),
            (Some(StandKind::Portal), "前後兩柱", Icon::Behind(Some(StandKind::Portal)), "兩支立柱一前一後撐住 Y 底座，都在 X 後面"),
            (Some(StandKind::Column), "單柱", Icon::Behind(Some(StandKind::Column)), "只有一支立柱撐在 Y 底座中間，比較軟"),
        ];
        cards(ui, &mut chosen, &kinds);
        k.on_floor = chosen.is_none();
        k.kind = chosen.unwrap_or(k.kind);
    } else {
        let kinds = [
            (StandKind::Portal, "龍門", Icon::Stand(StandKind::Portal), "兩支立柱跨過下面的軸，剛性好"),
            (StandKind::Column, "單柱懸臂", Icon::Stand(StandKind::Column), "只有一支立柱，三面開放，但比較軟"),
        ];
        cards(ui, &mut k.kind, &kinds);
    }
    let floor = behind && k.on_floor;
    let raised = if floor { "Z 再加高" } else { "立柱加高" };
    grid(ui, "stand", |ui| {
        if k.kind == StandKind::Column && !behind {
            switch_row(ui, "立柱位置", &mut k.place, &if xz { [(Face::Front, "左側", "−X 那一側"), (Face::Back, "右側", "+X 那一側")] } else { [(Face::Front, "前側", "−Y 那一側"), (Face::Back, "後側", "+Y 那一側")] });
        }
        if behind {
            ui.label("Z 斜撐");
            ui.checkbox(&mut k.brace, "加斜撐").on_hover_text("三角架兩側各一支斜撐，從 Z 背後直樑的頂端拉到 Y 滑台上橫樑的尾端");
            ui.end_row();
        }
        series_rows(ui, "stand_series", &mut k.series);
        let (along, across) = if xz { ("寬度格數 (Y)", "寬度格數 (X)") } else { ("寬度格數 (X)", "寬度格數 (Y)") };
        switch_row(ui, along, &mut k.wide, &[(1, "1 格", "單格"), (2, "2 格", "雙格，較穩")]);
        switch_row(ui, across, &mut k.high, &[(2, "2 格", if behind { "立柱前後兩格，三角架橫樑高兩格" } else { "立柱沿橫樑方向兩格" }), (3, "3 格", "比較硬"), (4, "4 格", "最硬")]);
        if s.room == 0.0 {
            number_row(ui, raised, &mut k.raise, " mm", limits::RAISE, 1.0, if floor { "Z 在直樑上再往上移多少，讓下面放得下更高的工件；橫樑不會變高" } else { "立柱比需要的最小高度再高多少，讓下面放得下更高的工件" });
        } else {
            ui.label(raised);
            ui.weak("由上面的「Z 下方淨空」決定").on_hover_text("把 Z 下方淨空改回自動，就可以直接填要加高多少");
            ui.end_row();
        }
        if let Some(d) = d.and_then(|d| d.stand.as_ref()) {
            ui.label(if floor { "三角架" } else { "立柱長度" });
            let frame = d.frame.as_ref().map(|f| {
                let post = if floor { String::new() } else { format!("{} mm；三角架", plain(d.post, 1)) };
                format!("{post}直樑 {} mm、橫樑 {} mm", plain(f.upright[0], 0), plain(f.beam[0], 0))
            });
            ui.weak(frame.unwrap_or_else(|| format!("{} mm，{} {} mm", plain(d.post, 1), if k.kind == StandKind::Portal { "柱間淨寬" } else { "中心到立柱" }, plain(d.throat, 1))));
            ui.end_row();
        }
    });
}

/// Changes the first lower axis. The second one stays as it is, also if it was like the first one until now.
fn keep_second(t: &mut TableSpec, change: impl FnOnce(&mut TableSpec)) {
    let before = Second::of(&t.x, t.x_pose);
    change(t);
    if t.kind == TableKind::H && !t.linked() && t.x2.is_none() && Second::of(&t.x, t.x_pose) != before {
        t.x2 = Some(before);
    }
}

/// How one axis lies, and where its motor is. `only`: there is no choice how it lies.
fn placing(ui: &mut Ui, label: &str, title: &str, x: &AxisSpec, q: &mut Second, link: Link, only: Option<Pose>) {
    ui.label(RichText::new(title).strong());
    let names = [format!("{label} 橫著"), format!("{label} 立著")];
    let up = upright(x, q.pose);
    let before = q.pose;
    if let Some(pose) = only {
        q.pose = pose;
    } else {
        cards(
            ui,
            &mut q.pose,
            &[
                (Pose::Flat, &names[0], Icon::Pose(Pose::Flat), "平放，滑台朝上"),
                (Pose::OnSide, &names[1], Icon::Pose(Pose::OnSide), "繞行程方向轉 90°，滑台朝側面；底座抗下垂較強"),
            ],
        );
    }
    let belt = x.drive.kind == DriveKind::Belt;
    if belt && link == Link::Motors && q.pose != before {
        // the motor stays as it was seen
        set_upright(&mut q.belt_plane, q.pose, up);
    }
    let of = format!("{label} ");
    ui.horizontal(|ui| {
        ui.label("馬達");
        let ends = if label == "Y" { [(Side::Left, "在前端", "馬達在 Y 軸的前端 (−Y)"), (Side::Right, "在後端", "馬達在 Y 軸的後端 (+Y)")] } else { [(Side::Left, "在左", "馬達在軸的左端 (−X)"), (Side::Right, "在右", "馬達在軸的右端 (+X)")] };
        switch_of(ui, &format!("{of}馬達"), &mut q.side, &ends);
        ui.add_space(8.0);
        if !belt {
            let why = if x.drive.kind == DriveKind::Rack { "齒輪齒條的馬達裝在滑台邊緣，跟著滑台移動" } else { "螺桿傳動的馬達沿著螺桿方向，只能橫躺；改用皮帶傳動才可以直立" };
            ui.weak("橫躺").on_hover_text(why);
        } else if link != Link::Motors {
            ui.weak(if up { "直立" } else { "橫躺" }).on_hover_text("連動時由連動方式決定");
        } else {
            let mut stands = upright(&AxisSpec { drive: Drive { belt_plane: q.belt_plane, ..x.drive.clone() }, ..x.clone() }, q.pose);
            let was = stands;
            switch_of(ui, &format!("{of}馬達"), &mut stands, &[(false, "橫躺", "馬達軸是水平的"), (true, "直立", "馬達軸是垂直的")]);
            if stands != was {
                set_upright(&mut q.belt_plane, q.pose, stands);
            }
        }
    });
    ui.add_space(4.0);
}

/// Puts the place of the motor back into the spec of an axis.
fn put(s: &mut AxisSpec, q: Second) {
    (s.motor.side, s.drive.belt_plane) = (q.side, q.belt_plane);
}

/// How the axes of a table are put together.
fn table_editor(ui: &mut Ui, t: &mut TableSpec, d: Option<&TableDims>) {
    section(ui, "", "平台型式");
    cards(
        ui,
        &mut t.kind,
        &[
            (TableKind::Cross, "十字型", Icon::Table(TableKind::Cross), "Y 軸橫跨在 X 軸的滑台上"),
            (TableKind::H, "H 型", Icon::Table(TableKind::H), "左右兩支 X 軸撐住 Y 軸的兩端"),
        ],
    );
    if t.kind == TableKind::H {
        ui.label("兩支 X 軸的連動");
        let before = t.link;
        cards(
            ui,
            &mut t.link,
            &[
                (Link::Motors, "兩顆馬達", Icon::Link(Link::Motors), "兩支 X 軸各有一顆馬達，由控制器同步"),
                (Link::Belt, "長皮帶", Icon::Link(Link::Belt), "一顆馬達，用一條長的環形皮帶把轉動傳到另一支 X 軸。螺桿和皮帶傳動都可以用，齒輪齒條會自動改成皮帶"),
                (Link::Shaft, "長軸", Icon::Link(Link::Shaft), "一顆馬達，用一支長軸接起兩支 X 軸的帶輪。X 軸要用皮帶傳動，選了會自動改成皮帶"),
            ],
        );
        if t.link == Link::Shaft && before != Link::Shaft || t.link == Link::Belt && before != Link::Belt && t.x.drive.kind == DriveKind::Rack {
            keep_guide_offset(&mut t.x, |x| x.drive.kind = DriveKind::Belt);
        }
        let k = d.and_then(|d| d.link.as_ref()).filter(|k| k.kind == t.link);
        if t.link == Link::Belt {
            grid(ui, "link", |ui| {
                list(ui, "link_belt", "皮帶型號", &mut t.link_belt, BeltModel::ALL, |x| format!("{}　容許 {} N", x.label_zh(), catalog::belt(x).pull));
                auto_count(ui, "連動帶輪", &mut t.link_teeth, " 齒", limits::TEETH, k.map(|k| k.teeth), "兩支 X 軸上的連動帶輪，齒數相同");
                if let Some(k) = k {
                    ui.label("皮帶長度");
                    ui.weak(format!("{} 齒 {} mm，{}", k.belt_teeth, plain(k.length, 1), if k.stock { "現成長度" } else { "訂製接合" }));
                    ui.end_row();
                }
            });
        } else if t.link == Link::Shaft {
            grid(ui, "link", |ui| {
                auto_row(ui, "長軸直徑", &mut t.link_shaft, " mm", limits::LINK_SHAFT, k.map(|k| k.shaft), "自動時選不會甩動、扭轉也夠小的最小直徑");
                if let Some(k) = k {
                    ui.label("長軸長度");
                    ui.weak(format!("{} mm，兩端各一個 Ø{} mm 聯軸器", plain(k.length, 1), plain(k.coupler[0], 1)));
                    ui.end_row();
                }
            });
        }
    }
    let two = t.kind == TableKind::H && !t.linked();
    let link = if t.linked() { t.link } else { Link::Motors };
    let (second, second_pose) = t.second();
    keep_second(t, |t| {
        let x = t.lower();
        let mut q = Second::of(&t.x, t.x_pose);
        placing(ui, if two { "X1" } else { "X" }, if two { "X1 軸（下，前面）" } else { "X 軸（下）" }, &x, &mut q, link, None);
        t.x_pose = q.pose;
        put(&mut t.x, q);
    });
    if two {
        let own = Second::of(&second, second_pose);
        let mut q = own;
        placing(ui, "X2", "X2 軸（下，後面）", &second, &mut q, link, None);
        if q != own {
            t.x2 = Some(q);
        }
        if t.mixed() {
            grid(ui, "raise", |ui| {
                switch_row(
                    ui,
                    "橫著那支的墊高",
                    &mut t.raise,
                    &[(Raise::Base, "底板墊高", "整支軸用墊高座墊起來；滑台輕，加速快"), (Raise::Carriage, "滑座墊高", "軸貼著機台，墊高裝在滑台上；底座穩，但滑台比較重、比較高")],
                );
            });
        }
    }
    let mut q = Second::of(&t.y, t.y_pose);
    placing(ui, "Y", "Y 軸（上）", &t.y, &mut q, Link::Motors, None);
    t.y_pose = q.pose;
    put(&mut t.y, q);
    grid(ui, "table", |ui| {
        if t.kind == TableKind::H {
            auto_row(ui, "兩腳間距", &mut t.leg_distance, " mm", limits::LEGS, d.map(|d| d.legs).filter(|v| *v > 0.0), "兩個連接板中心的距離。自動時盡量靠近 Y 軸兩端");
        }
        auto_row(ui, "連接板厚度", &mut t.plate, " mm", limits::PLATE, d.map(|d| d.plate), "連接板、直立板、肋板與腳座共用的板厚");
        stock_row(ui, "table_stock", "連接件材質", &mut t.material);
        number_row(ui, "負載重心", &mut t.load_height, " mm", limits::LOAD_HEIGHT, 1.0, "負載的重心離 Y 滑台面多遠，用來計算滑塊的偏心負荷");
    });
    cutting(ui, &mut t.cutting, false);
}
