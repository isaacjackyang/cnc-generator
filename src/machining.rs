//! Plate machining. Positions use the part's own drawing axes, +X towards the motor.
//! A custom grid is exact. Auto holes may move around it, but a manual bore never moves.
use crate::catalog::{M2, M3, M4, M5, M6, M8, M10, M12, Metric};
use crate::geom::{V3, plain, v2, v3};
use crate::params::{AxisSpec, BaseKind, DatumKind};
use crate::solids::{Body, Path, WALL, round};
use eframe::egui::{self, Ui};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Machining {
    pub base: PlateMachining,
    pub carriage: PlateMachining,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PlateMachining {
    pub corner: Corner,
    pub root: Root,
    pub grid: HoleGrid,
    pub tolerances: Tolerances,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    /// Original profile, square on the base and R4 on the carriage.
    #[default]
    Standard,
    Square,
    Chamfer,
    Round,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Corner {
    pub kind: Edge,
    /// Radius or setback on each side of a 45 degree corner [mm].
    pub size: f64,
}

impl Default for Corner {
    fn default() -> Self {
        Self { kind: Edge::Standard, size: 2.0 }
    }
}

impl Corner {
    pub(crate) fn size(self, carriage: bool) -> f64 {
        match self.kind {
            Edge::Standard if carriage => 4.0,
            Edge::Square | Edge::Standard => 0.0,
            _ => self.size,
        }
    }

    pub(crate) fn outline(self, l: f64, w: f64, carriage: bool) -> Result<Path, String> {
        let r = self.size(carriage);
        if 2.0 * r >= l.min(w) - 1e-6 {
            return Err("四角尺寸過大，請將 C 或 R 設定為短邊長度的一半以下（machining.corner.size）".into());
        }
        Ok(if self.kind == Edge::Chamfer { Path::chamfered(l, w, r) } else { Path::rounded(l, w, r) })
    }

    pub(crate) fn clips(self, carriage: bool, end: f64, edge: f64) -> bool {
        let r = self.size(carriage);
        if edge <= 0.0 {
            return true;
        }
        if end >= r || edge >= r {
            return false;
        }
        if self.kind == Edge::Chamfer { end + edge <= r + 1e-8 } else { (r - end).hypot(r - edge) >= r - 1e-8 }
    }
}

/// A longitudinal undercut on the contact side of a raised rib.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Root {
    pub enabled: bool,
    /// Distance cut into the rib from the contact face [mm].
    pub inset: f64,
    /// From the seating plane to the first full-width section [mm].
    pub height: f64,
}

impl Default for Root {
    fn default() -> Self {
        Self { enabled: false, inset: 0.5, height: 0.4 }
    }
}

/// Drawing limits for a machined relief, in mm. y[0] is always the contact face.
#[derive(Clone, Copy, Debug)]
pub struct Relief {
    pub x: [f64; 2],
    pub y: [f64; 2],
    pub height: f64,
    pub back: bool,
}

impl Root {
    pub(crate) fn relief(self, x: [f64; 2], face: f64, dir: f64, back: bool) -> Relief {
        Relief { x, y: [face, face + dir * self.inset], height: self.height, back }
    }
    /// Starts the contact flank in YZ, travelling from the seat towards the crown.
    pub(crate) fn flank(self, face: f64, dir: f64, seat: f64, crown: f64, width: f64, min_height: f64) -> Result<Vec<V3>, String> {
        let mut points = vec![];
        if self.enabled {
            if width - self.inset < WALL - 1e-9 || min_height - self.height < 0.1 - 1e-9 {
                return Err(format!(
                    "{}凸邊根部清角槽過大，槽底需保留 {WALL} mm 寬，槽上需保留 0.1 mm 高的承靠面（machining.root）",
                    if crown < seat { "滑台" } else { "底板" }
                ));
            }
            let y = face + dir * self.inset;
            let z = seat + (crown - seat).signum() * self.height;
            points.extend([v2(y, seat), v2(y, z), v2(face, z)]);
        } else {
            points.push(v2(face, seat));
        }
        points.push(v2(face, crown));
        Ok(points)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    #[default]
    Tapped,
    Through,
    Counterbore,
    Blind,
    Pin,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Spacing {
    #[default]
    Pitch,
    Edge,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct HoleGrid {
    pub enabled: bool,
    /// Retain the original automatic mounting or connection holes.
    pub keep_auto: bool,
    pub kind: HoleKind,
    pub spacing: Spacing,
    pub count: [u32; 2],
    /// X and Y pitch [mm].
    pub pitch: [f64; 2],
    /// Distance to the outermost centers before applying the center offset [mm].
    pub edge: [f64; 2],
    /// Shift from plate center in drawing coordinates [mm].
    pub offset: [f64; 2],
    /// Actual bore diameter for plain and locating holes [mm].
    pub diameter: f64,
    /// Nominal metric thread. The tapping drill is chosen from the catalog.
    pub thread: u8,
    /// Tapping drill, blind or locating bore depth from the front face [mm].
    pub depth: f64,
    pub tap_through: bool,
    pub counterbore_diameter: f64,
    pub counterbore_depth: f64,
}

impl Default for HoleGrid {
    fn default() -> Self {
        Self {
            enabled: false,
            keep_auto: false,
            kind: HoleKind::Tapped,
            spacing: Spacing::Pitch,
            count: [2, 2],
            pitch: [40.0, 20.0],
            edge: [20.0, 15.0],
            offset: [0.0; 2],
            diameter: 6.6,
            thread: 5,
            depth: 7.0,
            tap_through: false,
            counterbore_diameter: 11.0,
            counterbore_depth: 6.4,
        }
    }
}

const THREADS: [Metric; 8] = [M2, M3, M4, M5, M6, M8, M10, M12];

impl HoleGrid {
    pub(crate) fn replaces_auto(self) -> bool {
        self.enabled && !self.keep_auto
    }

    /// Multi-axis joints require a centered, rectangular M5 pattern.
    pub(crate) fn can_connect(self) -> bool {
        self.kind == HoleKind::Tapped && self.thread == 5 && self.count == [2, 2] && self.offset == [0.0; 2]
    }

    fn metric(self) -> Result<Metric, String> {
        THREADS
            .into_iter()
            .find(|m| m.d == f64::from(self.thread))
            .ok_or_else(|| "攻牙規格限 M2、M3、M4、M5、M6、M8、M10 或 M12（machining.grid.thread）".into())
    }

    fn check(self, name: &str) -> Result<(), String> {
        if !self.enabled {
            return Ok(());
        }
        if self.count.iter().any(|n| !(1..=64).contains(n)) || self.count[0] * self.count[1] > 256 {
            return Err(format!("{name}自訂孔陣各方向需有 1–64 孔，每板最多 256 孔（machining.grid.count）"));
        }
        for i in 0..2 {
            if self.count[i] > 1 {
                let v = if self.spacing == Spacing::Pitch { self.pitch[i] } else { self.edge[i] };
                check(name, "孔距或邊距", v, 0.1, 20000.0)?;
            }
            check(name, "孔陣偏移", self.offset[i], -10000.0, 10000.0)?;
        }
        if self.kind == HoleKind::Tapped {
            self.metric()?;
        } else {
            check(name, "孔徑", self.diameter, 0.5, 100.0)?;
        }
        if matches!(self.kind, HoleKind::Blind | HoleKind::Pin) || (self.kind == HoleKind::Tapped && !self.tap_through) {
            check(name, "孔深", self.depth, 0.1, 100.0)?;
        }
        if self.kind == HoleKind::Counterbore {
            check(name, "沉孔直徑", self.counterbore_diameter, self.diameter + 0.1, 150.0)?;
            check(name, "沉孔深度", self.counterbore_depth, 0.1, 100.0)?;
        }
        Ok(())
    }

    /// Do not slide a manual hole in order to make it fit.
    pub(crate) fn drill(self, body: &mut Body, name: &str, size: [f64; 2], rails: &[(f64, f64)]) -> Result<Vec<V3>, String> {
        if !self.enabled {
            return Ok(vec![]);
        }
        self.check(name)?;
        let through = matches!(self.kind, HoleKind::Through | HoleKind::Counterbore) || self.kind == HoleKind::Tapped && self.tap_through;
        let metric = if self.kind == HoleKind::Tapped { Some(self.metric()?) } else { None };
        let bore = metric.map_or(self.diameter, |m| m.tap);
        let cb = self.kind == HoleKind::Counterbore;
        let outer = if cb { self.counterbore_diameter } else { metric.map_or(bore, |m| m.d) };
        let mut steps = vec![];
        let thickness = body.z[1] - body.z[0];
        if cb {
            steps.push((round(0.5 * outer), self.counterbore_depth));
        }
        if (cb && self.counterbore_depth + WALL > thickness + 1e-9) || (!through && self.depth + WALL > thickness + 1e-9) {
            return Err(format!("{name}自訂孔過深，孔底或沉孔肩部至少須保留 {WALL} mm 肉厚（machining.grid）"));
        }
        steps.push((round(0.5 * bore), if through { 0.0 } else { self.depth }));
        let mut first = self.offset;
        let mut pitch = [0.0; 2];
        for i in 0..2 {
            if self.count[i] == 1 {
                continue;
            }
            let n = f64::from(self.count[i] - 1);
            pitch[i] = if self.spacing == Spacing::Pitch { self.pitch[i] } else { (size[i] - 2.0 * self.edge[i]) / n };
            if pitch[i] < outer + WALL - 1e-9 {
                return Err(format!(
                    "{name}自訂孔陣 {} 孔距過小，至少需 {} mm，請調整孔數、孔距或邊距（machining.grid）",
                    ["X", "Y"][i],
                    plain(outer + WALL, 3)
                ));
            }
            first[i] -= 0.5 * pitch[i] * n;
        }
        let mut points = vec![];
        for ix in 0..self.count[0] {
            for iy in 0..self.count[1] {
                let p = v3(first[0] + f64::from(ix) * pitch[0], first[1] + f64::from(iy) * pitch[1], body.z[1]);
                let fail = |why: &str| {
                    format!("{name}自訂孔陣第 {} 欄第 {} 列（X={}，Y={} mm）{why}（machining.grid）", ix + 1, iy + 1, plain(p.x, 4), plain(p.y, 4))
                };
                if rails.iter().any(|&(y, half)| (p.y - y).abs() < half + 0.5 * outer + WALL - 1e-9) {
                    return Err(fail("與導軌安裝面重疊，請調整 Y 孔距或偏移"));
                }
                if through && body.depth_at(p, -V3::Z).is_some_and(|d| (d - thickness).abs() > 1e-6) {
                    return Err(fail("穿過背面凸邊或其他孔"));
                }
                if let Some(m) = metric {
                    let envelope = [(round(0.5 * m.d), steps[0].1)];
                    if !body.can_drill(p, -V3::Z, &envelope, through) {
                        return Err(fail("攻牙外徑與板邊或既有孔位太近"));
                    }
                }
                body.drill(p, -V3::Z, &steps, through).map_err(|e| fail(&e))?;
                let cut = body.cuts.last_mut().unwrap();
                cut.thread_mm = metric.map(|m| m.d);
                cut.locating_pin = self.kind == HoleKind::Pin;
                points.push(p);
            }
        }
        body.machining_notes.push(format!(
            "自訂孔陣 {}×{}，X/Y 孔距 {} / {} mm，中心偏移 {} / {} mm",
            self.count[0],
            self.count[1],
            plain(pitch[0], 4),
            plain(pitch[1], 4),
            plain(self.offset[0], 4),
            plain(self.offset[1], 4)
        ));
        Ok(points)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    #[default]
    Unspecified,
    H7,
    H8,
    H7h6,
    H7m6,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Tolerances {
    pub enabled: bool,
    pub linear: f64,
    pub parallelism: f64,
    pub perpendicularity: f64,
    pub roughness_ra: f64,
    pub pin_fit: Fit,
}

impl Default for Tolerances {
    fn default() -> Self {
        Self { enabled: false, linear: 0.1, parallelism: 0.02, perpendicularity: 0.02, roughness_ra: 1.6, pin_fit: Fit::H7h6 }
    }
}

fn check(plate: &str, name: &str, v: f64, min: f64, max: f64) -> Result<(), String> {
    if !(min..=max).contains(&v) {
        return Err(format!("{plate}{name}應介於 {} 與 {} 之間（machining）", plain(min, 4), plain(max, 4)));
    }
    Ok(())
}

impl PlateMachining {
    pub(crate) fn annotate(self, body: &mut Body) {
        match self.corner.kind {
            Edge::Round => body.machining_notes.push(format!("平面外形四角 R{}", plain(self.corner.size, 4))),
            Edge::Chamfer => body.machining_notes.push(format!("平面外形四角 C{}×45°", plain(self.corner.size, 4))),
            Edge::Square => body.machining_notes.push("平面外形四角直角".into()),
            Edge::Standard => {}
        }
        if !body.reliefs.is_empty() {
            body.machining_notes.push(format!(
                "承靠根部清角槽 ×{}，沿 X 全凸邊長，側向切入 {} mm，從安裝面量高 {} mm",
                body.reliefs.len(),
                plain(self.root.inset, 4),
                plain(self.root.height, 4)
            ));
        }
        let t = self.tolerances;
        if !t.enabled {
            return;
        }
        body.machining_notes.push(format!("未註線性尺寸 ±{} mm，安裝面粗糙度 Ra {} µm", plain(t.linear, 4), plain(t.roughness_ra, 4)));
        body.machining_notes.push(format!("正背主平面平行度 {} mm，側面對主平面垂直度 {} mm", plain(t.parallelism, 4), plain(t.perpendicularity, 4)));
        if body.cuts.iter().any(|c| c.locating_pin) {
            let fit = match t.pin_fit {
                Fit::Unspecified => return,
                Fit::H7 => "孔 H7",
                Fit::H8 => "孔 H8",
                Fit::H7h6 => "孔 H7 / 銷 h6",
                Fit::H7m6 => "孔 H7 / 銷 m6",
            };
            body.machining_notes.push(format!("定位銷配合 {fit}"));
        }
    }
}

impl Machining {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn check(&self, spec: &AxisSpec) -> Result<(), String> {
        for (plate, name, supported, rib) in [
            (self.base, "底板", spec.base.kind == BaseKind::Plate, spec.rail_shoulder_height() > 0.0 && spec.base.shoulder_kind == DatumKind::Rib),
            (self.carriage, "滑台板", true, spec.block_shoulder_height() > 0.0 && spec.carriage.shoulder_kind == DatumKind::Rib),
        ] {
            if !supported {
                continue;
            }
            if matches!(plate.corner.kind, Edge::Chamfer | Edge::Round) {
                check(name, "四角尺寸", plate.corner.size, 0.1, 100.0)?;
            }
            if rib && plate.root.enabled {
                check(name, "清角槽切入", plate.root.inset, 0.05, 25.0)?;
                check(name, "清角槽高", plate.root.height, 0.05, 25.0)?;
            }
            if plate.tolerances.enabled {
                let t = plate.tolerances;
                for (label, v) in [("一般公差", t.linear), ("平行度", t.parallelism), ("垂直度", t.perpendicularity)] {
                    check(name, label, v, 0.0001, 10.0)?;
                }
                check(name, "粗糙度 Ra", t.roughness_ra, 0.01, 100.0)?;
            }
            plate.grid.check(name)?;
        }
        Ok(())
    }
}

fn number(ui: &mut Ui, name: &str, v: &mut f64, lo: f64, hi: f64, unit: &str) {
    let label = ui.label(name);
    ui.add(
        egui::DragValue::new(v)
            .range(lo..=hi)
            .clamp_existing_to_range(false)
            .speed(if hi > 100.0 {
                0.5
            } else if hi > 10.0 {
                0.05
            } else {
                0.001
            })
            .max_decimals(4)
            .suffix(unit),
    )
    .labelled_by(label.id);
    ui.end_row();
}

fn select<T: Copy + PartialEq>(ui: &mut Ui, name: &str, value: &mut T, choices: &[(T, &str)]) {
    ui.label(name);
    let current = choices.iter().find(|(k, _)| k == value).map_or("未指定", |(_, text)| *text);
    egui::ComboBox::from_id_salt(name).width(142.0).selected_text(current).show_ui(ui, |ui| {
        for &(key, label) in choices {
            ui.selectable_value(value, key, label);
        }
    });
    ui.end_row();
}

fn plate_editor(ui: &mut Ui, details: &mut PlateMachining, name: &str, rib: bool, carriage: bool) {
    egui::Grid::new("corners").num_columns(2).show(ui, |ui| {
        select(
            ui,
            "外形四角",
            &mut details.corner.kind,
            &[
                (Edge::Standard, if carriage { "原設計 R4" } else { "原設計直角" }),
                (Edge::Square, "直角"),
                (Edge::Round, "圓角 R"),
                (Edge::Chamfer, "倒角 C × 45°"),
            ],
        );
        if matches!(details.corner.kind, Edge::Round | Edge::Chamfer) {
            number(ui, "四角尺寸", &mut details.corner.size, 0.1, 100.0, " mm");
        }
    });
    if rib {
        ui.checkbox(&mut details.root.enabled, format!("{name}承靠根部清角槽"))
            .on_hover_text("沿凸邊全長，在貼靠側壁根部銑出退刀空間。從安裝面量槽高，從貼靠面量切入量。");
        if details.root.enabled {
            egui::Grid::new("root").num_columns(2).show(ui, |ui| {
                number(ui, "側向切入", &mut details.root.inset, 0.05, 25.0, " mm");
                number(ui, "清角槽高", &mut details.root.height, 0.05, 25.0, " mm");
            });
        }
    }
    let grid = &mut details.grid;
    ui.checkbox(&mut grid.enabled, format!("{name}自訂孔陣"));
    if grid.enabled {
        ui.checkbox(&mut grid.keep_auto, if carriage { "另保留自動 M5 連接孔" } else { "另保留底座頁的安裝孔設定" });
        ui.weak("從正面鑽孔，以板中心為原點，X 正向朝馬達端，Y 依加工圖。");
        egui::Grid::new("hole_grid").num_columns(2).show(ui, |ui| {
            select(
                ui,
                "孔型",
                &mut grid.kind,
                &[
                    (HoleKind::Tapped, "公制攻牙"),
                    (HoleKind::Through, "通孔"),
                    (HoleKind::Counterbore, "沉孔＋通孔"),
                    (HoleKind::Blind, "盲孔"),
                    (HoleKind::Pin, "定位銷孔"),
                ],
            );
            if grid.kind == HoleKind::Tapped {
                select(ui, "牙規", &mut grid.thread, &[(2, "M2"), (3, "M3"), (4, "M4"), (5, "M5"), (6, "M6"), (8, "M8"), (10, "M10"), (12, "M12")]);
                ui.label("牙孔");
                ui.checkbox(&mut grid.tap_through, "貫穿");
                ui.end_row();
            } else {
                number(ui, "孔徑", &mut grid.diameter, 0.5, 100.0, " mm");
            }
            if matches!(grid.kind, HoleKind::Blind | HoleKind::Pin) || grid.kind == HoleKind::Tapped && !grid.tap_through {
                number(ui, if grid.kind == HoleKind::Tapped { "攻牙底孔深" } else { "孔深" }, &mut grid.depth, 0.1, 100.0, " mm");
            }
            if grid.kind == HoleKind::Counterbore {
                number(ui, "沉孔直徑", &mut grid.counterbore_diameter, 0.6, 150.0, " mm");
                number(ui, "沉孔深度", &mut grid.counterbore_depth, 0.1, 100.0, " mm");
            }
            select(ui, "排列方式", &mut grid.spacing, &[(Spacing::Pitch, "指定孔距"), (Spacing::Edge, "指定兩端邊距")]);
            for (i, axis) in ["X", "Y"].into_iter().enumerate() {
                let label = ui.label(format!("{axis} 孔數"));
                ui.add(egui::DragValue::new(&mut grid.count[i]).range(1..=64).clamp_existing_to_range(false)).labelled_by(label.id);
                ui.end_row();
                if grid.count[i] > 1 {
                    if grid.spacing == Spacing::Pitch {
                        number(ui, &format!("{axis} 孔距"), &mut grid.pitch[i], 0.1, 20000.0, " mm");
                    } else {
                        number(ui, &format!("{axis} 邊距"), &mut grid.edge[i], 0.1, 20000.0, " mm");
                    }
                }
                number(ui, &format!("{axis} 中心偏移"), &mut grid.offset[i], -10000.0, 10000.0, " mm");
            }
        });
        if carriage && grid.replaces_auto() && !grid.can_connect() {
            ui.weak("此孔陣無法直接連接上層軸。需連接時請保留自動 M5 連接孔。");
        }
    }
    let t = &mut details.tolerances;
    ui.checkbox(&mut t.enabled, format!("{name}標註加工公差與粗糙度"));
    if t.enabled {
        ui.weak("作為圖面要求，幾何維持公稱尺寸。");
        egui::Grid::new("tolerances").num_columns(2).show(ui, |ui| {
            number(ui, "未註公差 ±", &mut t.linear, 0.0001, 10.0, " mm");
            number(ui, "正背平行度", &mut t.parallelism, 0.0001, 10.0, " mm");
            number(ui, "側面垂直度", &mut t.perpendicularity, 0.0001, 10.0, " mm");
            number(ui, "安裝面 Ra", &mut t.roughness_ra, 0.01, 100.0, " µm");
            select(
                ui,
                "定位銷配合",
                &mut t.pin_fit,
                &[(Fit::Unspecified, "不指定"), (Fit::H7, "H7"), (Fit::H8, "H8"), (Fit::H7h6, "H7 / h6"), (Fit::H7m6, "H7 / m6")],
            );
        });
    }
}

pub(crate) fn editor(ui: &mut Ui, s: &mut AxisSpec) {
    let base_rib = s.rail_shoulder_height() > 0.0 && s.base.shoulder_kind == DatumKind::Rib;
    let slide_rib = s.block_shoulder_height() > 0.0 && s.carriage.shoulder_kind == DatumKind::Rib;
    ui.separator();
    ui.label(egui::RichText::new("⑩  加工細節").size(16.0).strong());
    if s.base.kind == BaseKind::Plate {
        ui.collapsing("底板加工設定", |ui| plate_editor(ui, &mut s.machining.base, "底板", base_rib, false));
    }
    ui.collapsing("滑台加工設定", |ui| plate_editor(ui, &mut s.machining.carriage, "滑台", slide_rib, true));
}
