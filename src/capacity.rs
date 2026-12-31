//! How much the machine may carry: the largest load with which every check that depends on the load still passes. The parts stay as they are;
//! only the calculation is done again.

use crate::book::Check;
use crate::calc::{BENDING, G, INERTIA_RATIO, holding};
use crate::geom::plain;
use crate::machine::Machine;
use crate::model::Model;
use crate::office::{Block, Tone};
use crate::params::*;
use crate::table::Table;
use crate::xyz::Xyz;

/// No load beyond this is looked at [kg].
pub const MOST: f64 = 2000.0;

/// Largest load at one place, with the other loads as they are.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Capacity {
    /// Where the load is, and what it is.
    pub name: &'static str,
    pub hint: &'static str,
    /// What was asked for [kg]; none for a direction in which the axis is not used.
    pub now: Option<f64>,
    /// Recommended load [kg], rounded down: all checks pass, and the load of a stepper has not more than ten times the inertia of its rotor.
    /// None: it has more even without a load, so that only `most` can be given.
    pub advised: Option<f64>,
    /// Largest load [kg], rounded down. Even a passing load can round to zero.
    pub most: f64,
    /// A load-dependent check failed already at zero. There is no usable limit.
    pub no_load_failed: bool,
    /// The check that fails first with more load, or that fails already.
    pub limit: String,
    /// What has to be there besides.
    pub note: String,
}

impl Capacity {
    pub fn ok(&self) -> bool {
        !self.no_load_failed && self.now.is_none_or(|v| v <= self.most + 1e-9)
    }
    /// Not more than recommended.
    pub fn easy(&self) -> bool {
        self.ok() && self.advised.is_some_and(|a| self.now.is_none_or(|v| v <= a + 1e-9))
    }
    /// Recommended and largest load as text.
    pub fn texts(&self) -> [String; 2] {
        if self.no_load_failed { return ["空載不合格".into(), "—".into()]; }
        let text = |v: f64| if v >= MOST { format!("> {MOST:.0} kg") } else { format!("{} kg", plain(v, 2)) };
        [self.advised.map_or("—".into(), text), text(self.most)]
    }
}

/// A round number that is not larger.
fn round_down(v: f64) -> f64 {
    let step = match v {
        v if v < 2.0 => 0.05,
        v if v < 10.0 => 0.1,
        v if v < 50.0 => 0.5,
        v if v < 200.0 => 1.0,
        _ => 10.0,
    };
    (v / step + 1e-6).floor() * step
}

/// `at`: all checks with this load [kg].
fn largest(at: &dyn Fn(f64) -> Vec<Check>) -> (Option<f64>, String) {
    let empty = at(0.0);
    let heavy = at(MOST);
    // what is wrong for another reason says nothing about the load
    let known = |c: &Check| empty.iter().any(|e| e.name == c.name && !e.ok && heavy.iter().any(|h| h.name == c.name && (h.margin - e.margin).abs() <= 1e-9 * e.margin.abs()));
    let bad = |v: f64| at(v).into_iter().filter(|c| !c.ok && !known(c)).min_by(|a, b| a.margin.total_cmp(&b.margin));
    if let Some(c) = bad(0.0) {
        return (None, format!("{}（空載就不通過：{}，容許 {}）", c.name, c.value, c.limit));
    }
    // upwards until something fails, then between both
    let (mut good, mut fails) = (0.0, None);
    let mut v = 0.5;
    while fails.is_none() && good < MOST {
        match bad(v) {
            Some(c) => fails = Some((v, c)),
            None => good = v,
        }
        v = (v * 2.0).min(MOST);
    }
    let Some((mut high, mut first)) = fails else { return (Some(MOST), String::new()) };
    while high - good > 0.002 * high.max(1.0) {
        let mid = 0.5 * (good + high);
        match bad(mid) {
            Some(c) => (high, first) = (mid, c),
            None => good = mid,
        }
    }
    (Some(round_down(good)), first.name)
}

/// `at`: all checks and how many times the inertia of its rotor each stepper moves.
fn one(name: &'static str, hint: &'static str, now: Option<f64>, at: &dyn Fn(f64) -> (Vec<Check>, f64)) -> Capacity {
    let (most, limit) = largest(&|v| at(v).0);
    let Some(most) = most else {
        return Capacity { name, hint, now, advised: None, most: 0.0, no_load_failed: true, limit, note: String::new() };
    };
    let ratio = |v: f64| at(v).1;
    let mut note = String::new();
    let advised = if most == 0.0 || ratio(most) <= INERTIA_RATIO {
        Some(most)
    } else if ratio(0.0) > INERTIA_RATIO {
        note = format!("步進馬達空載時的負載慣量比就有 {} 倍（建議 {INERTIA_RATIO} 倍以內），容易失步；上限要實測，或換大一點的馬達、加減速比", plain(ratio(0.0), 1));
        None
    } else {
        note = format!("超過建議值時步進馬達的負載慣量比大於 {INERTIA_RATIO} 倍，容易失步");
        let (mut good, mut high) = (0.0, most);
        while high - good > 0.002 * high.max(1.0) {
            let mid = 0.5 * (good + high);
            *(if ratio(mid) <= INERTIA_RATIO { &mut good } else { &mut high }) = mid;
        }
        Some(round_down(good))
    };
    Capacity { name, hint, now, advised, most, no_load_failed: false, limit, note }
}

fn join(notes: [&str; 2]) -> String {
    notes.into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join("；")
}

/// The largest inertia ratio of all steppers. For servos it is one of the checks.
fn steppers(axes: &[(&str, &Model)]) -> f64 {
    axes.iter().filter(|a| a.1.layout.motor.stepper()).map(|a| a.1.calc.inertia_ratio()).fold(0.0, f64::max)
}

/// A single axis that lies flat, on something even or held only at both ends, and the same one upright.
pub(crate) fn of_axis(m: &Model) -> Vec<Capacity> {
    let mut all: Vec<Capacity> = [(Mounting::Horizontal, "水平安裝", "滑台朝上，底座整支貼平鎖在機台上"), (Mounting::Vertical, "垂直安裝", "滑台上下移動，像 Z 軸")]
        .into_iter()
        .map(|(mounting, name, hint)| {
            let used = m.spec.load.mounting == mounting;
            let mut c = one(name, hint, used.then_some(m.spec.load.mass), &|v| {
                let mut s = m.spec.clone();
                (s.load.mounting, s.load.mass) = (mounting, v);
                let m = m.loaded(s);
                (crate::book::checks(&m), steppers(&[("", &m)]))
            });
            if mounting == Mounting::Vertical && !holding(&m.spec, &m.layout.motor).1 {
                c.note = join(["要另外加煞車或自鎖螺桿，否則斷電會掉下來", &c.note]);
            }
            c
        })
        .collect();
    let hint = "底座中間沒有支撐，只有兩端鎖在機台上，下垂不超過 0.1 mm";
    all.insert(1, one("水平，只鎖兩端", hint, None, &|v| {
        let mut s = m.spec.clone();
        (s.load.mounting, s.load.mass) = (Mounting::Horizontal, v);
        let m = m.loaded(s);
        let mut all = crate::book::checks(&m);
        if let Some(b) = bridge(&m) {
            all.push(Check { name: "底座下垂".into(), value: format!("{} mm", plain(b.sag, 3)), limit: format!("≤ {BENDING} mm"), margin: BENDING / b.sag, ok: b.sag <= BENDING });
        }
        (all, steppers(&[("", &m)]))
    }));
    if m.spec.low_load() && m.spec.load.engineering.roll_limit_nm == 0.0 {
        for c in &mut all {
            c.note = join(["單軌容許滾轉力矩未填，數值不含該項檢核", &c.note]);
        }
    }
    all
}

pub(crate) fn of_table(t: &Table) -> Vec<Capacity> {
    let checks = |s: TableSpec| {
        let t = t.loaded(s, t.fixed.top.clone());
        (crate::tablecalc::table_checks(&t), steppers(&t.named()))
    };
    vec![
        one("檯面（Y 滑台）", "放在最上面的滑台上", Some(t.spec.y.load.mass), &|v| {
            let mut s = t.spec.clone();
            s.y.load.mass = v;
            checks(s)
        }),
        one("X 滑台另加", "除了 Y 軸以外，X 滑台上還能再放多少", Some(t.spec.x.load.mass), &|v| {
            let mut s = t.spec.clone();
            s.x.load.mass = v;
            checks(s)
        }),
    ]
}

pub(crate) fn of_xyz(m: &Xyz) -> Vec<Capacity> {
    let with = |change: &dyn Fn(&mut XyzSpec, f64), v: f64| {
        let mut s = m.spec.clone();
        change(&mut s, v);
        let m = m.loaded(s);
        (crate::xyzcalc::xyz_checks(&m), steppers(&m.named()))
    };
    let x: &dyn Fn(&mut XyzSpec, f64) = &|s, v| s.table.x.load.mass = v;
    let y: &dyn Fn(&mut XyzSpec, f64) = &|s, v| s.table.y.load.mass = v;
    let z: &dyn Fn(&mut XyzSpec, f64) = &|s, v| s.z.load.mass = v;
    const TOOL: &str = "刀具、主軸或夾爪，裝在 Z 滑台上";
    const WORK: &str = "工件與夾具";
    const MORE: &str = "除了它已經載著的軸以外，還能再加多少";
    let (names_x, names_y) = match m.spec.mount {
        ZMount::OnY => (("X 滑台另加", MORE), ("Y 滑台另加", MORE)),
        ZMount::Apart => (("X 滑台另加", MORE), ("檯面（Y 滑台）", WORK)),
        ZMount::YzApart => (("檯面（X 滑台）", WORK), ("Y 滑台另加", MORE)),
        ZMount::XzApart => (("X 滑台另加", MORE), ("檯面（Y 滑台）", WORK)),
    };
    let now = [m.spec.z.load.mass, m.spec.table.x.load.mass, m.spec.table.y.load.mass];
    let mut all = vec![
        one("Z 軸", TOOL, Some(now[0]), &|v| with(z, v)),
        one(names_x.0, names_x.1, Some(now[1]), &|v| with(x, v)),
        one(names_y.0, names_y.1, Some(now[2]), &|v| with(y, v)),
    ];
    // the place of the workpiece comes right after Z
    all.sort_by_key(|c| (c.name != "Z 軸", c.hint == MORE));
    if !holding(&m.spec.z, &m.z.layout.motor).1 {
        all[0].note = join(["Z 軸要加煞車或自鎖螺桿，否則斷電會掉下來", &all[0].note]);
    }
    all
}

impl Machine {
    /// The largest loads that are recommended. The first call has to look for them.
    pub fn capacity(&self) -> &[Capacity] {
        match self {
            Machine::Axis(m) => m.capacity.get_or_init(|| of_axis(m)),
            Machine::Table(t) => t.capacity.get_or_init(|| of_table(t)),
            Machine::Xyz(t) => t.capacity.get_or_init(|| of_xyz(t)),
        }
    }
    /// The same if they are known already.
    pub fn known_capacity(&self) -> Option<&[Capacity]> {
        match self {
            Machine::Axis(m) => m.capacity.get(),
            Machine::Table(t) => t.capacity.get(),
            Machine::Xyz(t) => t.capacity.get(),
        }
        .map(|c| c.as_slice())
    }
}

/// Table with the recommended loads, for the document.
pub(crate) fn capacity_blocks(all: &[Capacity]) -> [Block; 2] {
    let rows = all.iter().map(|c| {
        let tone = if c.easy() { Tone::Good } else if c.ok() { Tone::Plain } else { Tone::Bad };
        let [advised, most] = c.texts();
        let limit = if c.limit.is_empty() { "—".into() } else { c.limit.clone() };
        let place = format!("{}（{}）", c.name, if c.note.is_empty() { c.hint.to_string() } else { format!("{}；{}", c.hint, c.note) });
        vec![(place, Tone::Plain), (c.now.map_or("—".into(), |v| format!("{} kg", plain(v, 2))), Tone::Plain), (advised, tone), (most, Tone::Plain), (limit, Tone::Plain)]
    });
    [
        Block::Text("負載上限是在目前的速度、加速度與額外推力下，讓所有與負載有關的檢核都還通過的最大質量（容許值已含安全係數）；建議負載另外要求步進馬達的負載慣量比在 10 倍以內。橫放在機台上的底座以整支貼平鎖固為準。每一列只改變那一處的負載，其他負載維持目前的設定，不能同時都放到最大。".into()),
        Block::Table { widths: vec![36, 12, 13, 13, 26], head: ["位置", "目前負載", "建議負載", "負載上限", "超過上限時先不通過的檢核"].map(String::from).into(), rows: rows.collect() },
    ]
}

/// The base of a single flat axis, if it is held only at its two ends.
#[derive(Clone, Copy, Debug)]
pub struct Bridge {
    /// Length [mm], force in the middle [N], own weight [N/mm], second moment [mm⁴], modulus [N/mm²] and height [mm] of the base.
    pub span: f64,
    pub force: f64,
    pub line: f64,
    pub section: f64,
    pub young: f64,
    pub height: f64,
    /// [mm] and [N/mm²]
    pub sag: f64,
    pub stress: f64,
    /// Lowest frequency of its swinging up and down [Hz].
    pub hertz: f64,
}

/// Lowest frequency of something that its weight bends by this [mm], after Rayleigh [Hz].
pub fn hertz(sag: f64) -> f64 {
    (1e3 * G / sag.max(1e-9)).sqrt() / std::f64::consts::TAU
}

pub fn bridge(m: &Model) -> Option<Bridge> {
    let (s, d, l) = (&m.spec, &m.layout.dims, &m.layout);
    if s.load.mounting == Mounting::Vertical {
        return None;
    }
    let still: f64 = l.items.iter().map(|i| l.parts[i.part].mass() * (1.0 - i.motion.follow())).sum();
    let (span, force, line) = (d.base_length, m.calc.moving_mass * G + s.load.force + s.cutting.z.abs(), still * G / d.base_length);
    let (section, young) = (crate::table::section(s, d)[0], crate::tablecalc::young(s));
    let bend = |force: f64| force * span.powi(3) / (48.0 * young * section) + 5.0 * line * span.powi(4) / (384.0 * young * section);
    let stress = (0.25 * force * span + 0.125 * line * span * span) * 0.5 * d.base_height / section;
    Some(Bridge { span, force, line, section, young, height: d.base_height, sag: bend(force), stress, hertz: hertz(bend(m.calc.moving_mass * G)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::Spec;

    fn build(s: impl Into<Spec>) -> Machine {
        Machine::build(&s.into(), 0.1).unwrap()
    }

    fn close(a: &Machine, b: &Machine, what: &str) {
        let (a, b) = (a.checks(), b.checks());
        assert_eq!(a.len(), b.len(), "{what}");
        for (a, b) in a.iter().zip(&b) {
            assert!(a.name == b.name && a.ok == b.ok && (a.margin - b.margin).abs() <= 1e-6 * b.margin.abs().max(1e-6), "{what}: {a:?} {b:?}");
        }
    }

    /// Calculating again gives what a new machine with these loads gives.
    #[test]
    fn loads_can_be_changed_without_new_parts() {
        for e in TableExample::ALL {
            let mut s = e.spec();
            // the choice of a long shaft depends on the load
            if s.link == Link::Shaft && s.kind == TableKind::H {
                continue;
            }
            let Machine::Table(t) = build(s.clone()) else { panic!() };
            (s.x.load.mass, s.y.load.mass) = (1.5, 7.0);
            close(&Machine::Table(Box::new(t.loaded(s.clone(), None))), &build(s), &format!("{e:?}"));
        }
        for e in XyzExample::ALL {
            let mut s = e.spec();
            let Machine::Xyz(t) = build(s.clone()) else { panic!() };
            (s.table.x.load.mass, s.table.y.load.mass, s.z.load.mass) = (3.0, 1.0, 6.5);
            close(&Machine::Xyz(Box::new(t.loaded(s.clone()))), &build(s), &format!("{e:?}"));
        }
    }

    /// The recommended load passes, and a bit more does not.
    #[test]
    fn the_largest_load_is_the_largest() {
        let mut found = 0;
        for s in [Example::PlateRailScrew.spec(), Example::HeavyBallScrew.spec(), Example::ExtrusionRailBelt.spec()] {
            for (k, mounting) in [Mounting::Horizontal, Mounting::Vertical].into_iter().enumerate() {
                let c = build(s.clone()).capacity()[2 * k].clone();
                assert!(c.most > 0.0 && c.most < MOST, "{c:?}");
                let fails = |mass: f64| {
                    let mut s = s.clone();
                    (s.load.mounting, s.load.mass) = (mounting, mass);
                    build(s).checks().into_iter().filter(|c| !c.ok && c.name != "斷電防墜").map(|c| c.name).collect::<Vec<_>>()
                };
                assert!(fails(c.most).is_empty(), "{c:?} {:?}", fails(c.most));
                assert!(fails(1.06 * c.most + 0.06).contains(&c.limit), "{c:?} {:?}", fails(1.06 * c.most + 0.06));
                // the recommended load is where the inertia of the load is ten times that of the rotor, if that comes first
                let ratio = |mass: f64| {
                    let mut s = s.clone();
                    (s.load.mounting, s.load.mass) = (mounting, mass);
                    let Machine::Axis(m) = build(s) else { panic!() };
                    steppers(&[("", &m)])
                };
                match c.advised {
                    Some(v) if v < c.most => assert!(ratio(v) <= INERTIA_RATIO && ratio(1.06 * v + 0.06) > INERTIA_RATIO, "{c:?}"),
                    Some(v) => assert!(v == c.most && ratio(v) <= INERTIA_RATIO, "{c:?}"),
                    None => assert!(ratio(0.0) > INERTIA_RATIO, "{c:?}"),
                }
                found += 1;
            }
        }
        assert_eq!(found, 6);
    }

    #[test]
    fn every_place_of_a_machine_has_a_load() {
        for e in XyzExample::ALL {
            let m = build(e.spec());
            let all = m.capacity();
            assert!(all.len() == 3 && all[0].name == "Z 軸" && all.iter().all(|c| c.most > 0.0 && c.ok() && !c.limit.is_empty()), "{e:?} {all:#?}");
            // more on Z leaves less for others that carry it, and never more
            let mut s = e.spec();
            s.z.load.mass = all[0].most;
            let full = build(s);
            assert!(full.checks().iter().all(|c| c.ok), "{e:?} {:?}", full.checks().iter().filter(|c| !c.ok).collect::<Vec<_>>());
        }
        for e in TableExample::ALL {
            let m = build(e.spec());
            assert!(m.capacity().iter().all(|c| c.most > 0.0 && c.ok()), "{e:?} {:#?}", m.capacity());
        }
    }

    /// A motor that turns too fast has nothing to do with the load.
    #[test]
    fn other_faults_do_not_count() {
        let mut s = AxisSpec::default();
        s.load.speed = 120.0;
        let m = build(s);
        assert!(m.checks().iter().any(|c| c.name == "馬達轉速" && !c.ok));
        assert!(!m.capacity()[0].limit.contains("馬達轉速"), "{:?}", m.capacity());
    }

    #[test]
    fn pushing_forces_by_hand() {
        use std::f64::consts::PI;
        let Machine::Axis(m) = build(Example::HeavyBallScrew.spec()) else { panic!() };
        let (c, s, d) = (&m.calc, &m.spec, &m.layout.dims);
        let k = crate::catalog::screw(s.drive.screw);
        // the torque that the pushing force of the motor needs, with 1.5 for safety, is what the motor has
        let torque = if m.layout.motor.stepper() { c.torque_available } else { c.torque_available.min(c.torque_lasting) };
        let needed = c.thrust_motor * 1e-3 * c.per_turn / (2.0 * PI * c.efficiency);
        assert!((1.5 * needed - torque).abs() < 1e-9 * torque, "{needed} {torque}");
        assert!(c.thrust_drive <= c.buckling && c.thrust_free < c.thrust_motor.min(c.thrust_drive));
        let area = PI * k.root * k.root / 4.0;
        assert!((c.screw_stretch - c.force * d.free_length / (206_000.0 * area)).abs() < 0.01 * c.screw_stretch);
        // a stretch of 1 µm needs less force than the stiffness of a screw that is only stretched
        assert!(c.screw_twist > 0.0 && c.screw_stiffness < 1e-3 * 206_000.0 * area / d.free_length * 1.01);
        assert!((c.screw_stiffness * 1e3 * (c.screw_stretch + c.screw_twist) - c.force).abs() < 1e-6 * c.force);
        // with this force the ball screw lives as long as it has to
        if c.thrust_part == "滾珠螺桿壽命" {
            let life = k.lead * (k.rating / (1.5 * c.thrust_drive)).powi(3);
            assert!((life - 10_000.0).abs() < 1.0, "{life}");
        }
        // a belt has no screw that could stretch
        let Machine::Axis(m) = build(Example::ExtrusionRailBelt.spec()) else { panic!() };
        assert!(m.calc.screw_stiffness == 0.0 && m.calc.thrust_part.contains("皮帶") && m.calc.thrust_free > 0.0);
    }

    #[test]
    fn the_document_names_the_recommended_load() {
        let count = |t: &str| t.matches("負載上限是在").count();
        let Machine::Axis(m) = build(AxisSpec::default()) else { panic!() };
        let text = format!("{:?}", crate::book::blocks(&m, None));
        assert!(count(&text) == 1 && text.contains("等速時可用於加工的推力") && text.contains("底座只固定兩端時的下垂"));
        // only once for the whole machine, not for each axis
        let Machine::Table(t) = build(TableExample::ALL[0].spec()) else { panic!() };
        let text = format!("{:?}", crate::tablecalc::table_blocks(&t, None));
        assert!(count(&text) == 1 && !text.contains("底座只固定兩端時的下垂"));
        for e in [XyzExample::BedColumn, XyzExample::ALL[0]] {
            let Machine::Xyz(t) = build(e.spec()) else { panic!() };
            assert_eq!(count(&format!("{:?}", crate::xyzcalc::xyz_blocks(&t, None))), 1, "{e:?}");
        }
    }

    #[test]
    fn a_bridge_bends_like_a_beam() {
        let Machine::Axis(m) = build(AxisSpec::default()) else { panic!() };
        let b = bridge(&m).unwrap();
        // plate of 90 × 12 mm
        assert!((b.section - 90.0 * 12.0_f64.powi(3) / 12.0).abs() < 1e-6 && b.young == 69_000.0);
        let by_hand = b.force * b.span.powi(3) / (48.0 * 69_000.0 * 12_960.0) + 5.0 * b.line * b.span.powi(4) / (384.0 * 69_000.0 * 12_960.0);
        assert!((b.sag - by_hand).abs() < 1e-12);
        // 1 mm under its own weight: 15.8 Hz
        assert!((hertz(1.0) - 15.763).abs() < 0.001);
    }
}
