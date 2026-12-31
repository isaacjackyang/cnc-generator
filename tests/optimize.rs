use cnc_gen::engineering::Accuracy;
use cnc_gen::machine::Spec;
use cnc_gen::optimize::{MAX_TRIALS, Options, Report, search};
use cnc_gen::params::{AxisSpec, Example, TableSpec, XyzSpec};
use cnc_gen::shop::Library;

fn one() -> Options {
    Options { max_trials: 1, ..Options::default() }
}

fn run(s: &Spec, o: Options) -> Report {
    search(s, 0, &o, &Library::default(), |i, n| i <= n).unwrap()
}

#[test]
fn optimize_baseline_and_rankings() {
    let a = AxisSpec::default();
    let s = Spec::Axis(a.clone());
    let result = run(&s, Options { max_trials: 5, ..one() });
    assert_eq!(result.tried, 5);
    assert!(result.feasible > 0, "{:?}", result.rejected);
    assert_eq!(result.winners.len(), 6);
    let goals: Vec<_> = result.winners.iter().map(|w| w.goal.as_str()).collect();
    assert_eq!(goals, ["最低成本", "最輕", "最小體積", "最高剛性", "最長壽命", "平衡"]);
    let all = &result.winners;
    for w in all {
        assert!(w.cost_twd >= all[0].cost_twd && w.mass_kg >= all[1].mass_kg && w.volume_l >= all[2].volume_l);
        assert!(w.stiffness_n_per_um <= all[3].stiffness_n_per_um && w.life_km <= all[4].life_km);
        assert!(w.cost_twd > 0.0 && w.mass_kg > 0.0 && w.volume_l > 0.0);
        assert!(w.width_mm > 0.0 && w.position_error_mm.is_none());
        let Spec::Axis(b) = &w.spec else { panic!() };
        assert_eq!((b.travel_mode, b.travel, b.margin), (a.travel_mode, a.travel, a.margin));
        assert_eq!(b.load, a.load);
        assert_eq!(b.cover, a.cover);
        assert_eq!(b.limits, a.limits);
        assert_eq!(b.machining, a.machining);
        assert_eq!(b.base.width, a.base.width);
    }
    assert_eq!(s, Spec::Axis(a));
    let data = serde_json::to_value(&result).unwrap();
    assert!(data["winners"][0]["spec"]["travel"].is_number());
}

#[test]
fn optimize_limits_and_missing_data_are_not_waived() {
    let mut a = AxisSpec::default();
    for (option, reason) in [
        (Options { budget_twd: 1.0, ..one() }, "預算"),
        (Options { max_width_mm: 1.0, ..one() }, "外寬"),
        (Options { position_limit_mm: 1.0, ..one() }, "定位"),
    ] {
        let r = run(&a.clone().into(), option);
        assert!(r.feasible == 0 && r.winners.is_empty() && r.rejected.join("").contains(reason), "{:?}", r.rejected);
    }
    a.load.engineering.accuracy = Some(Accuracy::default());
    let limit = Options { position_limit_mm: 1.0, ..one() };
    assert_eq!(run(&a.clone().into(), limit.clone()).feasible, 0);
    a.load.engineering.accuracy.as_mut().unwrap().lead_um_per_300 = 10.0;
    let r = run(&a.clone().into(), limit);
    assert_eq!(r.feasible, 1, "{:?}", r.rejected);
    assert_eq!(r.winners[0].spec, Spec::Axis(a.clone()));
    assert!(r.winners[0].position_error_mm.unwrap() > 0.001);
    let tight = Options { position_limit_mm: 0.001, ..one() };
    assert_eq!(run(&a.into(), tight).feasible, 0);
    let mut single = Example::PlateSingleScrew.spec();
    for limit in [0.0, 1e-4] {
        single.load.engineering.roll_limit_nm = limit;
        let r = run(&single.clone().into(), one());
        assert!(r.feasible == 0 && r.rejected.join("").contains("滾轉"), "{:?}", r.rejected);
    }
}

#[test]
fn optimize_bounds_cancel_and_axis_selection() {
    let defaults: Options = serde_json::from_str("{}").unwrap();
    assert_eq!(defaults.max_trials, 12);
    let db = Library::default();
    let a = Spec::Axis(AxisSpec::default());
    for max_trials in [0, MAX_TRIALS + 1] {
        assert!(Options { max_trials, ..one() }.check().is_err());
    }
    assert!(Options { budget_twd: f64::NAN, ..one() }.check().is_err());
    assert!(search(&a, 1, &defaults, &db, |_, _| true).is_err());
    for (s, k) in [(a, 0), (TableSpec::default().into(), 1), (XyzSpec::default().into(), 3)] {
        assert_eq!(search(&s, k, &defaults, &db, |_, _| false).unwrap_err(), "選型已取消");
        assert!(search(&s, 2, &defaults, &db, |_, _| true).is_err());
    }
}
