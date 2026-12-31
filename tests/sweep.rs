//! Synthetic fixtures use the same solid mesher and placements as the generator.
use cnc_gen::asm::{Item, Material, Motion, Of, Part, Source};
use cnc_gen::clash::clashes;
use cnc_gen::geom::Placement;
use cnc_gen::machine::{Machine, Spec};
use cnc_gen::mesh::mesh_solid;
use cnc_gen::params::{Example, XyzExample};
use cnc_gen::solids::{Path, plate};
use cnc_gen::sweep::{Config, scan, scan_parts};
use std::sync::Mutex;

#[test]
fn extended_portal_clears_the_z_plate_through_the_actual_overrun() {
    let requested = XyzExample::XzPortalFlat.spec();
    let m = Machine::build(&Spec::from(requested.clone()), 0.05).unwrap();
    let xyz = m.xyz().unwrap();
    let x = &xyz.nth(0).unwrap().spec;
    assert!(x.overrun() > requested.table.x.overrun());
    assert_eq!(x.usable_travel(), requested.table.x.usable_travel());
    assert!(xyz.dims.riser > 0.0);
    assert!(m.clashes().is_empty());
    let report = scan(&m, Config::default(), |_| true).unwrap();
    assert!((report.ends[0] - (0.5 * x.usable_travel() + x.overrun() - 0.2)).abs() < 1e-8);
    assert!(report.ok(), "{:?}", report.hits);
}

fn block(name: &str, w: f64, h: f64, t: f64) -> Part {
    let mut solid = plate(&Path::rounded(w, h, 0.0), &[], [-t / 2.0, t / 2.0], 0.01).unwrap();
    let mesh = mesh_solid(&mut solid).unwrap();
    Part {
        name: name.into(),
        spec: String::new(),
        source: Source::Made,
        material: Material::Steel,
        color: [0.5; 3],
        solid,
        mesh,
        slim: None,
        body: None,
        weight: 0.0,
    }
}

fn item(part: usize, x: f64, y: f64, z: f64, motion: Motion) -> Item {
    Item::new(part, Placement::upright(x, y, z, 0.0), motion)
}

#[test]
fn transient_clash_is_found_even_between_coarse_steps_in_both_directions() {
    let parts = [block("滑台", 0.5, 3.0, 2.0), block("凸耳", 0.5, 1.5, 1.0)];
    let ends = [200.0, 0.0, 0.0];
    for x in [-19.73, 19.73] {
        let items = [item(0, 0.0, 0.0, 0.0, Motion::Slide), item(1, x, 0.0, 0.0, Motion::Fixed)];
        assert!(clashes(&parts, &items, ends).is_empty());
        let cfg = Config { step_mm: 100.0, ..Config::default() };
        for pair in [items.clone(), [items[1].clone(), items[0].clone()]] {
            let r = scan_parts(&parts, &pair, ends, cfg, |_| true).unwrap();
            assert_eq!((r.clashes(), r.poses, r.pairs), (1, 1, 1));
            assert!(!r.ok());
            let h = &r.hits[0];
            assert_eq!(h.items, [0, 1]);
            assert!((h.pos[0] - x).abs() < 1e-8 && (h.at[0] - x).abs() < 1e-8);
            assert!(h.gap_mm.is_none());
            assert_eq!(serde_json::to_value(&r).unwrap()["hits"][0]["items"], serde_json::json!([0, 1]));
        }
    }
}

#[test]
fn thin_penetration_is_distinct_from_a_joint_face_and_a_positive_clearance() {
    let parts = [block("板", 2.0, 2.0, 2.0)];
    let test = |distance: f64, cfg: Config| {
        let items = [item(0, 0.0, 0.0, 0.0, Motion::Slide), item(0, 7.5, distance, 0.0, Motion::Fixed)];
        scan_parts(&parts, &items, [20.0, 0.0, 0.0], cfg, |_| true).unwrap()
    };
    let fine = Config { tolerance_mm: 0.005, clearance_mm: 0.4, ..Config::default() };
    assert_eq!(test(1.95, Config::default()).clashes(), 0);
    assert_eq!(test(1.95, fine).clashes(), 1);
    assert!(test(2.0, fine).hits.is_empty());
    assert!(test(2.5, fine).hits.is_empty());
    let report = test(2.25, fine);
    assert!(report.ok());
    let warning = &report.hits[0];
    assert!((warning.gap_mm.unwrap() - 0.25).abs() < 1e-7);
    assert!((warning.at[1] - 1.125).abs() < 1e-7);
    assert!((warning.pos[0] - 7.5).abs() <= 2.0 + 1e-7);
}

#[test]
fn clearance_is_euclidean_and_never_uses_just_the_largest_axial_separation() {
    let parts = [block("方塊", 2.0, 2.0, 2.0)];
    let items = [item(0, 0.0, 0.0, 0.0, Motion::Fixed), item(0, 2.3, 2.4, 0.0, Motion::Fixed)];
    let at = |clearance_mm| scan_parts(&parts, &items, [0.0; 3], Config { clearance_mm, ..Config::default() }, |_| true).unwrap();
    assert!(at(0.45).hits.is_empty());
    assert!((at(0.55).hits[0].gap_mm.unwrap() - 0.5).abs() < 1e-7);
}

#[test]
fn mixed_axes_scan_combinations_and_distinguish_multiple_occurrences() {
    let parts = [block("同一個料號", 2.0, 2.0, 2.0)];
    let mut slide = item(0, 0.0, 0.0, 0.0, Motion::Slide);
    slide.of = Of::ZOnY;
    let items = [slide, item(0, 9.3, -13.1, 7.2, Motion::Fixed), item(0, -18.7, 4.7, -5.7, Motion::Fixed)];
    let ends = [1000.0, 1000.0, 1000.0];
    assert!(clashes(&parts, &items, ends).is_empty());
    let r = scan_parts(&parts, &items, ends, Config::default(), |_| true).unwrap();
    assert_eq!(r.clashes(), 2);
    assert!(r.poses < 100, "must clip the 3-D search to possible overlaps");
    for (i, h) in r.hits.iter().enumerate() {
        assert_eq!(h.items, [0, i + 1]);
        let p = &items[i + 1].place;
        for (k, target) in [p.x, p.y, p.z].into_iter().enumerate() {
            assert!((target - h.pos[k]).abs() < 2.0 && (target - h.at[k]).abs() < 1.0);
        }
    }
}

#[test]
fn common_motion_cancels_and_section_fractions_are_applied() {
    let parts = [block("罩板", 1.0, 1.0, 1.0)];
    let items = [
        item(0, 0.0, 0.0, 0.0, Motion::Section(0.75)),
        item(0, 10.0, 0.0, 0.0, Motion::Section(0.25)),
        item(0, 50.0, 0.0, 0.0, Motion::Section(0.75)),
    ];
    let r = scan_parts(&parts, &items, [30.0, 0.0, 0.0], Config::default(), |_| true).unwrap();
    assert_eq!(r.pairs, 1);
    let h = &r.hits[0];
    assert!((h.pos[0] - 20.0).abs() < 1e-8);
    assert!((h.at[0] - 15.0).abs() < 1e-8);
}

#[test]
fn a_revolving_bar_cannot_hide_between_whole_revolutions() {
    let parts = [block("轉臂", 20.0, 0.8, 1.0), block("固定塊", 1.0, 1.0, 1.0)];
    let items = [item(0, 0.0, 0.0, 0.0, Motion::Spin(std::f64::consts::TAU)), item(1, 0.0, 8.0, 0.0, Motion::Fixed)];
    let ends = [300.0, 0.0, 0.0];
    assert!(clashes(&parts, &items, ends).is_empty());
    let r = scan_parts(&parts, &items, ends, Config::default(), |_| true).unwrap();
    assert!(r.poses <= 34, "one complete relative revolution suffices");
    assert_eq!(r.clashes(), 1);
    assert!((r.hits[0].pos[0].abs() - 0.25).abs() < 0.04);
}

#[test]
fn cancellation_limits_and_invalid_numbers_do_not_look_like_passes() {
    let parts = [block("板", 4.0, 4.0, 4.0)];
    let mut items = [item(0, 0.0, 0.0, 0.0, Motion::Fixed), item(0, 0.0, 0.0, 0.0, Motion::Slide)];
    items[1].of = Of::ZOnY;
    let ends = [30.0; 3];
    let updates = Mutex::new(Vec::new());
    let cancelled = scan_parts(&parts, &items, ends, Config::default(), |p| {
        updates.lock().unwrap().push(p);
        p < 0.05
    });
    assert!(cancelled.unwrap_err().contains("取消"));
    let updates = updates.into_inner().unwrap();
    assert!(updates.windows(2).all(|w| w[0] <= w[1]));
    assert!(updates.last().unwrap() < &1.0);
    for step_mm in [0.0, -2.0, f64::NAN, f64::INFINITY] {
        let cfg = Config { step_mm, ..Config::default() };
        assert!(scan_parts(&parts, &items, ends, cfg, |_| true).is_err());
    }
    assert!(Config { tolerance_mm: 0.0, ..Config::default() }.check().is_err());
    assert!(Config { clearance_mm: -1.0, ..Config::default() }.check().is_err());
    let big = [block("板", 300.0, 300.0, 300.0)];
    let cfg = Config { step_mm: 0.01, ..Config::default() };
    assert!(scan_parts(&big, &items, ends, cfg, |_| true).unwrap_err().contains("上限"));
}

#[test]
fn machine_scan_agrees_with_the_selected_usable_or_overrun_limits() {
    let mut spec = Example::PlateRailScrew.spec();
    spec.travel = 120.0;
    let axis = Machine::build(&Spec::Axis(spec.clone()), 0.05).unwrap();
    for include_overrun in [false, true] {
        let progress = Mutex::new(Vec::new());
        let cfg = Config { include_overrun, ..Config::default() };
        let r = scan(&axis, cfg, |p| {
            progress.lock().unwrap().push(p);
            true
        })
        .unwrap();
        let updates = progress.into_inner().unwrap();
        assert!(updates.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(updates.first(), Some(&0.0));
        assert_eq!(updates.last(), Some(&1.0));
        let end = 60.0 + if include_overrun { spec.overrun() - 0.2 } else { 0.0 };
        assert_eq!(r.ends, [end, 0.0, 0.0]);
        assert!(r.ok(), "{:?}", r.hits);
    }
}
