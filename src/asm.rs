//! The store of an assembly: parts, where they are and how they move, and the screws that hold them.

use crate::brep::Solid;
use crate::catalog::*;
use crate::geom::*;
use crate::mesh::{SolidMesh, mesh_solid};
use crate::params::{Series, Stock};
use crate::parts;
use crate::solids::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Material {
    /// Bought parts, and the plate that is chosen for what is machined.
    Aluminium,
    Plate(Stock),
    Profile,
    Steel,
    Brass,
    Bronze,
    Plastic,
    Rubber,
    Urethane,
    Nylon,
    Motor,
}

impl Material {
    pub fn label_zh(self) -> &'static str {
        match self {
            Material::Aluminium => "鋁合金",
            Material::Plate(s) => s.label_zh(),
            Material::Profile => "鋁合金 6063",
            Material::Steel => "鋼",
            Material::Brass => "黃銅",
            Material::Bronze => "青銅",
            Material::Plastic => "塑膠",
            Material::Rubber => "橡膠",
            Material::Urethane => "優力膠 PU（90A）",
            Material::Nylon => "尼龍 PA6",
            Material::Motor => "—",
        }
    }
    /// [g/cm³]
    pub fn density(self) -> f64 {
        match self {
            Material::Aluminium | Material::Profile => 2.70,
            Material::Plate(s) => crate::catalog::stock(s).density,
            Material::Steel => 7.85,
            Material::Brass => 8.5,
            Material::Bronze => 8.8,
            Material::Plastic | Material::Rubber => 1.2,
            Material::Urethane => 1.22,
            Material::Nylon => 1.15,
            Material::Motor => 6.5,
        }
    }
}

/// Where a part comes from; also the order of the parts list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// Has to be machined; there is a drawing.
    Made,
    Bought,
    Screw,
}

impl Source {
    pub fn label_zh(self) -> &'static str {
        match self {
            Source::Made => "加工件",
            Source::Bought => "外購件",
            Source::Screw => "螺絲五金",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Fixed,
    /// Moves with the carriage.
    Slide,
    /// Turns about its own Z axis, by this angle for every mm that the carriage moves to the right [rad/mm].
    Spin(f64),
}

/// Places of the carriages of X, Y and Z [mm from the middle]. A single axis is the first one.
pub type Spot = [f64; 3];

/// The axis that a part belongs to, and what carries that axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// A single axis, or X of a table. It stands still.
    X,
    /// Travels along +Y on the carriage of X.
    Y,
    /// Travels upwards on the carriage of Y.
    ZOnY,
    /// Travels upwards on a stand of its own.
    Z,
    /// Y on a stand of its own, and Z on its carriage.
    YAlone,
    ZOnYAlone,
    /// Z on the carriage of X, which nothing carries.
    ZOnX,
}

impl Of {
    /// Place of the carriage of this axis in a `Spot`.
    pub fn index(self) -> usize {
        match self {
            Of::X => 0,
            Of::Y | Of::YAlone => 1,
            Of::ZOnY | Of::Z | Of::ZOnYAlone | Of::ZOnX => 2,
        }
    }
}

#[derive(Clone)]
pub struct Part {
    pub name: String,
    pub spec: String,
    pub source: Source,
    pub material: Material,
    pub color: [f32; 3],
    pub solid: Solid,
    pub mesh: SolidMesh,
    /// Shape for collision checks if it is another one: screws without their threads.
    pub slim: Option<SolidMesh>,
    /// Outline and holes of machined parts.
    pub body: Option<Body>,
    /// Mass from a catalog [kg]; 0: from the volume.
    pub weight: f64,
}

impl Part {
    /// [kg]
    pub fn mass(&self) -> f64 {
        if self.weight > 0.0 { self.weight } else { self.mesh.volume() * self.material.density() * 1e-6 }
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub part: usize,
    pub place: Placement,
    pub motion: Motion,
    pub of: Of,
}

impl Item {
    pub fn new(part: usize, place: Placement, motion: Motion) -> Item {
        Item { part, place, motion, of: Of::X }
    }

    /// How far it is moved when the carriages stand at `pos`.
    pub fn shift(&self, pos: Spot) -> V3 {
        let own = if self.motion == Motion::Slide { pos[self.of.index()] } else { 0.0 };
        match self.of {
            Of::X => v3(own, 0.0, 0.0),
            Of::Y => v3(pos[0], own, 0.0),
            Of::ZOnY => v3(pos[0], pos[1], own),
            Of::Z => v3(0.0, 0.0, own),
            Of::YAlone => v3(0.0, own, 0.0),
            Of::ZOnYAlone => v3(0.0, pos[1], own),
            Of::ZOnX => v3(pos[0], 0.0, own),
        }
    }

    /// Placement when the carriages stand at `pos`.
    pub fn placed(&self, pos: Spot) -> Placement {
        let d = self.shift(pos);
        // the shortest tilt to the axis comes after the turn about Z
        let turn = if let Motion::Spin(per_mm) = self.motion { per_mm * pos[self.of.index()] } else { 0.0 };
        Placement { x: self.place.x + d.x, y: self.place.y + d.y, z: self.place.z + d.z, rot: self.place.rot + turn, ..self.place }
    }
}

/// How a bought part looks in the parts list and in the view.
#[derive(Clone, Copy)]
pub struct Look {
    pub material: Material,
    pub color: [f32; 3],
}

pub const SILVER: Look = Look { material: Material::Aluminium, color: [0.80, 0.82, 0.85] };
pub const URETHANE: Look = Look { material: Material::Urethane, color: [0.90, 0.58, 0.16] };
pub const NYLON: Look = Look { material: Material::Nylon, color: [0.93, 0.92, 0.86] };
pub const PROFILE: Look = Look { material: Material::Profile, color: [0.80, 0.82, 0.85] };
pub const PLATE: Look = Look { material: Material::Aluminium, color: [0.62, 0.69, 0.78] };
pub const TABLE: Look = Look { material: Material::Aluminium, color: [0.36, 0.55, 0.78] };
pub const BRIGHT: Look = Look { material: Material::Steel, color: [0.86, 0.87, 0.89] };
pub const STEEL: Look = Look { material: Material::Steel, color: [0.62, 0.64, 0.67] };
pub const BLACK_STEEL: Look = Look { material: Material::Steel, color: [0.24, 0.25, 0.28] };
pub const BRASS: Look = Look { material: Material::Brass, color: [0.85, 0.68, 0.30] };
pub const BRONZE: Look = Look { material: Material::Bronze, color: [0.76, 0.52, 0.26] };
pub const BELT: Look = Look { material: Material::Rubber, color: [0.13, 0.13, 0.14] };
pub const MOTOR: Look = Look { material: Material::Motor, color: [0.20, 0.21, 0.24] };
pub const SWITCH: Look = Look { material: Material::Plastic, color: [0.16, 0.17, 0.20] };
pub const SPIDER: Look = Look { material: Material::Plastic, color: [0.80, 0.16, 0.16] };
pub const DOG: Look = Look { material: Material::Steel, color: [0.90, 0.48, 0.18] };

/// A machined part while holes are still added.
struct Work {
    body: Body,
    name: String,
    spec: String,
    look: Look,
    motion: Motion,
}

/// What a screw goes through, one behind the other.
#[derive(Clone, Copy, Debug)]
pub enum Layer {
    /// Clearance hole in a machined part, drawn out by this vector to both sides.
    Clear(usize, V3),
    /// Thickness of a bought part, which has its hole already.
    Own(f64),
    /// Thread in a machined part, used up to this depth.
    Tap(usize, f64),
    /// Thread that is there already, with its depth.
    Thread(f64),
    Nut,
    /// Slot nut in a profile.
    SlotNut(Series),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Head {
    Proud,
    Flush,
    LowProud,
    LowFlush,
    /// Low head, at least this deep below the surface.
    Sunk(f64),
}

pub struct Bolt {
    m: Metric,
    low: bool,
    at: V3,
    dir: V3,
    seat: f64,
    length: f64,
    holes: Vec<(usize, V3, Vec<(Bore, f64)>, bool)>,
    /// Start of what comes behind the parts, and what it is.
    end: Option<(f64, Layer)>,
}

pub struct Asm {
    pub tol: f64,
    works: Vec<Work>,
    pub parts: Vec<Part>,
    pub items: Vec<Item>,
    /// Motion of what is added next.
    pub motion: Motion,
    /// Direction of the slots into which slot nuts go.
    pub slots: V3,
    /// Plate from which the machined parts are made.
    pub stock: Stock,
}

/// Vertices of a solid, sorted so that two parts can be compared.
fn signature(s: &Solid, turn: impl Fn(V3) -> V3) -> Vec<[i64; 3]> {
    let key = |p: V3| [p.x, p.y, p.z].map(|v| (v * 1e3 + 0.317).round() as i64);
    // the middle of an edge must not depend on its direction
    let middle = |p: &Vec<V3>| (!p.is_empty()).then(|| (p[p.len() / 2] + p[(p.len() - 1) / 2]) * 0.5);
    let mut all: Vec<_> = s.edges.iter().filter_map(|e| middle(&e.poly)).map(|p| key(turn(p))).chain(s.vertices.iter().map(|p| key(turn(*p)))).collect();
    all.sort_unstable();
    all
}

impl Bolt {
    /// The same screw, sunk to the same depth.
    pub fn same(&self, b: &Bolt) -> bool {
        (self.m.d, self.length) == (b.m.d, b.length) && (self.seat - b.seat).abs() < 1e-6
    }
}

impl Asm {
    pub fn new(tol: f64) -> Asm {
        Asm { tol, works: Vec::new(), parts: Vec::new(), items: Vec::new(), motion: Motion::Fixed, slots: V3::X, stock: Stock::A6061 }
    }

    pub fn made(&mut self, name: &str, spec: String, look: Look, body: Body) -> usize {
        let mut look = look;
        if look.material == Material::Aluminium {
            look.material = Material::Plate(self.stock);
            if stock(self.stock).steel {
                look.color = look.color.map(|c| 0.45 * c + 0.14);
            }
        }
        self.works.push(Work { body, name: name.into(), spec, look, motion: self.motion });
        self.works.len() - 1
    }

    pub fn of(tol: f64, stock: Stock) -> Asm {
        Asm { stock, ..Asm::new(tol) }
    }

    /// Takes back the machined part that was added last.
    pub fn undo(&mut self) {
        self.works.pop();
    }

    /// Boxes around everything that is there, in the middle position, with its motion.
    pub fn boxes(&self) -> Vec<(Motion, V3, V3)> {
        let around = |all: &mut dyn Iterator<Item = V3>| {
            all.fold((V3::X * f64::INFINITY, V3::X * f64::NEG_INFINITY), |(a, b), p| {
                if a.x == f64::INFINITY { (p, p) } else { (v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)), v3(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z))) }
            })
        };
        let works = self.works.iter().map(|w| (w.motion, around(&mut w.body.solid.vertices.iter().chain(w.body.solid.edges.iter().flat_map(|e| e.poly.iter())).copied())));
        let items = self.items.iter().map(|i| (i.motion, around(&mut self.parts[i.part].mesh.faces.iter().flat_map(|f| f.pts.iter()).map(|p| i.place.apply(*p)))));
        works.chain(items).map(|(m, (a, b))| (m, a, b)).collect()
    }

    /// How the plate is called in a specification.
    pub fn plate_name(&self) -> String {
        let s = stock(self.stock);
        format!("{} {}", if s.steel { "鋼板" } else { "鋁板" }, s.name)
    }

    /// A box between two corners, whose edges along `axis` are rounded.
    pub fn block(&mut self, name: &str, look: Look, axis: V3, p: V3, q: V3, r: f64) -> Result<usize, String> {
        let f = across(axis);
        let [a, b] = [p, q].map(|c| v2(c.dot(f.x), c.dot(f.y)));
        let lo = v2(a.x.min(b.x), a.y.min(b.y));
        let hi = v2(a.x.max(b.x), a.y.max(b.y));
        let along = [p.dot(axis), q.dot(axis)];
        let t = (along[0] - along[1]).abs();
        let body = Body::new(axis, Path::rounded_box(lo, hi, r), vec![], [along[0].min(along[1]), along[0].max(along[1])], self.tol)?;
        let mut sizes = [t, hi.x - lo.x, hi.y - lo.y];
        sizes.sort_by(|a, b| b.total_cmp(a));
        let what = if look.material == Material::Steel { "鋼板".into() } else { self.plate_name() };
        let spec = format!("{what} {}", sizes.map(|v| plain(v, 1)).join("×"));
        Ok(self.made(name, spec, look, body))
    }

    pub fn body(&self, i: usize) -> &Body {
        &self.works[i].body
    }

    pub fn drill(&mut self, i: usize, at: V3, dir: V3, steps: &[(Bore, f64)], through: bool) -> Result<(), String> {
        let w = &mut self.works[i];
        w.body.drill(at, dir, steps, through).map_err(|e| format!("{}：{e}", w.name))
    }

    /// Adds a bought part. Parts with the same name and spec are built once.
    pub fn bought(&mut self, name: &str, spec: &str, look: Look, at: &Frame, solid: impl FnOnce() -> Result<Solid, String>) -> Result<(), String> {
        self.add(name, spec, look, Source::Bought, at, solid, None::<fn() -> Result<Solid, String>>)
    }

    /// Mass of the bought part with this name as its catalog gives it [kg].
    pub fn weigh(&mut self, name: &str, weight: f64) {
        self.parts.iter_mut().filter(|p| p.name == name).for_each(|p| p.weight = weight);
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        name: &str,
        spec: &str,
        look: Look,
        source: Source,
        at: &Frame,
        solid: impl FnOnce() -> Result<Solid, String>,
        slim: Option<impl FnOnce() -> Result<Solid, String>>,
    ) -> Result<(), String> {
        let part = match self.parts.iter().position(|p| p.name == name && p.spec == spec) {
            Some(i) => i,
            None => {
                let mut solid = solid().map_err(|e| format!("{name} {spec}：{e}"))?;
                let mesh = mesh_solid(&mut solid)?;
                let slim = slim.map(|s| s().and_then(|mut s| mesh_solid(&mut s))).transpose()?;
                self.parts.push(Part { name: name.into(), spec: spec.into(), source, material: look.material, color: look.color, solid, mesh, slim, body: None, weight: 0.0 });
                self.parts.len() - 1
            }
        };
        self.items.push(Item::new(part, at.place(), self.motion));
        Ok(())
    }

    /// Finds a screw for these layers, or nothing if there is none or a hole does not fit.
    pub fn plan(&self, m: Metric, at: V3, dir: V3, layers: &[Layer], head: Head) -> Option<Bolt> {
        let low = matches!(head, Head::LowProud | Head::LowFlush | Head::Sunk(_));
        let flush = matches!(head, Head::Flush | Head::LowFlush | Head::Sunk(_));
        let [dk, k, _] = if low { m.low } else { m.head };
        let (end, clamped) = layers.split_last()?;
        let mut grip = 0.0;
        let mut clear = Vec::new();
        for l in clamped {
            let t = match l {
                Layer::Clear(b, half) => {
                    let p = at + dir * grip;
                    let t = self.body(*b).depth_at(p, dir)?;
                    clear.push((*b, p, *half, t));
                    t
                }
                Layer::Own(t) => *t,
                _ => return None,
            };
            grip += t;
        }
        let from = at + dir * grip;
        let mut room = f64::INFINITY;
        // how far the screw may and should reach beyond the clamped parts
        let (least, most, best) = match end {
            Layer::Tap(b, max) => {
                room = self.body(*b).depth_at(from, dir)?;
                let most = room.min(*max);
                ((0.9 * m.d).min(0.9 * most), most, 1.4 * m.d)
            }
            Layer::Thread(max) => ((0.9 * m.d).min(0.7 * max), *max, 1.4 * m.d),
            Layer::Nut => (m.nut[1] + 0.5, m.nut[1] + 12.0, 0.0),
            Layer::SlotNut(s) => {
                let s = profile(*s);
                if m.d + 0.15 > s.open {
                    return None;
                }
                (s.lip + 0.7 * s.nut[2], 0.5 * s.grid - s.core - 0.4, 0.0)
            }
            _ => return None,
        };
        let first = clear.first().filter(|_| matches!(clamped.first(), Some(Layer::Clear(..))));
        let mut seat = match head {
            Head::Sunk(deep) => k + deep,
            _ if flush => k + 0.3,
            _ => 0.0,
        };
        loop {
            if flush && first.is_none_or(|f| f.3 - seat < 2.5 - 1e-9) {
                return None;
            }
            let reach = grip - seat;
            let fitting = || LENGTHS.iter().copied().filter(|l| *l >= reach + least - 1e-9 && *l <= reach + most + 1e-9);
            if let Some(length) = fitting().find(|l| *l >= reach + best).or_else(|| fitting().last()) {
                let mut holes: Vec<_> = clear
                    .iter()
                    .enumerate()
                    .map(|(i, (b, p, half, _))| {
                        let hole = (slotted(0.5 * m.clear, *half), 0.0);
                        let steps = if i == 0 && flush { vec![(slotted(0.5 * dk + 0.4, *half), seat), hole] } else { vec![hole] };
                        (*b, *p, steps, true)
                    })
                    .collect();
                if let Layer::Tap(b, _) = end {
                    let depth = length - reach + 1.5;
                    let through = depth > room - 1.0;
                    holes.push((*b, from, vec![(round(0.5 * m.tap), if through { 0.0 } else { depth })], through));
                }
                if holes.iter().all(|(b, p, steps, through)| self.body(*b).can_drill(*p, dir, steps, *through)) {
                    let end = matches!(end, Layer::Nut | Layer::SlotNut(_)).then_some((grip, *end));
                    return Some(Bolt { m, low, at, dir, seat, length, holes, end });
                }
            }
            if !flush {
                return None;
            }
            seat += 0.5;
        }
    }

    /// Drills the holes of a planned screw and puts it in.
    pub fn put(&mut self, b: Bolt) -> Result<(), String> {
        for (i, p, steps, through) in &b.holes {
            self.drill(*i, *p, b.dir, steps, *through)?;
        }
        let tol = self.tol;
        let (x, m) = (if b.dir.x.abs() > 0.5 { V3::Y } else { V3::X }, b.m);
        let name = if b.low { "低頭內六角螺絲" } else { "內六角螺絲" };
        let at = Frame::new(b.at + b.dir * b.seat, -b.dir, x);
        self.add(
            name,
            &format!("M{}×{}", m.d, b.length),
            BLACK_STEEL,
            Source::Screw,
            &at,
            || parts::cap_screw(m, b.low, b.length, false, tol),
            Some(|| parts::cap_screw(m, b.low, b.length, true, tol)),
        )?;
        let none = None::<fn() -> Result<Solid, String>>;
        match b.end {
            Some((z, Layer::Nut)) => {
                let at = Frame::new(b.at + b.dir * z, b.dir, x);
                self.add("六角螺帽", &format!("M{}", m.d), STEEL, Source::Screw, &at, || parts::nut(m.nut[0], m.nut[1], m.tap, tol), none)
            }
            Some((z, Layer::SlotNut(series))) => {
                let s = profile(series);
                let at = Frame::new(b.at + b.dir * (z + s.lip), -b.dir, self.slots);
                // the nuts of two series differ even if their slots have the same width
                let spec = format!("M{} {}", m.d, series.label_zh());
                self.add("鋁擠型滑塊螺帽", &spec, STEEL, Source::Screw, &at, || parts::slot_nut(s.nut, m, tol), none)
            }
            _ => Ok(()),
        }
    }

    pub fn bolt(&mut self, m: Metric, at: V3, dir: V3, layers: &[Layer], head: Head) -> Result<(), String> {
        let plan = self.plan(m, at, dir, layers, head).ok_or_else(|| {
            let names = layers.iter().filter_map(|l| if let Layer::Clear(b, _) | Layer::Tap(b, _) = l { Some(self.works[*b].name.as_str()) } else { None });
            format!(
                "{} 的 M{} 螺絲在 ({:.1}, {:.1}, {:.1}) 放不下 (no room for an M{} screw)",
                names.collect::<Vec<_>>().join("／"),
                m.d,
                at.x,
                at.y,
                at.z,
                m.d
            )
        })?;
        self.put(plan)
    }

    /// Puts a screw at the first of some points where it fits.
    pub fn bolt_first(&mut self, m: Metric, points: &[V3], dir: V3, layers: &[Layer], head: Head) -> Result<Option<V3>, String> {
        for p in points {
            if let Some(plan) = self.plan(m, *p, dir, layers, head) {
                self.put(plan)?;
                return Ok(Some(*p));
            }
        }
        Ok(None)
    }

    /// Finishes the machined parts. `turned`: everything is turned by 180° about Z.
    pub fn finish(mut self, turned: bool) -> Result<(Vec<Part>, Vec<Item>), String> {
        let mut parts: Vec<Part> = Vec::new();
        let mut items = Vec::new();
        let mut known: Vec<[Vec<[i64; 3]>; 4]> = Vec::new();
        for w in self.works {
            let solid = finished(w.body.solid.clone())?;
            let f = |k: usize| solid.vertices.iter().map(move |p| [p.x, p.y, p.z][k]);
            let mid = |k: usize| 0.5 * (f(k).fold(f64::INFINITY, f64::min) + f(k).fold(f64::NEG_INFINITY, f64::max));
            let center = v3(mid(0), mid(1), mid(2));
            let mut solid = solid.mapped(&Frame::new(-center, V3::Z, V3::X));
            let own = signature(&solid, |p| p);
            // the same part may be there already, perhaps turned over
            let turns = [(V3::Z, V3::X), (V3::Z, -V3::X), (-V3::Z, V3::X), (-V3::Z, -V3::X)];
            let same = parts.iter().zip(&known).enumerate().find_map(|(i, (p, k))| {
                let turned = k.iter().position(|k| *k == own).filter(|_| p.name == w.name && p.spec == w.spec);
                turned.map(|t| (i, turns[t]))
            });
            let (part, (z, x)) = match same {
                Some(found) => found,
                None => {
                    // meshing takes the points out of the edges
                    known.push(turns.map(|(z, x)| {
                        let f = Frame::new(V3::ZERO, z, x);
                        signature(&solid, |q| f.dir(q))
                    }));
                    let mesh = mesh_solid(&mut solid)?;
                    let Look { material, color } = w.look;
                    parts.push(Part { name: w.name, spec: w.spec, source: Source::Made, material, color, solid, mesh, slim: None, body: Some(w.body), weight: 0.0 });
                    (parts.len() - 1, turns[0])
                }
            };
            items.push(Item::new(part, Frame::new(center, z, x).place(), w.motion));
        }
        let first = parts.len();
        parts.append(&mut self.parts);
        items.extend(self.items.into_iter().map(|i| Item { part: i.part + first, ..i }));
        if turned {
            for i in &mut items {
                let (o, z, x) = (i.place.apply(V3::ZERO), i.place.apply_dir(V3::Z), i.place.apply_dir(V3::X));
                let half = |p: V3| v3(-p.x, -p.y, p.z);
                i.place = Placement::facing(half(o), half(z), half(x));
                if let Motion::Spin(per_mm) = &mut i.motion {
                    *per_mm = -*per_mm;
                }
            }
        }
        Ok((parts, items))
    }
}
