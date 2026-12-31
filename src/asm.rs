//! The store of an assembly: parts, where they are and how they move, and the screws that hold them.

use crate::brep::Solid;
use crate::catalog::*;
use crate::geom::*;
use crate::mesh::{SolidMesh, mesh_solid};
use crate::params::{Series, Stock};
use crate::parts;
use crate::solids::*;

/// Dimensions of a seated locating pin. The projection includes any spacer.
pub(crate) struct LocatingPin {
    pub diameter: f64,
    pub depth: f64,
    pub projection: f64,
    pub clearance: f64,
}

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
    /// A telescoping section moves a fraction of the carriage travel.
    Section(f64),
    /// A pair of crossed links opens in the local XY plane. Each link turns
    /// about its center; its outer pin follows the changing transverse span.
    Scissor {
        follow: f64,
        pitch: f64,
        length: f64,
        gaps: f64,
        branch: f64,
        joint: bool,
    },
    /// Centered on its own local Z axis, which runs from the end plate to the carriage.
    /// The value is its length in the middle position.
    Bellows(f64),
    /// Turns about its own Z axis, by this angle for every mm that the carriage moves to the right [rad/mm].
    Spin(f64),
    /// Moves with the carriage and turns like `Spin`: the pinion on a rack.
    Roll(f64),
}

impl Motion {
    /// Travels with the carriage.
    pub fn rides(self) -> bool {
        matches!(self, Motion::Slide | Motion::Roll(_))
    }

    /// Turn for every mm that the carriage moves [rad/mm].
    pub fn rate(self) -> Option<f64> {
        if let Motion::Spin(v) | Motion::Roll(v) = self { Some(v) } else { None }
    }

    /// Fraction of carriage travel followed by the center of mass.
    pub fn follow(self) -> f64 {
        match self {
            Motion::Fixed | Motion::Spin(_) => 0.0,
            Motion::Slide | Motion::Roll(_) => 1.0,
            Motion::Section(f) => f,
            Motion::Scissor { follow, .. } => follow,
            Motion::Bellows(_) => 0.5,
        }
    }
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

    /// Translation from the carrying axes and the part's fraction of its own stroke.
    fn travel(&self, pos: Spot) -> V3 {
        let own = self.motion.follow() * pos[self.of.index()];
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

    /// Undo the link's initial turn to recover the frame pointing from
    /// the fixed end towards the carriage. Pins already use that frame.
    fn scissor_frame(&self, pitch: f64, length: f64, branch: f64, joint: bool) -> (V3, V3, f64) {
        let initial = if joint { 0.0 } else { branch * (pitch / length).clamp(-1.0, 1.0).acos() };
        let [along, across, _] = Placement { rot: self.place.rot - initial, ..self.place }.frame();
        (along, across, initial)
    }

    /// Translation and additional turn about local Z. The placement already
    /// includes the motor-end reversal and any tilt of the assembled axis.
    fn movement(&self, pos: Spot) -> (V3, f64) {
        let travel = self.travel(pos);
        let k = self.of.index();
        let stroke = pos[k];
        match self.motion {
            Motion::Spin(rate) | Motion::Roll(rate) => (travel, rate * stroke),
            Motion::Scissor { pitch, length, gaps, branch, joint, .. } if stroke != 0.0 => {
                let (along, across, initial) = self.scissor_frame(pitch, length, branch, joint);
                let next = pitch + [along.x, along.y, along.z][k] * stroke / gaps;
                if joint {
                    let span = |p: f64| ((length - p) * (length + p)).max(0.0).sqrt();
                    (travel + across * (0.5 * branch * (span(next) - span(pitch))), 0.0)
                } else {
                    (travel, branch * (next / length).clamp(-1.0, 1.0).acos() - initial)
                }
            }
            _ => (travel, 0.0),
        }
    }

    /// Bounds over the full stroke relative to a moving frame. Corners of a
    /// rotating link can reach their furthest point between the two limits.
    pub(crate) fn scissor_sweep(&self, mesh: &SolidMesh, way: Spot, own: V3) -> Option<(V3, V3)> {
        let Motion::Scissor { pitch, length, gaps, branch, joint, .. } = self.motion else { return None };
        let k = self.of.index();
        if way[k] == 0.0 { return None; }
        let axis = [V3::X, V3::Y, V3::Z][k];
        let (along, across, _) = self.scissor_frame(pitch, length, branch, joint);
        let step = along.dot(axis) * way[k] / gaps;
        let relative = self.travel(way) - own;
        let slide = axis * relative.dot(axis);
        let carried = relative - slide;
        let pad = v3(carried.x.abs(), carried.y.abs(), carried.z.abs());
        // Over normalized stroke q in [-1,1], every coordinate has form
        // a*q + b*sqrt(length² - (pitch + step*q)²) plus a constant.
        let span = |p: f64| ((length - p) * (length + p)).max(0.0).sqrt();
        let mid = span(pitch);
        let range = |center: f64, a: f64, b: f64| {
            let at = |q: f64| center + a * q + b * (span(pitch + step * q) - mid);
            let (left, right) = (at(-1.0), at(1.0));
            let (mut lo, mut hi) = (left.min(right), left.max(right));
            let rate = b * step;
            if rate != 0.0 {
                // There is at most one interior point with zero derivative.
                let p = length * rate.signum() * a / a.hypot(rate);
                let q = (p - pitch) / step;
                if q.abs() < 1.0 {
                    let value = at(q);
                    lo = lo.min(value);
                    hi = hi.max(value);
                }
            }
            (lo, hi)
        };
        let to = self.place.mover();
        let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = -lo;
        for &p in mesh.faces.iter().flat_map(|f| &f.pts) {
            let (a, b) = if joint {
                (slide, across * (0.5 * branch))
            } else {
                (slide + (along * p.x + across * p.y) * (step / length), (across * p.x - along * p.y) * (branch / length))
            };
            let c = to(p);
            let (x, y, z) = (range(c.x, a.x, b.x), range(c.y, a.y, b.y), range(c.z, a.z, b.z));
            lo = v3(lo.x.min(x.0), lo.y.min(y.0), lo.z.min(z.0));
            hi = v3(hi.x.max(x.1), hi.y.max(y.1), hi.z.max(z.1));
        }
        Some((lo - pad, hi + pad))
    }

    /// How far it is moved when the carriages stand at `pos`.
    pub fn shift(&self, pos: Spot) -> V3 {
        self.movement(pos).0
    }

    /// Length factor of the pleats, including a left-hand motor and the world orientation of the axis.
    pub fn stretch(&self, pos: Spot) -> f64 {
        let Motion::Bellows(mid) = self.motion else { return 1.0 };
        let k = self.of.index();
        let dir = self.place.axis;
        1.0 + [dir.x, dir.y, dir.z][k] * pos[k] / mid
    }

    /// Change in half-extent of a flexible cover along its world axis.
    pub(crate) fn growth(&self, pos: Spot) -> V3 {
        if matches!(self.motion, Motion::Bellows(_)) { self.place.axis * (0.5 * pos[self.of.index()]) } else { V3::ZERO }
    }

    /// Point transform including changes in length, for the view and collision checks.
    pub fn mover(&self, pos: Spot) -> impl Fn(V3) -> V3 + use<> {
        let place = self.placed(pos);
        let stretch = self.stretch(pos);
        let [x, y, z] = place.frame();
        let to = v3(place.x, place.y, place.z);
        move |p| x * p.x + y * p.y + z * (stretch * p.z) + to
    }

    /// Placement when the carriages stand at `pos`.
    pub fn placed(&self, pos: Spot) -> Placement {
        let (d, turn) = self.movement(pos);
        // the shortest tilt to the axis comes after the turn about Z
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
    /// A stop extension with a tapped front and a stud in the end plate (plate, length, diameter).
    StopPost(usize, f64, f64),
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
    holes: Vec<(usize, V3, Vec<(Bore, f64)>, bool, Option<f64>)>,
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

    pub(crate) fn body_mut(&mut self, i: usize) -> &mut Body {
        &mut self.works[i].body
    }

    pub(crate) fn tap(&mut self, i: usize, at: V3, dir: V3, m: Metric, depth: f64) -> Result<(), String> {
        self.drill(i, at, dir, &[(round(0.5 * m.tap), depth)], false)?;
        self.body_mut(i).cuts.last_mut().unwrap().thread_mm = Some(m.d);
        Ok(())
    }

    /// Try the candidate positions in order. Only the bore gets bottom clearance.
    pub(crate) fn locating_pin(&mut self, host: usize, name: &str, points: impl Iterator<Item = V3>, dir: V3, pin: &LocatingPin) -> Result<V3, String> {
        let LocatingPin { diameter, depth, projection, clearance } = *pin;
        let steps = [(round(0.5 * diameter), depth + clearance)];
        let Some(at) = points.into_iter().find(|p| self.body(host).can_drill(*p, dir, &steps, false)) else {
            return Err(format!("{}找不到可避開既有孔位的{name}安裝位置（Ø{diameter}，埋入 {depth} mm），請減小銷徑、縮短埋入深度或調整板件尺寸。", self.works[host].name));
        };
        self.drill(host, at, dir, &steps, false)?;
        self.works[host].body.cuts.last_mut().unwrap().locating_pin = true;
        let length = projection + depth;
        let spec = format!("PIN Ø{diameter}×{}，埋入 {depth} mm，孔底間隙 {clearance} mm", plain(length, 8));
        let origin = Frame::new(at - dir * projection, dir, V3::X);
        let tol = self.tol;
        self.bought(name, &spec, STEEL, &origin, || parts::turned(&[(diameter, length)], [None, None], tol))?;
        Ok(at)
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
        // A small remaining deficit leaves too little stock for a tapped post.
        // Pass a longer screw through a plain shim into the original end plate.
        if let Layer::StopPost(plate, long, _) = *end && long < 16.0 {
            let mut stack = clamped.to_vec();
            stack.push(Layer::Own(long));
            stack.push(Layer::Tap(plate, self.body(plate).depth_at(from + dir * long, dir)? - 2.0));
            let mut bolt = self.plan(m, at, dir, &stack, head)?;
            bolt.end = Some((grip, *end));
            return Some(bolt);
        }
        let mut room = f64::INFINITY;
        // how far the screw may and should reach beyond the clamped parts
        let (least, most, best) = match end {
            Layer::Tap(b, max) => {
                room = self.body(*b).depth_at(from, dir)?;
                let most = room.min(*max);
                ((0.9 * m.d).min(0.9 * most), most, 1.4 * m.d)
            }
            Layer::Thread(max) => ((0.9 * m.d).min(0.7 * max), *max, 1.4 * m.d),
            Layer::StopPost(_, _, _) => (0.9 * m.d, 2.0 * m.d, 1.4 * m.d),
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
                        (*b, *p, steps, true, None)
                    })
                    .collect();
                if let Layer::Tap(b, _) = end {
                    let depth = length - reach + 1.5;
                    let through = depth > room - 1.0;
                    holes.push((*b, from, vec![(round(0.5 * m.tap), if through { 0.0 } else { depth })], through, Some(m.d)));
                }
                if let Layer::StopPost(plate, long, _) = end {
                    holes.push((*plate, from + dir * *long, vec![(round(0.5 * m.tap), m.d + 1.5)], false, Some(m.d)));
                }
                if holes.iter().all(|(b, p, steps, through, _)| self.body(*b).can_drill(*p, dir, steps, *through)) {
                    let end = matches!(end, Layer::Nut | Layer::SlotNut(_) | Layer::StopPost(..)).then_some((grip, *end));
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
        for (i, p, steps, through, thread) in &b.holes {
            self.drill(*i, *p, b.dir, steps, *through)?;
            self.body_mut(*i).cuts.last_mut().unwrap().thread_mm = *thread;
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
            Some((z, Layer::StopPost(_, long, diameter))) => {
                let at = Frame::new(b.at + b.dir * z, b.dir, x);
                if long < 16.0 {
                    let spec = format!("Ø{}×{}，通孔 Ø{}", plain(diameter, 1), plain(long, 6), m.clear);
                    return self.add("擋塊間隔墊片", &spec, STEEL, Source::Bought, &at, || parts::ring(m.clear, diameter, long, tol), none);
                }
                let make = |stud| parts::turned(&[(diameter, long), (stud, m.d)], [Some((m, 2.0 * m.d + 1.5)), None], tol);
                // The two ends may use slightly different lengths. The purchase
                // spec is also the solid cache key, so keep the shim precision.
                let spec = format!("Ø{}×{} M{} 公母牙", plain(diameter, 1), plain(long, 6), m.d);
                self.add("擋塊延長柱", &spec, STEEL, Source::Bought, &at, || make(m.d), Some(|| make(m.tap - 0.1)))
            }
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
        self.bolt_with_length(m, at, dir, layers, head).map(|_| ())
    }

    /// Installs a bolt and reports the actual catalogue length selected by the planner.
    pub(crate) fn bolt_with_length(&mut self, m: Metric, at: V3, dir: V3, layers: &[Layer], head: Head) -> Result<f64, String> {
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
        let length = plan.length;
        self.put(plan)?;
        Ok(length)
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
                if let Motion::Spin(per_mm) | Motion::Roll(per_mm) = &mut i.motion {
                    *per_mm = -*per_mm;
                }
            }
        }
        Ok((parts, items))
    }
}
