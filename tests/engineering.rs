//! Hand checks for guide reactions, accuracy, cover resistance and capacity flags.
use cnc_gen::calc::{G, SHOCK};
use cnc_gen::engineering::{self, Accuracy};
use cnc_gen::machine::Machine;
use cnc_gen::model::Model;
use cnc_gen::params::{AxisSpec, CoverKind, CoverSides, DriveKind, Example, Side};

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-8 * b.abs().max(1.0), "{a} ≠ {b}");
}

#[test]
fn engineering_zero_capacity_distinguishes_empty_failure() {
    let s: AxisSpec = serde_json::from_str(
        r#"{
        "travel":1500,
        "guide":{"kind":"shaft","shaft_mount":"ends","shaft_diameter":12},
        "load":{"mass":0}
    }"#,
    )
    .unwrap();
    let m = Machine::build(&s.into(), 0.1).unwrap();
    let c = &m.capacity()[0];
    assert!(c.no_load_failed && !c.ok() && !c.easy() && c.advised.is_none());
    assert!(c.limit.contains("光軸下垂"));
    assert_eq!(c.texts()[0], "空載不合格");
    let report = cnc_gen::agent::report(&m);
    assert_eq!(report["recommended_load"][0]["ok"], false);
    assert_eq!(report["recommended_load"][0]["no_load_failed"], true);
    let mut s = AxisSpec::default();
    s.load.mass = 0.0;
    let ok = Machine::build(&s.into(), 0.1).unwrap();
    assert!(ok.capacity()[0].ok() && !ok.capacity()[0].no_load_failed);
}

#[test]
fn engineering_single_rail_moment_tracks_real_offset_and_rating() {
    for example in [Example::PlateSingleScrew, Example::PlateSplitScrew] {
        let mut s = example.spec();
        let mut roll = Vec::new();
        for side in [Side::Left, Side::Right] {
            s.motor.side = side;
            s.load.engineering.roll_limit_nm = 0.0;
            let m = Model::build(&s, 0.1).unwrap();
            let d = &m.layout.dims;
            let r = &m.calc.engineering;
            let offset = if side == Side::Left { d.screw_y + d.spacing } else { d.screw_y - d.spacing };
            let want = G * m.calc.moving_mass * offset.abs() * 0.001;
            assert!(want > 0.0);
            near(r.moment_nm[0], want);
            near(r.roll_per_block_nm.unwrap(), want * SHOCK / s.block_count() as f64);
            near(r.blocks[0].y_mm, offset);
            assert_eq!(r.roll_ok, None);
            roll.push(want);
            s.load.engineering.roll_limit_nm = r.roll_per_block_nm.unwrap() * 0.99;
            let low = Model::build(&s, 0.1).unwrap();
            assert_eq!(low.calc.engineering.roll_ok, Some(false));
            assert!(cnc_gen::book::checks(&low).iter().any(|k| k.name.contains("滾轉力矩") && !k.ok));
            s.load.engineering.roll_limit_nm *= 1.1;
            assert_eq!(Model::build(&s, 0.1).unwrap().calc.engineering.roll_ok, Some(true));
        }
        near(roll[0], roll[1]);
    }
}

#[test]
fn engineering_off_center_load_and_three_axis_cut() {
    let mut s = AxisSpec::default();
    s.load.mass = 3.0;
    s.load.engineering.center_mm = [20.0, 0.0, 0.0];
    let m = Model::build(&s, 0.1).unwrap();
    let r = &m.calc.engineering;
    let d = &m.layout.dims;
    near(r.moment_nm[1], 20.0 * G * s.load.mass * 0.001);
    near(r.moment_nm[0], 0.0);
    let total = m.calc.moving_mass * G;
    for b in &r.blocks {
        let adjustment = b.x_mm.signum() * 20.0 * G * s.load.mass / d.block_shift;
        near(b.equivalent_n, SHOCK * (total + adjustment) / 4.0);
    }
    s.load.engineering.center_mm = [0.0, 0.0, 0.0];
    s.load.engineering.point_xy_mm = [12.0, 7.0];
    (s.cutting.x, s.cutting.y, s.cutting.z, s.cutting.height) = (15.0, 11.0, 2.0, 12.0);
    s.load.force = 10.0;
    let cut = Model::build(&s, 0.1).unwrap();
    let r = &cut.calc.engineering;
    near(cut.calc.force - m.calc.force, 15.0);
    let h = 0.5 * d.carriage_z + d.carriage[2] + 12.0;
    near(r.moment_nm[0], 0.001 * (h * 11.0 + 7.0 * 2.0));
    near(r.moment_nm[1], 0.001 * (h * 15.0 + 12.0 * 2.0));
    near(r.moment_nm[2], 0.001 * (12.0 * 11.0 + 7.0 * 15.0));
    near(cut.calc.block_load, r.blocks.iter().map(|b| b.equivalent_n).fold(0.0, f64::max));
}

#[test]
fn engineering_cover_drag_only_counts_installed_ends() {
    let mut s = AxisSpec::default();
    s.travel = 120.0;
    for (kind, sides, force) in [
        (CoverKind::None, CoverSides::Both, 0.0),
        (CoverKind::Bellows, CoverSides::Tail, 3.0),
        (CoverKind::Bellows, CoverSides::Motor, 5.0),
        (CoverKind::Bellows, CoverSides::Both, 8.0),
    ] {
        (s.cover.kind, s.cover.sides) = (kind, sides);
        s.load.engineering.cover_drag_n = [0.0; 2];
        let initial = Model::build(&s, 0.1).unwrap();
        s.load.engineering.cover_drag_n = [3.0, 5.0];
        let m = Model::build(&s, 0.1).unwrap();
        near(m.calc.force_cover, force);
        near(m.calc.force, initial.calc.force + force);
        near(m.calc.thrust_free, (initial.calc.thrust_free - force).max(0.0));
        near(m.calc.torque - initial.calc.torque, force * 0.001 * m.calc.per_turn / (std::f64::consts::TAU * m.calc.efficiency));
    }
}

#[test]
fn engineering_accuracy_uses_series_compliance_and_measured_data() {
    let mut s = AxisSpec::default();
    s.travel = 300.0;
    assert!(Model::build(&s, 0.1).unwrap().calc.engineering.position_error_mm.is_none());
    let a = Accuracy {
        lead_um_per_300: 10.0,
        backlash_um: 3.0,
        repeatability_um: 1.5,
        temperature_delta_k: -4.0,
        expansion_ppm_k: 10.0,
        nut_n_per_um: 20.0,
        bearing_n_per_um: 50.0,
        joint_n_per_um: 100.0,
        limit_mm: 0.01,
        ..Accuracy::default()
    };
    s.load.engineering.accuracy = Some(a);
    let m = Model::build(&s, 0.1).unwrap();
    let result = &m.calc.engineering;
    let compliance = m.calc.screw_stiffness.recip() + 0.05 + 0.02 + 0.01;
    near(result.stiffness_n_per_um.unwrap(), compliance.recip());
    near(result.lead_um.unwrap(), 10.0);
    near(result.thermal_um.unwrap(), 12.0);
    near(result.position_error_mm.unwrap(), (26.5 + m.calc.force * compliance) * 0.001);
    assert_eq!(result.position_ok, Some(false));
    assert!(cnc_gen::book::checks(&m).iter().any(|k| !k.ok && k.name.contains("定位誤差")));
    assert!(engineering::report(&m)["position_error_mm"].is_number());
    assert_eq!(s, serde_json::from_str::<AxisSpec>(&serde_json::to_string(&s).unwrap()).unwrap());
    s.drive.kind = DriveKind::Belt;
    assert!(s.check().unwrap_err().contains("drive_n_per_um"));
    s.load.engineering.accuracy = Some(Accuracy { drive_n_per_um: 15.0, limit_mm: 5.0, ..a });
    let belt = Model::build(&s, 0.1).unwrap();
    near(belt.calc.engineering.stiffness_n_per_um.unwrap(), (1.0_f64 / 15.0 + 0.02 + 0.01).recip());
    assert_eq!(belt.calc.engineering.position_ok, Some(true));
    s.load.engineering.cover_drag_n = [0.0, -1.0];
    assert!(s.check().unwrap_err().contains("cover_drag_n"));
}

#[test]
fn engineering_examples_round_trip() {
    for text in [include_str!("../docs/範例/工程_重心與單軌滾轉.json"), include_str!("../docs/範例/工程_切削力護罩阻力與定位精度.json")]
    {
        let s: AxisSpec = serde_json::from_str(text).unwrap();
        let m = Model::build(&s, 0.1).unwrap();
        assert!(m.clashes().is_empty());
        assert!(m.calc.engineering.checks().iter().all(|c| c.ok));
        assert_eq!(s, serde_json::from_str::<AxisSpec>(&serde_json::to_string(&s).unwrap()).unwrap());
    }
}
