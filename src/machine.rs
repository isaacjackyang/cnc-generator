//! What the program can make: a single axis, a table with two of them, or a machine with three.

use crate::asm::{Item, Part, Spot};
use crate::book::{self, Check};
use crate::clash::Clash;
use crate::model::{Model, Row};
use crate::params::{AxisSpec, TableSpec, XyzSpec};
use crate::render::{View, render_png};
use crate::table::Table;
use crate::tablecalc;
use crate::xyz::Xyz;
use crate::xyzcalc;

/// Parameters of one of them: what a parameter file holds.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum Spec {
    Axis(AxisSpec),
    Table(Box<TableSpec>),
    Xyz(Box<XyzSpec>),
}

impl Spec {
    pub fn parse(text: &str) -> Result<Spec, String> {
        let bad = |e: serde_json::Error| format!("spec JSON: {e}");
        let v: serde_json::Value = serde_json::from_str(text).map_err(bad)?;
        // only a table has axes with names, and only a machine with three axes has a table
        let has = |keys: &[&str]| v.as_object().is_some_and(|o| keys.iter().any(|k| o.contains_key(*k)));
        if has(&["table", "z", "mount", "stand"]) {
            return serde_json::from_str(text).map(|t| Spec::Xyz(Box::new(t))).map_err(bad);
        }
        let table = has(&["kind", "x", "y", "x_pose", "y_pose"]);
        if table { serde_json::from_str(text).map(|t| Spec::Table(Box::new(t))).map_err(bad) } else { serde_json::from_str(text).map(Spec::Axis).map_err(bad) }
    }
}

impl From<AxisSpec> for Spec {
    fn from(s: AxisSpec) -> Spec {
        Spec::Axis(s)
    }
}
impl From<TableSpec> for Spec {
    fn from(s: TableSpec) -> Spec {
        Spec::Table(Box::new(s))
    }
}
impl From<XyzSpec> for Spec {
    fn from(s: XyzSpec) -> Spec {
        Spec::Xyz(Box::new(s))
    }
}

pub enum Machine {
    Axis(Box<Model>),
    Table(Box<Table>),
    Xyz(Box<Xyz>),
}

impl Machine {
    pub fn build(s: &Spec, tol: f64) -> Result<Machine, String> {
        Ok(match s {
            Spec::Axis(s) => Machine::Axis(Box::new(Model::build(s, tol)?)),
            Spec::Table(s) => Machine::Table(Box::new(Table::build(s, tol)?)),
            Spec::Xyz(s) => Machine::Xyz(Box::new(Xyz::build(s, tol)?)),
        })
    }

    pub fn axis(&self) -> Option<&Model> {
        if let Machine::Axis(m) = self { Some(m) } else { None }
    }
    pub fn table(&self) -> Option<&Table> {
        if let Machine::Table(t) = self { Some(t) } else { None }
    }
    pub fn xyz(&self) -> Option<&Xyz> {
        if let Machine::Xyz(t) = self { Some(t) } else { None }
    }

    pub fn spec(&self) -> Spec {
        match self {
            Machine::Axis(m) => Spec::Axis(m.spec.clone()),
            Machine::Table(t) => Spec::Table(Box::new(t.spec.clone())),
            Machine::Xyz(t) => Spec::Xyz(Box::new(t.spec.clone())),
        }
    }

    pub fn parts(&self) -> &[Part] {
        match self {
            Machine::Axis(m) => &m.layout.parts,
            Machine::Table(t) => &t.parts,
            Machine::Xyz(t) => &t.parts,
        }
    }
    pub fn items(&self) -> &[Item] {
        match self {
            Machine::Axis(m) => &m.layout.items,
            Machine::Table(t) => &t.items,
            Machine::Xyz(t) => &t.items,
        }
    }
    /// How far the carriages move from the middle to both sides.
    pub fn reach(&self) -> Spot {
        match self {
            Machine::Axis(m) => m.reach(),
            Machine::Table(t) => t.reach(),
            Machine::Xyz(t) => t.reach(),
        }
    }
    pub fn rows(&self) -> Vec<Row> {
        crate::model::rows(self.parts(), self.items())
    }
    pub fn mass(&self) -> f64 {
        crate::model::mass(self.parts(), self.items())
    }
    /// Parts that take up the same space. The first call has to look for them.
    pub fn clashes(&self) -> &[Clash] {
        match self {
            Machine::Axis(m) => m.clashes(),
            Machine::Table(t) => t.clashes(),
            Machine::Xyz(t) => t.clashes(),
        }
    }
    pub fn known_clashes(&self) -> Option<&[Clash]> {
        match self {
            Machine::Axis(m) => m.known_clashes(),
            Machine::Table(t) => t.known_clashes(),
            Machine::Xyz(t) => t.known_clashes(),
        }
    }
    pub fn checks(&self) -> Vec<Check> {
        match self {
            Machine::Axis(m) => book::checks(m),
            Machine::Table(t) => tablecalc::table_checks(t),
            Machine::Xyz(t) => xyzcalc::xyz_checks(t),
        }
    }
    pub fn warnings(&self) -> Vec<String> {
        match self {
            Machine::Axis(m) => m.calc.warnings.clone(),
            Machine::Table(t) => tablecalc::table_warnings(t),
            Machine::Xyz(t) => xyzcalc::xyz_warnings(t),
        }
    }
    pub fn notes(&self) -> &[String] {
        match self {
            Machine::Axis(m) => &m.layout.notes,
            Machine::Table(t) => &t.notes,
            Machine::Xyz(t) => &t.notes,
        }
    }
    /// The design calculation as a Word file.
    pub fn book(&self) -> Result<Vec<u8>, String> {
        let ranking = crate::failure::failure_blocks(self);
        match self {
            Machine::Axis(m) => book::book(m, ranking),
            Machine::Table(t) => tablecalc::table_book(t, ranking),
            Machine::Xyz(t) => xyzcalc::xyz_book(t, ranking),
        }
    }
    /// The axis with this number: 0 is X or the only axis, 1 is Y, 2 is the second X axis of a table if it is calculated on its own, 3 is Z.
    pub fn nth(&self, k: usize) -> Option<&Model> {
        match self {
            Machine::Axis(m) => (k == 0).then_some(m),
            Machine::Table(t) => t.axes.iter().chain(&t.second).nth(k),
            Machine::Xyz(t) => t.nth(k),
        }
    }

    /// All axes that are calculated on their own, with their names. A single axis has none.
    pub fn named(&self) -> Vec<(&'static str, &Model)> {
        match self {
            Machine::Axis(m) => vec![("", m)],
            Machine::Table(t) => t.named(),
            Machine::Xyz(t) => t.named(),
        }
    }
    /// The same without names.
    pub fn axes(&self) -> Vec<&Model> {
        self.named().into_iter().map(|n| n.1).collect()
    }
    pub fn title(&self) -> &'static str {
        match self {
            Machine::Axis(_) => "單軸致動器",
            Machine::Table(_) => "雙軸平台",
            Machine::Xyz(_) => "三軸平台",
        }
    }
    /// Name of the files.
    pub fn stem(&self) -> &'static str {
        match self {
            Machine::Axis(_) => "linear_axis",
            Machine::Table(_) => "xy_table",
            Machine::Xyz(_) => "xyz_machine",
        }
    }
    pub fn picture(&self, view: View, size: (usize, usize), pos: Spot) -> Result<Vec<u8>, String> {
        render_png(self.parts(), self.items(), self.reach(), view, size, pos)
    }
}
