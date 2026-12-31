//! Axis-local guide reactions, drive losses and positioning error estimates.
//! The rolling moment limit is distinct from translational bearing life.
use crate::book::Check;
use crate::calc::{Calc, G, SHOCK};
use crate::geom::{V3, plain, v3};
use crate::layout::Dims;
use crate::model::Model;
use crate::params::{AxisSpec, DriveKind, Mounting, Side};
use eframe::egui::{self, Ui};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Inputs {
    /// Payload center from the middle of the top face in axis coordinates [mm].
    pub center_mm: [f64; 3],
    /// Cutting point relative to that same center [mm]. Z comes from cutting.height.
    pub point_xy_mm: [f64; 2],
    /// Vendor's permissible rolling moment of one block [N·m]. Zero means unknown.
    pub roll_limit_nm: f64,
    /// Opposing travel forces of the covers at tail and motor ends [N].
    pub cover_drag_n: [f64; 2],
    pub accuracy: Option<Accuracy>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Accuracy {
    pub enabled: bool,
    /// Travel error for a 300 mm reference length [µm].
    pub lead_um_per_300: f64,
    pub backlash_um: f64,
    /// User's measured one-sided repeatability allowance [µm].
    pub repeatability_um: f64,
    pub temperature_delta_k: f64,
    /// Effective expansion coefficient [µm/(m·K)].
    pub expansion_ppm_k: f64,
    /// Non-screw drive stiffness at the carriage [N/µm]. Screw stiffness is calculated.
    pub drive_n_per_um: f64,
    /// Additional series spring constants [N/µm]. Zero omits that contribution.
    pub nut_n_per_um: f64,
    pub bearing_n_per_um: f64,
    pub joint_n_per_um: f64,
    /// Optional largest permissible single-axis positioning error [mm].
    pub limit_mm: f64,
}

impl Default for Accuracy {
    fn default() -> Self {
        Self {
            enabled: true,
            lead_um_per_300: 0.0,
            backlash_um: 0.0,
            repeatability_um: 0.0,
            temperature_delta_k: 0.0,
            expansion_ppm_k: 0.0,
            drive_n_per_um: 0.0,
            nut_n_per_um: 0.0,
            bearing_n_per_um: 0.0,
            joint_n_per_um: 0.0,
            limit_mm: 0.0,
        }
    }
}

impl Inputs {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn check(&self, s: &AxisSpec) -> Result<(), String> {
        let range = |name: &str, value: f64, min: f64, max: f64| {
            if (min..=max).contains(&value) { Ok(()) } else { Err(format!("load.engineering.{name} 必須介於 {min} 和 {max} 之間")) }
        };
        for x in self.center_mm {
            range("center_mm", x, -10000.0, 10000.0)?;
        }
        for x in self.point_xy_mm {
            range("point_xy_mm", x, -10000.0, 10000.0)?;
        }
        range("roll_limit_nm", self.roll_limit_nm, 0.0, 1e6)?;
        for x in self.cover_drag_n {
            range("cover_drag_n", x, 0.0, 50000.0)?;
        }
        if let Some(a) = self.accuracy.filter(|a| a.enabled) {
            range("accuracy.temperature_delta_k", a.temperature_delta_k, -500.0, 500.0)?;
            range("accuracy.expansion_ppm_k", a.expansion_ppm_k, 0.0, 1000.0)?;
            range("accuracy.limit_mm", a.limit_mm, 0.0, 1000.0)?;
            for (name, x) in [
                ("accuracy.lead_um_per_300", a.lead_um_per_300),
                ("accuracy.backlash_um", a.backlash_um),
                ("accuracy.repeatability_um", a.repeatability_um),
                ("accuracy.nut_n_per_um", a.nut_n_per_um),
                ("accuracy.bearing_n_per_um", a.bearing_n_per_um),
                ("accuracy.joint_n_per_um", a.joint_n_per_um),
                ("accuracy.drive_n_per_um", a.drive_n_per_um),
            ] {
                range(name, x, 0.0, 1e6)?;
                if name.ends_with("_n_per_um") && x > 0.0 && x < 0.000001 {
                    return Err(format!("load.engineering.{name} 必須為 0 或至少 0.000001 N/µm"));
                }
            }
            if s.drive.kind != DriveKind::Screw && a.drive_n_per_um == 0.0 {
                return Err("皮帶或齒條估算精度時，請填入換算到滑台的傳動剛性（load.engineering.accuracy.drive_n_per_um）".into());
            }
            if a.temperature_delta_k != 0.0 && a.expansion_ppm_k == 0.0 {
                return Err("有溫差時請設定線膨脹係數（load.engineering.accuracy.expansion_ppm_k）".into());
            }
        }
        Ok(())
    }
}

pub fn cover_drag(s: &AxisSpec) -> [f64; 2] {
    std::array::from_fn(|i| if s.cover.enabled(i) { s.load.engineering.cover_drag_n[i] } else { 0.0 })
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct BlockLoad {
    pub x_mm: f64,
    pub y_mm: f64,
    /// Worst equivalent load, including the shock factor [N].
    pub equivalent_n: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Results {
    pub center_mm: [f64; 3],
    pub point_mm: [f64; 3],
    pub cutting_n: [f64; 3],
    pub cover_drag_n: [f64; 2],
    /// Maxima over both directions of acceleration and cutting, in order roll/pitch/yaw.
    pub moment_nm: [f64; 3],
    pub blocks: Vec<BlockLoad>,
    pub roll_per_block_nm: Option<f64>,
    pub roll_limit_nm: Option<f64>,
    pub roll_ok: Option<bool>,
    pub stiffness_n_per_um: Option<f64>,
    pub elastic_um: Option<f64>,
    pub lead_um: Option<f64>,
    pub thermal_um: Option<f64>,
    pub position_error_mm: Option<f64>,
    pub position_limit_mm: Option<f64>,
    pub position_ok: Option<bool>,
}

impl Results {
    pub(crate) fn worst_rail(&self, s: &AxisSpec) -> f64 {
        self.blocks.chunks(s.guide.blocks as usize).map(|rail| rail.iter().map(|b| b.equivalent_n / SHOCK).sum::<f64>()).fold(0.0, f64::max)
    }

    pub fn checks(&self) -> Vec<Check> {
        let mut out = Vec::new();
        for (what, val, limit, unit) in [
            ("單軌每顆滑塊滾轉力矩", self.roll_per_block_nm, self.roll_limit_nm, "N·m"),
            ("定位誤差估算", self.position_error_mm, self.position_limit_mm, "mm"),
        ] {
            if let (Some(v), Some(max)) = (val, limit) {
                out.push(Check {
                    name: what.to_string(),
                    value: format!("{} {unit}", plain(v, 6)),
                    limit: format!("≤ {} {unit}", plain(max, 6)),
                    margin: max / v.max(1e-12),
                    ok: v <= max,
                });
            }
        }
        out
    }

    fn accuracy(&mut self, s: &AxisSpec, d: &Dims, c: &Calc) {
        let Some(a) = s.load.engineering.accuracy.filter(|a| a.enabled) else { return };
        let drive = if s.drive.kind == DriveKind::Screw { c.screw_stiffness } else { a.drive_n_per_um };
        if drive <= 0.0 {
            return;
        }
        let nut = if s.drive.kind == DriveKind::Screw { a.nut_n_per_um } else { 0.0 };
        let compliance: f64 = [drive, nut, a.bearing_n_per_um, a.joint_n_per_um].into_iter().filter(|k| *k > 0.0).map(f64::recip).sum();
        let elastic = c.force * compliance;
        let lead = a.lead_um_per_300 * d.usable_travel / 300.0;
        let thermal = d.usable_travel * 0.001 * a.expansion_ppm_k * a.temperature_delta_k.abs();
        let total = 0.001 * (elastic + lead + thermal + a.backlash_um + a.repeatability_um);
        self.stiffness_n_per_um = Some(compliance.recip());
        self.elastic_um = Some(elastic);
        self.lead_um = Some(lead);
        self.thermal_um = Some(thermal);
        self.position_error_mm = Some(total);
        self.position_limit_mm = (a.limit_mm > 0.0).then_some(a.limit_mm);
        self.position_ok = self.position_limit_mm.map(|max| total <= max);
    }
}

/// Guide reactions from a rigid plate on identical linear springs. Σy² and
/// Σx² distribute roll and pitch. A single rail resists roll internally, so
/// report that moment separately from the translational force rating.
pub(crate) fn evaluate(s: &AxisSpec, d: &Dims, c: &Calc) -> Results {
    let input = &s.load.engineering;
    let [cx, cy, cz] = input.center_mm;
    let [px, py] = input.point_xy_mm;
    let cut = s.cutting;
    let mut out = Results {
        center_mm: input.center_mm,
        point_mm: [px, py, cut.height],
        cutting_n: [cut.x, cut.y, cut.z],
        cover_drag_n: cover_drag(s),
        ..Results::default()
    };
    let n = s.guide.blocks;
    let total = s.block_count() as f64;
    let half = 0.5 * d.spacing;
    let single = s.low_load();
    let gy = if single { d.screw_y + if s.motor.side == Side::Left { d.spacing } else { -d.spacing } } else { 0.0 };
    for rail in 0..s.guide_count() {
        let y_mm = if single {
            gy
        } else if rail == 0 {
            -half
        } else {
            half
        };
        for i in 0..n {
            let x_mm = if n == 1 { 0.0 } else { d.block_shift * (2.0 * i as f64 / (n - 1) as f64 - 1.0) };
            out.blocks.push(BlockLoad { x_mm, y_mm, equivalent_n: 0.0 });
        }
    }
    let xx: f64 = out.blocks.iter().map(|b| b.x_mm.powi(2)).sum();
    let yy: f64 = out.blocks.iter().map(|b| (b.y_mm - gy).powi(2)).sum();
    let standalone_arm = crate::tablecalc::arm(n, s.guide_count(), d);
    let vertical = s.load.mounting == Mounting::Vertical;
    let weight = if vertical { 0.0 } else { G };
    // Use the same nominal guide plane as the XY/XYZ bearing model.
    let face = 0.5 * d.carriage_z + d.carriage[2];
    let point = v3(px, py - gy, face + cut.height);
    let own = v3(0.0, -gy, 0.0).cross(-V3::Z * (c.own_mass * weight));
    let load = v3(cx, cy - gy, cz).cross(-V3::Z * (s.load.mass * weight));
    let signs = |v: f64| [v, -v].into_iter().take(if v == 0.0 { 1 } else { 2 });
    // Acceleration and axial gravity act on the entered offset from the
    // centered payload. Nominal thrust on a centered payload is axial.
    let ax = s.load.mass * (0.001 * s.load.acceleration + if vertical { G } else { 0.0 });
    for fx in signs(cut.x) {
        for fy in signs(cut.y) {
            for fz in signs(cut.z) {
                for push in signs(ax) {
                    let moment = own + load + point.cross(v3(fx, fy, fz)) + v3(cx, cy, cz).cross(V3::X * push);
                    for (value, component) in out.moment_nm.iter_mut().zip([moment.x, moment.y, moment.z]) {
                        *value = (*value).max(component.abs() * 0.001);
                    }
                    for block in &mut out.blocks {
                        let x = if xx > 0.0 { block.x_mm / xx } else { 0.0 };
                        let y = if yy > 0.0 { (block.y_mm - gy) / yy } else { 0.0 };
                        let lateral = fy / total + x * moment.z;
                        let normal = (fz - weight * c.moving_mass) / total + y * moment.x - x * moment.y;
                        let local = if n == 1 { (moment.y.abs() + moment.z.abs()) / standalone_arm } else { 0.0 };
                        let load = normal.abs() + lateral.abs() + local + c.rack_tilt + s.load.force / total;
                        block.equivalent_n = block.equivalent_n.max(SHOCK * load);
                    }
                }
            }
        }
    }
    if single {
        let roll = SHOCK * out.moment_nm[0] / total;
        out.roll_per_block_nm = Some(roll);
        out.roll_limit_nm = (input.roll_limit_nm > 0.0).then_some(input.roll_limit_nm);
        out.roll_ok = out.roll_limit_nm.map(|limit| roll <= limit);
    }
    out.accuracy(s, d, c);
    out
}

pub fn report(m: &Model) -> serde_json::Value {
    let mut out = serde_json::json!(&m.calc.engineering);
    out["accuracy_inputs"] = serde_json::json!(m.spec.load.engineering.accuracy);
    out["scope"] = serde_json::json!("axis_local");
    out
}

fn number(ui: &mut Ui, label: &str, val: &mut f64, unit: &str, min: f64, max: f64) {
    let l = ui.label(label);
    let step = if unit == " mm" && min >= 0.0 { 0.001 } else { 0.1 };
    ui.add(egui::DragValue::new(val).speed(step).range(min..=max).clamp_existing_to_range(false).max_decimals(6).suffix(unit)).labelled_by(l.id);
    ui.end_row();
}

pub fn editor(ui: &mut Ui, s: &mut AxisSpec, alone: bool) {
    let single = s.low_load();
    let covers = s.cover;
    let screw = s.drive.kind == DriveKind::Screw;
    let e = &mut s.load.engineering;
    ui.collapsing("偏心負載、護罩阻力與定位精度", |ui| {
        if alone {
            ui.weak("以滑台面中心為原點。X 沿行程，Y 橫向，Z 朝板面外。三向切削力沿用上方設定。");
            egui::Grid::new("load_points").show(ui, |ui| {
                for (axis, v) in ["重心 X", "重心 Y", "重心 Z"].into_iter().zip(&mut e.center_mm) {
                    number(ui, axis, v, " mm", -10000.0, 10000.0);
                }
                for (axis, v) in ["切削點 X", "切削點 Y"].into_iter().zip(&mut e.point_xy_mm) {
                    number(ui, axis, v, " mm", -10000.0, 10000.0);
                }
            });
        }
        if single || covers.active_sides().is_some() {
            egui::Grid::new("guide_and_drag").show(ui, |ui| {
                if single {
                    number(ui, "每顆容許滾轉力矩", &mut e.roll_limit_nm, " N·m", 0.0, 1e6);
                }
                for (i, label) in ["尾端護罩阻力", "馬達端護罩阻力"].into_iter().enumerate() {
                    if covers.enabled(i) {
                        number(ui, label, &mut e.cover_drag_n[i], " N", 0.0, 50000.0);
                    }
                }
            });
            if single {
                ui.weak("容許力矩填廠商數值，0 表示未檢核。單支圓軸仍需獨立防轉。");
            }
        }
        let mut enabled = e.accuracy.is_some_and(|a| a.enabled);
        if ui.checkbox(&mut enabled, "估算此軸定位誤差與剛性").changed() {
            e.accuracy.get_or_insert_default().enabled = enabled;
        }
        if let Some(a) = e.accuracy.as_mut().filter(|a| a.enabled) {
            ui.weak("依實測或規格填寫。各項填 0 表示略過，未計項目可能低估誤差。");
            egui::Grid::new("accuracy_budget").show(ui, |ui| {
                number(ui, "每 300 mm 導程誤差", &mut a.lead_um_per_300, " µm", 0.0, 1e6);
                number(ui, "反向背隙", &mut a.backlash_um, " µm", 0.0, 1e6);
                number(ui, "實測重複定位偏差", &mut a.repeatability_um, " µm", 0.0, 1e6);
                number(ui, "工作溫差", &mut a.temperature_delta_k, " K", -500.0, 500.0);
                number(ui, "線膨脹係數", &mut a.expansion_ppm_k, " µm/(m·K)", 0.0, 1000.0);
                if !screw {
                    number(ui, "傳動等效剛性", &mut a.drive_n_per_um, " N/µm", 0.0, 1e6);
                }
                if screw {
                    number(ui, "螺帽剛性", &mut a.nut_n_per_um, " N/µm", 0.0, 1e6);
                }
                number(ui, "軸承支撐剛性", &mut a.bearing_n_per_um, " N/µm", 0.0, 1e6);
                number(ui, "接合面等效剛性", &mut a.joint_n_per_um, " N/µm", 0.0, 1e6);
                number(ui, "容許定位誤差", &mut a.limit_mm, " mm", 0.0, 1000.0);
            });
        }
    });
}

pub(crate) fn summary(m: &Model) -> Vec<(&'static str, String)> {
    let r = &m.calc.engineering;
    let xyz = |values: [f64; 3]| values.map(|x| plain(x, 3)).join(" / ");
    let mut rows = vec![
        ("負載重心 XYZ", format!("{} mm", xyz(r.center_mm))),
        ("切削點 XYZ", format!("{} mm", xyz(r.point_mm))),
        ("切削力 XYZ", format!("{} N", xyz(r.cutting_n))),
        ("滾轉／俯仰／偏擺", format!("{} N·m", xyz(r.moment_nm))),
    ];
    if m.spec.cover.active_sides().is_some() {
        rows.push(("尾端／馬達端阻力", format!("{} N", r.cover_drag_n.map(|x| plain(x, 3)).join(" / "))));
    }
    if let Some(roll) = r.roll_per_block_nm {
        let status = r
            .roll_limit_nm
            .map_or("未填容許值，未檢核".into(), |n| format!("上限 {} N·m，{}", plain(n, 4), if roll <= n { "通過" } else { "超標" }));
        rows.push(("每顆滾轉力矩", format!("{} N·m，{status}", plain(roll, 4))));
    }
    if let Some(total) = r.position_error_mm {
        let a = m.spec.load.engineering.accuracy.unwrap();
        let um = |v| format!("{} µm", plain(v, 4));
        rows.extend([
            ("軸向串聯剛性", format!("{} N/µm", plain(r.stiffness_n_per_um.unwrap(), 4))),
            ("傳動彈性位移", um(r.elastic_um.unwrap())),
            ("導程累積誤差", um(r.lead_um.unwrap())),
            ("熱伸長絕對值", um(r.thermal_um.unwrap())),
            ("反向背隙", um(a.backlash_um)),
            ("重複定位偏差", um(a.repeatability_um)),
            ("定位誤差估算", format!("{} mm", plain(total, 6))),
            (
                "容許定位誤差",
                r.position_limit_mm.map_or("未設定".into(), |v| format!("{} mm，{}", plain(v, 6), if total <= v { "通過" } else { "超標" })),
            ),
        ]);
    }
    rows
}

pub fn results(ui: &mut Ui, m: &Model) {
    let r = &m.calc.engineering;
    let failed = r.roll_ok == Some(false) || r.position_ok == Some(false);
    if failed {
        ui.colored_label(egui::Color32::from_rgb(195, 50, 38), "力矩或定位誤差超出設定上限");
    }
    if r.roll_per_block_nm.is_some() && r.roll_ok.is_none() {
        ui.label("單軌滾轉尚未檢核，請填每顆容許力矩");
    }
    egui::CollapsingHeader::new("各滑塊受力與精度估算").default_open(failed).show(ui, |ui| {
        egui::Grid::new("engineering_summary").striped(true).show(ui, |ui| {
            for (label, text) in summary(m) {
                ui.label(label);
                ui.label(text);
                ui.end_row();
            }
        });
        ui.weak("此軸局部概算。負荷含衝擊係數，各顆取最不利組合。");
        egui::Grid::new("engineering_blocks").striped(true).show(ui, |ui| {
            for title in ["滑塊", "X mm", "Y mm", "負荷 N"] {
                ui.label(title);
            }
            ui.end_row();
            for (i, b) in r.blocks.iter().enumerate() {
                ui.label((i + 1).to_string());
                for v in [b.x_mm, b.y_mm, b.equivalent_n] {
                    ui.label(plain(v, 2));
                }
                ui.end_row();
            }
        });
        if r.position_error_mm.is_some() {
            ui.weak("誤差採各項絕對值加總，未填剛性與誤差項目略過。");
        }
    });
}
