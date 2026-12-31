//! Graphical user interface (egui): choices with pictures, 3D preview with the moving carriage, dimensions and parts list.

mod editor;
mod icons;
mod view3d;
mod studio;
mod window;

use crate::capacity::{Capacity, hertz};
use crate::failure::Weak;
use crate::agent;
use crate::export::What;
use crate::geom::plain;
use crate::machine::{Machine, Spec};
use crate::model::{Model, TOLERANCE};
use crate::params::*;
use crate::render::{Scene, View, encode_png};
use crate::table::Table;
use crate::xyz::Xyz;
use eframe::egui::{self, Align2, Color32, FontData, FontFamily, FontId, RichText, Stroke, vec2};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};
use view3d::View3D;

pub use window::run;

/// Start-up options.
#[derive(Default)]
pub struct Options {
    /// Spec to open.
    pub spec: Option<Spec>,
    /// Save a picture of the window to this PNG file once the machine is shown, then quit.
    pub screenshot: Option<PathBuf>,
}

/// Machine of a version of the parameters, with its picture, and how many seconds it took.
struct Built {
    version: u64,
    result: Result<(Arc<Machine>, Scene), String>,
    seconds: f64,
}

/// The result of `f` and its duration in seconds. A defect of the program is reported instead of leaving the window waiting forever.
fn timed<T>(f: impl FnOnce() -> Result<T, String>) -> (Result<T, String>, f64) {
    let t0 = Instant::now();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    (result.unwrap_or_else(|_| Err("內部錯誤 (internal error)".into())), t0.elapsed().as_secs_f64())
}

/// What waits for an answer, because it throws away parameters that have not been saved.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Close,
    Open,
    Example(Example),
    TableExample(TableExample),
    XyzExample(XyzExample),
}

/// What the window works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Axis,
    Table,
    Xyz,
}

impl Page {
    const ALL: [Page; 3] = [Page::Axis, Page::Table, Page::Xyz];

    fn of(m: &Machine) -> Page {
        match m {
            Machine::Axis(_) => Page::Axis,
            Machine::Table(_) => Page::Table,
            Machine::Xyz(_) => Page::Xyz,
        }
    }
}

/// Seconds from one end of the travel to the other in the animation.
const WAY_SECONDS: f64 = 3.0;

const ACCENT: Color32 = Color32::from_rgb(25, 105, 200);
const WARN: Color32 = Color32::from_rgb(176, 110, 0);
const ERR: Color32 = Color32::from_rgb(200, 30, 30);
const OK: Color32 = Color32::from_rgb(20, 130, 60);

pub struct App {
    ctx: egui::Context,
    page: Page,
    axis: AxisSpec,
    table: TableSpec,
    xyz: XyzSpec,
    /// Axis of the table whose parameters are shown, see `Machine::nth`.
    chosen: usize,
    /// The user has changed the parameters of the page since they were saved or opened.
    edited: [bool; 3],
    /// Question about them that is on screen.
    asked: Option<Step>,
    /// The user wants to close the window without saving them.
    careless: bool,
    version: u64,
    /// The version for which a build was started.
    requested: u64,
    building: bool,
    /// The version whose parts are checked for clashes in the background.
    checked: Arc<AtomicU64>,
    /// Files that are being written.
    writing: Option<mpsc::Receiver<Result<String, String>>>,
    changed_at: Option<Instant>,
    /// The machine that is shown, perhaps the last valid one.
    model: Option<Arc<Machine>>,
    error: Option<String>,
    build_secs: f64,
    tx: mpsc::Sender<Built>,
    rx: mpsc::Receiver<Built>,
    view: View3D,
    studio: studio::Studio,
    /// Whether what fails first is red, and the entry of the ranking that is red instead.
    show_weak: bool,
    chosen_weak: Option<String>,
    /// What decides how large the machine is that the camera looks at.
    looked_at: Option<String>,
    /// Places of the carriages from -1 (left, front, below) to 1 (right, back, above), and where they go.
    pos: [f64; 3],
    forward: [bool; 3],
    playing: bool,
    status: String,
    status_err: bool,
    screenshot: Option<PathBuf>,
    /// Whether the picture of the window could be saved, as soon as this is known.
    shot: Option<Result<(), String>>,
    settled_frames: u32,
}

/// Fonts for Traditional Chinese in the order of preference.
const FONTS: [&str; 7] = [
    "msjh.ttc",
    "msyh.ttc",
    "mingliu.ttc",
    "kaiu.ttf",
    "/System/Library/Fonts/PingFang.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
];

/// The fonts of egui have no Chinese characters: one of the system comes first.
fn fonts() -> egui::FontDefinitions {
    static SYSTEM: OnceLock<Option<Arc<FontData>>> = OnceLock::new();
    let system = SYSTEM.get_or_init(|| {
        let folder = PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
        // an absolute path replaces the folder
        FONTS.iter().find_map(|name| std::fs::read(folder.join(name)).ok()).map(|data| Arc::new(FontData::from_owned(data)))
    });
    let mut fonts = egui::FontDefinitions::default();
    if let Some(font) = system {
        fonts.font_data.insert("system".into(), font.clone());
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "system".into());
        fonts.families.entry(FontFamily::Monospace).or_default().push("system".into());
    }
    fonts
}

impl App {
    pub fn new(ctx: &egui::Context, opts: Options) -> Self {
        let mut app = App::closed(opts);
        app.attach(ctx);
        app
    }

    /// Everything but a window.
    fn closed(opts: Options) -> Self {
        let (tx, rx) = mpsc::channel();
        let (mut axis, mut table, mut xyz, mut page) = (AxisSpec::default(), TableSpec::default(), XyzSpec::default(), Page::Axis);
        match opts.spec {
            Some(Spec::Axis(s)) => axis = s,
            Some(Spec::Table(s)) => (table, page) = (*s, Page::Table),
            Some(Spec::Xyz(s)) => (xyz, page) = (*s, Page::Xyz),
            None => {}
        }
        App {
            ctx: egui::Context::default(),
            page,
            axis,
            table,
            xyz,
            chosen: 0,
            edited: [false; 3],
            asked: None,
            careless: false,
            version: 1,
            requested: 0,
            building: false,
            checked: Arc::default(),
            writing: None,
            changed_at: None,
            model: None,
            error: None,
            build_secs: 0.0,
            tx,
            rx,
            view: View3D::default(),
            studio: studio::Studio::default(),
            show_weak: true,
            chosen_weak: None,
            looked_at: None,
            pos: [0.0; 3],
            forward: [true; 3],
            playing: false,
            status: "就緒。在左邊選擇底座、導軌、傳動與馬達位置。".into(),
            status_err: false,
            screenshot: opts.screenshot,
            shot: None,
            settled_frames: 0,
        }
    }

    /// Goes on in the window of `ctx`.
    fn attach(&mut self, ctx: &egui::Context) {
        ctx.set_theme(egui::Theme::Light);
        ctx.set_fonts(fonts());
        self.ctx = ctx.clone();
        self.view.forget_picture();
        self.settled_frames = 0;
    }

    /// Parameters of the single axis.
    pub fn spec(&self) -> &AxisSpec {
        &self.axis
    }
    pub fn table_spec(&self) -> &TableSpec {
        &self.table
    }
    pub fn xyz_spec(&self) -> &XyzSpec {
        &self.xyz
    }
    pub fn page(&self) -> Page {
        self.page
    }

    /// Pause the preview at each axis's relative position, from -1 to +1, with 0 in the middle.
    pub fn set_preview_position(&mut self, pos: [f64; 3]) {
        self.playing = false;
        self.studio.clear_location();
        self.view.points.clear();
        self.pos = pos.map(|v| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
        self.ctx.request_repaint();
    }

    /// Parameters of the page that is shown.
    fn current(&self) -> Spec {
        match self.page {
            Page::Axis => Spec::Axis(self.axis.clone()),
            Page::Table => Spec::Table(Box::new(self.table.clone())),
            Page::Xyz => Spec::Xyz(Box::new(self.xyz.clone())),
        }
    }

    pub fn set_spec(&mut self, spec: Spec) {
        match spec {
            Spec::Axis(s) => (self.axis, self.page) = (s, Page::Axis),
            Spec::Table(s) => (self.table, self.page) = (*s, Page::Table),
            Spec::Xyz(s) => (self.xyz, self.page) = (*s, Page::Xyz),
        }
        self.edited[self.page as usize] = false;
        self.studio.reset_history(self.page);
        self.on_change();
    }

    /// Shows another page. The parameters of all are kept.
    pub fn turn_to(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.on_change();
        }
    }

    /// The machine for the current parameters, as soon as it is there.
    pub fn machine(&self) -> Option<&Arc<Machine>> {
        self.model.as_ref().filter(|_| self.settled() && self.error.is_none())
    }
    /// The same if it is a single axis, a table, or a machine with three axes.
    pub fn model(&self) -> Option<&Model> {
        self.machine().and_then(|m| m.axis())
    }
    pub fn table(&self) -> Option<&Table> {
        self.machine().and_then(|m| m.table())
    }
    pub fn three(&self) -> Option<&Xyz> {
        self.machine().and_then(|m| m.xyz())
    }

    /// The machine that is shown if it belongs to this page; it may be older than the parameters.
    fn shown(&self) -> Option<&Arc<Machine>> {
        self.model.as_ref().filter(|m| Page::of(m) == self.page)
    }

    /// True when the axis (or the error) for the current parameters is on screen.
    pub fn settled(&self) -> bool {
        !self.building && self.requested == self.version
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn on_change(&mut self) {
        self.version += 1;
        self.studio.invalidate();
        self.checked.store(self.version,Ordering::Relaxed);
        self.changed_at = Some(Instant::now());
    }

    fn poll(&mut self) {
        self.studio.poll();
        if let Some(done) = self.writing.as_ref().and_then(|w| match w.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("輸出作業中斷，請檢查目的地並重新輸出".into())),
        }) {
            self.writing = None;
            match done {
                Ok(text) => self.set_status(text, false),
                Err(e) => self.set_status(format!("無法輸出: {e}"), true),
            }
        }
        while let Ok(done) = self.rx.try_recv() {
            self.building = false;
            if done.version != self.version {
                continue;
            }
            match done.result {
                Ok((model, scene)) => {
                    let of = |s: &AxisSpec| {
                        let ends = [0, 1].map(|i| {
                            let kind = s.cover.installed_kind(i);
                            let count = if kind == CoverKind::Bellows { s.cover.folds_at(i) } else { s.cover.sections_at(i) };
                            let width = s.cover.width_at(i);
                            let height = s.cover.height_at(i);
                            let side = if width == 0.0 { s.cover.side_clearance_at(i) } else { 0.0 };
                            let top = if height == 0.0 { s.cover.top_clearance_at(i) } else { 0.0 };
                            let section = if s.cover.steel(i) && (width == 0.0 || height == 0.0) { s.cover.section_clearance_at(i) } else { 0.0 };
                            let scissors = s.cover.steel(i) && s.cover.scissors_at(i);
                            (kind, count, width, height, side, top, s.cover.bottom_clearance_at(i), section, scissors)
                        });
                        format!("{:?} {:?} {:.0} {ends:?} {}", s.drive.kind, s.base.kind, s.usable_travel(), s.cover.economy)
                    };
                    let two = |s: &TableSpec, legs: f64| format!("{:?} {:?} {:?} {legs:.0} {} {}", s.kind, (s.x_pose, s.second().1, s.raise), s.y_pose, of(&s.x), of(&s.y));
                    let what = Some(match &*model {
                        Machine::Axis(m) => of(&m.spec),
                        Machine::Table(t) => two(&t.spec, t.dims.legs),
                        Machine::Xyz(t) => format!("{:?} {:?} {:?} {:.0} {} {}", t.spec.mount, t.spec.stand_zh(), t.spec.stand.place, t.dims.size[2] / 50.0, of(&t.spec.z), two(&t.spec.table, 0.0)),
                    });
                    let has_scissors = model.axes().into_iter().any(|axis| {
                        let cover = &axis.spec.cover;
                        (0..2).any(|i| cover.steel(i) && cover.scissors_at(i))
                    });
                    self.view.hide_cover_panels = has_scissors.then_some(self.view.hide_cover_panels.unwrap_or(false));
                    self.view.set_scene(scene, self.looked_at.is_none());
                    if self.looked_at != what {
                        self.view.refit();
                    }
                    self.looked_at = what;
                    self.build_secs = done.seconds;
                    self.model = Some(model);
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    /// Builds the machine of the current parameters in the background.
    fn schedule(&mut self) {
        if self.building || self.requested == self.version {
            return;
        }
        let wait = self.changed_at.map_or(Duration::ZERO, |t| Duration::from_millis(150).saturating_sub(t.elapsed()));
        if !wait.is_zero() {
            return self.ctx.request_repaint_after(wait);
        }
        let (version, spec, tx, ctx) = (self.version, self.current(), self.tx.clone(), self.ctx.clone());
        self.requested = version;
        let latest = self.checked.clone();
        latest.store(version, Ordering::Relaxed);
        self.building = true;
        std::thread::spawn(move || {
            let (result, seconds) = timed(|| {
                let model = Machine::build(&spec, TOLERANCE)?;
                let scene = Scene::new(model.parts(), model.items(), model.reach());
                Ok((Arc::new(model), scene))
            });
            let model = result.as_ref().ok().map(|r| r.0.clone());
            let _ = tx.send(Built { version, result, seconds });
            ctx.request_repaint();
            // this takes longer and is only worth it for the last change
            std::thread::sleep(Duration::from_millis(300));
            if let Some(m) = model.filter(|_| latest.load(Ordering::Relaxed) == version) {
                let _ = timed(|| Ok(m.failures().len()));
                ctx.request_repaint();
                if latest.load(Ordering::Relaxed) != version {
                    return;
                }
                let _ = timed(|| Ok(m.capacity().len()));
                ctx.request_repaint();
                if latest.load(Ordering::Relaxed) != version {
                    return;
                }
                let _ = timed(|| Ok(m.clashes().len()));
                ctx.request_repaint();
            }
        });
    }

    fn set_status(&mut self, msg: impl Into<String>, err: bool) {
        self.status = msg.into();
        self.status_err = err;
    }

    // ---------------------------------------------------------------- files

    /// Whether parameters would be lost that have not been saved. Closing loses those of all pages.
    fn at_risk(&self, step: Step) -> bool {
        match step {
            // the file may belong to any page
            Step::Close | Step::Open => self.edited.contains(&true),
            Step::Example(_) => self.edited[0],
            Step::TableExample(_) => self.edited[1],
            Step::XyzExample(_) => self.edited[2],
        }
    }

    /// Replaces the parameters, or asks first if the current ones have not been saved.
    fn replace(&mut self, step: Step) {
        if self.at_risk(step) { self.asked = Some(step) } else { self.go_on(step) }
    }

    fn go_on(&mut self, step: Step) {
        self.asked = None;
        match step {
            Step::Open => self.load_spec(),
            Step::Example(e) => {
                self.set_spec(Spec::Axis(e.spec()));
                self.set_status(format!("已載入範例：{}", e.label_zh()), false);
            }
            Step::TableExample(e) => {
                self.set_spec(Spec::Table(Box::new(e.spec())));
                self.set_status(format!("已載入範例：{}", e.label_zh()), false);
            }
            Step::XyzExample(e) => {
                self.set_spec(Spec::from(e.spec()));
                self.set_status(format!("已載入範例：{}", e.label_zh()), false);
            }
            Step::Close => {
                self.careless = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn question(&mut self, ctx: &egui::Context) {
        let Some(step) = self.asked else { return };
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(18);
        let r = egui::Modal::new(egui::Id::new("unsaved")).frame(frame).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("設定還沒有儲存").size(18.0).strong());
            ui.add_space(4.0);
            ui.label(if step == Step::Close { "關閉視窗後，修改過的設定會消失。" } else { "目前的設定會被取代。" });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let save = ui.button(RichText::new("儲存參數…").strong()).clicked();
                let go = ui.button(if step == Step::Close { "不儲存，直接關閉" } else { "不儲存，繼續" }).clicked();
                (save, go, ui.button("取消").clicked())
            })
            .inner
        });
        let (save, go, cancel) = r.inner;
        if save {
            // the page with the changes may be another one
            if let Some(page) = Page::ALL.into_iter().find(|p| self.edited[*p as usize]).filter(|_| !self.edited[self.page as usize]) {
                self.turn_to(page);
            }
            if self.save_spec() && !self.at_risk(step) {
                self.go_on(step);
            }
        } else if go {
            self.go_on(step);
        } else if cancel || r.should_close() {
            self.asked = None;
        }
    }

    fn load_spec(&mut self) {
        let Some(p) = rfd::FileDialog::new().set_title("開啟參數檔").add_filter("CNC 參數 JSON", &["json"]).pick_file() else { return };
        match agent::read_spec(&p) {
            Ok(s) => {
                self.set_spec(s);
                self.set_status(format!("已載入 {}", p.display()), false);
            }
            Err(e) => self.set_status(format!("無法讀取參數檔: {e}"), true),
        }
    }

    fn save_spec(&mut self) -> bool {
        let dialog = rfd::FileDialog::new().set_title("儲存參數檔").add_filter("CNC 參數 JSON", &["json"]).set_file_name(["linear_axis.json", "xy_table.json", "xyz_machine.json"][self.page as usize]);
        dialog.save_file().is_some_and(|p| self.save_spec_to(&p))
    }

    /// Writes the parameters to a file. Returns whether this has worked.
    pub fn save_spec_to(&mut self, p: &Path) -> bool {
        let written = agent::write_spec(&self.current(), p);
        match &written {
            Ok(()) => {
                self.edited[self.page as usize] = false;
                self.set_status(format!("已儲存 {}", p.display()), false);
            }
            Err(e) => self.set_status(format!("無法儲存: {e}"), true),
        }
        written.is_ok()
    }

    /// Asks for a folder and writes files into it.
    fn export(&mut self, what: &[What], native: bool) {
        if let Some(folder) = rfd::FileDialog::new().set_title("選擇輸出資料夾").pick_folder() {
            self.export_job(&folder, what, native);
        }
    }

    /// Writes one revision at a time into a fresh directory.
    pub fn export_to(&mut self, folder: &Path, what: &[What]) {
        self.export_job(folder, what, false);
    }

    fn export_job(&mut self, folder: &Path, what: &[What], native: bool) {
        if self.is_writing() { return; }
        let Some(model) = self.machine().cloned() else { return };
        let review = match self.export_check() {
            Ok(r) => r,
            Err(e) => { self.set_status(e, true); return; }
        };
        let (tx, rx) = mpsc::channel();
        let (folder, what, ctx) = (folder.to_path_buf(), what.to_vec(), self.ctx.clone());
        self.writing = Some(rx);
        self.set_status(format!("正在輸出到 {} …", folder.display()), false);
        std::thread::spawn(move || {
            let (result, _) = timed(|| {
                let files = crate::delivery::publish(&model, &folder, &what, review.as_deref())?;
                if native {
                    let script = files.iter().find(|p| p.ends_with("Build.ps1")).ok_or("缺少 Inventor 轉檔腳本")?;
                    let assembly = crate::inventor::convert(script)?;
                    return Ok(format!("已輸出 Inventor 組立件 {}", assembly.display()));
                }
                let mut dir = files.first().and_then(|p| p.parent()).unwrap_or(&folder);
                if matches!(dir.file_name().and_then(|s| s.to_str()), Some("加工件" | "工程圖" | "Inventor")) {
                    dir = dir.parent().unwrap_or(dir);
                }
                Ok(format!("已輸出 {} 個檔案到 {}", files.len(), dir.display()))
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub fn is_writing(&self) -> bool {
        self.writing.is_some()
    }

    pub fn status(&self) -> (&str, bool) {
        (&self.status, self.status_err)
    }

    // ---------------------------------------------------------------- panels

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("CNC 產生器").size(20.0).strong());
            ui.add_space(4.0);
            let mut page = self.page;
            editor::switch(ui, &mut page, &[(Page::Axis, "單軸致動器", "一支軸"), (Page::Table, "雙軸平台", "兩個方向：十字型或 H 型"), (Page::Xyz, "三軸平台", "再加上 Z 軸")]);
            self.turn_to(page);
            ui.separator();
            let mut picked = None;
            egui::ComboBox::from_id_salt("example").selected_text("從範例開始…").width(210.0).show_ui(ui, |ui| {
                let axis = Example::ALL.iter().map(|e| (e.label_zh(), Step::Example(*e)));
                let table = TableExample::ALL.iter().map(|e| (e.label_zh(), Step::TableExample(*e)));
                let xyz = XyzExample::ALL.iter().map(|e| (e.label_zh(), Step::XyzExample(*e)));
                let all: Vec<(&str, Step)> = match self.page {
                    Page::Axis => axis.collect(),
                    Page::Table => table.collect(),
                    Page::Xyz => xyz.collect(),
                };
                for (label, step) in all {
                    if ui.selectable_label(false, label).clicked() {
                        picked = Some(step);
                    }
                }
            });
            if let Some(step) = picked {
                self.replace(step);
            }
            if ui.button("開啟參數…").on_hover_text("載入參數檔 (JSON)").clicked() {
                self.replace(Step::Open);
            }
            if ui.button("儲存參數…").on_hover_text("將目前設定存成參數檔 (JSON)").clicked() {
                self.save_spec();
            }
            ui.separator();
            ui.add_enabled_ui(self.machine().is_some() && self.writing.is_none(), |ui| {
                let mut what = None;
                let mut native = false;
                if ui.button(RichText::new("輸出全部…").strong()).on_hover_text("輸出 STEP、STL、DXF、A3 工程圖、BOM、計算書、圖片、參數與出圖清單").clicked() {
                    what = Some(What::ALL.to_vec());
                }
                if ui.button("BOM 零件表…").on_hover_text("Excel (xlsx) 與 CSV").clicked() {
                    what = Some(vec![What::Bom]);
                }
                if ui.button("設計計算書…").on_hover_text("Word (docx)：公式、代入數值、檢核總表").clicked() {
                    what = Some(vec![What::Book]);
                }
                ui.menu_button("只輸出… ⏷", |ui| {
                    for w in What::ALL.into_iter().chain([What::A4, What::Inventor]) {
                        if ui.button(w.label_zh()).clicked() {
                            what = Some(vec![w]);
                            ui.close();
                        }
                    }
                    if cfg!(windows) && ui.button("Inventor 原生 IPT＋IAM…")
                        .on_hover_text("本機須安裝 Inventor。轉入實體並在行程中點固定每個零件。").clicked() {
                        what = Some(vec![What::Inventor]);
                        native = true;
                        ui.close();
                    }
                });
                if let Some(w) = what {
                    self.export(&w, native);
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let color = if self.status_err { ERR } else { ui.visuals().text_color() };
            // Reserve the right end for the model status even with long export paths.
            let available = (ui.available_width() - 330.0).max(80.0);
            ui.allocate_ui(vec2(available, ui.spacing().interact_size.y), |ui| {
                ui.add(egui::Label::new(RichText::new(&self.status).color(color)).truncate()).on_hover_text(&self.status);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if !self.settled() {
                    ui.label("模型計算中…");
                    ui.add(egui::Spinner::new());
                } else if let Some(m) = self.machine() {
                    let text = format!("✔ 模型就緒：{} 種零件、共 {} 件 · {:.2} s", m.parts().len(), m.items().len(), self.build_secs);
                    match m.known_clashes() {
                        None=>{ui.colored_label(WARN,"模型就緒，快檢中…");}
                        Some([])=>{ui.label(RichText::new(text).color(OK));}
                        Some(hits)=>{ui.colored_label(ERR,format!("快檢發現 {} 處干涉",hits.len()));}
                    }
                }
            });
        });
    }

    fn view_ui(&mut self, ui: &mut egui::Ui) {
        self.prepare_inspection();
        let width = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("3D 預覽").size(15.0).strong());
            let views = [
                ("立體", View::Iso),
                ("背側", View::IsoBack),
                ("底側", View::Below),
                ("前", View::Front),
                ("後", View::Back),
                ("左", View::Left),
                ("右", View::Right),
                ("上", View::Top),
            ];
            for (label, v) in views {
                if ui.button(label).clicked() {
                    self.view.look(v);
                }
            }
            ui.checkbox(&mut self.view.show_edges, "邊線");
            if let Some(hide) = &mut self.view.hide_cover_panels {
                ui.checkbox(hide, "隱藏罩板")
                    .on_hover_text("隱藏硬式護罩的罩板，播放時可觀察剪刀連桿。只影響 3D 預覽，干涉檢查和匯出仍保留罩板。");
            }
        });
        let half = self.model.as_ref().map_or([0.0; 3], |m| m.reach());
        self.view.marked = if !self.studio.hits.is_empty() {self.studio.hits.clone()}
            else if let Some(id)=self.view.selected {vec![id]} else if self.view.picking {Vec::new()} else {self.weak_items()};
        let size = vec2(width, ui.available_height() - 4.0 - 28.0 * half.iter().filter(|h| **h > 0.0).count().max(1) as f32);
        let where_at=self.studio.witness.unwrap_or_else(||std::array::from_fn(|k|self.pos[k]*half[k]));
        let rect=self.view.ui(ui,size,where_at,self.playing).rect;
        let was=self.pos;
        self.play_bar(ui,half);
        if self.playing || self.pos!=was {
            self.view.points.clear();
            self.studio.clear_location();
        }
        let painter = ui.painter_at(rect);
        let weak = ui.visuals().weak_text_color();
        if self.view.scene().is_some() {
            let hint = "左鍵旋轉 · 右鍵平移 · 滾輪縮放 · 雙擊重設";
            painter.text(rect.right_bottom() - vec2(10.0, 8.0), Align2::RIGHT_BOTTOM, hint, FontId::proportional(12.0), weak);
        }
        if let Some(e) = self.error() {
            let stale = if self.view.scene().is_some() { "\n(畫面為上一個有效的模型)" } else { "" };
            let galley = painter.layout(format!("✖ {e}{stale}"), FontId::proportional(15.0), ERR, rect.width() - 60.0);
            let r = egui::Rect::from_min_size(rect.left_top() + vec2(16.0, 14.0), galley.size());
            painter.rect(r.expand(8.0), 6.0, Color32::from_rgb(255, 240, 240), Stroke::new(1.0_f32, ERR), egui::StrokeKind::Middle);
            painter.galley(r.min, galley, ERR);
        }
    }

    /// Moves the carriages.
    fn play_bar(&mut self, ui: &mut egui::Ui, half: [f64; 3]) {
        ui.horizontal(|ui| {
            let label = if self.playing { "⏸ 暫停" } else { "▶ 播放" };
            if ui.add_sized([76.0, 24.0], egui::Button::new(label)).on_hover_text("讓滑台來回移動").clicked() {
                self.playing = !self.playing;
            }
            let table = half[1] > 0.0;
            self.slider(ui, 0, half[0], if table { "X 滑台位置" } else { "滑台位置" });
        });
        for (k, label) in [(1, "Y 滑台位置"), (2, "Z 滑台高度")] {
            if half[k] > 0.0 {
                ui.horizontal(|ui| {
                    ui.add_space(76.0 + ui.spacing().item_spacing.x);
                    self.slider(ui, k, half[k], label);
                });
            }
        }
    }

    fn slider(&mut self, ui: &mut egui::Ui, k: usize, half: f64, label: &str) {
        let l = ui.label(label);
        ui.spacing_mut().slider_width = (ui.available_width() - 110.0).clamp(60.0, 620.0);
        // counted from the left, front or lower end of the travel
        if let Some(pos) = self.studio.witness && pos[k].abs() > half + 1e-7 {
            let label = RichText::new(format!("額外行程 {:.2} mm", pos[k] + half)).color(WARN);
            if ui.button(label).on_hover_text("相對可用行程起點。按一下回到可用行程端點。").clicked() {
                self.studio.clear_location();
            }
            return;
        }
        let mut at = (self.pos[k] + 1.0) * half;
        // The animated position has more precision than the readout. Rounding
        // it on every frame makes the slider report a user edit and stop playback.
        let r = ui.add(egui::Slider::new(&mut at, 0.0..=(2.0 * half).max(1e-6))
            .clamping(egui::SliderClamping::Edits).fixed_decimals(1).suffix(" mm")).labelled_by(l.id);
        if r.changed() && half > 0.0 {
            (self.pos[k], self.playing) = ((at / half - 1.0).clamp(-1.0, 1.0), false);
        }
    }

    fn animate(&mut self, ctx: &egui::Context) {
        if self.playing {
            // a window that was hidden does not jump
            let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
            for k in 0..3 {
                // every carriage has its own pace, so that all get everywhere
                let way = WAY_SECONDS * [1.0, 1.618, 0.77][k];
                self.pos[k] += 2.0 * dt / way * if self.forward[k] { 1.0 } else { -1.0 };
                if self.pos[k].abs() >= 1.0 {
                    (self.forward[k], self.pos[k]) = (self.pos[k] < 0.0, self.pos[k].clamp(-1.0, 1.0));
                }
            }
            ctx.request_repaint();
        }
    }

    /// What fails first; a click makes it red in the picture.
    fn ranking(&mut self, ui: &mut egui::Ui, all: Option<&[Weak]>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("失效排行").size(15.0).strong()).on_hover_text("最先失效的排在最上面。手算公式概算，用來找弱點，不能當強度證明");
            ui.checkbox(&mut self.show_weak, "標紅").on_hover_text("在 3D 預覽把最弱（或點選）的零件標成紅色，會透過前面的零件看到");
        });
        let Some(all) = all else {
            ui.weak("失效排行計算中…");
            return;
        };
        ui.weak("安全係數：負荷再放大幾倍才會失效").on_hover_text("轉速類的項目是轉速再提高幾倍。\n紅色：低於需要值，會失效\n橘色：夠，但比需要值多不到一半\n綠色：夠");
        let head = |ui: &mut egui::Ui| {
            for (t, hint) in [("名次", "依「安全係數 ÷ 需要值」由小到大"), ("安全係數", "負荷再放大幾倍才會失效"), ("需要", "至少要有的安全係數。壽命、轉速等檢核的容許值已含餘裕，所以只要 1 倍"), ("位置", "點一下，3D 預覽會把它標成紅色")] {
                ui.weak(t).on_hover_text(hint);
            }
            ui.end_row();
        };
        let row = |ui: &mut egui::Ui, n: usize, w: &Weak, chosen: &mut Option<String>| {
            let color = if !w.ok() { ERR } else if w.rank() < 1.5 { WARN } else { OK };
            ui.weak(format!("{}", n + 1));
            ui.label(RichText::new(format!("{} 倍", w.times())).strong().color(color)).on_hover_text(format!("安全係數 {} 倍，需要 {} 倍以上", w.times(), plain(w.wanted, 2)));
            ui.weak(format!("≥ {} 倍", plain(w.wanted, 2)));
            let on = chosen.as_ref().map_or(n == 0, |c| *c == w.name);
            let text = format!("{}\n{}\n{}", w.name, w.mode, w.detail);
            if ui.add(egui::Button::selectable(on, &w.name).truncate()).on_hover_text(text).clicked() {
                *chosen = Some(w.name.clone());
            }
            ui.end_row();
        };
        if self.chosen_weak.as_ref().is_some_and(|c| !all.iter().any(|w| w.name == *c)) {
            self.chosen_weak = None;
        }
        let chosen = &mut self.chosen_weak;
        egui::Grid::new("ranking").num_columns(4).spacing([8.0, 2.0]).show(ui, |ui| {
            head(ui);
            all.iter().take(SHOWN).enumerate().for_each(|(n, w)| row(ui, n, w, chosen));
        });
        if let Some(w) = chosen.as_ref().map_or(all.first(), |c| all.iter().find(|w| w.name == *c)) {
            ui.label(RichText::new(format!("會怎麼壞：{}", w.mode)).color(if w.ok() { WARN } else { ERR }));
            ui.weak(&w.detail);
        }
        if all.len() > SHOWN {
            ui.collapsing(format!("其餘 {} 項", all.len() - SHOWN), |ui| {
                egui::Grid::new("ranking_rest").num_columns(4).spacing([8.0, 2.0]).show(ui, |ui| all.iter().enumerate().skip(SHOWN).for_each(|(n, w)| row(ui, n, w, chosen)));
            });
        }
    }

    /// The items that are red in the picture that is shown.
    pub fn marked(&self) -> &[usize] {
        &self.view.marked
    }

    /// Those of the chosen entry of the ranking, or of the weakest.
    fn weak_items(&self) -> Vec<usize> {
        let all = self.shown().filter(|_| self.show_weak).and_then(|m| m.known_failures()).unwrap_or_default();
        let one = self.chosen_weak.as_ref().and_then(|c| all.iter().find(|w| w.name == *c)).or(all.first());
        one.map(|w| w.items.clone()).unwrap_or_default()
    }

    fn results_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::both().id_salt(("results", self.page as usize)).auto_shrink([false, false]).show(ui, |ui| {
            let width = (ui.available_width() - 8.0).max(1.0);
            ui.set_max_width(width);
            self.result_details(ui, width);
            ui.add_space(10.0);
        });
    }

    fn result_details(&mut self, ui: &mut egui::Ui, panel_width: f32) {
        let Some(m) = self.shown().cloned() else { return };
        ui.horizontal(|ui| {
            ui.label(RichText::new("建議負載").size(15.0).strong());
            if self.error.is_some() {
                ui.colored_label(WARN, "上一個有效的設計");
            }
        });
        let alone = m.axis().is_some();
        capacities(ui, m.known_capacity());
        ui.separator();
        self.ranking(ui, m.known_failures());
        ui.separator();
        ui.label(RichText::new("主要尺寸").size(15.0).strong());
        if let Some(t) = m.table() {
            pairs(ui, "table", table_sizes(t));
        }
        if let Some(t) = m.xyz() {
            pairs(ui, "xyz", xyz_sizes(t));
        }
        if !alone {
            ui.separator();
            let two = m.nth(2).is_some();
            let mut all = vec![(0, if two { "X1 軸 結果" } else { "X 軸 結果" }, if two { "下面前面的軸" } else { "左右移動的軸" })];
            if two {
                all.push((2, "X2 軸 結果", "下面後面的軸"));
            }
            all.push((1, "Y 軸 結果", "前後移動的軸"));
            if m.nth(3).is_some() {
                all.push((3, "Z 軸 結果", "上下移動的軸"));
            }
            ui.horizontal_wrapped(|ui| {
                if all.len() < 4 {
                    ui.label(RichText::new("單軸").size(15.0).strong());
                }
                editor::switch(ui, &mut self.chosen, &all);
            });
        }
        let Some(one) = m.nth(if alone { 0 } else { self.chosen }).or_else(|| m.nth(0)) else { return };
        crate::engineering::results(ui, one);
        let mut sizes = axis_sizes(one);
        if alone && let Some(b) = crate::capacity::bridge(one) {
            sizes.push(("只鎖兩端時下垂", format!("{} mm（自然頻率約 {:.0} Hz）", plain(b.sag, 3), b.hertz)));
        }
        if alone {
            sizes.push(("總重（不含負載）", format!("{:.2} kg", m.mass())));
        }
        pairs(ui, "dims", sizes);
        ui.separator();
        ui.label(RichText::new("計算").size(15.0).strong());
        pairs(ui, "calc", axis_numbers(one));
        for n in m.warnings().iter().chain(m.notes()) {
            ui.colored_label(WARN, format!("⚠ {n}"));
        }
        match m.known_clashes() {
            None => ui.weak("干涉檢查中…"),
            Some([]) => ui.colored_label(OK, "✔ 中央與兩端快檢未發現干涉"),
            Some(all) => {
                let names: Vec<String> = all.iter().take(4).map(|c| format!("{} × {}", c.parts[0], c.parts[1])).collect();
                ui.colored_label(ERR, format!("✖ {} 處干涉：{}", all.len(), names.join("、")))
            }
        };
        ui.separator();
        ui.label(RichText::new("零件表").size(15.0).strong()).on_hover_text("規格裡沒有寫單位的尺寸都是 mm：板材是長×寬×厚，螺絲是牙徑×長度");
        ui.weak("規格的尺寸單位：mm");
        ui.push_id("parts", |ui| {
            let mut group = None;
            // Keep the column sum inside this viewport. A long cover name must
            // wrap here, never make the next frame's resizable panel wider.
            let width = (panel_width - 16.0 - 52.0).max(120.0);
            let name_width = (width * 0.44).min(155.0).floor();
            let spec_width = width - name_width;
            egui::Grid::new("bom").num_columns(3).min_col_width(0.0).striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                for r in m.rows() {
                    if group != Some(r.source) {
                        group = Some(r.source);
                        ui.label(RichText::new(r.source.label_zh()).strong().color(ACCENT));
                        ui.end_row();
                    }
                    ui.scope(|ui| {
                        ui.set_width(name_width);
                        ui.add(egui::Label::new(&r.name).wrap());
                    });
                    ui.scope(|ui| {
                        ui.set_width(spec_width);
                        ui.add(egui::Label::new(&r.spec).wrap()).on_hover_text(&r.spec);
                    });
                    ui.label(format!("{} 件", r.count));
                    ui.end_row();
                }
            });
        });
    }

    /// Keeps the window open until the user has decided about parameters that are not saved.
    fn ask_first(&mut self) {
        if self.is_writing() && self.ctx.input(|i| i.viewport().close_requested()) {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.set_status("輸出完成後才能關閉視窗", false);
            return;
        }
        if !self.careless && self.screenshot.is_none() && self.at_risk(Step::Close) && self.ctx.input(|i| i.viewport().close_requested()) {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.asked = Some(Step::Close);
        }
    }

    /// `--screenshot`: once everything is on screen, save the window contents and quit.
    fn self_portrait(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.screenshot else { return };
        if self.shot.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let checked = self.error.is_some() || self.model.as_ref().is_some_and(|m| m.known_clashes().is_some());
        self.settled_frames = if self.settled() && checked { self.settled_frames + 1 } else { 0 };
        ctx.request_repaint();
        if self.settled_frames == 10 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let picture = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(image) = picture {
            let [w, h] = image.size;
            let data: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let saved = encode_png(w, h, &data, true).and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string()));
            self.shot = Some(saved.map_err(|e| format!("{}: {e}", path.display())));
        }
    }

    /// After the window has been closed: has the picture been saved, if one was wanted?
    fn portrait_result(&mut self) -> Result<(), String> {
        let missing = || Err("視窗在存圖前就關閉了 (the window was closed before the picture was saved)".into());
        self.shot.take().unwrap_or_else(|| if self.screenshot.is_some() { missing() } else { Ok(()) })
    }
}

/// Entries of the ranking that are always in sight.
const SHOWN: usize = 6;

type Pairs = Vec<(&'static str, String)>;

/// How much may be put on the machine, and what comes to its limit first.
fn capacities(ui: &mut egui::Ui, all: Option<&[Capacity]>) {
    let Some(all) = all else {
        ui.weak("建議負載計算中…");
        return;
    };
    egui::Grid::new("capacity").num_columns(4).spacing([10.0, 3.0]).show(ui, |ui| {
        for (t, hint) in [
            ("放在哪裡", "負載放在哪個滑台上"),
            ("建議", "平常使用的最大負載（kg）：所有檢核都通過，而且步進馬達的負載慣量比在 10 倍以內"),
            ("上限", "所有檢核都還通過的最大負載（kg），再重就有一項不通過"),
            ("先到上限的檢核", "負載超過上限時，最先不通過的那一項"),
        ] {
            ui.label(RichText::new(t).weak()).on_hover_text(hint);
        }
        ui.end_row();
        for c in all {
            ui.label(c.name).on_hover_text(c.hint);
            let [advised, most] = c.texts();
            let now = c.now.map_or(String::new(), |v| format!("目前 {} kg。", plain(v, 2)));
            let color = if c.easy() { OK } else if c.ok() { WARN } else { ERR };
            ui.label(RichText::new(advised).strong().color(color)).on_hover_text(format!("{now}以目前的速度、加速度與其他負載計算；步進馬達的負載慣量比在 10 倍以內"));
            ui.label(most).on_hover_text(format!("{now}所有檢核都還通過的最大負載；容許值已含安全係數"));
            let limit = if c.limit.is_empty() { "—" } else { &c.limit };
            let full = if c.note.is_empty() { limit.to_string() } else { format!("{limit}\n{}", c.note) };
            ui.add(egui::Label::new(RichText::new(limit).weak()).truncate()).on_hover_text(full);
            ui.end_row();
        }
    });
}

/// What a value in the lists of results tells.
fn meaning(name: &str) -> &'static str {
    // the ends of a cover have the same values
    let name = name.strip_prefix("馬達端").or(name.strip_prefix("尾端")).unwrap_or(name);
    match name {
        "外形 X×Y×Z" => "整台機器的外形：左右 × 前後 × 上下，滑台在中央",
        "Y 滑台面高度" => "放工件的面離機台面多高",
        "兩腳間距" => "Y 軸兩個連接板中心的距離",
        "長皮帶" => "連動兩支 X 軸的皮帶：齒數與一圈的長度",
        "長皮帶拉力" => "加速時長皮帶受的拉力，要小於容許值",
        "長軸" => "連動兩支 X 軸的軸：直徑 × 長度",
        "長軸扭轉落後" => "加速時長軸扭轉，讓遠的那支 X 軸落後多少",
        "連接板厚度" => "軸與軸之間的連接板、直立板與肋板的板厚",
        "滑台上的墊高" => "滑台與連接板之間墊高塊的高度",
        "一支 X 軸最多承載" => "Y 滑台走到端點時，比較重的那支 X 軸要承載的質量",
        "X 軸承載" => "X 滑台上所有東西的質量：Y 軸、連接件與負載",
        "滑塊壽命 X／Y" | "滑塊壽命 X／Y／Z" => "各軸滑塊的額定壽命，以走過的距離計，已算入偏心力矩；至少要 10000 km。10⁶ 是一百萬",
        "橫樑下垂" | "Y 軸橫樑下垂" => "負載在橫樑中央時往下彎多少。Hz 是只由這個彎曲算出的上下振動自然頻率，越高越不容易晃",
        "Y 軸懸臂下垂" | "懸臂下垂" => "負載在懸臂最遠處時往下彎多少。Hz 是只由這個彎曲算出的上下振動自然頻率，越高越不容易晃",
        "Z 刀具下垂" => "刀具因機架彎曲而下沉多少，取行程中最差的位置。Hz 是只由這個彎曲算出的上下振動自然頻率，越高越不容易晃",
        "只鎖兩端時下垂" => "底座只有兩端鎖住、中間懸空時，中央往下彎多少。Hz 是上下振動的自然頻率，越高越不容易晃",
        "總重（不含負載）" => "所有零件加起來的重量",
        "Z 滑台下緣離機台面" | "Z 滑台下緣離 X 滑台" | "Z 滑台下緣離 Y 滑台" => "Z 走到最低與最高時，Z 滑台下緣離放工件的面多高",
        "Z 軸固定部分最低點" => "Z 軸不會上下動的部分離放工件的面多高，更高的工件會撞到",
        "Z 滑台面伸出量" => "Z 滑台面離機架或 Y 滑台中心多遠",
        "立柱（X 後面）" | "龍門立柱" | "單柱" => "立柱鋁擠型的斷面與長度",
        "Z 三角架 直樑／橫樑" => "三角架直樑與橫樑的長度",
        "Z 斜撐" => "三角架兩側斜撐的中心線長度",
        "三角架離 X 滑台" => "三角架下緣離 X 滑台面多高",
        "柱間淨寬" => "兩支立柱內側的距離，工件要比這個窄",
        "中心到立柱" => "工件中心到立柱的距離",
        "Z 軸總重（含負載）" => "搭在另一支軸上的 Z 軸總質量，那支軸要推動它",
        "可用／機械行程" => "可用行程是平常能走的距離；機械行程是撞到端板前的總距離",
        "兩端實際預留" => "可用行程的每一端到機械極限保留的距離",
        "底座 長×寬×高" => "長度沿著行程方向。板材高度量到導軌安裝面，不含凸邊或定位銷的凸高",
        "底板承靠" => "每支導軌各靠一側，凸高從底板的導軌安裝面向上量",
        "底板凸邊寬" | "滑台凸邊寬" => "凸邊寬度垂直於導軌，長度沿著導軌",
        "底板兩端退縮" | "滑台兩端退縮" => "分別從板件尾端及馬達端往內量到凸邊端面",
        "底板凸邊避讓" => "貼軌處保留全高的寬度，以及避讓面與滑塊底面之間要求的最小間隙",
        "底板定位銷" | "滑台定位銷" => "定位銷直徑、埋入板內的長度及銷孔加工深度，孔深含孔底預留量",
        "底板銷孔底隙" | "滑台銷孔底隙" => "定位銷埋入後，銷底至孔底的間隙",
        "底板銷心端距" => "從底板兩端量至銷軸心。各軌距離不同時列出最小值到最大值",
        "滑塊銷心端距" => "從每個滑塊的兩端量至銷軸心。各滑塊距離不同時列出最小值到最大值",
        "底板總高" | "底板含銷總高" => "從底板底面量到凸邊或定位銷頂面，等於板厚加上凸高",
        "滑塊承靠" => "只選一排滑塊作定位基準，所列有效凸高從滑塊頂面往下量，不含墊塊",
        "滑台下凸總高" => "從滑台底面量到凸邊或定位銷末端，等於滑塊墊塊厚度加上有效凸高",
        "滑台 長×寬×厚" => "滑台板外形，長度沿著行程方向",
        "滑台頂面高度" => "滑台頂面離底座底面多高",
        "導軌配置" => "導軌與螺桿的數量，以及滑塊總數",
        "螺桿至底座中心" => "螺桿中心偏離底座中心線多少",
        "軌心至螺桿" => "滑軌中心到螺桿中心的距離",
        "導軌間距" => "兩支導軌中心的距離，越寬越能抗翻轉",
        "端板厚度" => "底座兩端端板的厚度",
        "伸縮護罩" => "護罩的種類與裝在哪一端",
        "收合／展開" => "護罩完全收合與完全展開的長度，以及節數或褶數",
        "板厚／搭接" => "每節護罩的板厚，以及展開時相鄰兩節重疊的長度",
        "節間間隙" => "相鄰兩節護罩之間的間隙",
        "內部機構" => "讓各節護罩一起動的機構",
        "固定孔" => "固定端兩片鎖片各有 2 個通孔，對準端板或延伸支架的螺牙孔。各片孔距、底孔深及螺絲長度見零件表",
        "隨動孔" => "隨動端兩片鎖片各有 2 個通孔，對準滑台板的螺牙孔。各片孔距、底孔深及螺絲長度見零件表",
        "屋脊高" => "屋脊比兩側簷口高多少",
        "褶距上限" => "風琴罩展開時，每一褶最長多少",
        "膜厚／褶深" => "風琴罩膜材的厚度，以及褶谷到褶峰的深度",
        "收合依據" => "收合長度是由每褶厚度或廠商長度決定",
        "護罩外寬" => "護罩最外側的總寬度",
        "護罩外高" => "護罩底緣到最高點的高度",
        "最小間隙" => "護罩內側與零件之間保留的距離",
        "底部間隙" => "底座頂面到護罩下緣的距離",
        "外移／補回" => "護罩固定面外移到端板外多少，以及底座內仍要補回多少",
        "護罩補回總長" | "護罩額外預留" => "為了收納護罩，底座內兩端合計多留的長度",
        "減速比" => "馬達轉幾圈，螺桿或帶輪轉一圈；括號內是馬達端與從動端的齒數",
        "偏置軸距" => "馬達軸與從動軸中心的距離",
        "馬達座" => "固定馬達的方式",
        "馬達座鎖固螺絲" => "螺絲規格 × 長度，以及顆數",
        "聯軸器" => "外徑 × 長度；額定扭矩是能長時間傳遞的扭矩",
        "主皮帶一圈" => "主皮帶的節線長，訂購皮帶用",
        "齒條長度" => "齒條全部接起來的長度，以及用幾支",
        "小齒輪" => "裝在馬達軸上的小齒輪：型號與齒數",
        "齒條推力／容許" => "加速時齒輪與齒條之間的力，以及齒條、小齒輪之中最小的容許值",
        "馬達軸軸向負荷" => "斜齒沿著馬達軸推或拉的力；請對照馬達型錄的容許軸向負荷。直齒與人字齒沒有這個力",
        "馬達軸徑向負荷" => "小齒輪把馬達軸往旁邊推的力；請對照馬達型錄的容許徑向負荷",
        "馬達每轉移動" => "馬達轉一圈，滑台移動多遠",
        "每 mm 脈波數" => "滑台移動 1 mm，控制器要送出多少脈波（步進馬達每轉 200 步，1/16 微步）",
        "馬達轉速" => "以設定的最高速度移動時，馬達每分鐘轉幾圈",
        "需要扭矩" => "加速時馬達要出的扭矩，也就是整個行程裡最大的",
        "可用扭矩（估計）" => "馬達在這個轉速還能出的扭矩。型錄沒有轉速－扭矩曲線，由保持扭矩估計",
        "可用扭矩（型錄）" => "馬達在這個轉速還能出的扭矩，取自型錄曲線",
        "均方根／連續扭矩" => "整個循環的平均發熱扭矩，以及馬達能長時間輸出的扭矩；前者要比較小",
        "負載慣量比" => "負載慣量是馬達轉子慣量的幾倍，越小越容易控制",
        "扭矩餘裕" => "可用扭矩是需要扭矩的幾倍，至少要 1.5 倍",
        "螺桿轉速／上限" => "螺桿實際轉速，以及開始甩動或超出型錄的轉速",
        "皮帶拉力／容許" => "加速時皮帶受的拉力，以及型錄的容許值",
        "馬達可推的力" => "可用扭矩換算到滑台上的推力，已除以 1.5 倍餘裕",
        "傳動件容許的力" => "螺桿、螺帽、皮帶、齒條或聯軸器裡最弱的一個容許的推力",
        "可用加工推力" => "等速移動時，扣掉摩擦與重力後還能用來加工的推力",
        "螺桿伸縮＋扭轉" => "加速時螺桿變形讓滑台落後多少；N/µm 是剛性：推多少牛頓才會移動千分之一 mm",
        "光軸下垂" => "負載在行程中央時，光軸往下彎多少",
        "走完行程" => "從可用行程一端走到另一端的時間，含加減速",
        _ => "",
    }
}

fn pairs(ui: &mut egui::Ui, id: &str, rows: Pairs) {
    let width = (ui.available_width().min(ui.clip_rect().width() - 16.0) - 12.0).max(120.0);
    let name_width = (width * 0.41).min(144.0).floor();
    egui::Grid::new(id).num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
        for (name, value) in rows {
            let hint = meaning(name);
            ui.scope(|ui| {
                ui.set_width(name_width);
                ui.add(egui::Label::new(name).wrap()).on_hover_text(hint);
            });
            ui.scope(|ui| {
                ui.set_width(width - name_width);
                ui.add(egui::Label::new(RichText::new(value).strong()).wrap()).on_hover_text(hint);
            });
            ui.end_row();
        }
    });
}

fn mm(v: f64) -> String {
    format!("{} mm", plain(v, 1))
}

fn table_sizes(t: &Table) -> Pairs {
    let (d, l) = (&t.dims, &t.loads);
    let mut rows = vec![("外形 X×Y×Z", d.size.map(|v| plain(v, 0)).join(" × ") + " mm"), ("Y 滑台面高度", mm(d.face))];
    if d.legs > 0.0 {
        rows.push(("兩腳間距", mm(d.legs)));
    }
    if let (Some(k), Some(c)) = (&d.link, &t.link) {
        if k.kind == Link::Belt {
            rows.push(("長皮帶", format!("{} 齒，長 {}（{}）", k.belt_teeth, mm(k.length), if k.stock { "現成長度" } else { "訂製接合" })));
            rows.push(("長皮帶拉力", format!("{:.0} N（容許 {:.0} N）", c.pull, c.pull_allowed)));
        } else {
            rows.push(("長軸", format!("Ø{} mm × {}", k.shaft, mm(k.length))));
            rows.push(("長軸扭轉落後", if c.lag < 0.001 { "< 0.001 mm".into() } else { format!("{} mm", plain(c.lag, 3)) }));
        }
    }
    rows.push(("連接板厚度", mm(d.plate)));
    if d.riser > 0.0 {
        rows.push(("滑台上的墊高", mm(d.riser)));
    }
    rows.push((if d.legs > 0.0 { "一支 X 軸最多承載" } else { "X 軸承載" }, format!("{} kg", plain(l.carried + t.spec.x.load.mass, 2))));
    let life = |v: f64| if v > 1e6 { "> 1000000 km".to_string() } else { format!("{v:.0} km") };
    rows.push(("滑塊壽命 X／Y", format!("{}／{}", life(l.bearings[0].life), life(l.bearings[1].life))));
    rows.push((if d.legs > 0.0 { "橫樑下垂" } else { "Y 軸懸臂下垂" }, if l.bending < 0.001 { "< 0.001 mm".into() } else { format!("{} mm（自然頻率約 {:.0} Hz）", plain(l.bending, 3), hertz(l.bending)) }));
    rows.push(("總重（不含負載）", format!("{:.2} kg", t.mass())));
    rows
}

fn xyz_sizes(t: &Xyz) -> Pairs {
    let (d, l, s) = (&t.dims, &t.loads, &t.spec);
    let range = |r: [f64; 2]| format!("{} ~ {} mm", plain(r[0], 1), plain(r[1], 1));
    let mut rows = vec![("外形 X×Y×Z", d.size.map(|v| plain(v, 0)).join(" × ") + " mm")];
    rows.push((
        match s.mount {
            ZMount::OnY => "Z 滑台下緣離機台面",
            ZMount::YzApart => "Z 滑台下緣離 X 滑台",
            ZMount::Apart | ZMount::XzApart => "Z 滑台下緣離 Y 滑台",
        },
        range(d.room),
    ));
    rows.push(("Z 軸固定部分最低點", mm(d.base)));
    if d.reach > 0.0 {
        rows.push(("Z 滑台面伸出量", mm(d.reach)));
    }
    rows.push(("連接板厚度", mm(d.plate)));
    if let Some(k) = &d.stand {
        let portal = s.stand.kind == StandKind::Portal;
        if !s.on_floor() {
            rows.push((if k.frame.is_some() { "立柱（X 後面）" } else if portal { "龍門立柱" } else { "單柱" }, format!("{}×{} mm，長 {}", plain(k.section[0], 0), plain(k.section[1], 0), mm(k.post))));
        }
        match &k.frame {
            Some(f) => {
                rows.push(("Z 三角架 直樑／橫樑", format!("{} ／ {}", mm(f.upright[0]), mm(f.beam[0]))));
                rows.push(("Z 斜撐", f.brace.map_or("沒有".into(), |b| format!("兩支，長 {}", mm(b.long())))));
                rows.push(("三角架離 X 滑台", mm(f.under)));
            }
            None => rows.push((if portal { "柱間淨寬" } else { "中心到立柱" }, mm(k.throat))),
        }
    }
    if let Some(k) = &l.sag {
        rows.push((if s.mount == ZMount::YzApart { "Z 刀具下垂" } else if s.stand.kind == StandKind::Portal { "橫樑下垂" } else { "懸臂下垂" }, if k.total() < 0.001 { "< 0.001 mm".into() } else { format!("{} mm（自然頻率約 {:.0} Hz）", plain(k.total(), 3), hertz(k.total())) }));
    }
    if let Some(k) = &t.table {
        let v = k.loads.bending;
        rows.push((if k.dims.legs > 0.0 { "Y 軸橫樑下垂" } else { "Y 軸懸臂下垂" }, if v < 0.001 { "< 0.001 mm".into() } else { format!("{} mm", plain(v, 3)) }));
    }
    rows.push(("Z 軸總重（含負載）", format!("{} kg", plain(l.total, 2))));
    let life = |v: f64| if v > 1e6 { "> 10⁶".to_string() } else { format!("{v:.0}") };
    rows.push(("滑塊壽命 X／Y／Z", t.bearings().map(|b| life(b.life)).join("／") + " km"));
    rows.push(("總重（不含負載）", format!("{:.2} kg", t.mass())));
    rows
}

fn rib_sizes(rows: &mut Pairs, [size, ends]: [&'static str; 2], width: f64, span: Option<crate::layout::RibDims>) {
    if let Some(r) = span {
        rows.push((size, format!("{} mm，長 {} mm", plain(width, 3), plain(r.length, 3))));
        rows.push((ends, format!("尾端 {}／馬達端 {} mm", plain(r.tail, 3), plain(r.motor, 3))));
    }
}

fn pin_sizes(rows: &mut Pairs, [pin, gap, ends]: [&'static str; 3], diameter: f64, depth: f64, clearance: f64, offsets: &[[f64; 2]]) {
    rows.push((pin, format!("Ø{}，埋入 {}，孔深 {} mm", plain(diameter, 3), plain(depth, 3), plain(depth + clearance, 3))));
    rows.push((gap, format!("{} mm", plain(clearance, 3))));
    if let Some(first) = offsets.first() {
        let range = |i: usize| {
            let (lo, hi) = offsets.iter().fold((first[i], first[i]), |(a, b), p| (a.min(p[i]), b.max(p[i])));
            if hi - lo < 1e-6 { plain(lo, 3) } else { format!("{}–{}", plain(lo, 3), plain(hi, 3)) }
        };
        rows.push((ends, format!("尾端 {}／馬達端 {} mm", range(0), range(1))));
    }
}

fn axis_sizes(m: &Model) -> Pairs {
    let d = &m.layout.dims;
    let mut rows = vec![
        ("可用／機械行程", format!("{} ／ {} mm", plain(d.usable_travel, 3), plain(d.mechanical_travel, 3))),
        ("兩端實際預留", format!("{} mm × 2", plain(m.spec.room(), 3))),
        ("底座 長×寬×高", format!("{} × {} × {}", plain(d.base_length, 1), plain(d.base_width, 1), mm(d.base_height))),
        ("滑台 長×寬×厚", format!("{} × {} × {}", plain(d.carriage[0], 1), plain(d.carriage[1], 1), mm(d.carriage[2]))),
        ("滑台頂面高度", mm(d.base_height + d.carriage_z + d.carriage[2])),
    ];
    let shoulder = m.spec.rail_shoulder_height();
    if shoulder > 0.0 {
        let b = &m.spec.base;
        let rails = if m.spec.low_load() { "單軌" } else { "雙軌" };
        let total = if b.shoulder_kind == DatumKind::Pin { "底板含銷總高" } else { "底板總高" };
        rows.push(("底板承靠", format!("{rails}{}，{} {} mm", b.shoulder_side.label_zh(), b.shoulder_kind.label_zh(), plain(shoulder, 3))));
        match b.shoulder_kind {
            DatumKind::Rib => {
                rib_sizes(&mut rows, ["底板凸邊寬", "底板兩端退縮"], b.shoulder_width, d.rail_rib);
                if m.spec.guide.kind == GuideKind::Rail {
                    rows.push(("底板凸邊避讓", format!("保留寬 {}，間隙 {} mm", plain(b.shoulder_land, 3), plain(b.shoulder_clearance, 3))));
                }
            }
            DatumKind::Pin => pin_sizes(&mut rows, ["底板定位銷", "底板銷孔底隙", "底板銷心端距"], b.pin_diameter, b.pin_depth, b.pin_clearance, &d.rail_pin_offsets),
        }
        rows.push((total, format!("{} mm", plain(d.base_height + shoulder, 3))));
    }
    let effective = m.spec.block_shoulder_height();
    if effective > 0.0 {
        let c = &m.spec.carriage;
        let row = m.spec.block_datum_rail().label_zh();
        rows.push(("滑塊承靠", format!("{row}一排{}，{} 有效 {} mm", c.shoulder_side.label_zh(), c.shoulder_kind.label_zh(), plain(effective, 3))));
        match c.shoulder_kind {
            DatumKind::Rib => rib_sizes(&mut rows, ["滑台凸邊寬", "滑台兩端退縮"], c.shoulder_width, d.block_rib),
            DatumKind::Pin => pin_sizes(&mut rows, ["滑台定位銷", "滑台銷孔底隙", "滑塊銷心端距"], c.pin_diameter, c.pin_depth, c.pin_clearance, &d.block_pin_offsets),
        }
        let spacer = d.block_datum_drop - effective;
        if spacer > 1e-6 {
            rows.push(("滑台下凸總高", format!("{} mm（含墊塊 {} mm）", plain(d.block_datum_drop, 3), plain(spacer, 3))));
        }
    }
    if m.spec.low_load() {
        let placement = if m.spec.split_guide() { "分置兩側" } else { "螺桿置中" };
        rows.push(("導軌配置", format!("單軌＋單螺桿，滑塊 {} 個", m.spec.block_count())));
        rows.push(("螺桿至底座中心", format!("{} mm（{placement}）", plain(d.screw_y.abs(), 2))));
        rows.push(("軌心至螺桿", format!("{} mm", plain(d.spacing, 2))));
    } else {
        rows.push(("導軌間距", mm(d.spacing)));
    }
    rows.push(("端板厚度", mm(d.end_thickness)));
    let cover = m.spec.cover;
    if let (Some(c), Some(sides)) = (&d.cover, cover.active_sides()) {
        let kinds = if cover.mixed() {
            format!("尾端{}、馬達端{}", cover.installed_kind(0).label_zh(), cover.installed_kind(1).label_zh())
        } else {
            let kind = cover.installed_kind(usize::from(sides == CoverSides::Motor));
            format!("{}，{}", kind.label_zh(), sides.label_zh())
        };
        rows.push(("伸縮護罩", kinds));
        let outer = |value: f64, input: f64| format!("{} mm（{}）", plain(value, 3), if input == 0.0 { "自動" } else { "手動" });
        for (i, label) in ["尾端收合／展開", "馬達端收合／展開"].into_iter().enumerate() {
            if !cover.enabled(i) { continue; }
            let unit = if cover.installed_kind(i) == CoverKind::Bellows { "褶" } else { "節" };
            rows.push((label, format!("{} ／ {} mm（{} {unit}）", plain(c.closed_lengths[i], 3), plain(c.openings[i], 3), c.counts[i])));
            if cover.steel(i) {
                let steel = ["尾端板厚／搭接", "馬達端板厚／搭接"][i];
                rows.push((steel, format!("{} ／ {} mm", plain(cover.thickness_at(i), 3), plain(cover.overlap_at(i), 3))));
                rows.push((["尾端節間間隙", "馬達端節間間隙"][i], format!("{} mm", plain(cover.section_clearance_at(i), 3))));
                if cover.scissors_at(i) {
                    rows.push((["尾端內部機構", "馬達端內部機構"][i], "剪刀機構".into()));
                }
                if cover.installed_kind(i) == CoverKind::Roof {
                    rows.push((["尾端屋脊高", "馬達端屋脊高"][i], format!("{} mm", plain(cover.rise_at(i), 3))));
                }
            } else {
                let mode = if cover.folds_at(i) == 0 { "自動" } else { "手動" };
                rows.push((["尾端褶距上限", "馬達端褶距上限"][i], format!("{} mm（褶數{mode}）", plain(cover.pitch_at(i), 3))));
                let profile = ["尾端膜厚／褶深", "馬達端膜厚／褶深"][i];
                rows.push((profile, format!("{} ／ {} mm", plain(cover.skin_at(i), 3), plain(cover.resolved_depth(i), 3))));
                let basis = if cover.uses_packed_pitch(i) {
                    format!("每褶 {} mm", plain(cover.packed_pitch_at(i), 3))
                } else {
                    format!("廠商長度 {} mm", plain(c.closed_lengths[i], 3))
                };
                rows.push((["尾端收合依據", "馬達端收合依據"][i], basis));
            }
            rows.push((["尾端護罩外寬", "馬達端護罩外寬"][i], outer(c.widths[i], cover.width_at(i))));
            rows.push((["尾端護罩外高", "馬達端護罩外高"][i], outer(c.heights[i], cover.height_at(i))));
            let clearance = ["尾端最小間隙", "馬達端最小間隙"][i];
            rows.push((clearance, format!("左右各 {} mm，上方 {} mm", plain(cover.side_clearance_at(i), 3), plain(cover.top_clearance_at(i), 3))));
            rows.push((["尾端底部間隙", "馬達端底部間隙"][i], format!("{} mm", plain(cover.bottom_clearance_at(i), 3))));
            rows.extend(crate::book::cover_holes(c, i, true));
            if cover.economy {
                let bracket = ["尾端外移／補回", "馬達端外移／補回"][i];
                rows.push((bracket, format!("{} ／ {} mm", plain(c.extension[i], 3), plain(c.extra[i], 3))));
            }
        }
        rows.push((if cover.economy { "護罩補回總長" } else { "護罩額外預留" }, format!("{} mm", plain(d.cover_extra, 3))));
    }
    if d.offset_teeth[0] > 0 {
        rows.push(("減速比", format!("{} : 1（{} 齒 → {} 齒）", plain(d.ratio, 3), d.offset_teeth[0], d.offset_teeth[1])));
        rows.push(("偏置軸距", mm(d.offset_distance)));
    }
    if d.coupler[0] > 0.0 {
        let name = m.spec.motor.mount.label_zh();
        let mount = match d.bracket {
            Some(b) => format!("{name}（{}）", if b.flange { "有法蘭" } else { "無法蘭" }),
            None => name.into(),
        };
        rows.push(("馬達座", mount));
        rows.push(("馬達座鎖固螺絲", format!("M5×{} mm（4 顆）", plain(d.mount_bolt, 1))));
        rows.push(("聯軸器", format!("Ø{} × {} mm（額定 {} N·m）", plain(d.coupler[0], 1), plain(d.coupler[1], 1), plain(d.coupler[2], 2))));
    }
    if let Some(r) = &d.rack {
        rows.push(("齒條長度", format!("{} mm（{} 支）", plain(r.length, 1), r.bars.len())));
        rows.push(("小齒輪", format!("{}，{} 齒", r.pinion, r.teeth)));
        if r.helix > 0.0 {
            rows.push(("齒型", format!("{}，螺旋角 {}°", r.tooth.label_zh(), plain(r.helix, 2))));
        }
    }
    if d.belt_length > 0.0 {
        rows.push(("主皮帶一圈", mm(d.belt_length)));
    }
    rows
}

fn axis_numbers(m: &Model) -> Pairs {
    let c = &m.calc;
    let mut rows = vec![("馬達每轉移動", format!("{} mm", plain(c.per_turn, 3)))];
    if c.steps_per_mm > 0.0 {
        rows.push(("每 mm 脈波數", format!("{} 脈波/mm（1/16 微步）", plain(c.steps_per_mm, 3))));
    }
    rows.push(("馬達轉速", format!("{:.0} rpm", c.motor_rpm)));
    rows.push(("需要扭矩", format!("{} N·m", plain(c.torque, 3))));
    let from = if c.estimated { "可用扭矩（估計）" } else { "可用扭矩（型錄）" };
    rows.push((from, format!("{} N·m", plain(c.torque_available, 2))));
    if c.torque_lasting > 0.0 {
        rows.push(("均方根／連續扭矩", format!("{}／{} N·m", plain(c.torque_rms, 3), plain(c.torque_lasting, 2))));
        rows.push(("負載慣量比", format!("{} 倍", plain(c.inertia_ratio(), 1))));
    }
    rows.push(("扭矩餘裕", format!("{} 倍", plain(c.safety(), 1))));
    if c.critical_rpm > 0.0 {
        let most = if c.ball_rpm > 0.0 { c.critical_rpm.min(c.ball_rpm) } else { c.critical_rpm };
        rows.push(("螺桿轉速／上限", format!("{:.0}／{most:.0} rpm", c.driven_rpm)));
    }
    if c.belt_pull > 0.0 {
        rows.push(("皮帶拉力／容許", format!("{:.0}／{:.0} N", c.force, c.belt_pull)));
    }
    if c.shaft_load > 0.0 {
        rows.push(("齒條推力／容許", format!("{:.0}／{:.0} N", c.force, crate::calc::weakest(c.rack_limits).0)));
        rows.push(("馬達軸徑向負荷", format!("{:.0} N", c.shaft_load)));
        if c.shaft_push > 0.0 {
            rows.push(("馬達軸軸向負荷", format!("{:.0} N", c.shaft_push)));
        }
    }
    rows.push(("馬達可推的力", format!("{:.0} N", c.thrust_motor)));
    rows.push(("傳動件容許的力", format!("{:.0} N（{}）", c.thrust_drive, c.thrust_part)));
    rows.push(("可用加工推力", format!("{:.0} N", c.thrust_free)));
    if c.screw_stiffness > 0.0 {
        rows.push(("螺桿伸縮＋扭轉", format!("{} mm（{} N/µm）", plain(c.screw_stretch + c.screw_twist, 4), plain(c.screw_stiffness, 1))));
    }
    if c.deflection > 0.0 {
        rows.push(("光軸下垂", format!("{} mm", plain(c.deflection, 3))));
    }
    rows.push(("走完行程", format!("{} s", plain(c.travel_time, 1))));
    rows
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll();
        self.animate(&ctx);
        egui::Panel::top("top").show_inside(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            self.toolbar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show_inside(ui, |ui| {
            ui.add_space(2.0);
            self.status_bar(ui);
            ui.add_space(2.0);
        });
        let before = self.current();
        let w = ui.available_width();
        // Keep the preview and its controls reachable when restoring wide panels on a smaller monitor.
        let editor = egui::Panel::left("params").resizable(true).default_size(370.0).size_range(350.0..=(w - 610.0).max(350.0))
            .show_inside(ui, |ui| self.editor_panel(ui));
        let right_max = (ui.available_width() - 330.0).max(280.0);
        egui::Panel::right("results").resizable(true).default_size((0.24 * w).clamp(300.0, 400.0)).size_range(280.0..=right_max)
            .show_inside(ui, |ui| self.results_panel(ui));
        egui::CentralPanel::default().show_inside(ui, |ui| self.view_ui(ui));
        if self.current() != before {
            self.studio.remember(self.page,before,ui.input(|i|i.pointer.any_down()));
            self.edited[self.page as usize] = true;
            self.on_change();
        }
        self.tools(&ctx, editor.response.rect);
        self.ask_first();
        self.question(&ctx);
        self.schedule();
        self.self_portrait(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{CoverKind, Example, TableExample, XyzExample};

    /// Every value has a unit, and people can look up what it means.
    #[test]
    fn values_are_explained() {
        let mut specs: Vec<Spec> = Example::ALL.iter().map(|e| e.spec().into()).collect();
        for kind in [CoverKind::Roof, CoverKind::Bellows] {
            let mut s = Example::PlateRailScrew.spec();
            s.cover.kind = kind;
            specs.push(s.clone().into());
            s.cover.economy = true;
            specs.push(s.into());
        }
        specs.extend(TableExample::ALL.iter().map(|e| Spec::from(e.spec())));
        specs.extend(XyzExample::ALL.iter().map(|e| Spec::from(e.spec())));
        for s in specs {
            let m = Machine::build(&s, 0.5).unwrap();
            let mut all: Pairs = m.axes().iter().flat_map(|a| axis_sizes(a).into_iter().chain(axis_numbers(a))).collect();
            all.extend(m.table().map(table_sizes).unwrap_or_default());
            all.extend(m.xyz().map(xyz_sizes).unwrap_or_default());
            for (name, value) in all {
                assert!(!meaning(name).is_empty(), "{name}");
                let unit = ["mm", "kg", "km", "N", "rpm", " s", "倍", " : 1", "個"].iter().any(|u| value.contains(u));
                assert!(unit || !value.contains(|c: char| c.is_ascii_digit()), "{name}: {value}");
            }
        }
        assert!(!meaning("只鎖兩端時下垂").is_empty() && !meaning("總重（不含負載）").is_empty());
    }
}
