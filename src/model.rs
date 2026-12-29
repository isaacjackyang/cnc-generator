//! A finished axis: its parts list and everything that is shown or exported.

use crate::asm::{Item, Material, Part, Source, Spot};
use crate::calc::{Calc, Twin, calc};
use crate::capacity::Capacity;
use crate::failure::Weak;
use crate::clash::{Clash, clashes};
use crate::layout::{Layout, layout};
use crate::params::AxisSpec;
use std::sync::{Arc, OnceLock};

/// Chord tolerance of the meshes [mm].
pub const TOLERANCE: f64 = 0.05;

pub struct Model {
    pub spec: AxisSpec,
    pub layout: Arc<Layout>,
    pub calc: Calc,
    twin: Option<Twin>,
    clashes: OnceLock<Vec<Clash>>,
    pub(crate) capacity: OnceLock<Vec<Capacity>>,
    pub(crate) failures: OnceLock<Vec<Weak>>,
}

/// Line of the parts list.
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub spec: String,
    pub source: Source,
    pub material: Material,
    pub count: usize,
    /// Of all of them [kg].
    pub mass: f64,
    /// Name of the files of a machined part, without their endings; otherwise empty.
    pub file: String,
}

impl Model {
    pub fn build(spec: &AxisSpec, tol: f64) -> Result<Model, String> {
        Ok(Model::of(spec.clone(), layout(spec, tol)?))
    }

    /// An axis that is laid out already.
    pub fn of(spec: AxisSpec, layout: impl Into<Arc<Layout>>) -> Model {
        Model::with_twin(spec, layout, None)
    }

    /// The same if its motor moves a second axis as well.
    pub fn with_twin(spec: AxisSpec, layout: impl Into<Arc<Layout>>, twin: Option<&Twin>) -> Model {
        let layout = layout.into();
        Model { calc: calc(&spec, &layout, twin), spec, layout, twin: twin.cloned(), clashes: OnceLock::new(), capacity: OnceLock::new(), failures: OnceLock::new() }
    }

    /// The same parts with another load.
    pub(crate) fn loaded(&self, spec: AxisSpec) -> Model {
        Model::with_twin(spec, self.layout.clone(), self.twin.as_ref())
    }

    /// Parts that take up the same space. The first call has to look for them.
    pub fn clashes(&self) -> &[Clash] {
        self.clashes.get_or_init(|| clashes(&self.layout.parts, &self.layout.items, [self.half() + self.spec.overrun() - 0.2, 0.0, 0.0]))
    }

    /// The same if they are known already.
    pub fn known_clashes(&self) -> Option<&[Clash]> {
        self.clashes.get().map(|c| c.as_slice())
    }

    /// Half of the travel, by which the carriage moves to both sides.
    pub fn half(&self) -> f64 {
        0.5 * self.layout.dims.usable_travel
    }

    /// The same for functions that know three axes.
    pub fn reach(&self) -> Spot {
        [self.half(), 0.0, 0.0]
    }

    /// Parts list: machined parts, bought parts, screws.
    pub fn rows(&self) -> Vec<Row> {
        rows(&self.layout.parts, &self.layout.items)
    }

    pub fn mass(&self) -> f64 {
        mass(&self.layout.parts, &self.layout.items)
    }
}

/// Parts list: machined parts, bought parts, screws.
pub fn rows(parts: &[Part], items: &[Item]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut count = vec![0; parts.len()];
    items.iter().for_each(|i| count[i.part] += 1);
    for ((p, n), file) in parts.iter().zip(count).zip(crate::export::made_names(parts, items)) {
        // what a bought part already contains is no line of its own
        if let Some((order, _)) = p.spec.split_once("（含在") {
            // Sliding sections share the order specification of the first sheet.
            // Count the whole kit once, with the mass of all its sheets.
            if let Some(kit) = rows.iter_mut().find(|r| r.name == p.name && r.spec == order) {
                kit.mass += p.mass() * n as f64;
            }
            continue;
        }
        rows.push(Row { name: p.name.clone(), spec: p.spec.clone(), source: p.source, material: p.material, count: n, mass: p.mass() * n as f64, file: file.unwrap_or_default() });
    }
    rows.sort_by_key(|r| r.source);
    rows
}

pub fn mass(parts: &[Part], items: &[Item]) -> f64 {
    items.iter().map(|i| parts[i.part].mass()).sum()
}
