//! Inspection tools. Background results are owned by the corresponding parameter revision.
use super::*;
use crate::sweep;
use std::sync::atomic::{AtomicBool, AtomicU32};

#[derive(Default)]
pub(super) struct Studio {
    open: bool,
    tab: usize,
    cfg: sweep::Config,
    report: Option<Arc<sweep::Report>>,
    running: Option<mpsc::Receiver<Result<sweep::Report, String>>>,
    progress: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    error: String,
    pub hits: Vec<usize>,
    pub witness: Option<[f64; 3]>,
    marker: Option<[f32; 3]>,
    filter: String,
    strict: bool,
    history: [Vec<Spec>; 3],
    future: [Vec<Spec>; 3],
    previous: Option<Instant>,
    pub shop: crate::shop::Panel,
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Studio {
    pub(super) fn clear_location(&mut self) {
        self.witness = None;
        self.marker = None;
        self.hits.clear();
    }

    pub fn invalidate(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.running = None;
        self.report = None;
        self.clear_location();
        self.error.clear();
        self.shop.invalidate();
    }
    pub fn remember(&mut self, page: Page, before: Spec, combine: bool) {
        let k = page as usize;
        if !combine || self.previous.is_none_or(|t| t.elapsed() > Duration::from_millis(420)) || self.history[k].is_empty() {
            if self.history[k].len() >= 80 {
                self.history[k].remove(0);
            }
            self.history[k].push(before);
        }
        self.previous = combine.then(Instant::now);
        self.future[k].clear();
    }
    pub fn reset_history(&mut self, page: Page) {
        self.history[page as usize].clear();
        self.future[page as usize].clear();
        self.previous = None;
    }
    pub fn checked(&self) -> Option<Arc<sweep::Report>> {
        self.report.clone().filter(|v| v.config == self.cfg && v.config.include_overrun)
    }
    fn run(&mut self, m: Arc<Machine>, ctx: egui::Context) {
        self.invalidate();
        self.progress = Arc::default();
        self.stop = Arc::default();
        let (tx, rx) = mpsc::channel();
        let (cfg, progress, stop) = (self.cfg, self.progress.clone(), self.stop.clone());
        self.running = Some(rx);
        std::thread::spawn(move || {
            let (result, _) = timed(|| {
                sweep::scan(&m, cfg, |p| {
                    let pct = (p * 1000.) as u32;
                    let prior = progress.fetch_max(pct, Ordering::Relaxed);
                    if pct > prior {
                        ctx.request_repaint();
                    }
                    !stop.load(Ordering::Relaxed)
                })
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) {
        if let Some(rx) = &self.running {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("掃描中斷".into()),
            };
            self.running = None;
            match result {
                Ok(r) if !self.stop.load(Ordering::Relaxed) => self.report = Some(Arc::new(r)),
                Ok(_) => self.error = "已取消掃描".into(),
                Err(e) => self.error = e,
            }
        }
    }
}

impl App {
    fn apply_edit(&mut self, s: Spec) {
        match s {
            Spec::Axis(s) => self.axis = s,
            Spec::Table(s) => self.table = *s,
            Spec::Xyz(s) => self.xyz = *s,
        }
        self.edited[self.page as usize] = true;
        self.on_change();
    }

    fn history(&mut self, undo: bool) {
        let current = self.current();
        let k = self.page as usize;
        let state = &mut self.studio;
        let (from, to) = if undo { (&mut state.history[k], &mut state.future[k]) } else { (&mut state.future[k], &mut state.history[k]) };
        if let Some(v) = from.pop() {
            to.push(current);
            state.previous = None;
            self.apply_edit(v);
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let k = self.page as usize;
        let shortcut = ui.ctx().memory(|mem| mem.focused().is_none()) && self.asked.is_none();
        let undo = shortcut && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
        let redo = shortcut && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y));
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.studio.history[k].is_empty(), egui::Button::new("復原")).on_hover_text("Ctrl+Z").clicked() || undo {
                self.history(true);
            }
            if ui.add_enabled(!self.studio.future[k].is_empty(), egui::Button::new("重做")).on_hover_text("Ctrl+Y").clicked() || redo {
                self.history(false);
            }
            ui.separator();
            for (i, name) in ["全行程干涉", "零件樹", "剖面與量測", "零件庫與成本", "自動選型"].into_iter().enumerate() {
                if ui.selectable_label(self.studio.open && self.studio.tab == i, name).clicked() {
                    self.studio.open = !self.studio.open || self.studio.tab != i;
                    self.studio.tab = i;
                }
            }
            ui.separator();
            ui.checkbox(&mut self.studio.strict, "正式出圖").on_hover_text("先完成含額外行程的掃描，檢核通過才會寫入");
            if self.studio.running.is_some() {
                ui.add(egui::ProgressBar::new(self.studio.progress.load(Ordering::Relaxed) as f32 / 1000.).desired_width(92.).show_percentage());
            } else if let Some(v) = &self.studio.report {
                let color = if !v.ok() {
                    ERR
                } else if !v.hits.is_empty() {
                    WARN
                } else {
                    OK
                };
                ui.colored_label(color, format!("掃描 {} 處干涉，{} 處間隙提示", v.clashes(), v.hits.len() - v.clashes()));
            } else if self.studio.strict {
                ui.colored_label(WARN, "尚需全行程掃描");
            } else {
                ui.weak("草稿輸出");
            }
        });
    }
    pub(super) fn export_check(&mut self) -> Result<Option<Arc<sweep::Report>>, String> {
        if !self.studio.strict {
            return Ok(None);
        }
        if let Some(r) = self.studio.checked() {
            return Ok(Some(r));
        }
        self.studio.open = true;
        self.studio.tab = 0;
        Err("請先完成包含額外行程的全行程掃描，再正式出圖".into())
    }
    pub(super) fn prepare_inspection(&mut self) {
        let st = &mut self.studio;
        let v = &mut self.view;
        let measuring = st.open && st.tab == 2;
        if measuring != v.measuring {
            v.points.clear();
            v.selected = None;
        }
        v.picking = st.open && matches!(st.tab, 1 | 2);
        v.measuring = measuring;
        if v.inspect.explode > 0.0 {
            st.clear_location();
        }
        v.marker = st.marker;
    }

    pub(super) fn tools(&mut self, ctx: &egui::Context, editor: egui::Rect) {
        let mut show = self.studio.open;
        if !show {
            return;
        }
        let title = ["全行程干涉", "零件樹", "剖面與量測", "零件庫與成本", "自動選型"][self.studio.tab];
        egui::Window::new(title)
            .id(egui::Id::new(("cnc_inspection", self.studio.tab)))
            .open(&mut show)
            // Leave the model and playback controls visible when a tool opens.
            // Keep the window movable and resizable once the user places it.
            .default_pos(editor.min + egui::vec2(8., 6.))
            .default_width((editor.width() - 32.).min(393.))
            .resizable(true)
            .hscroll(true)
            .vscroll(true)
            .max_height((editor.height() - 58.).max(180.))
            .show(ctx, |ui| {
                ui.spacing_mut().text_edit_width = (ui.available_width() - 144.).clamp(100., 250.);
                let Some(m) = self.machine().cloned() else {
                    if let Some(e) = self.error() {
                        ui.colored_label(ERR, e);
                    } else {
                        ui.spinner();
                    }
                    return;
                };
                match self.studio.tab {
                    0 => self.scan_ui(ui, m),
                    1 => self.tree_ui(ui, &m),
                    2 => self.section_ui(ui),
                    _ => {
                        let edit = self.studio.shop.ui(ui, m, self.studio.tab == 4, self.chosen);
                        if let Some(s) = edit {
                            let old = self.current();
                            self.studio.remember(self.page, old, false);
                            self.apply_edit(s);
                        }
                    }
                }
            });
        self.studio.open = show;
    }

    fn scan_ui(&mut self, ui: &mut egui::Ui, m: Arc<Machine>) {
        ui.label("直線平移掃掠整段行程，旋轉、折疊和多軸的其餘方向依步距取樣。");
        let st = &mut self.studio;
        let prev = st.cfg;
        ui.add_enabled_ui(st.running.is_none(), |ui| {
            for (name, value, min, max) in [
                ("取樣步距", &mut st.cfg.step_mm, 0.01, 1000.),
                ("表面容差", &mut st.cfg.tolerance_mm, 0.0001, 1.),
                ("間隙警示，0 關閉", &mut st.cfg.clearance_mm, 0., 100.),
            ] {
                ui.horizontal(|ui| {
                    ui.label(name);
                    ui.add(egui::DragValue::new(value).speed(0.01).range(min..=max).suffix(" mm"));
                });
            }
            ui.checkbox(&mut st.cfg.include_overrun, "包含兩端額外行程");
        });
        if prev != st.cfg {
            st.invalidate();
        }
        if st.running.is_none() {
            if ui.button("開始全行程檢查").clicked() {
                st.run(m.clone(), ui.ctx().clone());
            }
        } else if ui.button("停止掃描").clicked() {
            st.stop.store(true, Ordering::Relaxed);
        }
        if !st.error.is_empty() {
            ui.colored_label(ERR, &st.error);
        }
        if let Some(r) = st.report.clone() {
            ui.separator();
            ui.label(format!("{} 對候選零件，{} 次掃描或取樣", r.pairs, r.poses));
            let why = crate::delivery::problems(&m, &r);
            if why.is_empty() {
                ui.colored_label(OK, "本次檢核通過，仍須核對設計假設與加工公差。");
            }
            for w in why {
                ui.colored_label(ERR, w);
            }
            if ui.button("清除定位").clicked() {
                st.clear_location();
            }
            for hit in &r.hits {
                let label = hit.gap_mm.map_or_else(|| "干涉".to_string(), |g| format!("間隙 {g:.3} mm"));
                let [x, y, z] = hit.pos;
                let [a, b, c] = hit.at;
                let msg = format!(
                    "{}　{} × {}\n滑台相對中心 {x:.2} / {y:.2} / {z:.2} mm\n位置 {a:.2} / {b:.2} / {c:.2} mm",
                    label, hit.parts[0], hit.parts[1]
                );
                if ui.selectable_label(st.hits == hit.items && st.witness == Some(hit.pos), msg).clicked() {
                    self.playing = false;
                    self.view.inspect = Default::default();
                    self.view.selected = None;
                    self.view.hide_cover_panels.as_mut().map(|p| *p = false);
                    self.view.points.clear();
                    st.marker = Some(hit.at.map(|c| c as f32));
                    st.hits = hit.items.to_vec();
                    st.witness = Some(hit.pos);
                    self.pos = std::array::from_fn(|k| (hit.pos[k] / m.reach()[k].max(1e-6)).clamp(-1., 1.));
                }
            }
        }
    }

    fn tree_ui(&mut self, ui: &mut egui::Ui, m: &Machine) {
        ui.label("點選模型或零件名稱以標示。顯示設定只影響預覽。");
        ui.horizontal(|ui| {
            ui.label("篩選");
            ui.text_edit_singleline(&mut self.studio.filter);
        });
        if ui.button("顯示全部並清除選取").clicked() {
            self.view.inspect = Default::default();
            self.view.selected = None;
            self.view.points.clear();
            self.studio.clear_location();
        }
        let v = &mut self.view;
        ui.horizontal(|ui| {
            ui.label("爆炸距離");
            if ui.add(egui::Slider::new(&mut v.inspect.explode, 0.0..=2.0)).changed() {
                v.points.clear();
            }
        });
        if let Some(id) = v.selected
            && let Some(item) = m.items().get(id)
        {
            let p = &m.parts()[item.part];
            ui.strong(format!("{}　{}", p.name, p.spec));
            ui.label(format!("{} · {:.3} kg", p.material.label_zh(), p.mass()));
        }
        for (k, p) in m.parts().iter().enumerate() {
            if !format!("{} {}", p.name, p.spec).to_lowercase().contains(&self.studio.filter.trim().to_lowercase()) {
                continue;
            }
            let ids: Vec<_> = m.items().iter().enumerate().filter(|(_, i)| i.part == k).map(|(j, _)| j).collect();
            egui::CollapsingHeader::new(format!("{} × {}", p.name, ids.len())).id_salt(k).show(ui, |ui| {
                ui.weak(&p.spec);
                for id in ids {
                    ui.push_id(id, |ui| {
                        ui.horizontal(|ui| {
                            if ui.selectable_label(v.selected == Some(id), format!("#{}", id + 1)).clicked() {
                                v.selected = Some(id);
                                self.studio.hits.clear();
                            }
                            for (name, list) in [("隱藏", &mut v.inspect.hidden), ("透明", &mut v.inspect.ghost)] {
                                let on = list.contains(&id);
                                if ui.selectable_label(on, name).clicked() {
                                    if on {
                                        list.retain(|&a| a != id);
                                    } else {
                                        list.push(id);
                                    }
                                    if on || name == "隱藏" {
                                        v.inspect.isolated = None;
                                    }
                                }
                            }
                            let iso = v.inspect.isolated == Some(id);
                            if ui.selectable_label(iso, "隔離").clicked() {
                                v.inspect.isolated = (!iso).then_some(id);
                            }
                        })
                    });
                }
            });
        }
    }
    fn section_ui(&mut self, ui: &mut egui::Ui) {
        self.playing = false;
        let v = &mut self.view;
        v.inspect.explode = 0.;
        ui.horizontal(|ui| {
            for (i, name) in ["X 剖面", "Y 剖面", "Z 剖面"].into_iter().enumerate() {
                if ui.selectable_label(v.inspect.slice.is_some_and(|c| c.0 == i), name).clicked() {
                    let [a, b] = v.scene().unwrap().bounds(i);
                    v.inspect.slice = Some((i, (a + b) / 2., false));
                }
            }
            if ui.button("還原").clicked() {
                v.inspect.slice = None;
            }
        });
        if let Some((i, mut at, mut flip)) = v.inspect.slice {
            let [a, b] = v.scene().unwrap().bounds(i);
            ui.add(egui::Slider::new(&mut at, a..=b).suffix(" mm"));
            ui.checkbox(&mut flip, "反向切除");
            v.inspect.slice = Some((i, at, flip));
        }
        ui.separator();
        ui.label("在模型表面依序點 A、B、C，量取距離與 ∠ABC。數值依預覽網格估算。");
        if ui.button("清除量測").clicked() {
            v.points.clear();
            v.selected = None;
        }
        for (i, [x, y, z]) in v.points.iter().enumerate() {
            ui.label(format!("{}　{x:.3} / {y:.3} / {z:.3} mm", ["A", "B", "C"][i]));
        }
        let p: Vec<_> = v.points.iter().map(|q| crate::geom::v3(q[0] as f64, q[1] as f64, q[2] as f64)).collect();
        if p.len() > 1 {
            let u = p[0] - p[1];
            ui.strong(format!("AB = {:.3} mm", u.norm()));
            if p.len() == 3 {
                let t = p[2] - p[1];
                ui.label(format!("BC = {:.3} mm", t.norm()));
                if t.norm() * u.norm() > 1e-9 {
                    ui.strong(format!("∠ABC = {:.2}°", u.cross(t).norm().atan2(u.dot(t)).to_degrees()));
                }
            }
        }
    }
}
