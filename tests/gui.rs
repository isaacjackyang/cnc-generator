//! Uses the window like a person does: clicks on the choices and looks at what comes out.

use cnc_gen::export::What;
use cnc_gen::gui::{App, Options, Page};
use cnc_gen::machine::Spec;
use cnc_gen::params::*;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::time::{Duration, Instant};

type Window = Harness<'static, App>;

fn wait(h: &mut Window, done: impl Fn(&App) -> bool) {
    let t0 = Instant::now();
    h.step();
    while !done(h.state()) {
        assert!(t0.elapsed() < Duration::from_secs(60), "takes too long");
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    h.run_steps(3);
}

fn open(spec: impl Into<Spec>) -> Window {
    let spec = spec.into();
    let mut h = Harness::builder().with_size([1480.0, 2400.0]).build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(spec.into()), screenshot: None }));
    wait(&mut h, App::settled);
    h
}

fn click(h: &mut Window, label: &str) {
    h.get_by_role_and_label(Role::RadioButton, label).click();
    h.run_steps(3);
    wait(h, App::settled);
    assert_eq!(h.state().error(), None, "after {label}");
}

fn small() -> AxisSpec {
    AxisSpec { travel: 120.0, ..AxisSpec::default() }
}

fn has(h: &Window, part: &str) -> bool {
    h.state().model().unwrap().layout.parts.iter().any(|p| p.name.contains(part))
}

#[test]
fn every_choice_can_be_clicked() {
    let mut h = open(small());
    assert!(has(&h, "聯軸器（切槽撓性）"));
    for (label, part) in [("梅花", "梅花墊"), ("膜片", "膜片"), ("剛性夾持", "剛性夾持")] {
        click(&mut h, label);
        assert!(has(&h, part), "{label}");
    }
    click(&mut h, "鋁擠型");
    assert_eq!(h.state().spec().base.kind, BaseKind::Extrusion);
    click(&mut h, "光軸");
    assert!(has(&h, "直線軸承"));
    click(&mut h, "皮帶偏置");
    assert!(has(&h, "同步") && !has(&h, "聯軸器"));
    click(&mut h, "齒輪偏置");
    assert!(has(&h, "齒輪"));
    click(&mut h, "皮帶");
    assert_eq!(h.state().spec().drive.kind, DriveKind::Belt);
}

#[test]
fn support_units_can_be_chosen() {
    let mut s = small();
    s.drive.screw = ScrewModel::Sfu1605;
    let mut h = open(s);
    click(&mut h, "FK／FF 支撐座");
    assert!(has(&h, "支撐座（固定側）") && !has(&h, "軸承壓板"));
    click(&mut h, "端板內裝軸承");
    assert!(has(&h, "軸承壓板"));
    // a thin screw has no units, so there is nothing to choose
    let h = open(small());
    assert!(h.query_by_label("FK／FF 支撐座").is_none());
}

#[test]
fn motors_and_belts_can_be_chosen() {
    let mut h = open(small());
    click(&mut h, "伺服");
    let kind = |h: &Window| cnc_gen::motors::motor(h.state().spec().motor.model);
    // the servo of the size of a NEMA 17
    assert!(kind(&h).power > 0.0 && kind(&h).size == 40.0 && has(&h, "伺服馬達"));
    h.get_by_label("附煞車").click();
    h.run_steps(3);
    wait(&mut h, App::settled);
    assert!(h.state().spec().motor.brake && h.state().error().is_none());
    click(&mut h, "步進");
    assert!(kind(&h).stepper() && has(&h, "步進馬達"));
    click(&mut h, "皮帶");
    click(&mut h, "皮帶水平");
    assert_eq!(h.state().spec().drive.belt_plane, BeltPlane::Horizontal);
    h.get_by_label("下方").click();
    h.run_steps(3);
    wait(&mut h, App::settled);
    assert!(h.state().spec().motor.level == Level::Below && h.state().error().is_none());
}

#[test]
fn a_belt_drive_can_have_a_coupler() {
    let mut spec = small();
    spec.drive.kind = DriveKind::Belt;
    let mut h = open(spec);
    assert!(!has(&h, "聯軸器"));
    h.get_by_label("經聯軸器").click();
    h.run_steps(3);
    wait(&mut h, App::settled);
    assert!(h.state().error().is_none() && has(&h, "聯軸器"));
}

#[test]
fn problems_are_shown() {
    let mut spec = small();
    spec.guide.spacing = 20.0;
    let h = open(spec);
    assert!(h.state().error().unwrap().contains("導軌間距"));
    let mut spec = small();
    (spec.load.speed, spec.load.mass) = (400.0, 20.0);
    let h = open(spec);
    assert!(h.query_all_by_label_contains("馬達轉速").count() > 1);
}

#[test]
fn files_are_written() {
    let folder = std::env::temp_dir().join(format!("cnc-gen-gui-test-{}", std::process::id()));
    let mut h = open(small());
    h.state_mut().export_to(&folder, &[What::Bom, What::Step]);
    wait(&mut h, |a| !a.is_writing());
    let (text, bad) = h.state().status();
    assert!(!bad && text.contains("3 個檔案"), "{text}");
    assert!(std::fs::read_to_string(folder.join("零件表.csv")).unwrap().contains("聯軸器"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_second_page_makes_tables() {
    let mut h = open(small());
    click(&mut h, "雙軸平台");
    assert_eq!(h.state().page(), Page::Table);
    let made = |h: &Window, part: &str| h.state().table().unwrap().parts.iter().any(|p| p.name.contains(part));
    assert!(made(&h, "連接板") && !made(&h, "直立板"));
    click(&mut h, "Y 立著");
    assert!(made(&h, "Y 軸直立板") && !made(&h, "腳座"));
    click(&mut h, "X 立著");
    assert!(made(&h, "X 軸直立板") && made(&h, "腳座底板"));
    click(&mut h, "H 型");
    assert_eq!(h.state().table().unwrap().dims.lower.len(), 2);
    click(&mut h, "十字型");
    // the parameters of each axis are its own
    click(&mut h, "Y 軸（上）");
    click(&mut h, "皮帶");
    let t = h.state().table_spec();
    assert_eq!([t.x.drive.kind, t.y.drive.kind], [DriveKind::Screw, DriveKind::Belt]);
    // the first page is as it was
    click(&mut h, "單軸致動器");
    assert_eq!(*h.state().spec(), small());
}

#[test]
fn the_third_page_makes_machines_with_z() {
    let mut h = open(small());
    click(&mut h, "三軸平台");
    assert_eq!(h.state().page(), Page::Xyz);
    let made = |h: &Window, part: &str| h.state().three().unwrap().parts.iter().any(|p| p.name.contains(part));
    assert!(made(&h, "Z 軸安裝板") && !made(&h, "機架立柱"));
    let columns = |h: &Window| {
        let m = h.state().three().unwrap();
        m.items.iter().filter(|i| m.parts[i.part].name == "機架立柱").count()
    };
    click(&mut h, "Z 獨立於 XY");
    assert!(made(&h, "機架橫樑") && columns(&h) == 1);
    click(&mut h, "龍門");
    assert_eq!(columns(&h), 2);
    click(&mut h, "X 獨立、YZ 一起");
    let s = h.state().xyz_spec();
    assert_eq!((s.mount, s.table.x_pose, s.table.y_pose), (ZMount::YzApart, Pose::Flat, Pose::Flat));
    assert!(made(&h, "Y 軸安裝板") && made(&h, "Z 軸直樑") && !made(&h, "機架橫樑") && columns(&h) == 2);
    click(&mut h, "單柱");
    assert_eq!(columns(&h), 1);
    click(&mut h, "不墊高");
    assert!(h.state().xyz_spec().stand.on_floor && columns(&h) == 0 && made(&h, "Z 軸斜撐"));
    click(&mut h, "前後兩柱");
    assert!(!h.state().xyz_spec().stand.on_floor && columns(&h) == 2);
    click(&mut h, "Y 獨立、XZ 一起");
    let s = h.state().xyz_spec();
    assert_eq!((s.mount, s.table.x_pose, s.table.y_pose), (ZMount::XzApart, Pose::OnSide, Pose::Flat));
    assert!(made(&h, "X 軸安裝板") && columns(&h) == 2);
    click(&mut h, "Z 馬達在下端");
    assert_eq!(h.state().xyz_spec().z.motor.side, Side::Left);
    assert!(h.state().machine().unwrap().clashes().is_empty());
    // the parameters of Z are its own
    click(&mut h, "Z 軸");
    click(&mut h, "光軸");
    let s = h.state().xyz_spec();
    assert_eq!([s.table.x.guide.kind, s.table.y.guide.kind, s.z.guide.kind], [GuideKind::Rail, GuideKind::Rail, GuideKind::Shaft]);
    // the other pages are as they were
    click(&mut h, "雙軸平台");
    assert_eq!(*h.state().table_spec(), TableSpec::default());
    click(&mut h, "單軸致動器");
    assert_eq!(*h.state().spec(), small());
}

#[test]
fn lower_axes_can_be_linked() {
    let mut h = open(TableExample::HLegsOnSide.spec());
    // one motor for both lower axes; a long shaft needs belts
    click(&mut h, "長軸");
    let t = h.state().table_spec();
    assert_eq!((t.link, t.x.drive.kind), (Link::Shaft, DriveKind::Belt));
    click(&mut h, "長皮帶");
    assert_eq!(h.state().table_spec().link, Link::Belt);
    for label in ["X 橫著", "X 立著", "長軸", "X 橫著", "兩顆馬達"] {
        click(&mut h, label);
        assert!(h.state().machine().unwrap().clashes().is_empty(), "{label}");
    }
}

#[test]
fn each_axis_has_its_own_motor_place() {
    let mut h = open(TableExample::HFlat.spec());
    click(&mut h, "X1 馬達在左");
    click(&mut h, "X2 馬達在右");
    let t = h.state().table_spec();
    assert_eq!((t.x.motor.side, t.second().0.motor.side), (Side::Left, Side::Right));
    // the second axis keeps its place when the first one changes
    click(&mut h, "X1 馬達在右");
    click(&mut h, "X2 馬達在左");
    click(&mut h, "Y 馬達在後端");
    let t = h.state().table_spec();
    assert_eq!((t.x.motor.side, t.second().0.motor.side, t.y.motor.side), (Side::Right, Side::Left, Side::Right));
    click(&mut h, "X1 馬達直立");
    click(&mut h, "X2 馬達橫躺");
    let t = h.state().table_spec();
    assert!(upright(&t.x, t.x_pose) && !upright(&t.second().0, t.second().1));
    // one flat and one standing axis: the flat one is raised
    click(&mut h, "X2 立著");
    let made = |h: &Window, part: &str| h.state().table().unwrap().parts.iter().any(|p| p.name == part);
    assert!(made(&h, "墊高座"));
    let t = h.state().table_spec();
    assert!(!upright(&t.second().0, t.second().1), "the motor stays as it was");
    click(&mut h, "滑座墊高");
    assert!(made(&h, "滑座墊高側板") && !made(&h, "墊高座"));
    // the page of the second axis changes only its own motor
    click(&mut h, "X2（後）");
    click(&mut h, "右側");
    let t = h.state().table_spec();
    assert_eq!((t.x.motor.side, t.second().0.motor.side), (Side::Right, Side::Right));
    assert!(h.state().machine().unwrap().clashes().is_empty());
}

#[test]
fn stops_can_be_chosen() {
    let mut h = open(small());
    assert!(!has(&h, "擋塊"));
    for (kind, shape, part) in [("優力膠", "圓形", "優力膠擋塊"), ("優力膠", "方形", "優力膠擋塊"), ("尼龍", "圓形", "尼龍擋塊")] {
        click(&mut h, kind);
        click(&mut h, shape);
        assert!(has(&h, part), "{kind} {shape}");
        assert!(h.state().model().unwrap().clashes().is_empty());
    }
    click(&mut h, "不裝");
    assert!(!has(&h, "擋塊"));
}

/// Presses an ordinary button and waits for the model.
fn press(h: &mut Window, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(3);
    wait(h, App::settled);
    assert_eq!(h.state().error(), None, "after {label}");
}

#[test]
fn blocks_can_be_added_up_to_eight() {
    let mut h = open(small());
    let count = |h: &Window| (h.state().spec().guide.blocks, h.state().model().unwrap().layout.dims.carriage[0]);
    let (n, length) = count(&h);
    for i in n + 1..=8 {
        press(&mut h, "增加滑塊");
        assert_eq!(count(&h).0, i);
    }
    assert!(count(&h).1 > length);
    assert!(h.state().model().unwrap().clashes().is_empty());
    for _ in 1..8 {
        press(&mut h, "減少滑塊");
    }
    assert_eq!(count(&h).0, 1);
}

#[test]
fn profiles_and_materials_can_be_chosen() {
    let mut h = open(small());
    click(&mut h, "鋁擠型");
    click(&mut h, "日規");
    assert!(h.state().spec().base.series.japanese());
    let base = |h: &Window| h.state().model().unwrap().layout.parts.iter().find(|p| p.name == "鋁擠型底座").unwrap().spec.clone();
    assert!(base(&h).contains("日規 20"), "{}", base(&h));
    click(&mut h, "歐規");
    assert!(base(&h).contains("歐規"));
}

/// `CNC_PICTURES=<folder>`: pictures of the whole window for the manual.
#[test]
fn the_window_can_be_drawn() {
    let mut belt = Example::ExtrusionRailBelt.spec();
    (belt.motor.pulley, belt.motor.coupler.kind) = (PulleyDrive::Coupler, CouplerKind::Jaw);
    let table = |e: TableExample| Spec::from(e.spec());
    let stops = AxisSpec { stops: Stops { kind: StopKind::Urethane, ..Stops::default() }, ..AxisSpec::default() };
    let mut units = AxisSpec::default();
    (units.drive.screw, units.drive.ends, units.motor.model) = (ScrewModel::Sfu1605, ScrewEnds::Units, MotorModel::Mk23h2a8430);
    let all = [("window_units", units.into()), ("window_stops", stops.into()), ("window", AxisSpec::default().into()), ("window_belt", belt.into()), ("window_table", table(TableExample::CrossOnSide)), ("window_h", table(TableExample::HLegsOnSide)), ("window_link", table(TableExample::HLongShaft)), ("window_long_belt", table(TableExample::HLongBelt)), ("window_xyz", XyzExample::XzPortal.spec().into()), ("window_xyz_behind", XyzExample::BedFloor.spec().into()), ("window_xyz_on_y", XyzExample::GantryScrew.spec().into())];
    for (name, spec) in all {
        let mut h = Harness::builder().with_size([1480.0, 1420.0]).with_theme(eframe::egui::Theme::Light).build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(spec.into()), screenshot: None }));
        wait(&mut h, |a| a.settled() && a.machine().is_some_and(|m| m.known_clashes().is_some()));
        assert!(h.state().machine().unwrap().clashes().is_empty());
        if let Some(dir) = std::env::var_os("CNC_PICTURES") {
            h.render().unwrap().save(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }
}
