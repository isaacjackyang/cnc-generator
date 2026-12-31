//! Local supplier records keyed by BOM identity, and replayable component configurations.
use crate::{
    asm::Source,
    machine::{Machine, Spec},
    model::Row,
    params::AxisSpec,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Record {
    pub name: String,
    pub spec: String,
    pub vendor: String,
    pub sku: String,
    pub url: String,
    pub unit_twd: Option<f64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub label: String,
    pub axis: AxisSpec,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Library {
    pub version: u32,
    pub material_kg: f64,
    pub setup: f64,
    pub machining_kg: f64,
    pub hardware: f64,
    pub bought_kg: f64,
    pub bought_each: f64,
    pub scrap_percent: f64,
    pub items: Vec<Record>,
    pub presets: Vec<Preset>,
}

impl Default for Library {
    fn default() -> Self {
        // Editable examples only. No live or asserted market pricing.
        Self {
            version: 1,
            material_kg: 170.,
            setup: 250.,
            machining_kg: 240.,
            hardware: 3.,
            bought_kg: 750.,
            bought_each: 85.,
            scrap_percent: 15.,
            items: vec![],
            presets: vec![],
        }
    }
}

#[derive(Serialize)]
pub struct Line {
    pub name: String,
    pub spec: String,
    pub material: String,
    pub count: usize,
    pub vendor: String,
    pub sku: String,
    pub url: String,
    pub quoted: bool,
    pub material_twd: f64,
    pub machining_twd: f64,
    pub purchase_twd: f64,
    pub subtotal_twd: f64,
}
#[derive(Serialize)]
pub struct Estimate {
    pub total_twd: f64,
    pub material_twd: f64,
    pub machining_twd: f64,
    pub purchase_twd: f64,
    pub estimated_lines: usize,
    pub lines: Vec<Line>,
    pub notes: &'static str,
}
fn cents(x: f64) -> f64 {
    (100. * x).round() / 100.
}
impl Library {
    pub fn load(p: &std::path::Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
        let v: Self = serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        v.check()?;
        Ok(v)
    }
    pub fn check(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("零件庫的版本無法讀取".into());
        }
        if !(0.0..=1000.0).contains(&self.scrap_percent) {
            return Err("耗損率應在 0–1000%".into());
        }
        let mut keys = std::collections::HashSet::new();
        if self.items.iter().any(|r| r.name.trim().is_empty() || !keys.insert((&r.name, &r.spec))) {
            return Err("零件庫有空白名稱或重複的名稱與規格".into());
        }
        if [self.material_kg, self.setup, self.machining_kg, self.hardware, self.bought_kg, self.bought_each]
            .into_iter()
            .chain(self.items.iter().filter_map(|v| v.unit_twd))
            .any(|v| !(0.0..=1e12).contains(&v))
        {
            return Err("單價須是 0 到 10¹² 之間的數值".into());
        }
        Ok(())
    }
    fn record(&self, r: &Row) -> Option<&Record> {
        self.items.iter().find(|v| v.name == r.name && v.spec == r.spec)
    }
    pub fn add_bom(&mut self, m: &Machine) {
        for row in m.rows() {
            if self.record(&row).is_none() {
                self.items.push(Record { name: row.name, spec: row.spec, ..Record::default() });
            }
        }
    }
    fn line(&self, row: Row) -> Line {
        let n = row.count as f64;
        let kg = row.mass;
        let price = self.record(&row).cloned().unwrap_or_default();
        let (mat, work, buy) = match (price.unit_twd, row.source) {
            (Some(p), _) => (0., 0., n * p),
            (_, Source::Made) => (kg * (1. + self.scrap_percent / 100.) * self.material_kg, n * self.setup + kg * self.machining_kg, 0.),
            (_, Source::Screw) => (0., 0., n * self.hardware),
            (_, Source::Bought) => (0., 0., n * self.bought_each + kg * self.bought_kg),
        };
        Line {
            name: row.name,
            spec: row.spec,
            material: row.material.label_zh().into(),
            count: row.count,
            sku: price.sku,
            vendor: price.vendor,
            url: price.url,
            quoted: price.unit_twd.is_some(),
            material_twd: cents(mat),
            machining_twd: cents(work),
            purchase_twd: cents(buy),
            subtotal_twd: cents(cents(mat) + cents(work) + cents(buy)),
        }
    }
    pub fn estimate(&self, m: &Machine) -> Estimate {
        let lines: Vec<_> = m.rows().into_iter().map(|r| self.line(r)).collect();
        Estimate {
            total_twd: cents(lines.iter().map(|r| r.subtotal_twd).sum()),
            material_twd: cents(lines.iter().map(|r| r.material_twd).sum()),
            machining_twd: cents(lines.iter().map(|r| r.machining_twd).sum()),
            purchase_twd: cents(lines.iter().map(|r| r.purchase_twd).sum()),
            estimated_lines: lines.iter().filter(|r| !r.quoted).count(),
            lines,
            notes: "TWD。已填單價採整件報價。其餘按示例費率估算，材料按淨重加耗損，加工按件與重量計，未含稅運與組裝。",
        }
    }
    pub fn cost(&self, m: &Machine) -> f64 {
        self.estimate(m).total_twd
    }
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        self.check()?;
        crate::delivery::save(path, &serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?)
    }
    pub fn quote(&self, m: &Machine, path: &std::path::Path) -> Result<(), String> {
        self.check()?;
        let q = self.estimate(m);
        let escape = |v: &str| {
            let guard = if v.trim_start().starts_with(['=', '+', '-', '@']) { "'" } else { "" };
            format!("\"{guard}{}\"", v.replace('"', "\"\""))
        };
        let mut s = String::from("\u{feff}零件,規格,材料,數量,供應商,料號,網址,依據,材料費,加工費,採購費,小計 TWD\r\n");
        use std::fmt::Write;
        for r in &q.lines {
            let _ = write!(
                s,
                "{},{},{},{},{},{},{},{},{:.2},{:.2},{:.2},{:.2}\r\n",
                escape(&r.name),
                escape(&r.spec),
                escape(&r.material),
                r.count,
                escape(&r.vendor),
                escape(&r.sku),
                escape(&r.url),
                if r.quoted { "報價" } else { "估算" },
                r.material_twd,
                r.machining_twd,
                r.purchase_twd,
                r.subtotal_twd
            );
        }
        let _ =
            write!(s, "合計,,,,,,,,{:.2},{:.2},{:.2},{:.2}\r\n{}\r\n", q.material_twd, q.machining_twd, q.purchase_twd, q.total_twd, escape(q.notes));
        crate::delivery::save(path, s.as_bytes())
    }
}

fn axis_mut(spec: &mut Spec, k: usize) -> Option<&mut AxisSpec> {
    let t = match spec {
        Spec::Axis(a) => return Some(a),
        Spec::Xyz(x) => {
            if k == 3 {
                return Some(&mut x.z);
            }
            &mut x.table
        }
        Spec::Table(t) => t.as_mut(),
    };
    match k {
        0 => Some(&mut t.x),
        1 => Some(&mut t.y),
        _ => None,
    }
}

use crate::optimize;
use eframe::egui;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};
#[derive(Default)]
pub struct Panel {
    pub library: Library,
    vendor_filter: String,
    label: String,
    status: String,
    options: optimize::Options,
    task: Option<mpsc::Receiver<Result<optimize::Report, String>>>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    report: Option<optimize::Report>,
    source_axis: usize,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
impl Panel {
    fn optimize(&mut self, ui: &mut egui::Ui, m: Arc<Machine>, axis: usize) -> Option<Spec> {
        if self.source_axis != axis {
            self.invalidate();
            self.source_axis = axis;
        }
        if axis == 2 {
            ui.label("X2 與 X1 共用規格，請先選擇 X1 軸。");
            return None;
        }
        ui.strong(format!("比較 {} 軸方案", if m.axis().is_some() { "單" } else { ["X", "Y", "X2", "Z"][axis] }));
        ui.label("沿用目前行程、負載、速度與安裝條件。金額依零件庫估算，0 表示不限制。");
        if let Some(task) = &self.task {
            match task.try_recv() {
                Ok(v) => {
                    self.task = None;
                    if self.stop.load(Ordering::Relaxed) {
                        self.status = "選型已取消".into();
                    } else {
                        match v {
                            Ok(r) => self.report = Some(r),
                            Err(e) => self.status = e,
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    self.task = None;
                    self.status = "選型未完成，請縮小搜尋範圍重試".into();
                }
            }
        }
        ui.add_enabled_ui(self.task.is_none(), |ui| {
            let o = &mut self.options;
            let mut change = false;
            ui.horizontal(|ui| {
                ui.label("候選數量");
                change |= ui.add(egui::DragValue::new(&mut o.max_trials).range(1..=optimize::MAX_TRIALS)).changed();
            });
            for (name, value) in
                [("預算 NT$", &mut o.budget_twd), ("外寬上限 mm", &mut o.max_width_mm), ("定位誤差上限 mm", &mut o.position_limit_mm)]
            {
                ui.horizontal(|ui| {
                    ui.label(name);
                    change |= ui.add(egui::DragValue::new(value).range(0.0..=1e12).speed(if name.starts_with('定') { 0.001 } else { 1. })).changed();
                });
            }
            change |= ui.checkbox(&mut o.full_scan, "候選方案另做全行程檢查（較慢）").changed();
            if change {
                self.report = None
            }
        });
        if self.task.is_some() {
            let n = self.done.load(Ordering::Relaxed);
            ui.add(egui::ProgressBar::new((n as f32 / self.options.max_trials.max(1) as f32).min(1.)).text(format!("已比較 {n} 組")));
            if ui.button("取消選型").clicked() {
                self.stop.store(true, Ordering::Relaxed);
            }
        } else if ui.button("開始選型").clicked() {
            self.report = None;
            self.status.clear();
            self.done = Arc::default();
            self.stop = Arc::default();
            let (tx, rx) = mpsc::channel();
            self.task = Some(rx);
            let (done, stop, ctx) = (self.done.clone(), self.stop.clone(), ui.ctx().clone());
            let (spec, opts, lib) = (m.spec(), self.options.clone(), self.library.clone());
            std::thread::spawn(move || {
                let res = optimize::search(&spec, axis, &opts, &lib, |n, _| {
                    done.store(n, Ordering::Relaxed);
                    ctx.request_repaint();
                    !stop.load(Ordering::Relaxed)
                });
                let _ = tx.send(res);
                ctx.request_repaint();
            });
        }
        if !self.status.is_empty() {
            ui.weak(&self.status);
        }
        if let Some(r) = &self.report {
            ui.separator();
            ui.strong(format!("比較 {} 組，符合條件 {} 組", r.tried, r.feasible));
            if !self.options.full_scan {
                ui.weak("目前僅快檢，選定後請執行全行程掃描。");
            }
            ui.collapsing("排除原因", |ui| {
                for msg in &r.rejected {
                    ui.label(msg);
                }
            });
            let mut apply = None;
            for (i, w) in r.winners.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.strong(&w.goal);
                        if ui.button("套用此方案").clicked() {
                            apply = Some(w.spec.clone());
                        }
                        if ui.button("儲存方案").clicked()
                            && let Some(p) = rfd::FileDialog::new().set_file_name(format!("{}.json", w.goal)).save_file()
                        {
                            self.status = crate::agent::write_spec(&w.spec, &p).map_or_else(|e| e, |_| "已儲存方案".into());
                        }
                    });
                    ui.label(w.changes.join(" · "));
                    ui.label(format!("NT$ {:.0}　{:.2} kg　寬 {:.1} mm　{:.2} L", w.cost_twd, w.mass_kg, w.width_mm, w.volume_l));
                    let text = |v: Option<f64>, unit: &str| v.map_or("未評估".to_owned(), |v| format!("{v:.4} {unit}"));
                    ui.weak(format!(
                        "剛性 {}　壽命 {}　定位誤差 {}",
                        text(w.stiffness_n_per_um, "N/µm"),
                        text(w.life_km, "km"),
                        text(w.position_error_mm, "mm")
                    ));
                });
            }
            return apply;
        }
        None
    }
    pub fn invalidate(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.task = None;
        self.report = None;
    }
    pub fn ui(&mut self, ui: &mut egui::Ui, m: Arc<Machine>, opt: bool, mut axis: usize) -> Option<Spec> {
        if m.axis().is_some() {
            axis = 0;
        }
        if opt {
            return self.optimize(ui, m, axis);
        }
        let mut result = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("匯入零件庫").clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file()
            {
                match Library::load(&p) {
                    Ok(v) => {
                        self.library = v;
                        self.status = "已匯入零件庫".into();
                        self.invalidate()
                    }
                    Err(e) => self.status = e,
                }
            }
            if ui.button("儲存零件庫").clicked()
                && let Some(p) = rfd::FileDialog::new().set_file_name("零件庫.json").save_file()
            {
                self.status = self.library.save(&p).map_or_else(|e| e, |_| "零件庫已存檔".into());
            }
            if ui.button("輸出成本明細").clicked()
                && let Some(p) = rfd::FileDialog::new().set_file_name("成本估算.csv").save_file()
            {
                self.status = self.library.quote(&m, &p).map_or_else(|e| e, |_| "成本表已存檔".into());
            }
        });
        ui.label(&self.status);
        let q = self.library.estimate(&m);
        ui.heading(format!("估計 NT$ {:.2}", q.total_twd));
        ui.label(format!("材料 {:.0}　加工 {:.0}　採購 {:.0}", q.material_twd, q.machining_twd, q.purchase_twd));
        ui.weak(format!("共 {} 項，其中 {} 項尚未報價。{}", q.lines.len(), q.estimated_lines, q.notes));
        if ui
            .collapsing("調整費率", |ui| {
                let l = &mut self.library;
                let mut dirty = false;
                for (label, v) in [
                    ("材料 / kg", &mut l.material_kg),
                    ("耗損 %", &mut l.scrap_percent),
                    ("加工 / 件", &mut l.setup),
                    ("加工 / kg", &mut l.machining_kg),
                    ("螺絲 / 件", &mut l.hardware),
                    ("外購 / 件", &mut l.bought_each),
                    ("外購 / kg", &mut l.bought_kg),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        dirty |= ui.add(egui::DragValue::new(v).range(0.0..=if label.contains('%') { 1000. } else { 1e12 })).changed();
                    });
                }
                dirty
            })
            .body_returned
            == Some(true)
        {
            self.invalidate();
        }
        ui.collapsing("常用規格與供應商配置", |ui| {
            ui.label("儲存選定軸的零件設定，套用時保留目標行程與負載。X2 與 X1 共用規格。");
            let k = if axis == 2 { 0 } else { axis };
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.label);
                if ui.button("新增").clicked()
                    && let Some(src) = axis_mut(&mut m.spec(), k)
                {
                    let label = if self.label.trim().is_empty() { format!("配置 {}", self.library.presets.len() + 1) } else { self.label.clone() };
                    self.library.presets.push(Preset { label, axis: src.clone() });
                    self.label.clear();
                }
            });
            let mut remove = None;
            for (i, p) in self.library.presets.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&p.label);
                        for name in ["導軌", "傳動", "馬達", "護罩", "底板", "滑台", "整軸"] {
                            if ui.button(name).clicked() {
                                let mut spec = m.spec();
                                if let Some(d) = axis_mut(&mut spec, k) {
                                    let s = &p.axis;
                                    match name {
                                        "導軌" => d.guide = s.guide.clone(),
                                        "傳動" => d.drive = s.drive.clone(),
                                        "馬達" => d.motor = s.motor.clone(),
                                        "護罩" => d.cover = s.cover.clone(),
                                        "底板" => {
                                            d.base = s.base.clone();
                                            d.machining.base = s.machining.base.clone();
                                        }
                                        "滑台" => {
                                            d.carriage = s.carriage.clone();
                                            d.machining.carriage = s.machining.carriage.clone();
                                        }
                                        _ => {
                                            *d = AxisSpec {
                                                travel: d.travel,
                                                travel_mode: d.travel_mode,
                                                load: d.load.clone(),
                                                cutting: d.cutting.clone(),
                                                ..s.clone()
                                            }
                                        }
                                    }
                                    result = Some(spec);
                                }
                            }
                        }
                        if ui.small_button("移除").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                self.library.presets.remove(i);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("收錄目前 BOM").clicked() {
                self.library.add_bom(&m);
            }
            ui.label("搜尋");
            ui.text_edit_singleline(&mut self.vendor_filter);
        });
        let mut dirty = false;
        for (i, r) in q.lines.iter().enumerate() {
            let title = format!("{} × {}　NT$ {:.2} {}", r.name, r.count, r.subtotal_twd, if r.quoted { "已報價" } else { "估" });
            if !format!("{} {} {} {}", title, r.spec, r.sku, r.vendor).to_lowercase().contains(&self.vendor_filter.to_lowercase()) {
                continue;
            }
            egui::CollapsingHeader::new(title).id_salt(i).show(ui, |ui| {
                ui.label(&r.spec);
                let lib = &mut self.library;
                let index = lib.items.iter().position(|v| v.name == r.name && v.spec == r.spec).unwrap_or_else(|| {
                    lib.items.push(Record { name: r.name.clone(), spec: r.spec.clone(), ..Default::default() });
                    lib.items.len() - 1
                });
                let entry = &mut lib.items[index];
                for (name, val) in [("供應商", &mut entry.vendor), ("料號", &mut entry.sku), ("網址", &mut entry.url)] {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        ui.text_edit_singleline(val);
                    });
                }
                let mut enabled = entry.unit_twd.is_some();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut enabled, "使用整件報價").changed() {
                        entry.unit_twd = enabled.then_some(r.subtotal_twd / r.count.max(1) as f64);
                        dirty = true;
                    }
                    if let Some(price) = &mut entry.unit_twd {
                        dirty |= ui.add(egui::DragValue::new(price).range(0.0..=1e12).prefix("NT$ ")).changed();
                    }
                });
            });
        }
        if dirty {
            self.invalidate();
        }
        result
    }
}
