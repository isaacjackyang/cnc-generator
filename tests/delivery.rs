use cnc_gen::{
    agent, delivery,
    export::{What, export},
    machine::{Machine, Spec},
    params::Example,
    shop::Library,
    sweep,
};
use std::{fs, path::Path};
fn model() -> Machine {
    let mut s = Example::PlateRailScrew.spec();
    s.travel = 120.;
    Machine::build(&Spec::Axis(s), 0.1).unwrap()
}

#[test]
fn repeated_export_does_not_mix_manufacturing_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("project");
    let m = model();
    let files = export(&m, &dir, &[What::Parts, What::Spec]).unwrap();
    let untouched = dir.join("加工件/手繪補充.dxf");
    fs::write(&untouched, b"extra drawing").unwrap();
    assert!(files.iter().all(|f| f.starts_with(&dir) && f.is_file()));
    let next = export(&m, &dir, &[What::Parts, What::Spec]).unwrap();
    let revision = dir.join("Rev-001");
    assert!(next.iter().all(|f| f.starts_with(&revision) && f.is_file()));
    assert!(!revision.join("加工件/手繪補充.dxf").exists());
    assert_eq!(fs::read(&untouched).unwrap(), b"extra drawing");
    assert_eq!(agent::read_spec(&revision.join("linear_axis.json")).unwrap(), m.spec());
}

#[test]
fn strict_review_requires_overrun_and_a_clear_model() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("final");
    let m = model();
    let config = sweep::Config { include_overrun: false, ..Default::default() };
    let report = sweep::scan(&m, config, |_| true).unwrap();
    assert!(delivery::publish(&m, &out, &[What::Spec], Some(&report)).is_err());
    assert!(!out.exists());
    let report = sweep::scan(&m, Default::default(), |_| true).unwrap();
    let written = delivery::publish(&m, &out, &[What::Spec], Some(&report)).unwrap();
    let path = written.iter().find(|p| p.ends_with("出圖清單.json")).unwrap();
    let info: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(info["review"], "checked");
    assert!(info["sweep"]["poses"].as_u64().unwrap() > 0);
    let mut edited = Example::PlateRailScrew.spec();
    edited.travel = 135.;
    let other = Machine::build(&Spec::Axis(edited), 0.1).unwrap();
    assert!(delivery::publish(&other, &out, &[What::Spec], Some(&report)).is_err());
    let mut stale = report;
    stale.config.step_mm = 0.5;
    assert!(delivery::publish(&m, &out, &[What::Spec], Some(&stale)).is_err());
    assert!(!out.join("Rev-001").exists());
}

#[test]
fn price_override_round_trip_and_csv_formula_guard() {
    let m = model();
    let mut lib = Library::default();
    lib.add_bom(&m);
    let before = lib.estimate(&m);
    let n = before.lines[0].count;
    lib.items[0].unit_twd = Some(42.);
    lib.items[0].vendor = "=2+2".into();
    lib.items[0].sku = "bolt, \"sample\"".into();
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("shop.json");
    lib.save(&p).unwrap();
    let lib = Library::load(&p).unwrap();
    let after = lib.estimate(&m);
    assert_eq!(before.estimated_lines, after.estimated_lines + 1);
    assert!((before.total_twd - before.lines[0].subtotal_twd + 42. * n as f64 - after.total_twd).abs() < 1e-5);
    let csv = tmp.path().join("cost.csv");
    lib.quote(&m, &csv).unwrap();
    let text = fs::read_to_string(csv).unwrap();
    assert!(text.contains("'=2+2") && text.contains("\"bolt, \"\"sample\"\"\""));
}

#[test]
fn inventor_kit_preserves_assembly_instances_and_physical_units() {
    let m = model();
    let tmp = tempfile::tempdir().unwrap();
    let files = export(&m, &tmp.path().join("kit"), &[What::Inventor]).unwrap();
    let file = files.iter().find(|f| f.ends_with(Path::new("assembly.json"))).unwrap();
    let r: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(r["instances"], m.items().len());
    assert_eq!(r["units"], "mm");
    let parts = r["parts"].as_array().unwrap();
    let n: usize = parts.iter().map(|p| p["poses"].as_array().unwrap().len()).sum();
    assert_eq!(n, m.items().len());
    for part in parts {
        assert!(file.with_file_name(format!("{}.stp", part["id"].as_str().unwrap())).is_file());
    }
}
