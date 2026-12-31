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
    let mut h = Harness::builder().with_size([1480.0, 2700.0]).build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(spec.into()), screenshot: None }));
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
fn travel_modes_keep_the_selected_length_when_changing_covers() {
    let mut h = open(AxisSpec::default());
    let size = |h: &Window| {
        let d = &h.state().model().unwrap().layout.dims;
        [d.usable_travel, d.mechanical_travel, d.cover_extra, d.base_length]
    };
    let check = |h: &Window, expected: [f64; 4]| {
        for (a, b) in size(h).into_iter().zip(expected) {
            assert!((a - b).abs() < 1e-6, "{a} != {b}");
        }
    };
    check(&h, [300.0, 320.0, 0.0, 425.0]);
    click(&mut h, "山形");
    check(&h, [300.0, 520.0, 200.0, 625.0]);
    click(&mut h, "機械行程（絕對）");
    assert_eq!(h.state().spec().travel_mode, TravelMode::Mechanical);
    assert_eq!(h.state().spec().travel, 520.0);
    check(&h, [300.0, 520.0, 200.0, 625.0]);
    click(&mut h, "無護罩");
    check(&h, [500.0, 520.0, 0.0, 625.0]);
    click(&mut h, "風琴罩");
    let with_bellows = size(&h);
    assert!(with_bellows[0] < 500.0 && with_bellows[1] == 520.0);
    click(&mut h, "可用行程");
    check(&h, with_bellows);
    assert!((h.state().spec().travel - with_bellows[0]).abs() < 1e-6);
}

#[test]
fn ui_fix_cover_cannot_resize_the_results_panel_during_playback() {
    for [w, height] in [[1024.0, 650.0], [1480.0, 920.0]] {
        let mut h = Harness::builder().with_size([w, height]).with_theme(eframe::egui::Theme::Light)
            .build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(AxisSpec::default().into()), screenshot: None }));
        let ready = |a: &App| a.machine().is_some_and(|m| {
            m.known_clashes().is_some() && m.known_capacity().is_some() && m.known_failures().is_some()
        });
        wait(&mut h, ready);
        let widths = |h: &Window| {
            let left = h.get_by_label("3D 預覽").rect().left();
            let right = h.get_by_label("建議負載").rect().left();
            (w - right, right - left)
        };
        let initial = widths(&h);
        assert!(initial.1 >= 300.0, "{w}: missing preview {initial:?}");
        let editor_right = h.get_by_label("3D 預覽").rect().left() - 8.0;
        for choice in ["線性滑軌", "風琴罩"] {
            let button = h.get_by_role_and_label(Role::RadioButton, choice).rect();
            assert!(button.left() >= 0.0 && button.right() <= editor_right, "{w}: clipped {choice} {button:?}");
        }
        for (name, spec) in [
            ("bellows", AxisSpec { cover: Cover {kind: CoverKind::Bellows, ..Default::default()}, ..Default::default() }),
            ("roof", AxisSpec { cover: Cover {kind: CoverKind::Roof, ..Default::default()}, ..Default::default() }),
            ("scissors", AxisSpec { cover: Cover {kind: CoverKind::UShape, scissors: true, ..Default::default()}, ..Default::default() }),
            ("mixed", mixed_covers()),
            ("off", AxisSpec::default()),
        ] {
            h.state_mut().set_spec(Spec::Axis(spec));
            wait(&mut h, ready);
            h.get_by_label("▶ 播放").click();
            for frame in 0..32 {
                h.step();
                let current = widths(&h);
                assert!((current.0 - initial.0).abs() < 1.1 && (current.1 - initial.1).abs() < 1.1,
                    "cover {name}, {w}x{height} frame {frame}, right / 3D {initial:?} -> {current:?}");
            }
            h.get_by_label("⏸ 暫停").click();
            h.run_steps(3);
            if let Some(dir) = std::env::var_os("CNC_UI_FIX_PICTURES") {
                let path = std::path::Path::new(&dir).join(format!("cover_{name}_{w}.png"));
                h.render().unwrap().save(path).unwrap();
            }
            println!("{w} {name}: frame 32 right / 3D {:?}", widths(&h));
        }
    }
}

#[test]
fn cover_styles_switch_and_keep_the_travel() {
    let mut h = open(small());
    let base_length = |h: &Window| h.state().model().unwrap().layout.dims.base_length;
    let initial = base_length(&h);
    for kind in [CoverKind::UShape, CoverKind::Roof, CoverKind::Bellows, CoverKind::None] {
        click(&mut h, kind.label_zh());
        assert_eq!(h.state().spec().cover.kind, kind);
        assert_eq!(h.state().spec().travel, 120.0);
        assert_eq!(h.state().model().unwrap().layout.dims.cover.is_some(), kind != CoverKind::None);
        assert_eq!(h.query_by_label("節省模式").is_some(), kind != CoverKind::None);
        for label in ["尾端收合長度 自動", "馬達端收合長度 自動", "尾端所需展開", "馬達端所需展開", "尾端外寬 自動", "馬達端外寬 自動", "尾端外高 自動", "馬達端外高 自動"] {
            assert_eq!(h.query_by_label(label).is_some(), kind != CoverKind::None);
        }
        assert_eq!(base_length(&h) > initial, kind != CoverKind::None);
        assert_eq!(has(&h, "風琴罩"), kind == CoverKind::Bellows);
        assert_eq!(has(&h, "伸縮護罩"), matches!(kind, CoverKind::UShape | CoverKind::Roof));
        for tab in ["護罩固定端鎖片", "護罩滑台端鎖片"] {
            assert_eq!(has(&h, tab), kind != CoverKind::None);
        }
    }
    assert_eq!(base_length(&h), initial);
}

fn manual_cover() -> AxisSpec {
    AxisSpec { travel: 300.0, cover: Cover { kind: CoverKind::Bellows, closed: 60.0, ..Cover::default() }, ..AxisSpec::default() }
}

fn partial_cover() -> AxisSpec {
    let mut s = manual_cover();
    s.cover.economy = true;
    s.cover.extension_motor = Some(20.0);
    s
}

fn independent_covers() -> AxisSpec {
    AxisSpec { travel: 300.0, cover: Cover { kind: CoverKind::Bellows, closed_motor: Some(60.0), ..Cover::default() }, ..AxisSpec::default() }
}

fn single_cover() -> AxisSpec {
    let mut s = independent_covers();
    s.cover.sides = CoverSides::Motor;
    s.cover.economy = true;
    s.cover.extension_motor = Some(20.0);
    s
}

fn mixed_covers() -> AxisSpec {
    let cover = Cover { kind_tail: Some(CoverKind::Roof), kind_motor: Some(CoverKind::Bellows), ..Cover::default() };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn sized_covers() -> AxisSpec {
    let mut s = mixed_covers();
    s.cover.width_tail = Some(170.0);
    s.cover.height_motor = Some(58.0);
    s
}

fn cover_clearances() -> AxisSpec {
    let mut s = mixed_covers();
    s.cover.side_clearance_tail = Some(6.0);
    s.cover.top_clearance_tail = Some(3.0);
    s.cover.side_clearance_motor = Some(2.0);
    s.cover.top_clearance_motor = Some(8.0);
    s
}

fn bottom_clearances() -> AxisSpec {
    let mut s = mixed_covers();
    s.cover.bottom_clearance_tail = Some(3.5);
    s.cover.bottom_clearance_motor = Some(7.0);
    s
}

fn section_clearances() -> AxisSpec {
    let cover = Cover {
        kind_tail: Some(CoverKind::UShape),
        kind_motor: Some(CoverKind::Roof),
        section_clearance_tail: Some(0.4),
        section_clearance_motor: Some(1.2),
        ..Cover::default()
    };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn scissors_covers() -> AxisSpec {
    let cover = Cover {
        kind_tail: Some(CoverKind::UShape),
        kind_motor: Some(CoverKind::Roof),
        scissors_tail: Some(true),
        scissors_motor: Some(true),
        ..Cover::default()
    };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn steel_covers() -> AxisSpec {
    let cover = Cover {
        kind_tail: Some(CoverKind::UShape),
        kind_motor: Some(CoverKind::Roof),
        thickness_tail: Some(0.8),
        overlap_tail: Some(12.0),
        sections_motor: Some(6),
        thickness_motor: Some(1.5),
        overlap_motor: Some(20.0),
        ..Cover::default()
    };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn roof_ridges() -> AxisSpec {
    let cover = Cover { kind: CoverKind::Roof, rise_tail: Some(6.0), rise_motor: Some(16.0), ..Cover::default() };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn bellows_covers() -> AxisSpec {
    let cover = Cover { kind: CoverKind::Bellows, pitch_tail: Some(16.0), pitch_motor: Some(24.0), folds_motor: Some(20), ..Cover::default() };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn packed_bellows() -> AxisSpec {
    let cover = Cover { kind: CoverKind::Bellows, packed_pitch_tail: Some(1.5), packed_pitch_motor: Some(3.0), folds_motor: Some(20), ..Cover::default() };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn bellows_depth() -> AxisSpec {
    let cover = Cover {
        kind: CoverKind::Bellows,
        pitch_tail: Some(16.0),
        pitch_motor: Some(24.0),
        skin_tail: Some(0.4),
        skin_motor: Some(0.9),
        depth_motor: Some(14.0),
        ..Cover::default()
    };
    AxisSpec { travel: 300.0, cover, ..AxisSpec::default() }
}

fn toggle_cover(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
    wait(h, App::settled);
    assert_eq!(h.state().error(), None, "after {label}");
}

fn edit_cover_value(h: &mut Window, label: &str, value: &str) {
    h.get_by_role_and_label(Role::SpinButton, label).click();
    h.run_steps(3);
    h.event(eframe::egui::Event::Text(value.into()));
    h.run_steps(2);
    h.key_press(eframe::egui::Key::Enter);
    h.run_steps(3);
    wait(h, App::settled);
}

fn enter_cover_value(h: &mut Window, label: &str, value: &str) {
    edit_cover_value(h, label, value);
    assert_eq!(h.state().error(), None, "after {label}");
}

#[test]
fn scissors_can_be_enabled_independently_and_survive_hidden_ends() {
    let mut s = scissors_covers();
    s.cover.scissors_tail = None;
    s.cover.scissors_motor = None;
    let mut h = open(s);
    assert!(h.query_by_label("隱藏罩板").is_none());
    toggle_cover(&mut h, "尾端剪刀機構");
    assert!(h.query_by_label("隱藏罩板").is_some());
    let c = h.state().spec().cover;
    assert_eq!((c.scissors_tail, c.scissors_motor, c.scissors), (Some(true), None, false));
    toggle_cover(&mut h, "馬達端剪刀機構");
    assert_eq!(h.state().spec().cover, scissors_covers().cover);
    click(&mut h, "尾端型式 風琴罩");
    assert!(h.query_by_label("尾端剪刀機構").is_none());
    assert!(h.query_by_label("馬達端剪刀機構").is_some());
    click(&mut h, "僅尾端");
    assert!(h.query_by_label("馬達端剪刀機構").is_none());
    assert!(h.query_by_label("隱藏罩板").is_none());
    click(&mut h, "兩端");
    assert!(h.query_by_label("隱藏罩板").is_some());
    click(&mut h, "尾端型式 ㄇ型");
    assert_eq!(h.state().spec().cover, scissors_covers().cover);
}

#[test]
fn hiding_cover_panels_during_playback_only_changes_the_preview() {
    use egui_kittest::kittest::NodeT;

    let mut h = open(scissors_covers());
    let machine = h.state().machine().unwrap().clone();
    let hidden = |h: &Window| h.get_by_label("隱藏罩板").accesskit_node().toggled();
    assert_eq!(hidden(&h), Some(false.into()));
    toggle_cover(&mut h, "隱藏罩板");
    assert_eq!(hidden(&h), Some(true.into()));
    h.get_by_label("▶ 播放").click();
    h.run_steps(4);
    assert!(h.query_by_label("⏸ 暫停").is_some());
    assert!(has(&h, "伸縮護罩") && has(&h, "剪刀連桿"));
    assert!(std::sync::Arc::ptr_eq(&machine, h.state().machine().unwrap()));
    toggle_cover(&mut h, "隱藏罩板");
    assert_eq!(hidden(&h), Some(false.into()));
    assert_eq!(h.state().spec().cover, scissors_covers().cover);
    assert!(std::sync::Arc::ptr_eq(&machine, h.state().machine().unwrap()));
}

#[test]
fn shared_scissors_can_be_disabled_on_one_end() {
    let cover = Cover { kind: CoverKind::UShape, scissors: true, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    toggle_cover(&mut h, "馬達端剪刀機構");
    let c = h.state().spec().cover;
    assert_eq!((c.scissors_tail, c.scissors_motor, c.scissors), (None, Some(false), true));
    assert!(c.scissors_at(0) && !c.scissors_at(1));
}

#[test]
fn section_clearances_resize_the_two_steel_covers_independently() {
    let mut s = section_clearances();
    s.cover.section_clearance_tail = None;
    s.cover.section_clearance_motor = None;
    let mut h = open(s);
    let sizes = |h: &Window| h.state().model().unwrap().layout.dims.cover.unwrap();
    let before = sizes(&h);
    enter_cover_value(&mut h, "尾端節間間隙", "0.4");
    let tail = sizes(&h);
    let gaps = (tail.counts[0] - 1) as f64;
    assert!((before.widths[0] - tail.widths[0] - 2.0 * gaps * 0.2).abs() < 1e-8);
    assert!((before.heights[0] - tail.heights[0] - gaps * 0.2).abs() < 1e-8);
    assert_eq!((tail.widths[1], tail.heights[1]), (before.widths[1], before.heights[1]));
    enter_cover_value(&mut h, "馬達端節間間隙", "1.2");
    let both = sizes(&h);
    assert_eq!(h.state().spec().cover, section_clearances().cover);
    assert_eq!((both.widths[0], both.heights[0]), (tail.widths[0], tail.heights[0]));
    assert!(both.widths[1] > before.widths[1] && both.heights[1] > before.heights[1]);
    assert_eq!((both.closed_lengths, both.openings), (before.closed_lengths, before.openings));
    click(&mut h, "尾端型式 風琴罩");
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端節間間隙").is_none());
    click(&mut h, "僅尾端");
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端節間間隙").is_none());
    click(&mut h, "兩端");
    click(&mut h, "尾端型式 ㄇ型");
    assert_eq!(h.state().spec().cover, section_clearances().cover);
    assert_eq!(sizes(&h).widths, both.widths);
}

#[test]
fn shared_section_clearance_can_be_zero_at_one_end_with_manual_outer_sizes() {
    let cover = Cover { kind: CoverKind::UShape, section_clearance: 1.4, width: 210.0, height: 90.0, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    enter_cover_value(&mut h, "尾端節間間隙", "0");
    let c = h.state().spec().cover;
    assert_eq!((c.section_clearance_tail, c.section_clearance_motor, c.section_clearance), (Some(0.0), None, 1.4));
    edit_cover_value(&mut h, "馬達端節間間隙", "50");
    assert!(h.state().error().is_some());
    enter_cover_value(&mut h, "馬達端節間間隙", "1.2");
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!((d.widths, d.heights), ([210.0; 2], [90.0; 2]));
    assert_eq!(h.state().spec().cover.section_clearance_tail, Some(0.0));
}

#[test]
fn mixed_cover_clearances_only_resize_the_edited_end() {
    let mut h = open(mixed_covers());
    let sizes = |h: &Window| h.state().model().unwrap().layout.dims.cover.unwrap();
    let before = sizes(&h);
    enter_cover_value(&mut h, "尾端側邊間隙", "6");
    enter_cover_value(&mut h, "尾端上方間隙", "3");
    let tail = sizes(&h);
    assert!(tail.widths[0] > before.widths[0] && tail.heights[0] > before.heights[0]);
    assert_eq!((tail.widths[1], tail.heights[1]), (before.widths[1], before.heights[1]));
    enter_cover_value(&mut h, "馬達端側邊間隙", "2");
    enter_cover_value(&mut h, "馬達端上方間隙", "8");
    let both = sizes(&h);
    assert_eq!(h.state().spec().cover, cover_clearances().cover);
    assert_eq!((both.widths[0], both.heights[0]), (tail.widths[0], tail.heights[0]));
    assert!(both.heights[1] > tail.heights[1]);
    assert_eq!(both.closed_lengths, before.closed_lengths);
    click(&mut h, "僅馬達端");
    for label in ["尾端側邊間隙", "尾端上方間隙", "尾端底部間隙"] {
        assert!(h.query_by_role_and_label(Role::SpinButton, label).is_none());
    }
    click(&mut h, "兩端");
    assert_eq!(h.state().spec().cover, cover_clearances().cover);
    assert_eq!(sizes(&h).widths, both.widths);
    assert_eq!(sizes(&h).heights, both.heights);
}

/// Measure assembled cover geometry in the preview, relative to the base top.
fn cover_vertical_span(h: &Window, name: &str) -> [f64; 2] {
    let l = &h.state().model().unwrap().layout;
    let mut span = [f64::INFINITY, f64::NEG_INFINITY];
    for item in &l.items {
        let part = &l.parts[item.part];
        if part.name != name { continue; }
        for &p in &part.solid.vertices {
            let z = item.place.apply(p).z;
            span = [span[0].min(z), span[1].max(z)];
        }
    }
    assert!(span[0] < span[1], "{name}");
    span
}

#[test]
fn automatic_height_keeps_the_top_when_each_skirt_is_raised() {
    let mut h = open(mixed_covers());
    let names = ["山形伸縮護罩", "風琴罩"];
    let before = names.map(|name| cover_vertical_span(&h, name));
    enter_cover_value(&mut h, "尾端底部間隙", "3.5");
    assert_eq!(cover_vertical_span(&h, names[1]), before[1]);
    enter_cover_value(&mut h, "馬達端底部間隙", "7");
    assert_eq!(h.state().spec().cover, bottom_clearances().cover);
    let dims = h.state().model().unwrap().layout.dims.cover.unwrap();
    for (i, name) in names.into_iter().enumerate() {
        let [bottom, top] = cover_vertical_span(&h, name);
        assert!((bottom - [3.5, 7.0][i]).abs() < 1e-8);
        assert!((top - before[i][1]).abs() < 1e-8);
        assert!((top - bottom - dims.heights[i]).abs() < 1e-8);
    }
    click(&mut h, "僅尾端");
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端底部間隙").is_none());
    click(&mut h, "兩端");
    assert_eq!(h.state().spec().cover, bottom_clearances().cover);
}

#[test]
fn manual_height_moves_the_whole_cover_and_accepts_zero_bottom_clearance() {
    let cover = Cover { kind: CoverKind::UShape, height: 80.0, bottom_clearance: 3.0, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    enter_cover_value(&mut h, "尾端底部間隙", "0");
    let c = h.state().spec().cover;
    assert_eq!((c.bottom_clearance_tail, c.bottom_clearance_motor, c.bottom_clearance), (Some(0.0), None, 3.0));
    enter_cover_value(&mut h, "馬達端底部間隙", "7");
    assert_eq!(h.state().model().unwrap().layout.dims.cover.unwrap().heights, [80.0; 2]);
    let [low, high] = cover_vertical_span(&h, "ㄇ型伸縮護罩");
    assert!(low.abs() < 1e-8 && (high - 87.0).abs() < 1e-8);
    toggle_cover(&mut h, "尾端外高 自動");
    edit_cover_value(&mut h, "尾端底部間隙", "500");
    assert!(h.state().error().is_some());
    enter_cover_value(&mut h, "尾端底部間隙", "1");
    assert_eq!(h.state().spec().cover.bottom_clearance_motor, Some(7.0));
}

#[test]
fn manual_outer_sizes_check_minimum_clearances_and_accept_explicit_zero() {
    let cover = Cover { kind: CoverKind::UShape, width: 210.0, height: 90.0, side_clearance: 4.0, top_clearance: 5.0, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    enter_cover_value(&mut h, "尾端側邊間隙", "0");
    enter_cover_value(&mut h, "馬達端上方間隙", "0");
    let c = h.state().spec().cover;
    assert_eq!((c.side_clearance_tail, c.side_clearance_motor, c.side_clearance), (Some(0.0), None, 4.0));
    assert_eq!((c.top_clearance_tail, c.top_clearance_motor, c.top_clearance), (None, Some(0.0), 5.0));
    edit_cover_value(&mut h, "尾端側邊間隙", "120");
    assert!(h.state().error().is_some());
    enter_cover_value(&mut h, "尾端側邊間隙", "6");
    edit_cover_value(&mut h, "馬達端上方間隙", "100");
    assert!(h.state().error().is_some());
    enter_cover_value(&mut h, "馬達端上方間隙", "8");
    let dims = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!(dims.widths, [210.0; 2]);
    assert_eq!(dims.heights, [90.0; 2]);
}

#[test]
fn mixed_covers_use_the_exact_outer_size_and_keep_the_disabled_end() {
    let mut h = open(mixed_covers());
    let sizes = |h: &Window| h.state().model().unwrap().layout.dims.cover.unwrap();
    let original = sizes(&h);
    // The sloping roof has an unrounded height that must survive manual entry.
    assert_ne!(original.heights[0], (original.heights[0] * 100.0).round() / 100.0);
    toggle_cover(&mut h, "尾端外高 自動");
    assert_eq!(h.state().spec().cover.height_tail, Some(original.heights[0]));
    toggle_cover(&mut h, "尾端外高 自動");
    assert_eq!(h.state().spec().cover.height_tail, Some(0.0));
    toggle_cover(&mut h, "尾端外寬 自動");
    assert_eq!(h.state().spec().cover.width_tail, Some(original.widths[0]));
    enter_cover_value(&mut h, "尾端外寬", "170");
    let motor_height = sizes(&h).heights[1];
    toggle_cover(&mut h, "馬達端外高 自動");
    assert_eq!(h.state().spec().cover.height_motor, Some(motor_height));
    enter_cover_value(&mut h, "馬達端外高", "58");
    let after = sizes(&h);
    assert!((after.widths[0] - 170.0).abs() < 1e-8);
    assert!((after.heights[1] - 58.0).abs() < 1e-8);
    assert_eq!(h.state().spec().cover.width_motor, None);
    click(&mut h, "僅馬達端");
    assert!(h.query_by_label("尾端外寬 自動").is_none());
    assert!(h.query_by_label("尾端外高 自動").is_none());
    click(&mut h, "兩端");
    assert_eq!(h.state().spec().cover.width_tail, Some(170.0));
    assert_eq!(h.state().spec().cover.height_motor, Some(58.0));
    assert_eq!(sizes(&h).widths, after.widths);
    assert_eq!(sizes(&h).heights, after.heights);
}

#[test]
fn supplier_length_allows_independent_overrides_of_shared_outer_sizes() {
    let mut s = manual_cover();
    s.cover.width = 180.0;
    s.cover.height = 65.0;
    let mut h = open(s);
    toggle_cover(&mut h, "尾端外寬 自動");
    toggle_cover(&mut h, "馬達端外高 自動");
    let c = h.state().spec().cover;
    assert_eq!((c.width_tail, c.width_motor, c.width), (Some(0.0), None, 180.0));
    assert_eq!((c.height_tail, c.height_motor, c.height), (None, Some(0.0), 65.0));
    enter_cover_value(&mut h, "尾端外高", "70");
    enter_cover_value(&mut h, "馬達端外寬", "190");
    let dims = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!(dims.closed_lengths, [60.0; 2]);
    assert!((dims.heights[0] - 70.0).abs() < 1e-8);
    assert!((dims.widths[1] - 190.0).abs() < 1e-8);
    assert_eq!(h.state().spec().cover.height_tail, Some(70.0));
    assert_eq!(h.state().spec().cover.width_motor, Some(190.0));
}

#[test]
fn shared_roof_style_keeps_independent_ridges() {
    let cover = Cover { kind: CoverKind::Roof, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    enter_cover_value(&mut h, "尾端屋脊高度", "6");
    let c = h.state().spec().cover;
    assert_eq!((c.rise_tail, c.rise_motor, c.rise), (Some(6.0), None, cover.rise));
    enter_cover_value(&mut h, "馬達端屋脊高度", "16");
    assert_eq!(h.state().spec().cover, roof_ridges().cover);
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert!(d.heights[1] > d.heights[0] + 9.0);
    click(&mut h, "僅馬達端");
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端屋脊高度").is_none());
    click(&mut h, "兩端");
    click(&mut h, "ㄇ型");
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端屋脊高度").is_none());
    click(&mut h, "山形");
    assert_eq!(h.state().spec().cover, roof_ridges().cover);
}

#[test]
fn shared_bellows_style_allows_independent_pitch_and_fold_counts() {
    let cover = Cover { kind: CoverKind::Bellows, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    enter_cover_value(&mut h, "尾端最大褶距", "16");
    let c = h.state().spec().cover;
    assert_eq!((c.pitch_tail, c.pitch_motor, c.pitch), (Some(16.0), None, cover.pitch));
    enter_cover_value(&mut h, "馬達端最大褶距", "24");
    let counts = h.state().model().unwrap().layout.dims.cover.unwrap().counts;
    assert!(counts[0] > counts[1]);
    toggle_cover(&mut h, "馬達端褶數 自動");
    assert_eq!(h.state().spec().cover.folds_motor, Some(counts[1]));
    enter_cover_value(&mut h, "馬達端褶數", "20");
    assert_eq!(h.state().spec().cover, bellows_covers().cover);
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!(d.counts, [counts[0], 20]);
    assert_eq!((d.closed_lengths[1], d.openings[1]), (40.0, 360.0));
    toggle_cover(&mut h, "尾端褶數 自動");
    assert_eq!(h.state().spec().cover.folds_tail, Some(counts[0]));
    enter_cover_value(&mut h, "尾端褶數", "25");
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!((d.counts, d.closed_lengths), ([25, 20], [50.0, 40.0]));
    let saved = h.state().spec().cover;
    click(&mut h, "僅馬達端");
    assert!(h.query_by_label("尾端褶數 自動").is_none());
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端最大褶距").is_none());
    click(&mut h, "兩端");
    click(&mut h, "山形");
    assert!(h.query_by_label("馬達端褶數 自動").is_none());
    click(&mut h, "風琴罩");
    assert_eq!(h.state().spec().cover, saved);
}

#[test]
fn packed_pitch_is_independent_and_supplier_length_takes_priority() {
    let cover = Cover { kind: CoverKind::Bellows, folds_motor: Some(20), ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    let settings = |h: &Window| h.state().model().unwrap().layout.dims.cover.unwrap();
    let initial = settings(&h);
    let edge = h.get_by_role_and_label(Role::RadioButton, "風琴罩").rect().right();
    for label in ["尾端每褶收合厚度", "馬達端每褶收合厚度"] {
        assert!(h.get_by_role_and_label(Role::SpinButton, label).rect().right() <= edge + 1.0);
    }
    enter_cover_value(&mut h, "尾端每褶收合厚度", "1.5");
    let c = h.state().spec().cover;
    assert_eq!((c.packed_pitch_tail, c.packed_pitch_motor, c.packed_pitch), (Some(1.5), None, cover.packed_pitch));
    assert!(settings(&h).closed_lengths[0] < initial.closed_lengths[0]);
    assert_eq!(settings(&h).closed_lengths[1], initial.closed_lengths[1]);
    enter_cover_value(&mut h, "馬達端每褶收合厚度", "3");
    assert_eq!(h.state().spec().cover, packed_bellows().cover);
    let auto = settings(&h);
    assert_eq!((auto.counts[1], auto.closed_lengths[1], auto.openings[1]), (20, 60.0, 380.0));
    toggle_cover(&mut h, "馬達端收合長度 自動");
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端每褶收合厚度").is_none());
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端每褶收合厚度").is_some());
    enter_cover_value(&mut h, "馬達端收合長度", "50");
    assert_eq!(settings(&h).closed_lengths, [auto.closed_lengths[0], 50.0]);
    assert_eq!(h.state().spec().cover.packed_pitch_motor, Some(3.0));
    toggle_cover(&mut h, "馬達端收合長度 自動");
    assert_eq!(settings(&h).closed_lengths, auto.closed_lengths);
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端每褶收合厚度").is_some());
    click(&mut h, "僅馬達端");
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端每褶收合厚度").is_none());
    click(&mut h, "兩端");
    click(&mut h, "山形");
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端每褶收合厚度").is_none());
    click(&mut h, "風琴罩");
    assert_eq!(settings(&h).closed_lengths, auto.closed_lengths);
}

#[test]
fn bellows_skin_and_depth_follow_each_end_and_survive_style_changes() {
    let cover = Cover { kind: CoverKind::Bellows, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    enter_cover_value(&mut h, "尾端最大褶距", "16");
    enter_cover_value(&mut h, "馬達端最大褶距", "24");
    enter_cover_value(&mut h, "尾端膜厚", "0.4");
    let c = h.state().spec().cover;
    assert_eq!((c.skin_tail, c.skin_motor, c.skin), (Some(0.4), None, cover.skin));
    assert!((c.resolved_depth(0) - 6.4).abs() < 1e-8);
    assert!((c.resolved_depth(1) - 9.6).abs() < 1e-8);
    enter_cover_value(&mut h, "馬達端膜厚", "0.9");
    toggle_cover(&mut h, "馬達端褶深 自動");
    assert_eq!(h.state().spec().cover.depth_motor, Some(c.resolved_depth(1)));
    enter_cover_value(&mut h, "馬達端褶深", "14");
    assert_eq!(h.state().spec().cover, bellows_depth().cover);
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert!(d.widths[1] > d.widths[0] && d.heights[1] > d.heights[0]);
    click(&mut h, "僅尾端");
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端膜厚").is_none());
    assert!(h.query_by_label("馬達端褶深 自動").is_none());
    click(&mut h, "兩端");
    click(&mut h, "山形");
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端膜厚").is_none());
    assert!(h.query_by_label("尾端褶深 自動").is_none());
    click(&mut h, "風琴罩");
    assert_eq!(h.state().spec().cover, bellows_depth().cover);
}

#[test]
fn supplier_length_still_allows_skin_and_depth_overrides() {
    let mut s = manual_cover();
    s.cover.depth = 13.0;
    let mut h = open(s);
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端每褶收合厚度").is_none());
    enter_cover_value(&mut h, "尾端膜厚", "0.5");
    enter_cover_value(&mut h, "尾端褶深", "11");
    toggle_cover(&mut h, "馬達端褶深 自動");
    let c = h.state().spec().cover;
    assert_eq!((c.depth, c.depth_tail, c.depth_motor), (13.0, Some(11.0), Some(0.0)));
    assert_eq!((c.skin_tail, c.skin_motor), (Some(0.5), None));
    enter_cover_value(&mut h, "馬達端最大褶距", "40");
    assert_eq!(h.state().spec().cover.resolved_depth(1), 12.0);
    toggle_cover(&mut h, "馬達端褶深 自動");
    assert_eq!(h.state().spec().cover.depth_motor, Some(12.0));
    assert_eq!(h.state().model().unwrap().layout.dims.cover.unwrap().closed_lengths, [60.0; 2]);
}

#[test]
fn automatic_folds_override_the_shared_count_at_one_end_only() {
    let cover = Cover { kind: CoverKind::Bellows, folds: 22, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    toggle_cover(&mut h, "尾端褶數 自動");
    let c = h.state().spec().cover;
    assert_eq!((c.folds_tail, c.folds_motor, c.folds), (Some(0), None, 22));
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert!(d.counts[0] < 22);
    assert_eq!(d.counts[1], 22);
}

#[test]
fn shared_style_allows_independent_steel_settings_and_keeps_legacy_values() {
    let cover = Cover { kind: CoverKind::UShape, sections: 6, ..Cover::default() };
    let mut h = open(AxisSpec { cover, ..AxisSpec::default() });
    toggle_cover(&mut h, "尾端節數 自動");
    let c = h.state().spec().cover;
    assert_eq!((c.sections_tail, c.sections_motor, c.sections), (Some(0), None, 6));
    let counts = h.state().model().unwrap().layout.dims.cover.unwrap().counts;
    assert_eq!(counts, [5, 6]);
    toggle_cover(&mut h, "尾端節數 自動");
    assert_eq!(h.state().spec().cover.sections_tail, Some(counts[0]));
    enter_cover_value(&mut h, "尾端板厚", "0.8");
    enter_cover_value(&mut h, "尾端搭接長度", "12");
    let c = h.state().spec().cover;
    assert_eq!((c.thickness_tail, c.overlap_tail), (Some(0.8), Some(12.0)));
    assert_eq!((c.thickness_motor, c.overlap_motor), (None, None));
    assert_eq!((c.thickness, c.overlap), (cover.thickness, cover.overlap));
    enter_cover_value(&mut h, "馬達端節數", "7");
    enter_cover_value(&mut h, "馬達端板厚", "1.5");
    enter_cover_value(&mut h, "馬達端搭接長度", "20");
    let c = h.state().spec().cover;
    assert_eq!((c.sections_motor, c.thickness_motor, c.overlap_motor), (Some(7), Some(1.5), Some(20.0)));
    assert_eq!((c.sections_tail, c.thickness_tail, c.overlap_tail), (Some(5), Some(0.8), Some(12.0)));
    assert_eq!(h.state().model().unwrap().layout.dims.cover.unwrap().counts, [5, 7]);
}

#[test]
fn steel_settings_survive_a_bellows_or_disabled_end() {
    let s = steel_covers();
    let mut h = open(s.clone());
    let check = |h: &Window, end: &str, show: bool| {
        assert_eq!(h.query_by_label(&format!("{end}節數 自動")).is_some(), show);
        for key in ["板厚", "節間間隙", "搭接長度"] {
            assert_eq!(h.query_by_role_and_label(Role::SpinButton, &format!("{end}{key}")).is_some(), show);
        }
    };
    check(&h, "尾端", true);
    check(&h, "馬達端", true);
    click(&mut h, "馬達端型式 風琴罩");
    check(&h, "尾端", true);
    check(&h, "馬達端", false);
    click(&mut h, "僅馬達端");
    check(&h, "尾端", false);
    click(&mut h, "馬達端型式 山形");
    check(&h, "馬達端", true);
    click(&mut h, "兩端");
    assert_eq!(h.state().spec().cover, s.cover);
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!(d.counts, [5, 6]);
    assert_ne!(d.widths[0], d.widths[1]);
}

#[test]
fn mixed_cover_styles_keep_each_ends_settings_and_use_the_right_count() {
    let mut h = open(AxisSpec::default());
    toggle_cover(&mut h, "分端選型");
    let c = h.state().spec().cover;
    assert_eq!([c.kind_at(0), c.kind_at(1)], [CoverKind::UShape; 2]);
    click(&mut h, "尾端型式 山形");
    click(&mut h, "馬達端型式 風琴罩");
    assert_eq!(h.state().spec().cover, mixed_covers().cover);
    assert!(h.query_by_role_and_label(Role::SpinButton, "尾端屋脊高度").is_some());
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端屋脊高度").is_none());
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端最大褶距").is_some());
    assert!(h.query_by_role_and_label(Role::SpinButton, "馬達端膜厚").is_some());
    assert!(h.query_by_label("馬達端褶深 自動").is_some());
    assert!(h.query_by_label("尾端褶深 自動").is_none());
    assert!(h.query_by_label("馬達端褶數 自動").is_some());
    assert!(h.query_by_label("尾端褶數 自動").is_none());
    assert!(has(&h, "山形伸縮護罩") && has(&h, "風琴罩"));
    assert!(h.query_by_label("護罩兩端合計").is_some());
    assert!(h.query_by_label("取消分端選型會統一使用尾端的山形。").is_some());
    let d = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert!(d.counts[1] > d.counts[0]);
    toggle_cover(&mut h, "尾端節數 自動");
    assert_eq!(h.state().spec().cover.sections_tail, Some(d.counts[0]));
    assert!(h.query_by_label("馬達端節數 自動").is_none());
    click(&mut h, "僅馬達端");
    assert!(h.query_by_label("尾端型式").is_none());
    assert!(h.query_by_label("尾端節數 自動").is_none());
    assert!(h.query_by_label("馬達端護罩預留").is_some());
    assert!(has(&h, "風琴罩") && !has(&h, "伸縮護罩"));
    click(&mut h, "僅尾端");
    assert!(h.query_by_label("馬達端型式").is_none());
    assert!(h.query_by_label("尾端節數 自動").is_some());
    assert!(has(&h, "山形伸縮護罩") && !has(&h, "風琴罩"));
    click(&mut h, "兩端");
    assert!(h.state().spec().cover.mixed());
    toggle_cover(&mut h, "分端選型");
    let c = h.state().spec().cover;
    assert_eq!((c.kind, c.kind_tail, c.kind_motor), (CoverKind::Roof, None, None));
    assert_eq!(c.sections_tail, Some(d.counts[0]));
    assert_eq!(c.sections_motor, None);
    assert!(!has(&h, "風琴罩"));
    toggle_cover(&mut h, "分端選型");
    let c = h.state().spec().cover;
    assert_eq!([c.kind_at(0), c.kind_at(1)], [CoverKind::Roof; 2]);
}

#[test]
fn imported_empty_end_can_be_restored_and_motor_only_becomes_the_common_style() {
    let mut s = mixed_covers();
    s.cover.kind_tail = Some(CoverKind::None);
    let mut h = open(s);
    assert!(h.query_by_label("尾端收合長度 自動").is_none());
    assert!(h.query_by_label("馬達端護罩預留").is_some());
    click(&mut h, "尾端型式 ㄇ型");
    assert!(h.state().spec().cover.mixed());
    assert!(h.query_by_label("尾端收合長度 自動").is_some());
    click(&mut h, "僅馬達端");
    assert!(h.query_by_label("取消分端選型會統一使用馬達端的風琴罩。").is_some());
    toggle_cover(&mut h, "分端選型");
    let c = h.state().spec().cover;
    assert_eq!((c.kind, c.kind_tail, c.kind_motor), (CoverKind::Bellows, None, None));
    assert_eq!(c.sides, CoverSides::Motor);
}

#[test]
fn economy_cover_frees_the_base_or_the_usable_travel() {
    let mut h = open(manual_cover());
    let toggle = |h: &mut Window| toggle_cover(h, "節省模式");
    let check = |h: &Window, economy: bool, usable: f64, mechanical: f64, base: f64| {
        let s = h.state().spec();
        let d = &h.state().model().unwrap().layout.dims;
        assert_eq!((s.cover.economy, s.cover.closed), (economy, 60.0));
        assert_eq!((d.usable_travel, d.mechanical_travel, d.base_length), (usable, mechanical, base));
        assert_eq!(d.cover_extra, if economy { 0.0 } else { 120.0 });
        for label in ["尾端延伸量 自動", "馬達端延伸量 自動", "護罩補回合計"] {
            assert_eq!(h.query_by_label(label).is_some(), economy);
        }
        assert_eq!(h.query_by_label("護罩兩端合計").is_some(), !economy);
        if economy {
            assert_eq!(d.cover.unwrap().extension, [60.0; 2]);
            assert_eq!(d.cover.unwrap().extra, [0.0; 2]);
        }
    };
    check(&h, false, 300.0, 440.0, 545.0);
    toggle(&mut h);
    check(&h, true, 300.0, 320.0, 425.0);
    toggle(&mut h);
    check(&h, false, 300.0, 440.0, 545.0);

    click(&mut h, "機械行程（絕對）");
    toggle(&mut h);
    check(&h, true, 420.0, 440.0, 545.0);
    toggle(&mut h);
    check(&h, false, 300.0, 440.0, 545.0);
}

#[test]
fn partial_cover_keeps_the_motor_end_when_the_motor_is_on_the_left() {
    let mut s = partial_cover();
    s.motor.side = Side::Left;
    let mut h = open(s);
    let check = |h: &Window, usable: f64, mechanical: f64, extra: f64, base: f64| {
        let d = &h.state().model().unwrap().layout.dims;
        assert_eq!((d.usable_travel, d.mechanical_travel, d.cover_extra, d.base_length), (usable, mechanical, extra, base));
    };
    check(&h, 300.0, 360.0, 40.0, 465.0);
    let cover = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!(cover.extension, [60.0, 20.0]);
    assert_eq!(cover.extra, [0.0, 40.0]);
    assert!(h.query_by_label("40 mm（加到機械行程）").is_some());
    toggle_cover(&mut h, "節省模式");
    check(&h, 300.0, 440.0, 120.0, 545.0);
    assert_eq!(h.state().spec().cover.extension_motor, Some(20.0));
    toggle_cover(&mut h, "節省模式");
    check(&h, 300.0, 360.0, 40.0, 465.0);
    click(&mut h, "機械行程（絕對）");
    assert!(h.query_by_label("40 mm（從可用行程扣除）").is_some());
    toggle_cover(&mut h, "馬達端延伸量 自動");
    assert_eq!(h.state().spec().cover.extension_motor, None);
    check(&h, 340.0, 360.0, 0.0, 465.0);
    toggle_cover(&mut h, "馬達端延伸量 自動");
    assert_eq!(h.state().spec().cover.extension_motor, Some(60.0));
    assert_eq!(h.state().spec().cover.extension_tail, None);
    check(&h, 340.0, 360.0, 0.0, 465.0);
}

#[test]
fn zero_extension_is_manual_and_switching_to_manual_keeps_the_exact_offset() {
    let mut s = partial_cover();
    s.cover.closed = 60.12345;
    s.cover.extension_motor = Some(0.0);
    let mut h = open(s);
    let dims = h.state().model().unwrap().layout.dims.cover.unwrap();
    assert_eq!(dims.extension, [60.12345, 0.0]);
    assert_eq!(dims.extra, [0.0, 60.12345]);
    toggle_cover(&mut h, "尾端延伸量 自動");
    assert_eq!(h.state().spec().cover.extension_tail, Some(60.12345));
    assert_eq!(h.state().spec().cover.extension_motor, Some(0.0));
    toggle_cover(&mut h, "尾端延伸量 自動");
    assert_eq!(h.state().spec().cover.extension_tail, None);
    assert_eq!(h.state().model().unwrap().layout.dims.cover.unwrap().extension, dims.extension);
}

#[test]
fn single_cover_only_shows_the_installed_end_and_preserves_the_other_settings() {
    let mut s = single_cover();
    s.motor.side = Side::Left;
    let mut h = open(s);
    let check = |h: &Window, sides: CoverSides| {
        assert_eq!(h.state().spec().cover.sides, sides);
        let dims = &h.state().model().unwrap().layout.dims;
        let c = dims.cover.unwrap();
        for (i, end) in ["尾端", "馬達端"].into_iter().enumerate() {
            let enabled = sides == CoverSides::Both || sides == [CoverSides::Tail, CoverSides::Motor][i];
            for field in ["收合長度 自動", "所需展開", "延伸量 自動"] {
                assert_eq!(h.query_by_label(&format!("{end}{field}")).is_some(), enabled);
            }
            assert_eq!(c.counts[i] > 0, enabled);
            assert_eq!(c.closed_lengths[i] > 0.0, enabled);
        }
        let extra = if sides == CoverSides::Tail { 0.0 } else { 40.0 };
        assert_eq!(dims.cover_extra, extra);
        assert_eq!((dims.usable_travel, dims.mechanical_travel), (300.0, 320.0 + extra));
        let saved = h.state().spec().cover;
        assert_eq!((saved.closed_motor, saved.extension_motor), (Some(60.0), Some(20.0)));
    };
    check(&h, CoverSides::Motor);
    click(&mut h, "僅尾端");
    check(&h, CoverSides::Tail);
    let tail = h.state().model().unwrap().layout.dims.cover.unwrap().closed_lengths[0];
    toggle_cover(&mut h, "尾端收合長度 自動");
    click(&mut h, "僅馬達端");
    check(&h, CoverSides::Motor);
    click(&mut h, "兩端");
    check(&h, CoverSides::Both);
    assert_eq!(h.state().spec().cover.closed_tail, Some(tail));
    assert_eq!(h.state().model().unwrap().layout.dims.cover.unwrap().closed_lengths, [tail, 60.0]);
    toggle_cover(&mut h, "節省模式");
    click(&mut h, "僅馬達端");
    assert!(h.query_by_label("馬達端護罩預留").is_some());
    assert_eq!(h.state().model().unwrap().layout.dims.cover_extra, 60.0);
}

#[test]
fn manual_cover_keeps_exact_length_and_fixed_mechanical_travel() {
    let mut h = open(manual_cover());
    let initial = h.state().model().unwrap().layout.dims.clone();
    let dims = initial.cover.unwrap();
    assert_eq!((dims.closed, dims.open), (60.0, 380.0));
    assert_eq!((initial.usable_travel, initial.mechanical_travel, initial.cover_extra), (300.0, 440.0, 120.0));

    click(&mut h, "機械行程（絕對）");
    assert_eq!(h.state().spec().travel, 440.0);
    assert_eq!(h.state().spec().cover.closed, 60.0);
    toggle_cover(&mut h, "尾端收合長度 自動");
    let c = h.state().spec().cover;
    assert_eq!((c.closed, c.closed_tail, c.closed_motor), (60.0, Some(0.0), None));
    assert_eq!(h.state().model().unwrap().layout.dims.cover.unwrap().closed_lengths[1], 60.0);
    toggle_cover(&mut h, "馬達端收合長度 自動");
    assert_eq!(h.state().spec().cover.closed_motor, Some(0.0));
    let auto = h.state().model().unwrap().layout.dims.clone();
    assert_eq!(auto.mechanical_travel, 440.0);
    assert_eq!(auto.base_length, initial.base_length);
    assert!(auto.usable_travel > initial.usable_travel);

    // This automatic stack length cannot be represented by two decimal places.
    let closed = auto.cover.unwrap().closed_lengths[0];
    assert_ne!(closed, (closed * 100.0).round() / 100.0);
    toggle_cover(&mut h, "尾端收合長度 自動");
    assert_eq!(h.state().spec().cover.closed_tail, Some(closed));
    let motor = h.state().model().unwrap().layout.dims.cover.unwrap().closed_lengths[1];
    toggle_cover(&mut h, "馬達端收合長度 自動");
    assert_eq!(h.state().spec().cover.closed_motor, Some(motor));
    let manual = &h.state().model().unwrap().layout.dims;
    assert_eq!(manual.cover.unwrap().closed_lengths, [closed, motor]);
    assert_eq!(manual.mechanical_travel, 440.0);
    assert!((manual.usable_travel - auto.usable_travel).abs() < 1e-6);
    click(&mut h, "可用行程");
    assert_eq!(h.state().spec().cover.closed_tail, Some(closed));
    assert_eq!(h.state().spec().cover.closed_motor, Some(motor));
    assert!((h.state().model().unwrap().layout.dims.mechanical_travel - 440.0).abs() < 1e-6);
}

#[test]
fn a_supplier_stack_can_fit_when_the_automatic_one_does_not() {
    let mut s = AxisSpec { travel_mode: TravelMode::Mechanical, travel: 100.0, ..AxisSpec::default() };
    s.cover.kind = CoverKind::Roof;
    (s.limits.left.enabled, s.limits.right.enabled) = (false, false);
    let mut h = open(s);
    assert!(h.state().error().is_some());
    h.get_by_label("尾端收合長度 自動").click();
    h.run_steps(3);
    wait(&mut h, App::settled);
    toggle_cover(&mut h, "馬達端收合長度 自動");
    let d = &h.state().model().unwrap().layout.dims;
    assert_eq!((d.cover.unwrap().closed, d.usable_travel, d.mechanical_travel), (30.0, 20.0, 100.0));
}

#[test]
fn low_load_switch_keeps_the_rail_offset() {
    let mut spec = small();
    spec.guide.spacing = 90.0;
    let mut h = open(spec);
    let count = |h: &Window, name: &str| {
        let l = &h.state().model().unwrap().layout;
        l.items.iter().filter(|i| l.parts[i.part].name == name).count()
    };
    assert_eq!(count(&h, "線性滑軌"), 2);
    click(&mut h, "單軌（低負載）");
    assert_eq!(h.state().spec().guide.spacing, 45.0);
    assert_eq!(count(&h, "線性滑軌"), 1);
    assert_eq!(count(&h, "滑塊"), 2);
    assert_eq!(count(&h, "梯形螺桿"), 1);
    assert!(h.state().model().unwrap().layout.notes.iter().any(|v| v.contains("滾轉力矩")));
    click(&mut h, "皮帶");
    assert_eq!(h.state().spec().guide.spacing, 90.0);
    assert_eq!(count(&h, "線性滑軌"), 2);
    assert!(h.query_by_role_and_label(Role::RadioButton, "單軌（低負載）").is_none());
    click(&mut h, "梯形螺桿");
    assert_eq!(count(&h, "線性滑軌"), 1);
    click(&mut h, "SBR 導軌");
    assert_eq!(count(&h, "光軸支撐座"), 1);
    click(&mut h, "雙軌");
    assert_eq!(h.state().spec().guide.spacing, 90.0);
    assert_eq!(count(&h, "光軸支撐座"), 2);
    assert_eq!(count(&h, "直線軸承座"), 4);
}

#[test]
fn split_guide_is_a_narrower_single_screw_option() {
    let mut h = open(Example::PlateSingleScrew.spec());
    let size = |h: &Window| {
        let d = &h.state().model().unwrap().layout.dims;
        (d.base_width, d.carriage[1], d.spacing, d.screw_y)
    };
    let original = size(&h);
    assert_eq!(original.3, 0.0);
    click(&mut h, "分置兩側");
    let split = size(&h);
    assert!(split.0 < original.0 && split.1 < original.1);
    assert_eq!(split.2, original.2);
    assert!(split.3 > 0.0 && split.3 < split.2);
    assert!(h.state().spec().split_guide() && h.state().model().unwrap().clashes().is_empty());
    click(&mut h, "雙軌");
    assert!(h.query_by_role_and_label(Role::RadioButton, "分置兩側").is_none());
    assert_eq!(size(&h).3, 0.0);
    click(&mut h, "單軌（低負載）");
    assert_eq!(size(&h), split);
    click(&mut h, "螺桿置中");
    assert_eq!(size(&h), original);
}

#[test]
fn rail_shoulder_follows_plate_and_guide_selection() {
    let mut h = open(small());
    let visible = |h: &Window| h.query_by_role_and_label(Role::SpinButton, "承靠邊凸高").is_some();
    assert!(!h.state().spec().base.rail_shoulder && !visible(&h));
    toggle_cover(&mut h, "導軌承靠邊");
    assert!(visible(&h));
    assert_eq!(h.state().spec().rail_shoulder_height(), 2.0);
    assert!(h.query_by_label("雙軌靠內，凸邊 2 mm").is_some());
    assert!(h.query_by_label("底板總高").is_some());
    enter_cover_value(&mut h, "承靠邊凸高", "1.5");
    assert_eq!(h.state().spec().rail_shoulder_height(), 1.5);
    click(&mut h, "SBR 導軌");
    assert!(visible(&h));
    assert_eq!(h.state().spec().rail_shoulder_height(), 1.5);
    click(&mut h, "單軌（低負載）");
    assert!(h.query_by_label("單軌靠內，凸邊 1.5 mm").is_some());
    click(&mut h, "雙軌");
    for (off, on) in [("光軸", "線性滑軌"), ("鋁擠型", "板材")] {
        click(&mut h, off);
        assert!(h.query_by_label("導軌承靠邊").is_none() && !visible(&h));
        assert_eq!(h.state().spec().rail_shoulder_height(), 0.0);
        click(&mut h, on);
        assert!(visible(&h));
        assert_eq!(h.state().spec().rail_shoulder_height(), 1.5);
    }
    toggle_cover(&mut h, "導軌承靠邊");
    assert!(!visible(&h) && h.query_by_label("底板總高").is_none());
    assert_eq!(h.state().spec().base.shoulder_height, 1.5);
}

#[test]
fn rail_shoulder_and_block_shoulder_are_independent() {
    let mut h = open(small());
    let choose_row = |h: &Window| h.query_by_role_and_label(Role::RadioButton, "滑塊承靠排 右側").is_some();
    assert!(!choose_row(&h));
    toggle_cover(&mut h, "滑塊承靠邊");
    assert!(choose_row(&h));
    assert_eq!(h.state().spec().block_shoulder_height(), 2.0);
    assert_eq!(h.state().spec().rail_shoulder_height(), 0.0);
    assert_eq!(h.state().spec().block_datum_rail(), DatumRail::Left);
    click(&mut h, "滑塊承靠面 左面（靠外）");
    assert_eq!(h.state().spec().carriage.shoulder_side, DatumSide::Outward);
    click(&mut h, "滑塊承靠面 右面（靠內）");
    click(&mut h, "滑塊承靠排 右側");
    assert_eq!(h.state().spec().carriage.shoulder_side, DatumSide::Inward);
    click(&mut h, "滑塊承靠面 右面（靠外）");
    click(&mut h, "滑台承靠方式 PIN");
    enter_cover_value(&mut h, "滑塊有效凸高", "1.5");
    assert!(h.query_by_label("右側一排靠外，PIN 有效 1.5 mm").is_some());
    let upper = h.state().spec().carriage.clone();
    assert_eq!(upper.datum_rail, DatumRail::Right);
    assert_eq!(upper.shoulder_kind, DatumKind::Pin);
    assert_eq!(upper.shoulder_side, DatumSide::Outward);
    assert_eq!(upper.shoulder_height, 1.5);
    toggle_cover(&mut h, "導軌承靠邊");
    assert!(h.query_by_label("雙軌靠內，凸邊 2 mm").is_some());
    assert!(has(&h, "滑塊定位銷") && !has(&h, "導軌定位銷"));
    click(&mut h, "底板承靠方式 PIN");
    click(&mut h, "底板承靠方向 靠外");
    assert_eq!(h.state().spec().carriage, upper);
    assert!(has(&h, "滑塊定位銷") && has(&h, "導軌定位銷"));
    assert!(h.query_by_label("底板含銷總高").is_some());
    click(&mut h, "單軌（低負載）");
    assert!(!choose_row(&h));
    assert_eq!(h.state().spec().block_datum_rail(), DatumRail::Left);
    click(&mut h, "滑塊承靠面 右面（靠內）");
    assert_eq!(h.state().spec().carriage.shoulder_side, DatumSide::Inward);
    click(&mut h, "滑塊承靠面 左面（靠外）");
    click(&mut h, "雙軌");
    assert_eq!(h.state().spec().block_datum_rail(), DatumRail::Right);
    click(&mut h, "滑塊承靠排 左側");
    assert_eq!(h.state().spec().block_datum_rail(), DatumRail::Left);
    click(&mut h, "滑塊承靠排 右側");
    click(&mut h, "光軸");
    assert!(h.query_by_label("滑塊承靠邊").is_none());
    click(&mut h, "SBR 導軌");
    assert_eq!(h.state().spec().carriage, upper);
    toggle_cover(&mut h, "滑塊承靠邊");
    assert!(!has(&h, "滑塊定位銷") && has(&h, "導軌定位銷"));
    assert!(!choose_row(&h));
}

#[test]
fn rail_shoulder_pin_sizes_and_rib_widths_are_independent() {
    let mut s = small();
    s.base.rail_shoulder = true;
    s.carriage.block_shoulder = true;
    s.carriage.shoulder_side = DatumSide::Outward;
    let mut h = open(s);
    let values = |h: &Window| {
        let s = h.state().spec();
        let (b, c) = (&s.base, &s.carriage);
        [[b.shoulder_width, b.pin_diameter, b.pin_depth], [c.shoulder_width, c.pin_diameter, c.pin_depth]]
    };
    let fields = |h: &Window, plate: &str, pins: bool| {
        let shown = |label: &str| h.query_by_role_and_label(Role::SpinButton, &format!("{plate}{label}")).is_some();
        assert_eq!(shown("凸邊寬度"), !pins);
        assert_eq!(shown(" PIN 直徑"), pins);
        assert_eq!(shown(" PIN 埋入深度"), pins);
    };
    assert_eq!(values(&h), [[3.0, 4.0, 6.0]; 2]);
    fields(&h, "底板", false);
    fields(&h, "滑台", false);
    enter_cover_value(&mut h, "底板凸邊寬度", "3.5");
    enter_cover_value(&mut h, "滑台凸邊寬度", "2.5");
    click(&mut h, "底板承靠方式 PIN");
    fields(&h, "底板", true);
    fields(&h, "滑台", false);
    enter_cover_value(&mut h, "底板 PIN 直徑", "5");
    enter_cover_value(&mut h, "底板 PIN 埋入深度", "7");
    click(&mut h, "滑台承靠方式 PIN");
    enter_cover_value(&mut h, "滑台 PIN 直徑", "3");
    enter_cover_value(&mut h, "滑台 PIN 埋入深度", "5");
    let expected = [[3.5, 5.0, 7.0], [2.5, 3.0, 5.0]];
    assert_eq!(values(&h), expected);
    assert!(h.query_by_label("Ø5，埋入 7，孔深 7.5 mm").is_some());
    assert!(h.query_by_label("Ø3，埋入 5，孔深 5.5 mm").is_some());
    click(&mut h, "底板承靠方式 凸邊");
    fields(&h, "底板", false);
    fields(&h, "滑台", true);
    assert!(h.query_by_label("底板凸邊寬").is_some());
    assert!(h.query_by_label("Ø5，埋入 7，孔深 7.5 mm").is_none());
    click(&mut h, "滑台承靠方式 凸邊");
    fields(&h, "滑台", false);
    assert!(h.query_by_label("滑台凸邊寬").is_some());
    assert_eq!(values(&h), expected);
}

#[test]
fn rail_shoulder_spans_start_at_the_actual_geometry_and_keep_inactive_settings() {
    let mut s = small();
    s.base.rail_shoulder = true;
    s.carriage.block_shoulder = true;
    let mut h = open(s);
    let visible = |h: &Window, label| h.query_by_role_and_label(Role::SpinButton, label).is_some();
    let d = &h.state().model().unwrap().layout.dims;
    let (plate_length, base, slide) = (d.base_length, d.rail_rib.unwrap(), d.block_rib.unwrap());
    assert!(!visible(&h, "底板凸邊長度") && !visible(&h, "滑台尾端退縮"));
    click(&mut h, "底板凸邊範圍 指定長度");
    assert_eq!(h.state().spec().base.rib.length, base.length);
    click(&mut h, "滑台凸邊範圍 兩端退縮");
    let saved = h.state().spec().carriage.rib;
    assert_eq!((saved.tail, saved.motor), (slide.tail, slide.motor));
    assert!(visible(&h, "滑台尾端退縮") && !visible(&h, "滑台中心偏移"));
    enter_cover_value(&mut h, "底板凸邊長度", "205");
    enter_cover_value(&mut h, "底板中心偏移", "4");
    click(&mut h, "底板凸邊範圍 兩端退縮");
    let b = h.state().spec().base.rib;
    assert!((b.tail + 205.0 + b.motor - plate_length).abs() < 1e-6);
    assert!((0.5 * (b.tail - b.motor) - 4.0).abs() < 1e-6);
    enter_cover_value(&mut h, "底板尾端退縮", "12");
    enter_cover_value(&mut h, "底板馬達端退縮", "8");
    assert!(h.query_by_label("尾端 12／馬達端 8 mm").is_some());
    assert_eq!(h.state().spec().carriage.rib, saved);
    enter_cover_value(&mut h, "貼軌保留寬", "0.35");
    enter_cover_value(&mut h, "滑塊底部間隙", "0.4");
    assert!(h.query_by_label("保留寬 0.35，間隙 0.4 mm").is_some());
    let stored = h.state().spec().base.clone();
    toggle_cover(&mut h, "導軌承靠邊");
    assert!(!visible(&h, "底板馬達端退縮"));
    toggle_cover(&mut h, "導軌承靠邊");
    assert_eq!(h.state().spec().base, stored);
    click(&mut h, "滑台凸邊範圍 自動");
    click(&mut h, "SBR 導軌");
    assert!(!visible(&h, "貼軌保留寬") && !visible(&h, "滑塊底部間隙"));
    assert_eq!(h.state().spec().base, stored);
}

#[test]
fn rail_shoulder_pin_offsets_and_bore_clearances_are_per_plate() {
    let mut s = small();
    s.base.rail_shoulder = true;
    s.base.shoulder_kind = DatumKind::Pin;
    s.base.shoulder_side = DatumSide::Outward;
    s.carriage.block_shoulder = true;
    s.carriage.shoulder_kind = DatumKind::Pin;
    s.carriage.shoulder_side = DatumSide::Outward;
    let mut h = open(s);
    let d = &h.state().model().unwrap().layout.dims;
    let (rail, block) = (d.rail_pin_offsets[0], d.block_pin_offsets[0]);
    assert!(h.query_by_label("貼軌保留寬").is_none());
    toggle_cover(&mut h, "底板 PIN 尾端距 自動");
    assert_eq!(h.state().spec().base.pin_tail, rail[0]);
    assert_eq!(h.state().spec().base.pin_motor, 0.0);
    toggle_cover(&mut h, "滑台 PIN 馬達端距 自動");
    assert_eq!(h.state().spec().carriage.pin_motor, block[1]);
    assert_eq!(h.state().spec().carriage.pin_tail, 0.0);
    enter_cover_value(&mut h, "底板 PIN 尾端距", "20");
    enter_cover_value(&mut h, "滑台 PIN 馬達端距", "6");
    enter_cover_value(&mut h, "底板 PIN 孔底間隙", "0.75");
    enter_cover_value(&mut h, "滑台 PIN 孔底間隙", "0.25");
    assert!(h.query_by_label("Ø4，埋入 6，孔深 6.75 mm").is_some());
    assert!(h.query_by_label("Ø4，埋入 6，孔深 6.25 mm").is_some());
    let d = &h.state().model().unwrap().layout.dims;
    assert!(d.rail_pin_offsets.iter().all(|p| (p[0] - 20.0).abs() < 1e-6));
    assert!(d.block_pin_offsets.iter().all(|p| (p[1] - 6.0).abs() < 1e-6));
    click(&mut h, "滑台承靠方式 凸邊");
    assert!(h.query_by_label("滑台 PIN 馬達端距 自動").is_none());
    click(&mut h, "滑台承靠方式 PIN");
    assert_eq!(h.state().spec().carriage.pin_motor, 6.0);
    toggle_cover(&mut h, "底板 PIN 尾端距 自動");
    assert_eq!(h.state().spec().base.pin_tail, 0.0);
}

#[test]
fn rail_shoulder_preview() {
    draw_windows([
        ("window_rail_shoulder", Spec::parse(include_str!("../docs/範例/上下承靠_SBR.json")).unwrap()),
        ("window_block_shoulder", Spec::parse(include_str!("../docs/範例/上下承靠_線性滑軌.json")).unwrap()),
        ("window_cover_mounts", Spec::parse(include_str!("../docs/範例/護罩鎖付_端板與延伸支架.json")).unwrap()),
    ], false);
}

#[test]
fn sbr_guides_and_matching_blocks_can_be_chosen() {
    let mut h = open(small());
    click(&mut h, "SBR 導軌");
    assert_eq!(h.state().spec().guide, Example::PlateSbrScrew.spec().guide);
    for d in [16, 20, 25, 30] {
        if d != 16 {
            h.get_by_role_and_label(Role::ComboBox, "SBR 型號").click();
            h.run_steps(3);
            h.get_by_label(&format!("SBR{d}　Ø{d} mm")).click();
            h.run_steps(3);
            wait(&mut h, App::settled);
        }
        let m = h.state().model().unwrap();
        assert_eq!(m.spec.guide.shaft_diameter, d as f64);
        let rows = h.state().machine().unwrap().rows();
        assert!(rows.iter().any(|r| r.spec.starts_with(&format!("SBR{d} L=")) && r.count == 2));
        assert!(rows.iter().any(|r| r.spec == format!("SBR{d}UU") && r.count == 4));
        assert_eq!(m.calc.deflection, 0.0);
        assert!(m.clashes().is_empty());
    }
    click(&mut h, "線性滑軌");
    assert!(has(&h, "線性滑軌") && !has(&h, "光軸支撐座"));
    click(&mut h, "光軸");
    assert_eq!(h.state().spec().guide.active_mount(), Some(ShaftMount::Ends));
    assert!(has(&h, "直線軸承") && !has(&h, "光軸支撐座"));
    click(&mut h, "SBR 導軌");
    assert_eq!(h.state().spec().guide.shaft_diameter, 30.0);
}

#[test]
fn sbr_preserves_loaded_settings_and_offers_a_plate() {
    let s: AxisSpec = serde_json::from_str(r#"{"guide":{"kind":"shaft","shaft_mount":"supported","shaft_diameter":20}}"#).unwrap();
    let mut h = open(s.clone());
    assert_eq!(*h.state().spec(), s);
    assert!(has(&h, "光軸支撐座"));
    h.get_by_role_and_label(Role::RadioButton, "鋁擠型").click();
    h.run_steps(3);
    wait(&mut h, App::settled);
    assert!(h.state().error().unwrap().contains("SBR"));
    press(&mut h, "改用板材");
    assert_eq!(*h.state().spec(), s);
}

#[test]
fn sbr_only_changes_the_selected_axis() {
    let mut h = open(TableSpec::default());
    click(&mut h, "Y 軸（上）");
    click(&mut h, "SBR 導軌");
    let t = h.state().table_spec();
    assert_eq!(t.x.guide, Guide::default());
    assert_eq!(t.y.guide.active_mount(), Some(ShaftMount::Supported));
    assert!(h.state().machine().unwrap().clashes().is_empty());
    click(&mut h, "三軸平台");
    click(&mut h, "Z 軸");
    click(&mut h, "SBR 導軌");
    let s = h.state().xyz_spec();
    assert_eq!(s.table, XyzSpec::default().table);
    assert_eq!(s.z.guide.active_mount(), Some(ShaftMount::Supported));
    assert!(h.state().machine().unwrap().clashes().is_empty());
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
fn one_piece_motor_mount_replaces_the_plate_and_spacers() {
    let legacy = Spec::parse(r#"{"motor":{"coupling":"direct"},"travel":120}"#).unwrap();
    let mut h = open(legacy);
    assert_eq!(h.state().spec().motor.mount, MotorMount::Spacers);
    assert!(has(&h, "馬達板") && has(&h, "鋁間隔柱"));
    click(&mut h, "一體式馬達座");
    assert!(has(&h, "一體式馬達座") && !has(&h, "馬達板") && !has(&h, "鋁間隔柱"));
    let saved = serde_json::to_string(h.state().spec()).unwrap();
    assert!(saved.contains(r#""mount":"one_piece""#));
    assert_eq!(Spec::parse(&saved).unwrap(), Spec::Axis(h.state().spec().clone()));
    click(&mut h, "皮帶偏置");
    assert!(h.query_by_role_and_label(Role::RadioButton, "一體式馬達座").is_none());
    assert!(!has(&h, "一體式馬達座"));
    click(&mut h, "直結");
    assert!(has(&h, "一體式馬達座"));
    click(&mut h, "皮帶");
    assert!(h.query_by_role_and_label(Role::RadioButton, "一體式馬達座").is_none());
    click(&mut h, "經聯軸器");
    assert!(has(&h, "一體式馬達座") && h.state().model().unwrap().clashes().is_empty());
    click(&mut h, "支柱＋馬達板");
    assert!(has(&h, "馬達板") && has(&h, "鋁間隔柱") && !has(&h, "一體式馬達座"));
}

#[test]
fn one_piece_mount_settings_follow_the_model() {
    let mut h = open(Spec::parse(r#"{"motor":{"mount":"one_piece"},"travel":120}"#).unwrap());
    let original = h.state().model().unwrap().layout.dims.mount_bolt;
    assert!(original > 16.0);
    click(&mut h, "有法蘭");
    let d = &h.state().model().unwrap().layout.dims;
    assert_eq!(d.mount_bolt, 16.0);
    assert!(d.bracket.unwrap().flange);
    for label in ["側壁厚度 自動", "馬達端厚度 自動", "開窗寬度 自動", "開窗高度 自動"] {
        h.get_by_label(label).click();
        h.run_steps(3);
        wait(&mut h, App::settled);
        assert_eq!(h.state().error(), None, "after {label}");
    }
    let b = h.state().spec().motor.bracket;
    assert!(b.wall > 0.0 && b.web > 0.0 && b.window_width > 0.0 && b.window_height > 0.0);
    assert_eq!(h.state().model().unwrap().layout.dims.bracket, Some(b));
    let saved = serde_json::to_string(h.state().spec()).unwrap();
    assert_eq!(Spec::parse(&saved).unwrap(), Spec::Axis(h.state().spec().clone()));
    click(&mut h, "支柱＋馬達板");
    assert!(h.query_by_label("側壁厚度 自動").is_none());
    assert_eq!(h.state().model().unwrap().layout.dims.mount_bolt, original);
    click(&mut h, "一體式馬達座");
    assert_eq!(h.state().model().unwrap().layout.dims.bracket, Some(b));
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
fn ui_fix_tools_open_clear_of_the_preview_and_toggle_closed() {
    use eframe::egui::{Event, Id, Modifiers, PointerButton};
    let spec = AxisSpec { cover: Cover { kind: CoverKind::UShape, scissors: true, ..Default::default() }, ..Default::default() };
    let mut h = Harness::builder().with_size([1000.0, 600.0]).with_theme(eframe::egui::Theme::Light)
        .build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(spec.into()), screenshot: None }));
    wait(&mut h, App::settled);
    let preview = h.get_by_label("3D 預覽").rect().left() - 8.0;
    for (tab, (tool, command)) in [
        ("全行程干涉", "開始全行程檢查"),
        ("零件樹", "顯示全部並清除選取"),
        ("剖面與量測", "清除量測"),
        ("零件庫與成本", "匯入零件庫"),
        ("自動選型", "候選方案另做全行程檢查（較慢）"),
    ].into_iter().enumerate() {
        let pos = h.get_by_label(tool).rect().center();
        h.get_by_label(tool).click();
        h.run_steps(8);
        let rect = h.ctx.memory(|m| m.area_rect(Id::new(("cnc_inspection", tab)))).unwrap();
        assert!(rect.right() <= preview && rect.top() > pos.y && rect.bottom() <= 600.0, "{tool}: {rect:?}, preview {preview}");
        assert!(h.query_by_label(command).is_some(), "{tool}: missing {command}");
        if let Some(dir) = std::env::var_os("CNC_UI_FIX_PICTURES") {
            h.render().unwrap().save(std::path::Path::new(&dir).join(format!("tool_{tab}.png"))).unwrap();
        }
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.step();
        }
        h.run_steps(8);
        assert!(h.query_by_label(command).is_none(), "{tool} should close when clicked again");
    }
}

#[test]
fn v1_inspection_tools_and_revision_history() {
    let mut h = open(small());
    let original = h.state().spec().clone();
    click(&mut h, "梅花");
    let changed = h.state().spec().clone();
    assert_ne!(original, changed);
    for (button, expected) in [("復原", &original), ("重做", &changed)] {
        h.get_by_label(button).click();
        wait(&mut h, App::settled);
        assert_eq!(h.state().spec(), expected);
    }
    for (window, control) in [
        ("零件樹", "顯示全部並清除選取"),
        ("剖面與量測", "清除量測"),
        ("零件庫與成本", "匯入零件庫"),
        ("自動選型", "候選方案另做全行程檢查（較慢）"),
        ("全行程干涉", "開始全行程檢查"),
    ] {
        h.get_by_label(window).click();
        h.run_steps(5);
        assert!(h.query_by_label(control).is_some(), "{window} / {control}");
    }
}

#[test]
fn v1_studio_picture() {
    let Some(dir) = std::env::var_os("CNC_V1_PICTURES") else { return };
    let spec = Spec::parse(include_str!("../docs/範例/加工_清角槽與孔陣.json")).unwrap();
    let mut h = Harness::builder().with_size([1600.0, 1050.0]).with_theme(eframe::egui::Theme::Light)
        .build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(spec.into()), screenshot: None }));
    wait(&mut h, |a| a.machine().is_some_and(|m| m.known_clashes().is_some()));
    h.get_by_label("剖面與量測").click();
    h.run_steps(5);
    h.get_by_label("X 剖面").click();
    h.run_steps(6);
    h.render().unwrap().save(std::path::Path::new(&dir).join("window_v1_section.png")).unwrap();
}

#[test]
fn v1_formal_export_requires_a_current_full_sweep() {
    let mut h = open(small());
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("checked");
    h.get_by_label("正式出圖").click();
    h.run_steps(3);
    h.state_mut().export_to(&out, &[What::Spec]);
    assert!(h.state().status().1 && !out.exists());
    h.run_steps(5);
    h.get_by_label("開始全行程檢查").click();
    let start = Instant::now();
    h.run_steps(3);
    while h.query_by_label("掃描 0 處干涉，0 處間隙提示").is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "sweep did not complete");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.state_mut().export_to(&out, &[What::Spec]);
    wait(&mut h, |app| !app.is_writing());
    assert!(out.join("出圖清單.json").exists(), "{:?}", h.state().status());
    let mut modified = small();
    modified.travel += 100.;
    h.state_mut().set_spec(Spec::Axis(modified));
    wait(&mut h, App::settled);
    h.state_mut().export_to(&out, &[What::Spec]);
    assert!(!h.state().is_writing() && h.state().status().1);
    assert!(!out.join("Rev-001").exists());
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
fn the_cover_windows_can_be_drawn() {
    let cover = AxisSpec { cover: Cover { kind: CoverKind::Roof, ..Cover::default() }, ..AxisSpec::default() };
    let mut economy = manual_cover();
    economy.cover.economy = true;
    let absolute = AxisSpec { travel_mode: TravelMode::Mechanical, travel: 520.0, cover: Cover { kind: CoverKind::Bellows, ..Cover::default() }, ..AxisSpec::default() };
    draw_windows([
        ("window_mechanical", absolute.into()),
        ("window_cover_scissors", scissors_covers().into()),
        ("window_cover_linkage", scissors_covers().into()),
        ("window_cover_section_clearance", section_clearances().into()),
        ("window_cover_bottom", bottom_clearances().into()),
        ("window_cover_clearance", cover_clearances().into()),
        ("window_cover_size", sized_covers().into()),
        ("window_cover_depth", bellows_depth().into()),
        ("window_cover_packed", packed_bellows().into()),
        ("window_cover_bellows", bellows_covers().into()),
        ("window_cover_ridges", roof_ridges().into()),
        ("window_cover_steel", steel_covers().into()),
        ("window_cover_mixed", mixed_covers().into()),
        ("window_cover_single", single_cover().into()),
        ("window_cover_ends", independent_covers().into()),
        ("window_cover_partial", partial_cover().into()),
        ("window_cover_economy", economy.into()),
        ("window_cover_manual", manual_cover().into()),
        ("window_cover", cover.into()),
    ], true);
}

#[test]
fn the_window_can_be_drawn() {
    let mut bracket = Example::PlateSbrScrew.spec();
    bracket.motor.mount = MotorMount::OnePiece;
    bracket.motor.bracket = MotorBracket { flange: true, wall: 6.0, web: 10.0, window_width: 12.0, window_height: 18.0 };
    let mut belt = Example::ExtrusionRailBelt.spec();
    (belt.motor.pulley, belt.motor.coupler.kind) = (PulleyDrive::Coupler, CouplerKind::Jaw);
    let table = |e: TableExample| Spec::from(e.spec());
    let stops = AxisSpec { stops: Stops { kind: StopKind::Urethane, ..Stops::default() }, ..AxisSpec::default() };
    let mut units = AxisSpec::default();
    (units.drive.screw, units.drive.ends, units.motor.model) = (ScrewModel::Sfu1605, ScrewEnds::Units, MotorModel::Mk23h2a8430);
    let mut rack = AxisSpec::default();
    (rack.drive.kind, rack.drive.rack, rack.drive.rack_teeth, rack.motor.model) = (DriveKind::Rack, RackModel::Srfd2, RackTeeth::Helical, MotorModel::Csm22323);
    rack.suit_rack();
    rack.support_rack();
    draw_windows([
        ("window_rack", rack.into()),
        ("window_units", units.into()),
        ("window_stops", stops.into()),
        ("window", AxisSpec::default().into()),
        ("window_single", Example::PlateSingleScrew.spec().into()),
        ("window_split", Example::PlateSplitScrew.spec().into()),
        ("window_sbr", Example::PlateSbrScrew.spec().into()),
        ("window_mount", bracket.into()),
        ("window_belt", belt.into()),
        ("window_table", table(TableExample::CrossOnSide)),
        ("window_h", table(TableExample::HLegsOnSide)),
        ("window_link", table(TableExample::HLongShaft)),
        ("window_long_belt", table(TableExample::HLongBelt)),
        ("window_xyz", XyzExample::XzPortal.spec().into()),
        ("window_xyz_behind", XyzExample::BedFloor.spec().into()),
        ("window_xyz_on_y", XyzExample::GantryScrew.spec().into()),
    ], false);
}

fn draw_windows(all: impl IntoIterator<Item = (&'static str, Spec)>, move_slide: bool) {
    for (name, spec) in all {
        let height = if name.starts_with("window_cover") || name == "window_mechanical" { 1600.0 } else { 1420.0 };
        let mut h = Harness::builder().with_size([1480.0, height]).with_theme(eframe::egui::Theme::Light).build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(spec.into()), screenshot: None }));
        wait(&mut h, |a| a.settled() && (a.error().is_some() || a.machine().is_some_and(|m| m.known_clashes().is_some())));
        assert_eq!(h.state().error(), None, "{name}");
        assert!(h.state().machine().unwrap().clashes().is_empty(), "{name}");
        if name == "window_cover_linkage" {
            toggle_cover(&mut h, "隱藏罩板");
            // The links travel in the horizontal plane, just below each panel.
            h.get_by_role_and_label(Role::Button, "上").click();
            h.run_steps(3);
        }
        if move_slide {
            h.state_mut().set_preview_position([0.65, 0.0, 0.0]);
            h.run_steps(3);
        }
        if let Some(dir) = std::env::var_os("CNC_PICTURES") {
            h.render().unwrap().save(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }
}

#[test]
fn the_weakest_part_is_red_and_another_can_be_chosen() {
    let mut s = small();
    s.cutting = Cutting { x: 100.0, y: 100.0, z: 100.0, ..Cutting::default() };
    let mut h = open(s);
    wait(&mut h, |a| a.machine().is_some_and(|m| m.known_failures().is_some()));
    let m = h.state().machine().unwrap().clone();
    let all = m.failures();
    assert_eq!(h.state().marked(), all[0].items);
    let (n, other) = all.iter().enumerate().find(|(n, w)| (1..6).contains(n) && !w.items.is_empty() && w.items != all[0].items).unwrap();
    assert!(n > 0);
    h.get_by_label(&other.name).click();
    h.run_steps(4);
    assert_eq!(h.state().marked(), other.items);
    h.get_by_label("標紅").click();
    h.run_steps(4);
    assert!(h.state().marked().is_empty());
}

/// The three kinds of screws, and racks with all their teeth, by clicks only.
#[test]
fn screws_and_racks_can_be_chosen() {
    let mut h = open(small());
    for (label, kind, nut) in [("滾珠螺桿", ThreadKind::Ball, "滾珠螺帽"), ("方形螺桿", ThreadKind::Square, "方形螺帽"), ("梯形螺桿", ThreadKind::Trapezoidal, "梯形螺帽")] {
        click(&mut h, label);
        assert!(h.state().spec().drive.screw.kind() == kind && has(&h, nut), "{label}");
    }
    click(&mut h, "齒輪齒條");
    let first = h.state().spec().clone();
    assert!(first.drive.kind == DriveKind::Rack && has(&h, "齒條") && has(&h, "小齒輪"));
    for (label, teeth) in [("斜齒", RackTeeth::Helical), ("人字齒", RackTeeth::Herringbone), ("正常（直齒）", RackTeeth::Straight)] {
        click(&mut h, label);
        assert_eq!(h.state().spec().drive.rack_teeth, teeth);
        let r = h.state().model().unwrap().layout.dims.rack.clone().unwrap();
        assert_eq!((r.tooth, r.helix > 0.0), (teeth, teeth != RackTeeth::Straight));
    }
    click(&mut h, "皮帶");
    click(&mut h, "梯形螺桿");
    assert!(has(&h, "梯形螺帽") && !has(&h, "齒條"));
}

#[test]
fn ui_fix_scroll_to_bom_and_switch_pages_at_desktop_sizes() {
    use eframe::egui::{Event, Modifiers, MouseWheelUnit, TouchPhase, pos2, vec2};

    // A touchpad gesture avoids wheel inertia carrying over to the other panel.
    fn scroll(h: &mut Window, x: f32, y: f32, distance: f32) {
        h.hover_at(pos2(x, y));
        h.step();
        for (phase, dy) in [(TouchPhase::Start, 0.0), (TouchPhase::Move, -distance), (TouchPhase::End, 0.0)] {
            h.event(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, dy), phase, modifiers: Modifiers::NONE });
            h.step();
        }
        h.run_steps(2);
    }

    for [w, height] in [[1024.0, 650.0], [1480.0, 920.0]] {
        let spec = Spec::parse(include_str!("../docs/範例/加工_清角槽與孔陣.json")).unwrap();
        let mut h = Harness::builder().with_size([w, height]).with_theme(eframe::egui::Theme::Light)
            .build_eframe(move |cc| App::new(&cc.egui_ctx, Options { spec: Some(spec.into()), screenshot: None }));
        wait(&mut h, |a| a.machine().is_some_and(|m| m.known_clashes().is_some()));
        let picture = |h: &mut Window, name: &str| {
            if let Some(dir) = std::env::var_os("CNC_UI_FIX_PICTURES") {
                let file = std::path::Path::new(&dir).join(format!("ui_{w}x{height}_{name}.png"));
                h.render().unwrap().save(file).unwrap();
            }
        };
        let top = h.get_by_label("建議負載").rect().top();
        let editor_top = h.get_by_role_and_label(Role::RadioButton, "可用行程").rect().top();
        let bom_visible = |h: &Window| {
            h.query_by_label("零件表").is_some_and(|node| {
                let r = node.rect();
                r.left() > w * 0.5 && r.right() <= w && r.top() >= top - 1.0 && r.bottom() < height - 95.0
            })
        };
        picture(&mut h, "top");
        assert!(!bom_visible(&h), "fixture must initially put the parts list below the fold");
        for _ in 0..16 {
            scroll(&mut h, w - 105.0, height * 0.5, 120.0);
            if bom_visible(&h) {
                break;
            }
        }
        assert!(bom_visible(&h), "{w}×{height}: scrolling results must reveal the parts list and room for its rows");
        picture(&mut h, "bom");
        scroll(&mut h, 150.0, height * 0.5, 400.0);
        assert!(h.query_by_role_and_label(Role::RadioButton, "可用行程").is_none_or(|n| n.rect().top() < editor_top - 100.0));
        click(&mut h, "雙軸平台");
        assert!((h.get_by_label("平台型式").rect().top() - editor_top).abs() < 15.0, "{w}: editor should start at the top");
        assert!((h.get_by_label("建議負載").rect().top() - top).abs() < 15.0, "{w}: results should start at the top");
        picture(&mut h, "table");
    }
}
