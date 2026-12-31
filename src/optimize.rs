//! A bounded, deterministic neighbourhood search. Every proposal is assembled
//! from the full input spec before it can participate in any ranking.
use crate::machine::{Machine, Spec};
use crate::model::TOLERANCE;
use crate::motors::motor;
use crate::params::{AxisSpec, BaseKind, DriveKind, GuideKind, MotorModel, RailModel, ScrewModel};
use crate::shop::Library;
use crate::sweep;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_TRIALS: usize = 128;

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub max_trials: usize,
    /// Zero disables each numeric limit.
    pub budget_twd: f64,
    pub max_width_mm: f64,
    pub position_limit_mm: f64,
    pub full_scan: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { max_trials: 12, budget_twd: 0.0, max_width_mm: 0.0, position_limit_mm: 0.0, full_scan: false }
    }
}

impl Options {
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_TRIALS).contains(&self.max_trials) {
            return Err(format!("試算次數需介於 1 和 {MAX_TRIALS}"));
        }
        for (label, value) in [("預算", self.budget_twd), ("外寬上限", self.max_width_mm), ("定位誤差上限", self.position_limit_mm)] {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{label}需為非負有限數值"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub tried: usize,
    pub feasible: usize,
    pub rejected: Vec<String>,
    pub winners: Vec<Winner>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Winner {
    pub goal: String,
    pub changes: Vec<String>,
    pub cost_twd: f64,
    pub mass_kg: f64,
    pub width_mm: f64,
    pub volume_l: f64,
    pub stiffness_n_per_um: Option<f64>,
    pub life_km: Option<f64>,
    pub position_error_mm: Option<f64>,
    pub spec: Spec,
}

fn axis_mut(spec: &mut Spec, k: usize) -> Result<&mut AxisSpec, String> {
    match (spec, k) {
        (Spec::Axis(a), 0) => Ok(a),
        (Spec::Table(t), 0) => Ok(&mut t.x),
        (Spec::Table(t), 1) => Ok(&mut t.y),
        (Spec::Xyz(t), 0) => Ok(&mut t.table.x),
        (Spec::Xyz(t), 1) => Ok(&mut t.table.y),
        (Spec::Xyz(t), 3) => Ok(&mut t.z),
        _ => Err("此機型沒有選定的軸。單軸可選 x，雙軸可選 x 或 y，三軸可選 x、y 或 z。".into()),
    }
}

#[derive(Clone, Copy)]
enum Change {
    Rail(RailModel),
    Shaft(f64),
    Motor(MotorModel),
    Screw(ScrewModel),
    Base(f64),
    Slide(f64),
    Spacing(f64),
    Blocks(u32),
}

impl Change {
    fn apply(self, a: &mut AxisSpec) -> String {
        macro_rules! set {
            ($label:expr, $field:expr, $value:expr, $fmt:expr) => {{
                let old = ($fmt)($field);
                $field = $value;
                format!("{} {} → {}", $label, old, ($fmt)($value))
            }};
        }
        let mm = |n: f64| if n == 0.0 { "自動".to_string() } else { format!("{n} mm") };
        match self {
            Self::Rail(v) => set!("線軌", a.guide.rail, v, RailModel::label_zh),
            Self::Shaft(v) => set!("圓軸直徑", a.guide.shaft_diameter, v, mm),
            Self::Motor(v) => set!("馬達", a.motor.model, v, MotorModel::label_zh),
            Self::Screw(v) => set!("螺桿", a.drive.screw, v, ScrewModel::label_zh),
            Self::Base(v) => set!("底板厚度", a.base.thickness, v, mm),
            Self::Slide(v) => set!("滑台板厚", a.carriage.thickness, v, mm),
            Self::Spacing(v) => set!("軌距", a.guide.spacing, v, mm),
            Self::Blocks(v) => set!("每軌滑塊數", a.guide.blocks, v, |n| n),
        }
    }
}

fn nearest<T: Copy + PartialEq>(values: &[T], start: T, key: impl Fn(T) -> f64, proposal: impl Fn(T) -> Change) -> Vec<Change> {
    let mut choices: Vec<_> = values.iter().copied().filter(|v| *v != start).collect();
    choices.sort_by(|a, b| (key(*a) - key(start)).abs().total_cmp(&(key(*b) - key(start)).abs()));
    choices.into_iter().map(proposal).collect()
}

// Keep manual installation dimensions and custom catalog overrides. In
// particular, a single-guide block's moment rating belongs only to that model.
fn proposals(a: &AxisSpec, spacing: Option<f64>, count: usize) -> Vec<Vec<Change>> {
    let mut groups = Vec::new();
    if !a.low_load() {
        match a.guide.kind {
            GuideKind::Rail => groups.push(nearest(RailModel::ALL, a.guide.rail, |r| r as u8 as f64, Change::Rail)),
            GuideKind::Shaft if a.guide.sbr_hole_spacing == 0.0 && a.guide.sbr_hole_pitch == 0.0 && a.guide.sbr_width == 0.0 => {
                groups.push(nearest(crate::catalog::shaft_sizes(a.guide.shaft_mount), a.guide.shaft_diameter, |d| d, Change::Shaft));
            }
            _ => {}
        }
    }
    if a.motor.torque == 0.0 && a.motor.length == 0.0 {
        let series = motor(a.motor.model).series;
        let motors: Vec<_> = MotorModel::ALL.iter().copied().filter(|m| motor(*m).series == series).collect();
        groups.push(nearest(&motors, a.motor.model, |m| motor(m).torque, Change::Motor));
    }
    if a.drive.kind == DriveKind::Screw {
        let ref_screw = crate::catalog::screw(a.drive.screw);
        let screws: Vec<_> = ScrewModel::ALL.iter().copied().filter(|s| s.kind() == ref_screw.kind).collect();
        groups.push(nearest(
            &screws,
            a.drive.screw,
            |m| {
                let s = crate::catalog::screw(m);
                (s.d - ref_screw.d).abs() + 0.5 * (s.lead - ref_screw.lead).abs()
            },
            Change::Screw,
        ));
    }
    let stock = [8.0, 10.0, 12.0, 15.0, 16.0, 18.0, 20.0, 25.0, 30.0];
    if a.base.kind == BaseKind::Plate {
        groups.push(nearest(&stock[1..], a.base.thickness, |n| n, Change::Base));
    }
    groups.push(nearest(&stock, a.carriage.thickness, |n| n, Change::Slide));
    if a.guide.spacing == 0.0 {
        if let Some(d) = spacing {
            groups.push([5.0, 10.0, 20.0, 30.0].map(|delta| Change::Spacing((d + delta).ceil())).to_vec());
        }
    }
    groups.push(nearest(&[1, 2, 3, 4, 5, 6, 7, 8], a.guide.blocks, f64::from, Change::Blocks));
    groups.retain(|g| !g.is_empty());
    let mut out = vec![vec![]]; // always evaluate the original
    // Two rounds of single-variable comparisons before mixing changes.
    // Each pair of groups and pair of level indices is generated exactly once.
    for round in 0..groups.iter().map(Vec::len).max().unwrap_or_default() {
        for group in &groups {
            if out.len() == count {
                return out;
            }
            if let Some(&change) = group.get(round) {
                out.push(vec![change]);
            }
        }
        if round == 0 {
            continue;
        }
        for left in 0..round {
            let right = round - 1 - left;
            for (i, first) in groups.iter().enumerate() {
                for second in &groups[i + 1..] {
                    if out.len() == count {
                        return out;
                    }
                    if let (Some(&a), Some(&b)) = (first.get(left), second.get(right)) {
                        out.push(vec![a, b]);
                    }
                }
            }
        }
    }
    out
}

// Compare the same installed envelope for all machines, at mid travel.
// Include the brackets, switches, motors and covers outside the base plate.
fn size(m: &Machine) -> [f64; 3] {
    match m {
        Machine::Table(t) => t.dims.size,
        Machine::Xyz(t) => t.dims.size,
        Machine::Axis(_) => {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for item in m.items() {
                let to = item.mover([0.0; 3]);
                for p in m.parts()[item.part].mesh.faces.iter().flat_map(|f| &f.pts) {
                    let q = to(*p);
                    for (j, v) in [q.x, q.y, q.z].into_iter().enumerate() {
                        lo[j] = lo[j].min(v);
                        hi[j] = hi[j].max(v);
                    }
                }
            }
            std::array::from_fn(|j| hi[j] - lo[j])
        }
    }
}

fn measure(m: &Machine, k: usize, spec: Spec, changes: Vec<String>, options: &Options, library: &Library) -> Result<Winner, String> {
    let axis = m.nth(k).ok_or("找不到選型軸")?;
    for (name, a) in m.named() {
        if a.spec.low_load() && a.calc.engineering.roll_ok.is_none() {
            return Err(format!("{name}單軌未填每顆滑塊的容許滾轉力矩，無法確認承載"));
        }
        let input = a.spec.load.engineering.accuracy.filter(|p| p.enabled);
        let needs_position = (std::ptr::eq(a, axis) && options.position_limit_mm > 0.0) || input.is_some_and(|p| p.limit_mm > 0.0);
        if needs_position && !input.is_some_and(|p| p.lead_um_per_300 > 0.0 || p.backlash_um > 0.0 || p.repeatability_um > 0.0) {
            return Err(format!("{name}設定定位誤差上限須先啟用精度估算並填入導程誤差、背隙或重複定位資料"));
        }
        if needs_position && !a.calc.engineering.position_error_mm.is_some_and(|e| e.is_finite()) {
            return Err(format!("{name}無法估算定位誤差，請檢查傳動剛性"));
        }
    }
    let calc = &axis.calc;
    let position_error_mm = calc.engineering.position_error_mm;
    if options.position_limit_mm > 0.0 && position_error_mm.is_none_or(|e| e > options.position_limit_mm) {
        return Err("選型軸定位誤差超過上限或無法評估".into());
    }
    if let Some(check) = m.checks().iter().find(|c| !c.ok) {
        return Err(format!("工程檢核未通過，{}", check.name));
    }
    let cost_twd = library.cost(m);
    if !cost_twd.is_finite() || cost_twd < 0.0 {
        return Err("無法估價".into());
    }
    if options.budget_twd > 0.0 && cost_twd > options.budget_twd {
        return Err("整機估價超過預算".into());
    }
    let dims = size(m);
    let width_mm = dims[1];
    if options.max_width_mm > 0.0 && width_mm > options.max_width_mm {
        return Err("整機外寬超過上限".into());
    }
    let volume_l = dims.iter().product::<f64>() / 1e6;
    let mass_kg = m.mass();
    if ![mass_kg, volume_l, width_mm].iter().all(|v| v.is_finite() && *v > 0.0) {
        return Err("無法估算整機外形或重量".into());
    }
    let stiffness_n_per_um = calc.engineering.stiffness_n_per_um.or(Some(calc.screw_stiffness)).filter(|v| v.is_finite() && *v > 0.0);
    let block_life = match m {
        Machine::Axis(_) => calc.block_life,
        Machine::Table(t) => t.loads.bearings[k].life,
        Machine::Xyz(t) => t.bearings()[k.min(2)].life,
    };
    let life_km = [block_life, calc.screw_life].into_iter().filter(|v| *v > 0.0 && v.is_finite()).min_by(f64::total_cmp);
    if !m.clashes().is_empty() {
        return Err("快檢發現零件干涉".into());
    }
    Ok(Winner { goal: String::new(), changes, cost_twd, mass_kg, width_mm, volume_l, stiffness_n_per_um, life_km, position_error_mm, spec })
}

fn rankings(candidates: &[Winner]) -> Vec<Winner> {
    // Convert every criterion into a loss. A missing measurement cannot win
    // its criterion. A criterion missing for everyone has zero weight.
    let losses: Vec<_> = candidates
        .iter()
        .map(|w| [Some(w.cost_twd), Some(w.mass_kg), Some(w.volume_l), w.stiffness_n_per_um.map(|k| -k), w.life_km.map(|l| -l)])
        .collect();
    let mut result = Vec::new();
    let mut balance = vec![0.0; candidates.len()];
    for (j, goal) in ["最低成本", "最輕", "最小體積", "最高剛性", "最長壽命"].into_iter().enumerate() {
        let scores = || losses.iter().enumerate().filter_map(|(i, v)| v[j].map(|x| (i, x)));
        let Some((best, lo)) = scores().min_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        let hi = scores().map(|(_, v)| v).fold(lo, f64::max);
        for (score, loss) in balance.iter_mut().zip(&losses) {
            *score += match loss[j] {
                None => 1.0,
                Some(v) if hi > lo => (v - lo) / (hi - lo),
                _ => 0.0,
            };
        }
        result.push(Winner { goal: goal.to_string(), ..candidates[best].clone() });
    }
    if let Some((best, _)) = balance.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)) {
        result.push(Winner { goal: "平衡".into(), ..candidates[best].clone() });
    }
    result
}

/// k = 0 (single axis or X), 1 (Y) or 3 (Z). Number 2 is an H table's
/// other X, which shares the first X's parameters. Progress returns false
/// to cancel. Even during a full scan, never return a partial ranking.
pub fn search(
    source: &Spec,
    axis: usize,
    options: &Options,
    library: &Library,
    progress: impl Fn(usize, usize) -> bool + Sync,
) -> Result<Report, String> {
    options.check()?;
    library.check()?;
    let mut copy = source.clone();
    let original = axis_mut(&mut copy, axis)?;
    let cancelled = || "選型已取消".to_string();
    if !progress(0, options.max_trials) {
        return Err(cancelled());
    }
    let mut baseline = Some(Machine::build(source, TOLERANCE));
    let spacing = baseline.as_ref().and_then(|res| res.as_ref().ok()).and_then(|m| m.nth(axis)).map(|a| a.layout.dims.spacing);
    let proposals = proposals(original, spacing, options.max_trials);
    let count = proposals.len();
    let mut rejected = BTreeMap::<String, usize>::new();
    let mut valid = Vec::new();
    for (i, proposal) in proposals.into_iter().enumerate() {
        let mut spec = source.clone();
        let a = axis_mut(&mut spec, axis)?;
        let mut changes: Vec<_> = proposal.iter().map(|p| p.apply(a)).collect();
        if changes.is_empty() {
            changes.push("原始配置".into());
        }
        let model = baseline.take().unwrap_or_else(|| Machine::build(&spec, TOLERANCE));
        if !progress(i, count) {
            return Err(cancelled());
        }
        let mut assessment = model.as_ref().map_err(Clone::clone).and_then(|m| measure(m, axis, spec, changes, options, library));
        if options.full_scan
            && let (Ok(m), Ok(_)) = (&model, &assessment)
        {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let scan = sweep::scan(m, sweep::Config::default(), |_| {
                let more = progress(i, count);
                if !more {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                more
            });
            if stop.into_inner() {
                return Err(cancelled());
            }
            match scan {
                Ok(report) if report.ok() => {}
                Ok(_) => assessment = Err("全行程掃描發現零件干涉".into()),
                Err(err) => assessment = Err(format!("全行程掃描未完成，{err}")),
            }
        }
        match assessment {
            Ok(w) => valid.push(w),
            Err(reason) => *rejected.entry(reason).or_default() += 1,
        }
        if !progress(i + 1, count) {
            return Err(cancelled());
        }
    }
    Ok(Report {
        tried: count,
        feasible: valid.len(),
        rejected: rejected.into_iter().map(|(reason, n)| format!("{n} 案，{reason}")).collect(),
        winners: rankings(&valid),
    })
}
