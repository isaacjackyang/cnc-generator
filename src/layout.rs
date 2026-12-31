//! Lays out an axis: where everything goes and which holes the machined parts get.
//!
//! X is the direction of travel, the front is -Y, Z points up; the top of the base is at z = 0. Everything is laid out with the motor
//! at +X. For a motor on the left it is turned by 180° at the end.

use crate::asm::*;
use crate::catalog::*;
pub use crate::cover::{CoverBolt, CoverDims};
use crate::geom::*;
use crate::params::*;
use crate::parts;
use crate::solids::*;

type Done = Result<(), String>;

fn datum_direction(center: f64, side: DatumSide) -> f64 {
    if side == DatumSide::Inward { -center.signum() } else { center.signum() }
}

/// Effective distances measured from the two edges of the host plate [mm].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibDims {
    pub length: f64,
    pub tail: f64,
    pub motor: f64,
}

impl RibDims {
    fn resolve(spec: RibSpan, plate: f64, standard: f64, name: &str) -> Result<Self, String> {
        let (tail, motor) = match spec.mode {
            RibMode::Auto => (0.5 * (plate - standard), 0.5 * (plate - standard)),
            RibMode::Length => {
                let gap = 0.5 * (plate - spec.length);
                (gap + spec.offset, gap - spec.offset)
            }
            RibMode::Ends => (spec.tail, spec.motor),
        };
        if tail < -1e-8 || motor < -1e-8 || plate - tail - motor < 1.0 - 1e-8 {
            return Err(format!("{name}長 {} mm，凸邊須留在板內且長度至少 1 mm，請調整凸邊長度、偏移或兩端退縮量（rib）", plain(plate, 3)));
        }
        let (tail, motor) = (tail.max(0.0), motor.max(0.0));
        Ok(Self { length: plate - tail - motor, tail, motor })
    }

    fn bounds(self, plate: f64) -> [f64; 2] {
        [self.tail - 0.5 * plate, 0.5 * plate - self.motor]
    }

}

/// Main dimensions, for the summary, the drawing and the calculation [mm].
#[derive(Clone, Debug, Default)]
pub struct Dims {
    /// Travel available to the user and the full end plate gap minus the carriage.
    pub usable_travel: f64,
    pub mechanical_travel: f64,
    /// From the middle of the travel to where the stops are compressed or the carriage touches an end plate.
    pub reach: f64,
    /// Total travel reserved for the covers in addition to the two end allowances.
    pub cover_extra: f64,
    /// Working midpoint relative to the base center on the assembled axis (+X right).
    pub travel_center: f64,
    pub base_length: f64,
    pub base_width: f64,
    pub base_height: f64,
    /// Center distance between guides, or from the single guide to the screw.
    pub spacing: f64,
    /// Screw center relative to the middle of the base, including the turn for a left motor.
    pub screw_y: f64,
    pub carriage: [f64; 3],
    /// Total reach below the carriage, including any block spacers.
    pub block_datum_drop: f64,
    pub rail_rib: Option<RibDims>,
    pub block_rib: Option<RibDims>,
    /// Resolved pin setbacks [tail, motor] for each reference rail or block.
    pub rail_pin_offsets: Vec<[f64; 2]>,
    pub block_pin_offsets: Vec<[f64; 2]>,
    /// Per-end way cover, if installed.
    pub cover: Option<CoverDims>,
    /// Underside of the carriage and middle of the screw or pulley above the base.
    pub carriage_z: f64,
    pub drive_z: f64,
    pub end_thickness: f64,
    /// Teeth of the pulleys of the belt that moves the carriage.
    pub pulley_teeth: u32,
    /// Teeth on the motor and on the driven shaft, and the distance of the shafts; 0 for a direct drive.
    pub offset_teeth: [u32; 2],
    pub offset_distance: f64,
    pub module: f64,
    /// Turns of the motor per turn of the screw or pulley.
    pub ratio: f64,
    pub closed_belt: u32,
    /// Shaft coupling: outer diameter, length and rated torque [N·m]; 0 if there is none.
    pub coupler: [f64; 3],
    /// One-piece motor mount with the automatic dimensions filled in, when fitted.
    pub bracket: Option<MotorBracket>,
    /// Selected M5 mounting screw length, excluding its head [mm].
    pub mount_bolt: f64,
    /// Between the bearings of the screw, or between the supports of the shafts.
    pub free_length: f64,
    pub belt_length: f64,
    /// Bearing blocks: length, and from the middle of the carriage to the middle of the outermost ones; 0 for a single one.
    pub block_length: f64,
    pub block_shift: f64,
    /// Stops at the ends: size, length, and area that touches the carriage [mm²]; 0 without stops. There are two at each end.
    pub stop: [f64; 3],
    /// Grid cells across one profile of the base, and number of profiles; 0 for a plate.
    pub cells: u32,
    pub profiles: usize,
    pub rack: Option<RackDims>,
}

/// Rack on the side of the base and its pinion.
#[derive(Clone, Debug)]
pub struct RackDims {
    pub module: f64,
    pub tooth: RackTeeth,
    /// Helix angle [°], and pressure angle in the section along the travel [rad].
    pub helix: f64,
    pub pressure: f64,
    /// Pinion: name of the one in the catalog, teeth and radius of its pitch circle.
    pub pinion: String,
    pub teeth: u32,
    pub radius: f64,
    /// Length of the rack with all of its pieces, and what they are.
    pub length: f64,
    pub bars: Vec<String>,
    /// From the middle of the carriage to the middle of the teeth, across the travel.
    pub offset: f64,
}

impl RackDims {
    /// Push along the motor shaft [N]. Both halves of herringbone teeth balance each other.
    pub fn axial(&self, force: f64) -> f64 {
        if self.tooth == RackTeeth::Helical { force * self.helix.to_radians().tan() } else { 0.0 }
    }
}

impl Dims {
    /// Width of the region for symmetric supports about the working midpoint.
    pub(crate) fn centered_span(&self) -> f64 {
        self.base_length - 2.0 * self.travel_center.abs()
    }
}

/// A place below the base where something else is screwed to it: four screws at `c ± a` along the axis and `± b` across it.
#[derive(Clone, Debug)]
pub struct Pad {
    pub c: f64,
    /// The first one that fits is taken.
    pub a: Vec<f64>,
    pub b: [f64; 2],
}

/// Screw holes to other machines, in the frame of the axis.
#[derive(Clone, Debug)]
pub struct Links {
    /// Threads M5 in the carriage for its load, and their depth.
    pub payload: Vec<V3>,
    pub payload_depth: f64,
    /// Below the base, with the screw and what it goes into.
    pub seats: Vec<V3>,
    pub seat_screw: Metric,
    pub seat_layer: Layer,
    pub port: Option<PortAt>,
}

/// How an axis is linked to a second one that runs in parallel, so that one motor moves both.
#[derive(Clone, Debug)]
pub struct Port {
    pub link: Link,
    /// The motor sits on this axis; the other one is driven by the link only.
    pub motor: bool,
    /// Direction to the other axis, in the frame of this one.
    pub towards: V3,
    /// Long belt: its model and the teeth of its pulleys.
    pub belt: Belt,
    pub teeth: u32,
    /// Long shaft: the coupling to it.
    pub coupler: CouplerSize,
    /// Diameter of the long shaft.
    pub shaft: f64,
}

/// Where the link begins, in the frame of the axis.
#[derive(Clone, Copy, Debug)]
pub struct PortAt {
    /// Belt: its edge in the middle of the pulley. Shaft: where the coupling begins.
    pub at: V3,
    /// Belt: across its width. Shaft: along it, away from the axis.
    pub dir: V3,
    /// Turning vector for a carriage that moves to +X [rad/mm].
    pub omega: V3,
    /// Diameter of the shaft that is linked.
    pub bore: f64,
}

pub struct Layout {
    pub parts: Vec<Part>,
    pub items: Vec<Item>,
    pub dims: Dims,
    pub notes: Vec<String>,
    /// With or without its brake, as it is ordered.
    pub motor: MotorSize,
    pub links: Links,
}

/// Guide blocks with what has to be known of them.
struct Block {
    width: f64,
    length: f64,
    /// Holes across and along, their screw and depth.
    holes: [f64; 2],
    screw: Metric,
    depth: f64,
    /// Lowest underside of the carriage, and top of the block below it.
    least: f64,
    /// Half of the width that the guide takes up on the base.
    foot: f64,
}

struct Lay<'a> {
    s: &'a AxisSpec,
    a: Asm,
    d: Dims,
    notes: Vec<String>,
    /// 1 with the motor at the right, -1 at the left.
    k: f64,
    /// Side of the motor, 1 is +Y.
    fy: f64,
    block: Block,
    motor: MotorSize,
    /// Lateral offset and both heights of the original motor plate screws.
    standoffs: [f64; 3],
    /// Half of the base length.
    xe: f64,
    /// Inner side of the brackets of the switches.
    y1: f64,
    bases: Vec<usize>,
    base_y: Vec<f64>,
    cells: u32,
    carriage: usize,
    ends: [usize; 2],
    payload: Vec<V3>,
    port: Option<&'a Port>,
    port_at: Option<PortAt>,
    /// Bar between the base and a rack; 0 without one. Radius of the pitch circle of the pinion.
    shim: f64,
    pinion: Option<Pinion>,
    /// For the idler of a long belt: the plate it sits on with the middle of the pulley on it, the way out, and the side of the idler.
    tighten: Option<Tighten>,
}

/// Radius of the smooth idler that tightens a long belt, and how wide its bracket is.
const ROLLER: f64 = 11.0;
const BRACKET: f64 = 30.0;
/// Maximum tap into the edge of the carriage for the limit-switch dog [mm].
const DOG_TAP_DEPTH: f64 = 8.0;

pub(crate) fn up_to(v: f64, step: f64) -> f64 {
    (v / step - 1e-9).ceil() * step
}

/// Wheels of an offset drive.
struct Gearing {
    /// Teeth on the motor and on the driven shaft, their distance, and the teeth of a closed belt.
    z: [u32; 2],
    c: f64,
    closed: u32,
    module: f64,
    /// Width of the wheels and of their hubs, and radius of the driven one with its flanges.
    width: f64,
    hub: f64,
    outer: f64,
}

/// A motor in line with a shaft, behind a coupler.
struct Inline {
    /// Plate that carries the motor, with its thickness.
    mount: usize,
    thick: f64,
    /// Middle of the shaft on that plate; `w` points to the motor, `v` across it.
    o: V3,
    w: V3,
    v: V3,
    /// Third direction, and both places of the spacers along it.
    t: V3,
    ts: [f64; 2],
    /// Where the coupler starts, and the diameter of the shaft in it.
    start: f64,
    bore: f64,
    spin: f64,
}

/// Axes of the wheels of an offset drive.
struct Fold {
    mount: usize,
    /// Spacers below the plate, and half the side of the square that they have to leave free.
    lift: f64,
    keep: f64,
    /// Middle of the driven shaft on the face where the plate sits; `w` points away from it, `u` to the motor.
    o: V3,
    w: V3,
    u: V3,
    /// Extent of the plate against `u` and to both sides.
    back: f64,
    half: f64,
    /// Radius of the opening for the shaft, its diameter and the smallest distance to the motor.
    opening: f64,
    bore: f64,
    spin: f64,
}

/// Where the idler of a long belt goes.
struct Tighten {
    mount: usize,
    /// Point on the plate in line with the shaft; `w` points away from the plate, `side` across the belt.
    o: V3,
    w: V3,
    side: V3,
    /// How much farther out the pulley sits than right on the plate, and half the side of what lies around the shaft.
    lift: f64,
    keep: f64,
}

impl Lay<'_> {
    fn note(&mut self, text: String) {
        if !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }

    /// Thickness of the plate of an offset motor.
    fn fold_plate(&self) -> f64 {
        if self.motor.size < 70.0 { 8.0 } else { 10.0 }
    }

    fn motor_length(&self) -> f64 {
        if self.s.motor.length > 0.0 { self.s.motor.length } else { self.motor.length }
    }

    /// Bottom of the base.
    fn low(&self) -> f64 {
        -self.d.base_height
    }

    /// The usable flank ends at the raceway or at the top of the SBR foot.
    fn check_rail_datum(&self, rise: f64) -> Result<f64, String> {
        let (max_rise, clear) = match self.s.guide.kind {
            GuideKind::Rail => {
                let r = rail(self.s.guide.rail);
                let limit = if self.s.base.shoulder_kind == DatumKind::Pin { r.h1 - 0.2 } else { r.h1 };
                (limit.min(0.4 * r.hr), r.h1)
            }
            GuideKind::Shaft => (self.s.guide.sbr_support().t, f64::INFINITY),
        };
        if rise > max_rise + 1e-9 {
            return Err(format!("導軌承靠凸高 {rise} mm 超出導軌底部可用高度，請降至 {} mm 以下 (base.shoulder_height is too high for this guide)", plain(max_rise, 3)));
        }
        Ok(clear)
    }

    /// Mill both guide seats into the same plate, referenced from the actual feet.
    fn shouldered_base(&mut self, rise: f64, clear: f64) -> Result<usize, String> {
        let b = &self.s.base;
        let width = b.shoulder_width;
        let (l, w, h) = (self.d.base_length, self.d.base_width, self.d.base_height);
        let span = self.d.rail_rib.unwrap();
        let (x, y) = (span.bounds(l), 0.5 * w);
        let mut profiles = Vec::new();
        let mut reliefs = Vec::new();
        let details = self.s.machining.base;
        let mut section = vec![v2(-y, -h), v2(y, -h), v2(y, 0.0)];
        let centers: Vec<_> = self.guide_centers().collect();
        // Travel along the top surface from +Y to -Y, including a single offset rail.
        for center in centers.into_iter().rev() {
            let direction = datum_direction(center, self.s.base.shoulder_side);
            let face = center + direction * self.block.foot;
            let at = |u: f64, z| v2(face + direction * u, z);
            let margin = y - face.abs().max(at(width, 0.0).x.abs());
            if details.corner.clips(false, span.tail.min(span.motor), margin) {
                return Err("底板凸邊超出四角輪廓，請增加退縮量或底板寬度（machining.base.corner）".into());
            }
            // There is 0.5 mm between the rail flank and the inside of the block.
            // Keep the full datum height there and relieve the rest under a low block (MGN9).
            let top = rise.min(clear - b.shoulder_clearance);
            if top < 0.05 - 1e-9 {
                return Err("滑塊底部間隙過大，避讓後的凸邊高度至少需 0.05 mm（base.shoulder_clearance）".into());
            }
            let mut edge = details.root.flank(face, direction, 0.0, rise, width, top)?;
            if details.root.enabled {
                reliefs.push(details.root.relief(x, face, direction, false));
            }
            if top < rise - 1e-9 {
                if b.shoulder_land >= width {
                    return Err("貼軌保留寬必須小於凸邊寬度（base.shoulder_land）".into());
                }
                edge.push(at(b.shoulder_land, rise));
                edge.push(at(b.shoulder_land, top));
            }
            edge.extend([at(width, top), at(width, 0.0)]);
            if direction > 0.0 {
                edge.reverse();
            }
            profiles.push(edge.iter().rev().copied().collect());
            section.extend(edge);
        }
        section.push(v2(-y, 0.0));
        let section = Path::polygon(&section);
        let outline = details.corner.outline(l, w, false)?;
        let solid = if span.tail == 0.0 && span.motor == 0.0 && details.corner.size(false) == 0.0 {
            plate(&section, &[], x, self.a.tol)?.mapped(&across(V3::X))
        } else {
            ribbed_plate(&outline, [-h, 0.0], true, x, &profiles, self.a.tol)?
        };
        let mut body = Body::of(solid, self.a.tol);
        body.outline = outline;
        body.rib_x = Some(x);
        body.end_section = Some(section);
        body.reliefs = reliefs;
        body.z = [-h, 0.0];
        let side = self.s.base.shoulder_side.label_zh();
        let spec = format!("{} {}×{}×{}　{side}承靠邊 {} 條，寬 {} 凸 {}，總高 {}，長 {}，尾退 {}，馬達退 {}",
            self.a.plate_name(), plain(l, 3), plain(w, 3), plain(h, 3), self.s.guide_count(), width, plain(rise, 3), plain(h + rise, 3),
            plain(span.length, 3), plain(span.tail, 3), plain(span.motor, 3));
        Ok(self.a.made("底板", spec, SILVER, body))
    }

    fn base(&mut self) -> Done {
        let (l, w, h, tol) = (self.d.base_length, self.d.base_width, self.d.base_height, self.a.tol);
        if self.s.base.kind == BaseKind::Plate {
            self.a.stock = self.s.base.material;
            let rise = self.s.rail_shoulder_height();
            let clear = self.check_rail_datum(rise)?;
            let b = if rise > 0.0 && self.s.base.shoulder_kind == DatumKind::Rib {
                self.shouldered_base(rise, clear)?
            } else if self.s.machining.base.corner.size(false) != 0.0 {
                let path = self.s.machining.base.corner.outline(l, w, false)?;
                let body = Body::new(V3::Z, path, vec![], [-h, 0.0], tol)?;
                let spec = format!("{} {}×{}×{}", self.a.plate_name(), plain(l, 3), plain(w, 3), plain(h, 3));
                self.a.made("底板", spec, SILVER, body)
            } else {
                self.a.block("底板", SILVER, V3::Z, v3(-0.5 * l, -0.5 * w, -h), v3(0.5 * l, 0.5 * w, 0.0), 0.0)?
            };
            self.a.stock = self.s.plates;
            self.bases.push(b);
            return Ok(());
        }
        let (g, series) = (profile(self.s.base.series).grid, self.s.base.series);
        for y in self.base_y.clone() {
            let (path, inner) = parts::profile_path(series, self.cells, self.s.base.high);
            let at = v2(y, 0.0);
            let inner = inner.into_iter().map(|p| p.moved(at)).collect();
            let body = Body::new(V3::X, path.moved(at), inner, [-0.5 * l, 0.5 * l], tol)?;
            let known = catalog_section(series, self.cells, self.s.base.high).map_or(String::new(), |k| format!("（{}）", k.name));
            let spec = format!("{} {}×{}{known} L={}", series.label_zh(), g * self.s.base.high as f64, g * self.cells as f64, plain(l, 1));
            self.bases.push(self.a.made("鋁擠型底座", spec, PROFILE, body));
        }
        Ok(())
    }

    /// Layer of the base below a point, for screws from above.
    fn into_base(&self, y: f64) -> Layer {
        if self.s.base.kind == BaseKind::Plate {
            return Layer::Tap(self.bases[0], 14.0);
        }
        let _ = y;
        Layer::SlotNut(self.s.base.series)
    }

    /// Local screw coordinate before the final turn for a left motor.
    fn screw_y(&self) -> f64 {
        self.d.screw_y * self.k
    }

    /// A single guide is on the negative Y side in the construction frame.
    fn guide_offset(&self) -> f64 {
        self.d.spacing / self.s.guide_count() as f64 - self.screw_y()
    }

    fn guide_centers(&self) -> impl Iterator<Item = f64> + use<> {
        let y = self.guide_offset();
        [-y, y].into_iter().take(self.s.guide_count() as usize)
    }

    /// Only one row of blocks is the reference, even when both rails are located.
    /// Resolve left/right in the finished end view, then undo the motor reversal.
    fn block_datum(&self) -> (f64, f64) {
        let y = self.face(self.s.block_datum_rail().face()) * self.guide_offset();
        let direction = datum_direction(y, self.s.carriage.shoulder_side);
        (y + direction * 0.5 * self.block.width, direction)
    }

    fn carriage_plate(&mut self) -> Result<usize, String> {
        let [l, w, t] = self.d.carriage;
        let (z, drop) = (self.d.carriage_z, self.d.block_datum_drop);
        let c = &self.s.carriage;
        let details = self.s.machining.carriage;
        if drop == 0.0 || c.shoulder_kind != DatumKind::Rib {
            if details.corner.kind != crate::machining::Edge::Standard {
                let path = details.corner.outline(l, w, true)?;
                let body = Body::new(V3::Z, path, vec![], [z, z + t], self.a.tol)?;
                let spec = format!("{} {}×{}×{}", self.a.plate_name(), plain(l, 3), plain(w, 3), plain(t, 3));
                return Ok(self.a.made("滑台板", spec, TABLE, body));
            }
            return self.a.block("滑台板", TABLE, V3::Z, v3(-0.5 * l, -0.5 * w, z), v3(0.5 * l, 0.5 * w, z + t), 4.0);
        }
        let (face, dir) = self.block_datum();
        let y = face + dir * 0.5 * c.shoulder_width;
        let span = self.d.block_rib.unwrap();
        let length = span.length;
        let x = span.bounds(l);
        let center = 0.5 * (span.tail - span.motor);
        let edge = w * 0.5 - y.abs() - 0.5 * c.shoulder_width;
        let end = span.tail.min(span.motor);
        if details.corner.clips(true, end, edge) {
            return Err("凸邊超出滑台圓角或倒角，請增加端部退縮量或滑台寬度（carriage.rib）".into());
        }
        let rib = Path::rounded(length, c.shoulder_width, 0.0);
        let mut plate = Body::new(V3::Z, details.corner.outline(l, w, true)?, vec![], [z, z + t], self.a.tol)?;
        plate.back_rib = Some((rib.clone().moved(v2(center, y)), drop));
        if end >= details.corner.size(true).max(WALL) && !details.root.enabled {
            let at = Frame::new(v3(center, y, z), -V3::Z, V3::X);
            plate.solid = with_boss(plate.solid, &at, &[(rib, drop)], self.a.tol)?;
        } else {
            let far = face + dir * c.shoulder_width;
            let mut profile = details.root.flank(face, dir, z, z - drop, c.shoulder_width, drop)?;
            profile.extend([v2(far, z - drop), v2(far, z)]);
            if dir < 0.0 { profile.reverse(); }
            if details.root.enabled {
                plate.reliefs.push(details.root.relief(x, face, dir, true));
            }
            plate.solid = ribbed_plate(&plate.outline, plate.z, false, x, &[profile], self.a.tol)?;
        }
        let spec = format!("{} {}×{}×{}，滑塊{}承靠邊 {}×{}，下凸 {}，總厚 {}，尾退 {}，馬達退 {}",
            self.a.plate_name(), plain(l, 3), plain(w, 3), plain(t, 3), c.shoulder_side.label_zh(),
            plain(length, 3), c.shoulder_width, plain(drop, 3), plain(t + drop, 3), plain(span.tail, 3), plain(span.motor, 3));
        Ok(self.a.made("滑台板", spec, TABLE, plate))
    }

    /// Manual offsets are exact. Only automatic pins can move along X to clear a hole.
    fn pin_pair(&mut self, at: V3, length: f64, pin: &LocatingPin, upper: bool) -> Result<[f64; 2], String> {
        let (host, name, axis, settings) = if upper {
            (self.carriage, "滑塊定位銷", V3::Z, [self.s.carriage.pin_tail, self.s.carriage.pin_motor])
        } else {
            (self.bases[0], "導軌定位銷", -V3::Z, [self.s.base.pin_tail, self.s.base.pin_motor])
        };
        let (half, radius) = (0.5 * length, 0.5 * pin.diameter);
        let first = if upper { radius.max(5.0) } else { 18.0 };
        let inner = (radius + 0.5 * WALL).max(if upper { 4.0 } else { 6.0 });
        let mut actual = [0.0; 2];
        // Allocate a specified position first so the opposite automatic pin avoids it.
        let order = if settings[0] == 0.0 && settings[1] > 0.0 { [1, 0] } else { [0, 1] };
        for i in order {
            let (side, offset, end) = ([-1.0, 1.0][i], settings[i], ["尾端", "馬達端"][i]);
            // Specified centers may pass the midpoint. Keep their order, and
            // let can_drill check the actual wall between the two blind holes.
            let limit = length - actual[1 - i];
            if offset >= limit {
                return Err(format!("{name}{end}距離必須小於 {} mm，兩支銷的中心不可重合或交錯", plain(limit, 3)));
            }
            let inward = (0..).map(|j| first + j as f64).take_while(|d| half - d >= inner);
            let outward = (1..).map(|j| first - j as f64).take_while(|&d| d >= radius);
            let auto = inward.chain(outward).filter(|&d| d < limit);
            let candidates = (offset > 0.0).then_some(offset).into_iter().chain(auto.take_while(|_| offset == 0.0));
            let points = candidates.map(|d| at + V3::X * (side * (half - d)));
            let center = self.a.locating_pin(host, name, points, axis, pin).map_err(|err| {
                if offset == 0.0 { err } else {
                    format!("{name}指定的{end}位置 {offset} mm 放不下，請調整位置或改為自動。{err}")
                }
            })?;
            actual[i] = half - side * (center.x - at.x);
        }
        Ok(actual)
    }

    fn rail_pins(&mut self) -> Done {
        let b = &self.s.base;
        let rise = self.s.rail_shoulder_height();
        if rise > 0.0 && b.shoulder_kind == DatumKind::Pin {
            let pin = LocatingPin { diameter: b.pin_diameter, depth: b.pin_depth, projection: rise, clearance: b.pin_clearance };
            let radius = 0.5 * pin.diameter;
            self.a.motion = Motion::Fixed;
            for center in self.guide_centers() {
                let y = center + datum_direction(center, b.shoulder_side) * (self.block.foot + radius);
                let offsets = self.pin_pair(v3(0.0, y, 0.0), self.d.base_length, &pin, false)?;
                self.d.rail_pin_offsets.push(offsets);
            }
            if self.k < 0.0 {
                self.d.rail_pin_offsets.reverse();
            }
        }
        Ok(())
    }

    fn block_pins(&mut self) -> Done {
        let drop = self.d.block_datum_drop;
        let c = &self.s.carriage;
        if drop > 0.0 && c.shoulder_kind == DatumKind::Pin {
            let pin = LocatingPin { diameter: c.pin_diameter, depth: c.pin_depth, projection: drop, clearance: c.pin_clearance };
            let radius = 0.5 * pin.diameter;
            self.a.motion = Motion::Slide;
            let (face, dir) = self.block_datum();
            let (y, z) = (face + dir * radius, self.d.carriage_z);
            for x in self.block_centers() {
                let offsets = self.pin_pair(v3(x, y, z), self.block.length, &pin, true)?;
                self.d.block_pin_offsets.push(offsets);
            }
        }
        self.a.motion = Motion::Fixed;
        Ok(())
    }

    fn guides(&mut self) -> Done {
        let (l, tol) = (self.d.base_length, self.a.tol);
        let ys = self.guide_centers();
        match (self.s.guide.kind, self.s.guide.shaft_mount) {
            (GuideKind::Rail, _) => {
                let r = rail(self.s.guide.rail);
                let length = l - 1.0;
                // the last slot nut stays inside of the profile
                let edge = if self.s.base.kind == BaseKind::Extrusion { (0.5 * profile(self.s.base.series).nut[0]).max(6.0) } else { 6.0 };
                let n = ((length - 2.0 * edge) / r.pitch).floor().max(0.0);
                let first = 0.5 * (length - n * r.pitch);
                let holes: Vec<f64> = (0..=n as usize).map(|i| first + i as f64 * r.pitch).collect();
                for y in ys {
                    let at = Frame::new(v3(-0.5 * length, y, 0.0), V3::Z, V3::X);
                    self.a.bought("線性滑軌", &format!("{} L={}", r.rail_name, plain(length, 1)), BRIGHT, &at, || parts::rail_body(&r, length, &holes, tol))?;
                    for x in &holes {
                        let p = v3(x - 0.5 * length, y, r.hr - r.bore[1]);
                        self.a.bolt(r.rail_screw, p, -V3::Z, &[Layer::Own(p.z), self.into_base(y)], Head::Proud)?;
                    }
                }
            }
            (GuideKind::Shaft, ShaftMount::Supported) => {
                let d = self.s.guide.shaft_diameter;
                let p = self.s.guide.sbr_support();
                let length = l - 1.0;
                let n = ((length - 20.0) / p.pitch).floor().max(0.0);
                let first = 0.5 * (length - n * p.pitch);
                let holes: Vec<f64> = (0..=n as usize).map(|i| first + i as f64 * p.pitch).collect();
                for y in ys {
                    let at = Frame::new(v3(-0.5 * length, y, 0.0), V3::Z, V3::X);
                    let spec = format!("SBR{d} L={}，座寬 {}，橫距 {}，縱距 {}，每側 {} 孔", plain(length, 3), p.b, p.c, p.pitch, holes.len());
                    self.a.bought("光軸支撐座", &spec, SILVER, &at, || parts::support_body(&p, d, length, &holes, tol))?;
                    let at = Frame::new(v3(-0.5 * length, y, p.h), V3::X, V3::Y);
                    self.a.bought("光軸", &format!("Ø{d} L={}", plain(length, 1)), BRIGHT, &at, || parts::turned(&[(d, length)], [None, None], tol))?;
                    for x in &holes {
                        for side in [-0.5, 0.5] {
                            let at = v3(x - 0.5 * length, y + side * p.c, p.t);
                            self.a.bolt(p.screw, at, -V3::Z, &[Layer::Own(p.t), self.into_base(y)], Head::Proud)?;
                        }
                    }
                }
            }
            (GuideKind::Shaft, ShaftMount::Ends) => {
                let (d, te) = (self.s.guide.shaft_diameter, self.d.end_thickness);
                let m = shaft_screw(d);
                let wall = m.head[1] + 0.3 + 3.5;
                let z = self.d.carriage_z - shaft_block(d, ShaftMount::Ends)?.up;
                let length = l + 2.0 * (te - wall);
                let thread = Some((m, 3.0 * m.d));
                for y in ys {
                    let at = Frame::new(v3(-0.5 * length, y, z), V3::X, V3::Y);
                    let spec = format!("Ø{d} L={} 兩端 M{} 牙", plain(length, 1), m.d);
                    self.a.bought("光軸", &spec, BRIGHT, &at, || parts::turned(&[(d, length)], [thread, thread], tol))?;
                    for (side, end) in [(-1.0, self.ends[0]), (1.0, self.ends[1])] {
                        let dir = V3::X * side;
                        self.a.drill(end, v3(side * self.xe, y, z), dir, &[(round(0.5 * d), te - wall)], false)?;
                        self.a.bolt(m, v3(side * (self.xe + te), y, z), -dir, &[Layer::Clear(end, V3::ZERO), Layer::Thread(2.5 * m.d)], Head::Flush)?;
                    }
                }
                self.d.free_length = l;
            }
        }
        Ok(())
    }

    fn block_centers(&self) -> impl Iterator<Item = f64> + use<> {
        let (n, shift) = (self.s.guide.blocks, self.d.block_shift);
        (0..n).map(move |i| if n == 1 { 0.0 } else { shift * (2.0 * i as f64 / (n - 1) as f64 - 1.0) })
    }

    fn blocks(&mut self) -> Done {
        let tol = self.a.tol;
        let (zc, tc) = (self.d.carriage_z, self.d.carriage[2]);
        let gap = match self.s.guide.kind {
            GuideKind::Rail => zc - self.block.least,
            GuideKind::Shaft if self.s.guide.shaft_mount == ShaftMount::Supported => zc - self.block.least,
            GuideKind::Shaft => 0.0,
        };
        for y in self.guide_centers() {
            for x in self.block_centers() {
                match self.s.guide.kind {
                    GuideKind::Rail => {
                        let r = rail(self.s.guide.rail);
                        self.a.bought("滑塊", r.name, STEEL, &Frame::new(v3(x, y, 0.0), V3::Z, V3::X), || parts::rail_carriage(&r, tol))?;
                    }
                    GuideKind::Shaft => {
                        let d = self.s.guide.shaft_diameter;
                        let b = shaft_block(d, self.s.guide.shaft_mount)?;
                        let open = self.s.guide.shaft_mount == ShaftMount::Supported;
                        let z = zc - gap - b.up;
                        self.a.bought("直線軸承座", &b.name, SILVER, &Frame::new(v3(x, y, z), V3::Z, V3::X), || parts::shaft_block_body(&b, d, open, tol))?;
                        if !open {
                            let at = Frame::new(v3(x - 0.5 * b.inside, y, z), V3::X, V3::Y);
                            self.a.bought("直線軸承", &format!("LM{d}UU（含在軸承座內）"), STEEL, &at, || parts::ring(d, b.bearing, b.inside, tol))?;
                        }
                    }
                }
                let spacer = if gap > 0.1 {
                    let h = v3(0.5 * self.block.length, 0.5 * self.block.width, 0.0);
                    let c = v3(x, y, 0.0);
                    Some(self.a.block("滑塊墊塊", PLATE, V3::Z, (c - h).with_z(zc - gap), (c + h).with_z(zc), 0.0)?)
                } else {
                    None
                };
                for (i, k) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
                    let at = v3(x + 0.5 * i * self.block.holes[1], y + 0.5 * k * self.block.holes[0], zc + tc);
                    let mut layers = vec![Layer::Clear(self.carriage, V3::ZERO)];
                    layers.extend(spacer.map(|s| Layer::Clear(s, V3::ZERO)));
                    layers.push(Layer::Thread(self.block.depth));
                    self.a.bolt(self.block.screw, at, -V3::Z, &layers, Head::Flush)?;
                }
            }
        }
        Ok(())
    }

    /// Core holes in the ends of the profiles (y, z).
    fn cores(&self) -> Vec<(f64, f64)> {
        if self.s.base.kind == BaseKind::Plate {
            return Vec::new();
        }
        let g = profile(self.s.base.series).grid;
        let place = |y: f64, i: u32, k: u32| (y + g * (i as f64 - 0.5 * (self.cells as f64 - 1.0)), -g * (k as f64 + 0.5));
        self.base_y.iter().flat_map(|y| (0..self.cells).flat_map(move |i| (0..self.s.base.high).map(move |k| place(*y, i, k)))).collect()
    }

    /// Fixes the end plates to the ends of the base.
    fn end_screws(&mut self) -> Done {
        let te = self.d.end_thickness;
        for (side, end) in [(-1.0, self.ends[0]), (1.0, self.ends[1])] {
            let (x, dir) = (side * (self.xe + te), V3::X * -side);
            let mut count = 0;
            if self.s.base.kind == BaseKind::Plate {
                let (half, z) = (0.5 * self.d.base_width, 0.5 * self.low());
                let layers = [Layer::Clear(end, V3::ZERO), Layer::Tap(self.bases[0], 12.0)];
                let from = |a: f64, b: f64| {
                    let n = ((b - a).abs() / 1.5) as i32;
                    (0..=n).map(move |i| a + (b - a).signum() * 1.5 * i as f64).collect::<Vec<f64>>()
                };
                // On a narrow split axis a guide tap can cover the usual end
                // screw positions. Try further inboard before asking for a wider plate.
                let inner = if self.s.split_guide() && half < 40.0 { 0.30 } else { 0.45 };
                let mut ranges = vec![from(half - 9.0, inner * half)];
                if half > 60.0 {
                    ranges.push(from(0.2 * half, 0.42 * half));
                }
                for ys in ranges {
                    for s in [-1.0, 1.0] {
                        let points: Vec<V3> = ys.iter().map(|y| v3(x, s * y, z)).collect();
                        count += self.a.bolt_first(M5, &points, dir, &layers, Head::Flush)?.is_some() as u32;
                    }
                }
            } else {
                let p = profile(self.s.base.series);
                for (y, z) in self.cores() {
                    let layers = [Layer::Clear(end, V3::ZERO), Layer::Thread(2.5 * p.screw.d)];
                    count += self.a.bolt_first(p.screw, &[v3(x, y, z)], dir, &layers, Head::Flush)?.is_some() as u32;
                }
            }
            if count < 2 {
                return Err("端板鎖不到底座上，請把底座加寬 (no room for the screws between the end plates and the base, make the base wider)".into());
            }
        }
        Ok(())
    }

    /// Blocks on the inside of the end plates, which the edge of the carriage hits.
    fn stops(&mut self) -> Done {
        let st = self.s.stops.clone();
        if st.kind == StopKind::None {
            return Ok(());
        }
        let long = st.long();
        let sizes = if st.size > 0.0 { vec![st.size] } else { vec![20.0, 18.0, 15.0] };
        for size in sizes.iter().copied().filter(|s| *s >= long) {
            // shorter threads until all four are the same part, otherwise the longest ones
            let most = self.d.end_thickness - 2.0;
            let shorter = (0..).map(|i| most - 1.5 * i as f64).take_while(|t| *t >= 5.0);
            for (tap, last) in shorter.map(|t| (t, false)).chain([(most, true)]) {
                let Some(plans) = self.stops_of(size, long, tap)? else {
                    // no room even for the longest threads
                    if tap == most {
                        break;
                    }
                    continue;
                };
                if !last && !plans.iter().all(|(p, _)| p.same(&plans[0].0)) {
                    plans.iter().for_each(|_| self.a.undo());
                    continue;
                }
                let area = plans.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                self.d.stop = [size, long, area];
                return plans.into_iter().try_for_each(|(plan, _)| self.a.put(plan));
            }
        }
        Err(format!(
            "端板上沒有空位放 {} mm 的擋塊；請把擋塊改小（或設為自動），或把底座和滑台加寬、滑台加厚 (no room for the stops on the end plates)",
            sizes.iter().map(|s| plain(*s, 1)).collect::<Vec<_>>().join("／")
        ))
    }

    /// Four stops of this size, or nothing if they do not fit, with threads of at most `tap` in the end plates.
    /// Returns their screws, which are not yet in, and the area of each that touches the carriage.
    fn stops_of(&mut self, size: f64, long: f64, tap: f64) -> Result<Option<Vec<(Bolt, f64)>>, String> {
        let (r, st, tol) = (0.5 * size, self.s.stops.clone(), self.a.tol);
        // Stand the stops off the end plates by exactly the space reserved for the covers.
        let extras = self.d.cover.map_or([0.0; 2], |c| c.extra);
        let [lc, wc, tc] = self.d.carriage;
        let zc = self.d.carriage_z;
        let screws: &[Metric] = if size >= 30.0 { &[M6, M5, M4] } else if size >= 20.0 { &[M5, M4] } else { &[M4] };
        let boxes = self.a.boxes();
        let round_one = st.shape == StopShape::Round;
        // the part of the face that the edge of the carriage meets, without the hole for the head of the screw
        let area = |y: f64, z: f64, hole: f64| {
            let n = 60;
            let step = size / n as f64;
            let at = |i: i32| (i as f64 + 0.5) * step - r;
            let hits = |(u, v): &(f64, f64)| u.hypot(*v) > hole && (!round_one || u.hypot(*v) < r) && (y + u).abs() < 0.5 * wc && (zc..zc + tc).contains(&(z + v));
            step * step * (0..n).flat_map(|i| (0..n).map(move |k| (at(i), at(k)))).filter(hits).count() as f64
        };
        let whole = if round_one { std::f64::consts::PI * r * r } else { size * size };
        let mut chosen = Vec::new();
        for ((side, end), extra) in [(-1.0, self.ends[0]), (1.0, self.ends[1])].into_iter().zip(extras) {
            let (face, front) = (side * (self.xe - extra), side * (self.xe - extra - long));
            // what the stop would touch: everything that is fixed there, and what moves ahead of the carriage
            let in_the_way: Vec<_> = boxes
                .iter()
                .filter(|(m, a, b)| {
                    let (near, far) = if side > 0.0 { (a.x, b.x) } else { (-b.x, -a.x) };
                    if m.rides() { far > 0.5 * lc + 0.05 } else { near < self.xe - 0.01 && far > self.xe - extra - long - 0.5 }
                })
                .collect();
            let free = |y: f64, z: f64| in_the_way.iter().all(|(_, a, b)| y + r + 0.5 <= a.y || y - r - 0.5 >= b.y || z + r + 0.5 <= a.z || z - r - 0.5 >= b.z);
            let plate = self.a.body(end).solid.vertices.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[a, b], p| [[a[0].min(p.y), a[1].min(p.z)], [b[0].max(p.y), b[1].max(p.z)]]);
            let on_plate = |y: f64, z: f64| y - r >= plate[0][0] && y + r <= plate[1][0] && z - r >= plate[0][1] && z + r <= plate[1][1];
            let steps = |span: f64| (0..=span.max(0.0) as i32).map(|i| i as f64);
            let mut places: Vec<(f64, f64, f64)> = Vec::new();
            for z in steps(size).map(|v| (plate[1][1] - r).min(zc + tc) - v) {
                for y in steps(0.5 * wc - r).map(|v| 0.5 * wc - r - v).filter(|y| *y >= r + 0.5) {
                    if [y, -y].iter().all(|y| on_plate(*y, z) && free(*y, z)) {
                        places.push((y, z, area(y, z, 0.0)));
                    }
                }
            }
            // as much contact as possible, then as far outside as possible
            places.retain(|p| p.2 >= 0.3 * whole);
            places.sort_by(|a, b| b.2.total_cmp(&a.2).then(b.0.total_cmp(&a.0)));
            let mut done = false;
            for (y, z, _) in places {
                let mut plans = Vec::new();
                for y in [y, -y] {
                    let outline = if round_one { Path::circle(v2(y, z), r) } else { Path::polygon(&[v2(y - r, z - r), v2(y + r, z - r), v2(y + r, z + r), v2(y - r, z + r)]) };
                    let body = Body::new(V3::X, outline, vec![], [face.min(front), face.max(front)], tol)?;
                    let (name, what, look) = if st.kind == StopKind::Urethane { ("優力膠擋塊", "PU 90A", URETHANE) } else { ("尼龍擋塊", "PA6", NYLON) };
                    let [a, t] = [size, long].map(|v| plain(v, 1));
                    let spec = if round_one { format!("{what} Ø{a}×{t}") } else { format!("{what} {a}×{a}×{t}") };
                    let stop = self.a.made(name, spec, look, body);
                    let seat = if extra > 0.0 { Layer::StopPost(end, extra, size) } else { Layer::Tap(end, tap) };
                    let layers = [Layer::Clear(stop, V3::ZERO), seat];
                    // the head stays below the face even if the stop is compressed as far as it may be
                    let deep = Head::Sunk(st.most() * long + 0.5);
                    let plan = screws.iter().find_map(|m| self.a.plan(*m, v3(front, y, z), V3::X * side, &layers, deep).map(|p| (p, 0.5 * m.low[0] + 0.4)));
                    let found = plan.is_some();
                    plans.extend(plan);
                    if !found {
                        break;
                    }
                }
                if plans.len() < 2 {
                    (0..=plans.len()).for_each(|_| self.a.undo());
                    continue;
                }
                chosen.extend(plans.into_iter().map(|(plan, hole)| (plan, area(y, z, hole))));
                done = true;
                break;
            }
            if !done {
                chosen.iter().for_each(|_| self.a.undo());
                return Ok(None);
            }
        }
        Ok(Some(chosen))
    }

    fn mounting_holes(&mut self) -> Done {
        if self.s.base.kind != BaseKind::Plate {
            return Ok(());
        }
        let grid = self.s.machining.base.grid;
        if grid.enabled {
            let rails = self.guide_centers().map(|y| (y, self.block.foot)).collect::<Vec<_>>();
            grid.drill(self.a.body_mut(self.bases[0]), "底板", [self.d.base_length, self.d.base_width], &rails)?;
        }
        if !self.s.base.mounting_holes || grid.replaces_auto() {
            return Ok(());
        }
        // Keep the M6 counterbores on the mounting plane, beside the raised strip.
        let shoulder = if self.s.rail_shoulder_height() > 0.0 && self.s.base.shoulder_side == DatumSide::Inward {
            self.s.base.shoulder_kind.width(self.s.base.shoulder_width, self.s.base.pin_diameter)
        } else { 0.0 };
        let y = self.guide_offset() - self.block.foot - shoulder - 7.5;
        let rows = if self.s.split_guide() {
            // Leave the full width of the support clear, especially on an SBR guide.
            let (lo, hi) = (-y, 0.5 * self.d.base_width - 8.0);
            if hi - lo >= 15.0 { vec![lo, hi] } else { vec![0.5 * (lo + hi)] }
        } else if y > 9.0 { vec![-y, y] } else { vec![0.0] };
        let x = self.xe - 22.0;
        let n = (2.0 * x / 200.0).ceil().max(1.0) as i32;
        let steps = [(round(0.5 * M6.head[0] + 0.5), M6.head[1] + 0.4), (round(0.5 * M6.clear), 0.0)];
        for i in 0..=n {
            for y in &rows {
                let x = -x + 2.0 * x * i as f64 / n as f64;
                let at = [0.0, 3.0, -3.0, 6.0, -6.0, 10.0, -10.0].map(|d| v3(x + d, *y, 0.0));
                if let Some(p) = at.iter().find(|p| self.a.body(self.bases[0]).can_drill(**p, -V3::Z, &steps, true)) {
                    self.a.drill(self.bases[0], *p, -V3::Z, &steps, true)?;
                }
            }
        }
        Ok(())
    }

    /// Screw for what is fixed below the base, and what it goes into.
    fn seat(&self) -> (Metric, Layer) {
        match (self.s.base.kind, self.s.base.series) {
            (BaseKind::Plate, _) => (M6, Layer::Thread((self.d.base_height - 1.5).min(12.0))),
            (BaseKind::Extrusion, Series::J20) => (M4, Layer::SlotNut(Series::J20)),
            (BaseKind::Extrusion, Series::S20) => (M5, Layer::SlotNut(Series::S20)),
            (BaseKind::Extrusion, series) => (M6, Layer::SlotNut(series)),
        }
    }

    /// Threads in the lower side of a plate, or places at the slots of profiles.
    fn seats(&mut self, pads: &[Pad]) -> Result<Vec<V3>, String> {
        let mut out = Vec::new();
        let (m, layer) = self.seat();
        for pad in pads {
            let c = self.k * (pad.c + self.d.travel_center);
            let mut across: Vec<f64> = if self.s.base.kind == BaseKind::Plate {
                (0..).map(|i| pad.b[1] - 2.5 * i as f64).take_while(|b| *b >= pad.b[0]).collect()
            } else {
                self.cores().iter().map(|(y, _)| *y).filter(|y| *y >= pad.b[0].min(8.0) && *y <= pad.b[1].max(10.0)).collect()
            };
            across.sort_by(|a, b| b.total_cmp(a));
            let steps = if let Layer::Thread(depth) = layer { vec![(round(0.5 * m.tap), depth)] } else { vec![] };
            let points = |a: f64, b: f64| [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].map(|(i, k)| v3(c + i * a, k * b, self.low()));
            // slot nuts do not reach the end plates either
        let edge = if let Layer::SlotNut(series) = layer { (0.5 * profile(series).nut[0] + 1.0).max(10.5) } else { 10.5 };
        let fits = |p: &[V3; 4]| p.iter().all(|p| p.x.abs() < self.xe - edge && (steps.is_empty() || self.a.body(self.bases[0]).can_drill(*p, V3::Z, &steps, false)));
            let found = pad.a.iter().flat_map(|a| across.iter().map(move |b| (*a, *b))).map(|(a, b)| points(a, b)).find(fits);
            let Some(all) = found else {
                return Err("底座底面沒有空位鎖連接板，請把底座加寬或把行程加長 (no room below the base for the screws of the connecting plate)".into());
            };
            for p in all {
                if !steps.is_empty() {
                    self.a.tap(self.bases[0], p, V3::Z, m, steps[0].1)?;
                }
                out.push(p);
            }
        }
        Ok(out)
    }

    /// Threads in the carriage for what it carries.
    fn payload_holes(&mut self) -> Done {
        let [lc, wc, tc] = self.d.carriage;
        let steps = [(round(0.5 * M5.tap), (tc - 1.5).min(12.0))];
        let grid = |half: f64| {
            let n = ((half - 7.0) / 2.5).floor() as i32;
            (2..=n).rev().map(|i| i as f64 * 2.5).collect::<Vec<f64>>()
        };
        let mut best: Option<(f64, [V3; 4])> = None;
        for x in grid(0.5 * lc) {
            for y in grid(0.5 * wc) {
                let score = x.min(y) * 2.0 + x + y;
                if best.is_some_and(|b| b.0 >= score) {
                    continue;
                }
                let all = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].map(|(i, k)| v3(i * x, k * y, self.d.carriage_z + tc));
                if all.iter().all(|p| self.a.body(self.carriage).can_drill(*p, -V3::Z, &steps, false)) {
                    best = Some((score, all));
                }
            }
        }
        match best {
            Some((_, all)) => {
                self.payload = all.into();
                all.iter().try_for_each(|p| self.a.tap(self.carriage, *p, -V3::Z, M5, steps[0].1))
            }
            None => {
                self.note("滑台上沒有空位放負載的安裝孔，請把滑台加長或加寬 (no room for payload holes on the carriage)".into());
                Ok(())
            }
        }
    }

    /// Holes for a motor in a plate that lies on its face, and the motor. `at`: middle of the face, Z along the shaft.
    fn mount_motor(&mut self, plate: usize, thickness: f64, at: Frame, slot: V3) -> Done {
        let (tol, length) = (self.a.tol, self.motor_length());
        let m = self.motor;
        self.a.drill(plate, at.o, at.z, &[(slotted(0.5 * m.pilot[0] + 0.15, slot), 0.0)], true)?;
        let what = if m.stepper() { "步進馬達" } else { "伺服馬達" };
        let brake = if self.s.motor.brake && !m.stepper() { "，附煞車" } else { "" };
        self.a.bought(what, &format!("{} L={}{brake}", m.name, plain(length, 1)), MOTOR, &at, || parts::motor_body(&m, length, tol))?;
        self.a.weigh(what, m.mass);
        for (x, y) in parts::motor_corners(&m) {
            let p = at.point(v3(x, y, thickness));
            let mut layers = vec![Layer::Clear(plate, slot)];
            if m.thread > 0.0 {
                layers.push(Layer::Thread(m.thread));
            } else {
                layers.extend([Layer::Own(m.flange), Layer::Nut]);
            }
            self.a.bolt(m.screw, p, -at.z, &layers, Head::LowFlush)?;
        }
        Ok(())
    }

    /// Finds wheels for a motor at least `apart` from a shaft with the diameter `driven`.
    fn gearing(&self, apart: f64, driven: f64) -> Result<Gearing, String> {
        let m = &self.motor;
        let q = &self.s.motor;
        let (gears, ratio, shaft) = (q.coupling == Coupling::Gear, q.ratio, m.shaft);
        let b = belt(m.belt);
        // the least teeth that leave some material around a bore
        let least = |bore: f64| least_teeth(&b, bore);
        let (width, hub) = if gears { (up_to(8.0 * m.module, 2.0), 8.0) } else { (parts::pulley_length(&b), b.hub) };
        let set = [q.motor_teeth, q.driven_teeth];
        let mut module = if q.module > 0.0 { q.module } else { m.module };
        let too_close = |c: f64| {
            format!(
                "馬達偏置的軸距只有 {} mm，馬達會撞到軸，至少要 {} mm；請增加齒數、改用自動，或把馬達放到下方 (the motor needs a shaft distance of at least {} mm)",
                plain(c, 1),
                plain(apart, 1),
                plain(apart, 1)
            )
        };
        let (z, c, closed) = if gears {
            let smallest = |bore: f64, m: f64| (((bore + 4.0) / m + 2.5).ceil() as u32).max(17);
            let teeth = |module: f64| {
                let [z1, z2] = match set {
                    [0, 0] => {
                        let sum = (2.0 * apart / module).max(0.0);
                        let small = smallest(shaft[0], module).max((smallest(driven, module) as f64 / ratio).ceil() as u32);
                        let z1 = ((sum / (1.0 + ratio)).ceil() as u32).max(small);
                        [z1, (z1 as f64 * ratio).round() as u32]
                    }
                    [z1, 0] => [z1, (z1 as f64 * ratio).round().max(1.0) as u32],
                    [0, z2] => [(z2 as f64 / ratio).round().max(1.0) as u32, z2],
                    both => both,
                };
                [z1, z2]
            };
            let mut z = teeth(module);
            if set == [0, 0] && q.module == 0.0 {
                while z[0].max(z[1]) > 150 && module < 4.0 {
                    module += 0.5;
                    z = teeth(module);
                }
            }
            for (z, bore, zh) in [(z[0], shaft[0], "馬達端"), (z[1], driven, "從動端")] {
                if module * (z as f64 - 2.5) < bore + 3.0 {
                    return Err(format!("{zh}齒輪只有 {z} 齒，裝不下 Ø{bore} 的軸孔，請增加齒數或模數 (a gear with {z} teeth is too small for its bore)"));
                }
            }
            let c = 0.5 * module * (z[0] + z[1]) as f64;
            if c < apart - 1e-9 {
                return Err(too_close(c));
            }
            (z, c, 0)
        } else {
            let z = match set {
                [0, 0] => {
                    let z1 = b.usual.max(least(shaft[0])).max((least(driven) as f64 / ratio).ceil() as u32);
                    [z1, (z1 as f64 * ratio).round() as u32]
                }
                [z1, 0] => [z1, (z1 as f64 * ratio).round() as u32],
                [0, z2] => [(z2 as f64 / ratio).round() as u32, z2],
                both => both,
            };
            for (z, bore, zh) in [(z[0], shaft[0], "馬達端"), (z[1], driven, "從動端")] {
                if z < least(bore) {
                    return Err(format!(
                        "{zh}帶輪只有 {z} 齒，Ø{bore} 的軸孔至少要 {} 齒 (a pulley with {z} teeth is too small for its bore, it needs {})",
                        least(bore),
                        least(bore)
                    ));
                }
            }
            let r = z.map(|z| parts::pulley_radii(&b, z));
            let apart = apart.max(r[0][1] + r[1][1] + 3.0);
            let distance = |teeth: u32| {
                let l = teeth as f64 * b.pitch;
                let (mut lo, mut hi) = ((r[0][0] - r[1][0]).abs() + 0.01, l);
                if parts::belt_length(lo, [r[0][0], r[1][0]]) > l {
                    return 0.0;
                }
                for _ in 0..60 {
                    let mid = 0.5 * (lo + hi);
                    if parts::belt_length(mid, [r[0][0], r[1][0]]) < l { lo = mid } else { hi = mid }
                }
                lo
            };
            let found = closed_belts(b.pitch).iter().map(|n| (*n, distance(*n))).find(|x| x.1 >= apart);
            let (n, c) = found.ok_or("沒有夠長的閉口皮帶，請把馬達放到下方或減小滑台寬度 (no closed belt is long enough for this offset)")?;
            (z, c, n)
        };
        let outer = if gears { 0.5 * module * (z[1] + 2) as f64 } else { parts::pulley_radii(&b, z[1])[1] };
        Ok(Gearing { z, c, closed, module, width, hub, outer })
    }

    /// Motor beside a shaft, with a belt or gears. Returns how far the shaft has to reach beyond the mounting face.
    fn fold(&mut self, f: &Fold, g: &Gearing) -> Result<f64, String> {
        let (tol, h, tf) = (self.a.tol, 0.5 * self.motor.size, self.fold_plate());
        let (gears, shaft, b) = (self.s.motor.coupling == Coupling::Gear, self.motor.shaft, belt(self.motor.belt));
        let &Gearing { z, c, closed, module, width, hub, .. } = g;
        let Fold { mount, w, u, lift, .. } = *f;
        let o = f.o + w * lift;
        let v = w.cross(u);
        let half = f.half.max(h + 2.0);
        let name = if gears { "齒輪箱板" } else { "馬達偏置板" };
        let plate = self.a.block(name, PLATE, w, o - u * f.back - v * half, o + u * (c + h + 4.0) + v * half + w * tf, 3.0)?;
        self.a.drill(plate, o, w, &[(round(f.opening), 0.0)], true)?;
        // screws around the driven shaft, as far apart as possible
        let mut spots: Vec<(f64, f64)> = (4..24).flat_map(|i| (0..24).map(move |k| (2.0 * i as f64, 2.0 * k as f64))).collect();
        spots.sort_by(|a, b| {
            let score = |p: &(f64, f64)| 2.0 * p.0.min(p.1) + p.0 + p.1;
            score(b).total_cmp(&score(a))
        });
        // they leave room for the screws of the motor, which has slots with a belt
        let (motor, slide) = (self.motor, if gears { 0.0 } else { 2.5 });
        let apart = 0.5 * (M5.head[0] + motor.screw.head[0].max(1.16 * motor.screw.nut[0])) + 1.0;
        let taken = |p: V3| {
            let clear = |(x, y): (f64, f64)| {
                let (a, b) = ((p - o).dot(u) - c - x, (p - o).dot(v) - y);
                (a.abs() - slide).max(0.0).hypot(b) < apart
            };
            parts::motor_corners(&motor).into_iter().any(clear)
        };
        // the screws of the end plate have only one place each, those of this plate go elsewhere if they can
        let (cores, away) = (self.cores(), 0.5 * (M5.head[0] + profile(self.s.base.series).screw.head[0]) + 1.0);
        // spacers do not touch each other, the motor or what lies around the shaft
        let free = |su: f64, (a, b): &(f64, f64)| lift == 0.0 || (a.min(*b) >= 7.0 && a.max(*b) >= f.keep + 6.5 && su * a < c - h - 6.5 - slide);
        let blocks = |p: &V3| cores.iter().any(|(y, z)| (p.y - y).hypot(p.z - z) < away);
        let mut count = 0;
        for (su, sv) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            let mut points: Vec<V3> = spots.iter().filter(|p| free(su, p)).map(|(a, b)| o + u * (su * a) + v * (sv * b) + w * tf).filter(|p| !taken(*p)).collect();
            points.sort_by_key(|p| blocks(p));
            let mut layers = vec![Layer::Clear(plate, V3::ZERO), Layer::Tap(mount, 9.0)];
            if lift > 0.0 {
                layers.insert(1, Layer::Own(lift));
            }
            let Some(p) = self.a.bolt_first(M5, &points, -w, &layers, Head::Flush)? else { continue };
            count += 1;
            if lift > 0.0 {
                let at = Frame::new(p - w * (tf + lift), w, u);
                self.a.bought("鋁間隔柱", &format!("Ø12×{} 孔 5.5", plain(lift, 1)), SILVER, &at, || parts::ring(M5.clear, 12.0, lift, tol))?;
            }
        }
        if count < 3 {
            return Err(format!("{name}鎖不到端板上，請把底座加寬或換一種馬達位置 (no room for the screws of the motor plate)"));
        }
        self.mount_motor(plate, tf, Frame::new(o + u * c, w, u), if gears { V3::ZERO } else { u * 2.5 })?;
        // the wheels
        let start = tf + 1.0;
        let i = z[1] as f64 / z[0] as f64;
        let turn = if gears && z[0] % 2 == 0 { std::f64::consts::PI / z[0] as f64 } else { 0.0 };
        for (teeth, bore, at, spin, turn) in [(z[1], f.bore, o, f.spin, 0.0), (z[0], shaft[0], o + u * c, f.spin * if gears { -i } else { i }, turn)] {
            self.a.motion = Motion::Spin(spin);
            let x = u * f64::cos(turn) + v * f64::sin(turn);
            let at = Frame::new(at + w * start, w, x);
            if gears {
                let spec = format!("M{module} {teeth}T 寬 {width} 孔 {bore}");
                self.a.bought("正齒輪", &spec, STEEL, &at, || parts::gear(module, teeth, width, hub, bore, tol))?;
            } else {
                self.a.bought("同步帶輪", &format!("{} {teeth}T 孔 {bore}", b.name), SILVER, &at, || parts::pulley(&b, teeth, bore, true, tol))?;
            }
        }
        self.a.motion = Motion::Fixed;
        if !gears {
            let r = z.map(|z| parts::pulley_radii(&b, z)[0]);
            let at = Frame::new(o + w * (start + hub + 1.5), w, u);
            let spec = format!("{} 閉口 {}T ({} mm)", b.name, closed, closed as f64 * b.pitch);
            self.a.bought("同步帶", &spec, BELT, &at, || parts::belt_band(&b, [V3::ZERO, v2(c, 0.0)], [r[1], r[0]], tol))?;
        }
        let held = (shaft[1] - start).min(hub + width);
        if held < 1.2 * shaft[0] {
            self.note(format!(
                "馬達軸只插入{} {} mm，建議換長軸馬達 (the motor shaft reaches only {} mm into its wheel)",
                if gears { "齒輪" } else { "帶輪" },
                plain(held, 1),
                plain(held, 1)
            ));
        }
        self.d.offset_teeth = z;
        self.d.offset_distance = c;
        self.d.module = if gears { module } else { 0.0 };
        self.d.closed_belt = closed;
        self.d.ratio = i;
        Ok(start + hub + width)
    }

    fn screw_drive(&mut self) -> Done {
        let tol = self.a.tol;
        let s = screw(self.s.drive.screw);
        let (b, zc, xe) = (s.bearing, self.d.drive_z, self.xe);
        let yc = self.screw_y();
        let (r, w) = (0.5 * b.outer, b.width);
        let (lock, lock_d, lock_w) = s.lock;
        // the nut in its housing below the carriage
        let (under, hm) = (self.d.carriage_z, nut_half(&s));
        let thick = s.flange[2];
        let lh = (s.length - thick).max(20.0);
        let x0 = -0.5 * (lh + thick);
        let low = zc - 0.5 * s.flange[1];
        self.a.motion = Motion::Slide;
        let housing = self.a.block("螺帽座", PLATE, V3::X, v3(x0, yc - hm, low), v3(x0 + lh, yc + hm, under), 0.0)?;
        self.a.drill(housing, v3(x0 + lh, yc, zc), -V3::X, &[(round(0.5 * s.body + 0.1), 0.0)], true)?;
        let at = Frame::new(v3(x0 + lh + thick, yc, zc), -V3::X, V3::Y);
        self.a.bought(s.nut_zh(), s.name, if s.ball { STEEL } else if s.bronze { BRONZE } else { BRASS }, &at, || parts::screw_nut(&s, tol))?;
        for a in s.angles {
            let p = at.point(V3::X.rot_z(a.to_radians()) * (0.5 * s.circle));
            self.a.bolt(s.screw, p, -V3::X, &[Layer::Own(thick), Layer::Tap(housing, 2.5 * s.screw.d)], Head::Proud)?;
        }
        let top = under + self.d.carriage[2];
        let m = if hm < 16.0 { M4 } else { M5 };
        let mut count = 0;
        for (i, k) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            let mut points = Vec::new();
            for a in 0..12 {
                for y in 0..24 {
                    points.push(v3(x0 + 0.5 * lh + i * (0.5 * lh - 4.0 - a as f64 * 0.75), yc + k * (hm - 3.0 - 0.5 * y as f64), top));
                }
            }
            let points: Vec<V3> = points.into_iter().filter(|p| (p.x - x0 - 0.5 * lh) * i > 3.5).collect();
            let layers = [Layer::Clear(self.carriage, V3::ZERO), Layer::Tap(housing, 2.5 * m.d)];
            count += self.a.bolt_first(m, &points, -V3::Z, &layers, Head::Flush)?.is_some() as u32;
        }
        if count < 2 {
            return Err("螺帽座鎖不到滑台上，請把滑台加長 (no room for the screws of the nut housing, make the carriage longer)".into());
        }
        self.a.motion = Motion::Fixed;
        if let Some((fixed, free)) = self.s.drive.units() {
            return self.screw_units(&s, &fixed, &free);
        }
        // bearings
        let [left, right] = self.ends;
        let lip = r - 2.0;
        self.a.drill(right, v3(xe, yc, zc), V3::X, &[(round(r), 2.0 * w), (round(lip), 0.0)], true)?;
        self.a.drill(left, v3(-xe, yc, zc), -V3::X, &[(round(r), w), (round(lip), 0.0)], true)?;
        for x in [xe, xe + w, -xe - w] {
            self.a.bought("軸承", b.name, STEEL, &Frame::new(v3(x, yc, zc), V3::X, V3::Y), || parts::ring(b.d, b.outer, w, tol))?;
        }
        let keeper = self.a.block("軸承壓板", PLATE, V3::X, v3(xe - 3.0, yc - r - 8.0, zc - r - 1.0), v3(xe, yc + r + 8.0, zc + r + 1.0), 4.0)?;
        self.a.drill(keeper, v3(xe - 3.0, yc, zc), V3::X, &[(round(r - 1.75), 0.0)], true)?;
        for y in [yc - r - 4.5, yc + r + 4.5] {
            self.a.bolt(M3, v3(xe - 3.0, y, zc), V3::X, &[Layer::Clear(keeper, V3::ZERO), Layer::Tap(right, 8.0)], Head::LowProud)?;
        }
        let per_mm = -std::f64::consts::TAU / s.lead;
        // the motor and how far the screw reaches
        let end = if !self.has_motor() {
            xe + 2.0 * w + lock_w + 1.0
        } else if self.s.motor.coupling == Coupling::Direct { self.screw_direct(&s, per_mm)? } else { self.screw_fold(&s, per_mm)? };
        self.a.motion = Motion::Spin(per_mm);
        let ring = Frame::new(v3(xe + 2.0 * w, yc, zc), V3::X, V3::Y);
        self.a.bought(if s.turned() { "軸承鎖緊螺帽" } else { "軸固定環" }, lock, BLACK_STEEL, &ring, || parts::ring(b.d, lock_d, lock_w, tol))?;
        // the screw ends behind its bearing, or carries a pulley outside of the end plate
        let mut start = -xe - w - 1.0;
        if let Some(q) = self.port.filter(|q| q.link == Link::Belt) {
            let out = v3(-xe - self.d.end_thickness, yc, zc);
            let bore = if s.turned() { s.journal } else { s.d };
            start = out.x - self.link_pulley(q, out, -V3::X, V3::Y, bore, V3::X * per_mm)?;
            let side = if q.towards.z.abs() > 0.5 { V3::Y * self.k } else { V3::Z };
            self.tighten = Some(Tighten { mount: left, o: out, w: -V3::X, side, lift: 0.0, keep: 0.0 });
        }
        let steps = if s.turned() {
            self.a.motion = Motion::Spin(per_mm);
            let after = xe + 2.0 * w + lock_w;
            vec![(s.journal, 1.0 - xe - start), (s.d, 2.0 * xe - 1.0), (s.journal, after - xe), (s.stub, end - after)]
        } else {
            let inner = Frame::new(v3(xe - lock_w, yc, zc), V3::X, V3::Y);
            self.a.bought("軸固定環", lock, BLACK_STEEL, &inner, || parts::ring(b.d, lock_d, lock_w, tol))?;
            vec![(s.d, end - start)]
        };
        let name = s.kind.label_zh();
        let spec = format!("{} L={}{}", s.name, plain(end - start, 1), if s.turned() { " 兩端加工" } else { "" });
        self.a.bought(name, &spec, BRIGHT, &Frame::new(v3(start, yc, zc), V3::X, V3::Y), || parts::turned(&steps, [None, None], tol))?;
        self.a.motion = Motion::Fixed;
        self.d.free_length = 2.0 * xe + w;
        Ok(())
    }

    /// Bought units on the outside of the end plates hold the ends of the screw.
    fn screw_units(&mut self, s: &Screw, fixed: &FixedUnit, free: &FreeUnit) -> Done {
        let yc = self.screw_y();
        let (tol, zc, te) = (self.a.tol, self.d.drive_z, self.d.end_thickness);
        let [left, right] = self.ends;
        let per_mm = -std::f64::consts::TAU / s.lead;
        let recess = [free.bearing[0], free.flange.length() - free.bearing[1]];
        for (side, plate, f, bore, recess, name, spec) in
            [(1.0, right, &fixed.flange, fixed.journal[0], None, "螺桿支撐座（固定側）", fixed.name), (-1.0, left, &free.flange, free.journal[0], Some(recess), "螺桿支撐座（支撐側）", free.name)]
        {
            let (x, dir) = (side * (self.xe + te), V3::X * -side);
            self.a.drill(plate, v3(x, yc, zc), dir, &[(round(0.5 * f.pilot[0]), 0.0)], true)?;
            let front = x + side * f.thick;
            self.a.bought(name, spec, BLACK_STEEL, &Frame::new(v3(front, yc, zc), dir, V3::Y), || parts::flange_unit(f, bore, recess, tol))?;
            let away = 0.5 * f.circle * std::f64::consts::FRAC_1_SQRT_2;
            for (y, z) in [(away, away), (-away, away), (-away, -away), (away, -away)] {
                let layers = [Layer::Own(f.thick - f.head[1]), Layer::Tap(plate, (2.5 * f.screw.d).min(te - 2.0))];
                self.a.bolt(f.screw, v3(front - side * f.head[1], yc + y, zc + z), dir, &layers, Head::Proud)?;
            }
        }
        // shoulders of the screw, front of the flange at the free end
        let x1 = self.xe + te - fixed.flange.pilot[1];
        let front = -self.xe - te - free.flange.thick;
        let x0 = front + free.bearing[1];
        let nut = self.xe + te + fixed.flange.thick;
        self.a.motion = Motion::Spin(per_mm);
        self.a.bought("支撐座鎖緊螺帽", &format!("{}（含在 {} 內）", fixed.thread.0, fixed.name), BLACK_STEEL, &Frame::new(v3(nut, yc, zc), V3::X, V3::Y), || {
            parts::ring(fixed.journal[0], fixed.nut[0], fixed.nut[1], tol)
        })?;
        let [thick, high] = free.ring;
        self.a.bought("C 形扣環", &format!("軸用 {}（含在 {} 內）", free.journal[0], free.name), STEEL, &Frame::new(v3(front - thick, yc, zc), V3::X, V3::Y), || {
            parts::ring(free.groove[0], free.groove[0] + 2.0 * high, thick, tol)
        })?;
        self.a.motion = Motion::Fixed;
        let after = x1 + fixed.journal[1];
        let end = if !self.has_motor() {
            after
        } else if self.s.motor.coupling == Coupling::Direct {
            self.screw_direct(s, per_mm)?
        } else {
            self.screw_fold(s, per_mm)?
        };
        let mut start = x0 - free.journal[1];
        if let Some(q) = self.port.filter(|q| q.link == Link::Belt) {
            let lift = free.flange.thick + free.groove[1] + 0.5;
            let o = v3(-self.xe - te, yc, zc);
            let out = o - V3::X * lift;
            start = out.x - self.link_pulley(q, out, -V3::X, V3::Y, free.journal[0], V3::X * per_mm)?;
            let side = if q.towards.z.abs() > 0.5 { V3::Y * self.k } else { V3::Z };
            self.tighten = Some(Tighten { mount: left, o, w: -V3::X, side, lift, keep: 0.5 * free.flange.square });
        }
        let steps = [
            (free.journal[0], front - free.groove[1] - start),
            (free.groove[0], free.groove[1]),
            (free.journal[0], x0 - front),
            (s.d, x1 - x0),
            (fixed.journal[0], after - x1),
            (fixed.stub[0], end - after),
        ];
        let stub = if end - after > 0.01 { format!("＋Ø{}h7×{}", fixed.stub[0], plain(end - after, 1)) } else { String::new() };
        let spec = format!(
            "{} L={}；固定側 Ø{}h7×{}（端部 {} 長 {}）{stub}；支撐側 Ø{}h7×{}，扣環槽 Ø{}×{} 距肩 {}",
            s.name,
            plain(end - start, 1),
            fixed.journal[0],
            fixed.journal[1],
            fixed.thread.0,
            fixed.thread.1,
            free.journal[0],
            plain(x0 - start, 1),
            free.groove[0],
            free.groove[1],
            free.bearing[1]
        );
        self.a.motion = Motion::Spin(per_mm);
        let name = s.kind.label_zh();
        self.a.bought(name, &spec, BRIGHT, &Frame::new(v3(start, yc, zc), V3::X, V3::Y), || parts::turned(&steps, [None, None], tol))?;
        self.a.motion = Motion::Fixed;
        self.d.free_length = x1 - front - 0.5 * free.bearing[1];
        if !fixed.usual.contains(&(s.d as u32)) {
            let usual = fixed.usual.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("、");
            self.note(format!(
                "{} 的牙底只有 Ø{}，支撐座改用小一級的 {}（型錄建議配 Ø{usual} 的螺桿），軸頸 Ø{} 才車得出來 (the thread is deep, so the support unit is one size smaller)",
                s.name,
                plain(s.root, 1),
                fixed.name,
                fixed.journal[0]
            ));
        }
        Ok(())
    }

    fn has_motor(&self) -> bool {
        self.port.is_none_or(|q| q.motor)
    }

    /// Pulley of a long belt on a shaft that comes out of a plate at `o` in the direction `w`. Returns how far it reaches.
    fn link_pulley(&mut self, q: &Port, o: V3, w: V3, x: V3, bore: f64, omega: V3) -> Result<f64, String> {
        let (b, tol) = (q.belt, self.a.tol);
        self.a.motion = Motion::Spin(omega.dot(w));
        self.a.bought("同步帶輪", &format!("{} {}T 孔 {bore}", b.name, q.teeth), SILVER, &Frame::new(o + w * 2.0, w, x), || parts::pulley(&b, q.teeth, bore, true, tol))?;
        self.a.motion = Motion::Fixed;
        self.port_at = Some(PortAt { at: o + w * (3.5 + b.hub), dir: w, omega, bore });
        Ok(2.0 + b.hub + parts::pulley_length(&b))
    }

    /// Smooth idler that is pushed against the back of the long belt. Its bracket has slots.
    fn tightener(&mut self) -> Done {
        let (Some(q), Some(Tighten { mount, o, w, side, lift, keep })) = (self.port, self.tighten.take()) else { return Ok(()) };
        if q.motor {
            return Ok(());
        }
        let (b, tol) = (q.belt, self.a.tol);
        let e = v3(q.towards.x * self.k, q.towards.y * self.k, q.towards.z);
        let [rp, rf, _] = parts::pulley_radii(&b, q.teeth);
        let edge = lift + 3.5 + b.hub;
        let t = (edge - 2.0).floor();
        let (near, far) = ((rf + 3.0).max(keep + 1.0), rp + b.back + ROLLER + 0.15);
        let pt = |a: f64, s: f64, h: f64| o + e * a + side * s + w * h;
        // down to the bottom of the base at most
        let deep = if side.z > 0.5 { (o.z - self.low() - 0.5).min(24.0) } else { 24.0 };
        let bracket = self.a.block("張緊輪座", PLATE, w, pt(near, -deep, 0.0), pt(near + BRACKET, far + 9.0, t), 3.0)?;
        let (c, wide) = (near + 0.5 * BRACKET, b.width + 2.0);
        // a washer below the head makes up for the steps between the lengths of the screws
        let head = edge - 1.0 + wide;
        let plan = |a: &Asm, more: f64| a.plan(M6, pt(c, far, head + more), -w, &[Layer::Own(head + more - t), Layer::Tap(bracket, t - 1.0)], Head::Proud);
        let more = (0..=10).map(|i| 0.5 * i as f64).filter(|v| *v == 0.0 || *v >= 1.0).find(|v| plan(&self.a, *v).is_some());
        let more = more.ok_or("長皮帶的張緊輪沒有合用的螺絲長度 (no screw fits the idler of the long belt)")?;
        self.a.bolt(M6, pt(c, far, head + more), -w, &[Layer::Own(head + more - t), Layer::Tap(bracket, t - 1.0)], Head::Proud)?;
        if more > 0.0 {
            let at = Frame::new(pt(c, far, head), w, e);
            self.a.bought("張緊輪墊圈", &format!("6×10×{}", plain(more, 1)), STEEL, &at, || parts::ring(6.1, 10.0, more, tol))?;
        }
        let at = |h: f64| Frame::new(pt(c, far, h), w, e);
        self.a.bought("張緊輪墊圈", &format!("6×10×{}", plain(edge - 1.0 - t, 1)), STEEL, &at(t), || parts::ring(6.1, 10.0, edge - 1.0 - t, tol))?;
        self.a.bought("張緊輪（平面，含軸承）", &format!("Ø{}×{wide} 孔 6", 2.0 * ROLLER), STEEL, &at(edge - 1.0), || parts::ring(6.1, 2.0 * ROLLER, wide, tol))?;
        let layers = [Layer::Clear(bracket, side * 4.0), Layer::Tap(mount, 9.0)];
        let mut count = 0;
        for up in [false, true] {
            let mut points = Vec::new();
            for i in 0..60 {
                for a in [0.0, 5.0, -5.0, 8.0, -8.0] {
                    let s = if up { far - 14.0 - i as f64 } else { i as f64 - deep + 9.0 };
                    if (9.0 - deep..=far - 14.0).contains(&s) {
                        points.push(pt(c + a, s, t));
                    }
                }
            }
            count += self.a.bolt_first(M5, &points, -w, &layers, Head::Flush)?.is_some() as u32;
        }
        if count < 2 {
            return Err("長皮帶的張緊輪座鎖不上去，請把底座加寬或加厚，或改用長軸連動 (no room for the tightener of the long belt)".into());
        }
        Ok(())
    }

    /// The cavity stays the same size when the user changes the outside of the walls.
    fn mount_half(&self) -> f64 {
        let ys = self.standoffs[0];
        match self.d.bracket {
            Some(b) => b.outer(ys) + b.foot()[1],
            None => ys + 7.0,
        }
    }

    /// The web, walls and optional mounting feet form a single machined piece.
    fn motor_bracket(&mut self, f: &Inline, face: f64, mut b: MotorBracket, height: [f64; 2], diameter: f64) -> Result<usize, String> {
        let outer = b.outer(self.standoffs[0]);
        let inner = outer - b.wall;
        let [foot, extension] = b.foot();
        // Leave a flat seat for the counterbores and at least 0.5 mm radial clearance around the coupler.
        let seats = 0.5 * (self.motor.holes + self.motor.screw.low[0]) + 1.0;
        let r = (inner - seats.max(0.5 * diameter + 0.5) + 1e-9).floor().min(3.0);
        if r < 1.0 {
            return Err(format!("一體式馬達座裝不下 Ø{diameter} 的聯軸器，請將外徑減至 {} mm 以下 (coupler too large for one-piece motor mount)", plain(2.0 * (inner - 1.5), 1)));
        }
        // A flange occupies the first part of the wall but frees the space between the long through bolts.
        let span = face - b.web - foot;
        let [bottom, top] = if b.flange { height } else { f.ts };
        let available_height = top - bottom;
        let opening = |name: &str, requested: f64, auto: f64, room: f64| {
            let max = ((room - 8.0) * 100.0 + 1e-7).floor() / 100.0;
            let min = *limits::BRACKET_WINDOW.start();
            if max < min {
                return Err(format!("一體式馬達座的{name}空間不足，請減少馬達端厚度或加長聯軸器 (not enough room for the access window)"));
            }
            if requested > max {
                return Err(format!("一體式馬達座的{name} {} mm 太大，這組尺寸最多 {} mm。請縮小或改用自動 (access window exceeds available space)", plain(requested, 2), plain(max, 2)));
            }
            Ok(if requested == 0.0 { auto.clamp(min, max) } else { requested })
        };
        b.window_width = opening("開窗寬度", b.window_width, span - 10.0, span)?;
        b.window_height = opening("開窗高度", b.window_height, if b.flange { 0.5 * available_height } else { available_height - 12.0 }, available_height)?;
        self.d.bracket = Some(b);
        // The profile is symmetric about the shaft, so rotating it to w also covers the opposite motor face.
        let plane = across(f.t);
        let project = |p: V3| v2(p.dot(plane.x), p.dot(plane.y));
        let path = parts::motor_mount_path(face, inner, r, b).rotated(project(f.w).angle()).moved(project(f.o));
        let body = Body::new(f.t, path, vec![], height.map(|h| f.o.dot(f.t) + h), self.a.tol)?;
        let size = [face, 2.0 * (outer + extension), height[1] - height[0]].map(|x| plain(x, 2)).join("×");
        let spec = format!("{} {size}，{}", stock(self.a.stock).name, b.description());
        let part = self.a.made("一體式馬達座", spec, PLATE, body);

        let center = f.o + f.w * (foot + 0.5 * span) + f.t * (0.5 * (bottom + top));
        let r = (0.4 * b.window_width.min(b.window_height)).min(4.0);
        let window = Bore { r, half: f.w * (0.5 * b.window_width - r), wide: f.t * (0.5 * b.window_height - r) };
        for side in [f.v, -f.v] {
            self.a.drill(part, center + side * outer, -side, &[(window, 0.0)], true)?;
        }
        Ok(part)
    }

    /// Motor in line behind a coupler. Returns how far the shaft reaches beyond the mounting face.
    fn inline(&mut self, f: &Inline) -> Result<f64, String> {
        let tol = self.a.tol;
        let h = 0.5 * self.motor.size;
        let (shaft, pilot, torque) = (self.motor.shaft, self.motor.pilot, self.motor.torque.max(self.s.motor.torque).max(0.5 * self.motor.peak));
        let q = self.s.motor.coupler;
        let (bore, thin) = (shaft[0].max(f.bore), shaft[0].min(f.bore));
        let sizes = couplers(q.kind);
        let fitting = |c: &&CouplerSize| c.bore >= bore && (q.diameter > 0.0 || c.rated(thin) >= torque);
        let mut c = *sizes.iter().find(fitting).or_else(|| sizes.iter().find(|c| c.bore >= bore)).unwrap_or(&sizes[sizes.len() - 1]);
        if q.diameter > 0.0 {
            // the torque of the usual size that is closest
            c.torque = sizes.iter().min_by(|a, b| (a.d - q.diameter).abs().total_cmp(&(b.d - q.diameter).abs())).map_or(c.torque, |s| s.rated(thin));
            (c.d, c.grip) = (q.diameter, [0.0; 2]);
        }
        if q.length > 0.0 {
            c.l = q.length;
        }
        let hub = 0.5 * (c.l - c.gap);
        if c.d < bore + 7.0 {
            return Err(format!("聯軸器外徑 {} mm 裝不下 Ø{bore} 的軸，至少要 {} mm (motor.coupler.diameter must be at least {} mm)", c.d, bore + 7.0, bore + 7.0));
        }
        if hub < 0.65 * bore {
            let least = plain(1.3 * bore + c.gap, 1);
            return Err(format!("聯軸器長度 {} mm 太短，夾不住 Ø{bore} 的軸，至少要 {least} mm (motor.coupler.length must be at least {least} mm)", c.l));
        }
        let tp = self.d.bracket.map_or_else(|| motor_web(self.motor), |b| b.web);
        let flanged = self.d.bracket.is_some_and(|b| b.flange);
        let min_web = self.motor.screw.low[1] + 0.3 + 2.5;
        if tp < min_web - 1e-9 {
            return Err(format!("馬達端厚度不足，這顆馬達的螺絲沉孔至少需要 {} mm (motor.bracket.web is too thin)", plain(min_web, 1)));
        }
        // a coupler that does not fit into the opening of the motor plate stays in front of it
        let free = if c.d + 1.0 > pilot[0] { shaft[1] - tp - 1.0 } else { shaft[1] - pilot[1] - 0.5 };
        // the motor moves out a little if that is needed for screws of a usual length
        let most = (hub - 0.5).min(free);
        let fits = |held: f64| {
            let grip = f.start + c.l - held + shaft[1];
            LENGTHS.iter().any(|l| (grip + 0.9 * M5.d..=grip + f.thick - 1.5).contains(l))
        };
        let held = if flanged { most } else { (0..=20).map(|i| most - 0.5 * i as f64).filter(|h| *h >= 0.65 * shaft[0]).find(|h| fits(*h)).unwrap_or(most) };
        if held < 0.65 * shaft[0] && self.d.bracket.is_some() && self.s.motor.bracket.web > 0.0 && c.d + 1.0 > pilot[0] {
            let limit = shaft[1] - 1.0 - 0.65 * shaft[0];
            return Err(format!("馬達端太厚，馬達軸伸入聯軸器的長度不足。請將馬達端厚度減至 {} mm 以下 (motor.bracket.web is too thick)", plain((limit * 100.0).floor() / 100.0, 2)));
        }
        if held < 0.65 * shaft[0] {
            self.note(format!("馬達軸只插入聯軸器 {} mm，建議用較小的聯軸器或長軸馬達 (the motor shaft reaches only {} mm into the coupler)", plain(held, 1), plain(held, 1)));
        }
        let face = f.start + c.l - held + shaft[1];
        let (ys, [ta, tb]) = (self.standoffs[0], f.ts);
        let corner = |a: f64, t: f64, w: f64| f.o + f.v * a + f.t * t + f.w * w;
        let length = face - tp;
        let height = [(ta - 7.0).min(-h - 1.0), (tb + 7.0).max(h + 1.0)];
        let plate = match self.d.bracket {
            None => self.a.block("馬達板", PLATE, f.w, corner(-ys - 7.0, height[0], length), corner(ys + 7.0, height[1], face), 4.0)?,
            Some(b) => self.motor_bracket(f, face, b, height, c.d)?,
        };
        self.mount_motor(plate, tp, Frame::new(f.o + f.w * face, -f.w, f.v), V3::ZERO)?;
        let mut layers = vec![Layer::Clear(plate, V3::ZERO)];
        if self.s.motor.mount == MotorMount::Spacers {
            layers.push(Layer::Own(length));
        }
        layers.push(Layer::Tap(f.mount, f.thick - 1.5));
        let (fix_y, fix_w) = match self.d.bracket {
            Some(b) if b.flange => (b.flange_center(ys), b.foot()[0]),
            _ => (ys, face),
        };
        for (y, z) in [(fix_y, ta), (-fix_y, ta), (-fix_y, tb), (fix_y, tb)] {
            self.d.mount_bolt = self.a.bolt_with_length(M5, corner(y, z, fix_w), -f.w, &layers, Head::Proud)?;
            if self.s.motor.mount == MotorMount::Spacers {
                let at = Frame::new(corner(y, z, 0.0), f.w, f.v);
                self.a.bought("鋁間隔柱", &format!("Ø12×{} 孔 5.5", plain(length, 1)), SILVER, &at, || parts::ring(M5.clear, 12.0, length, tol))?;
            }
        }
        // the coupler
        self.a.motion = Motion::Spin(f.spin);
        put_coupler(&mut self.a, q.kind, &c, [f.bore, shaft[0]], &Frame::new(f.o + f.w * f.start, f.w, f.v))?;
        self.a.motion = Motion::Fixed;
        self.d.coupler = [c.d, c.l, c.rated(thin)];
        Ok(f.start + hub - 0.5)
    }

    fn screw_direct(&mut self, s: &Screw, per_mm: f64) -> Result<f64, String> {
        let (te, x) = (self.d.end_thickness, self.xe + self.d.end_thickness);
        let (start, bore) = match self.s.drive.units() {
            // behind the nut and the thread
            Some((u, _)) => ((u.flange.thick + u.nut[1]).max(u.journal[1] - u.flange.pilot[1]) + 1.0, u.stub[0]),
            None => ((2.0 * s.bearing.width + s.lock.2 - te).max(0.0) + 2.0, s.stub),
        };
        let o = v3(x, self.screw_y(), self.d.drive_z);
        let [_, za, zb] = self.standoffs;
        let ts = [za - o.z, zb - o.z];
        let f = Inline { mount: self.ends[1], thick: te, o, w: V3::X, v: V3::Y, t: V3::Z, ts, start, bore, spin: per_mm };
        Ok(x + self.inline(&f)?)
    }

    /// How far everything reaches out at one side of the carriage.
    fn side_extent(&self, fy: f64) -> f64 {
        let l = &self.s.limits;
        let any = [l.left, l.right].iter().any(|s| s.enabled && self.face(s.face) == fy);
        let switch = if l.kind == SwitchKind::Microswitch { 14.0 } else { 15.5 };
        let [a, b] = self.end_bounds(true);
        let ends = if fy > 0.0 { b } else { -a };
        (0.5 * self.d.carriage[1]).max(0.5 * self.d.base_width).max(ends).max(if any { self.y1 + switch } else { 0.0 })
    }

    fn face(&self, f: Face) -> f64 {
        (if f == Face::Front { -1.0 } else { 1.0 }) * self.k
    }

    fn screw_fold(&mut self, s: &Screw, per_mm: f64) -> Result<f64, String> {
        let (zc, te, h) = (self.d.drive_z, self.d.end_thickness, 0.5 * self.motor.size);
        let r = 0.5 * s.bearing.outer;
        let (u, least) = match self.s.motor.offset {
            Offset::Beside => (V3::Y * self.fy, self.side_extent(self.fy) - self.fy * self.screw_y() + h + 2.0),
            Offset::Below => (-V3::Z, zc + self.d.base_height + h + 2.0),
        };
        let o = v3(self.xe + te, self.screw_y(), zc);
        if let Some((unit, _)) = self.s.drive.units() {
            // on spacers above the flange; the thread and the nut end inside of the plate
            let lift = (unit.flange.thick + 1.0).max(unit.journal[1] - unit.flange.pilot[1] - self.fold_plate());
            let (keep, opening) = (0.5 * unit.flange.square, 0.5 * unit.nut[0] + 1.5);
            let (wide, slim) = (keep + 13.5, opening + 10.0);
            let (back, half) = if self.s.motor.offset == Offset::Below { ((self.end_top() - zc).min(slim), wide) } else { (wide, slim) };
            let bore = unit.stub[0];
            let g = self.gearing(least, bore)?;
            let reach = self.fold(&Fold { mount: self.ends[1], lift, keep, o, w: V3::X, u, back, half, opening, bore, spin: per_mm }, &g)?;
            return Ok(self.xe + te + lift + reach);
        }
        let sticks = 2.0 * s.bearing.width + s.lock.2 > te + 8.0;
        debug_assert!(!sticks);
        let back = if self.s.motor.offset == Offset::Below { (self.end_top() - zc).min(r + 14.0) } else { r + 14.0 };
        let half = if self.s.motor.offset == Offset::Below { r + 14.0 } else { r + 9.0 };
        let g = self.gearing(least, s.stub)?;
        let reach = self.fold(&Fold { mount: self.ends[1], lift: 0.0, keep: 0.0, o, w: V3::X, u, back, half, opening: r - 2.0, bore: s.stub, spin: per_mm }, &g)?;
        Ok(self.xe + te + reach)
    }

    /// The belt that moves the carriage lies horizontally.
    fn flat(&self) -> bool {
        self.s.drive.kind == DriveKind::Belt && self.s.drive.belt_plane == BeltPlane::Horizontal
    }

    /// The pulley of the belt drive sits on the motor shaft.
    fn on_motor(&self) -> bool {
        self.s.motor.coupling == Coupling::Direct && self.s.motor.pulley == PulleyDrive::MotorShaft
    }

    /// Top of the side plates with the bearings of the pulley shaft.
    fn cheek_top(&self, b: &Belt) -> f64 {
        let top = self.d.drive_z + 0.5 * b.shaft.outer + 9.0;
        if self.s.motor.coupling == Coupling::Direct { top.max(self.standoffs[2] + 7.0) } else { top }
    }

    /// Each end plate may extend past the base to support the offset screw or motor.
    fn end_bounds(&self, motor_end: bool) -> [f64; 2] {
        if !self.s.split_guide() {
            let half = self.end_half();
            return [-half, half];
        }
        let base = 0.5 * self.d.base_width;
        let yc = self.screw_y();
        let guide = if self.s.guide.active_mount() == Some(ShaftMount::Ends) {
            self.guide_offset() + 0.5 * self.s.guide.shaft_diameter + 7.0
        } else {
            0.0
        };
        let mut reach = if let Some((fixed, free)) = self.s.drive.units() {
            let flange = if motor_end { fixed.flange } else { free.flange };
            0.5 * flange.square + if motor_end && self.s.motor.coupling != Coupling::Direct { 13.0 } else { 1.0 }
        } else {
            0.5 * screw(self.s.drive.screw).bearing.outer + if motor_end { 8.5 } else { 3.0 }
        };
        if motor_end && self.has_motor() && self.s.motor.coupling == Coupling::Direct {
            reach = reach.max(self.mount_half());
        }
        [(-base.max(guide)).min(yc - reach), base.max(yc + reach)]
    }

    fn end_half(&self) -> f64 {
        let mut half = 0.5 * self.d.base_width;
        if self.s.guide.kind == GuideKind::Shaft && self.s.guide.shaft_mount == ShaftMount::Ends {
            half = half.max(self.guide_offset() + 0.5 * self.s.guide.shaft_diameter + 7.0);
        }
        if self.s.drive.kind == DriveKind::Screw && self.s.motor.coupling == Coupling::Direct {
            half = half.max(self.mount_half());
        }
        if let Some((u, _)) = self.s.drive.units() {
            // the flange, and the spacers of an offset motor beside it
            half = half.max(0.5 * u.flange.square + if self.s.motor.coupling == Coupling::Direct { 1.0 } else { 13.0 });
        }
        half
    }

    fn end_top(&self) -> f64 {
        let zc = self.d.drive_z;
        let mut top: f64 = 0.0;
        if self.s.guide.kind == GuideKind::Shaft && self.s.guide.shaft_mount == ShaftMount::Ends {
            if let Ok(b) = shaft_block(self.s.guide.shaft_diameter, ShaftMount::Ends) {
                top = self.d.carriage_z - b.up + 0.5 * self.s.guide.shaft_diameter + 7.0;
            }
        }
        if self.s.drive.kind == DriveKind::Rack {
            // the edge of the carriage meets the end plates
            return top.max(self.d.carriage_z + 0.5 * self.d.carriage[2]);
        }
        if self.s.drive.kind == DriveKind::Screw {
            top = top.max(match self.s.drive.units() {
                Some((u, _)) => zc + 0.5 * u.flange.square + 1.0,
                None => zc + 0.5 * screw(self.s.drive.screw).bearing.outer + 8.0,
            });
            if self.s.motor.coupling == Coupling::Direct {
                top = top.max(self.standoffs[2] + 7.0);
            }
            return top;
        }
        let b = belt(self.s.drive.belt);
        if self.flat() {
            let e = flat_extent(self.s, &b);
            return top.max(zc + 1.0 + e[if self.s.motor.level == Level::Above { 1 } else { 0 }]);
        }
        let rp = parts::pulley_radii(&b, self.d.pulley_teeth);
        top = top.max(zc + rp[1] + 9.0);
        top.max(if self.on_motor() { zc + 0.5 * self.motor.size + 1.0 } else { self.cheek_top(&b) })
    }

    /// Top of the end plates. With stops they stand behind the edge of the carriage, but still below what is fixed to it.
    fn plate_top(&self) -> f64 {
        let top = self.end_top();
        if self.s.stops.kind == StopKind::None { top } else { top.max(self.d.carriage_z + self.d.carriage[2] - 2.5) }
    }

    fn end_plates(&mut self) -> Done {
        let (top, low, te) = (self.plate_top(), self.low(), self.d.end_thickness);
        for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
            let [a, b] = self.end_bounds(i == 1);
            let (mut p, mut q) = (v3(side * self.xe, a, low), v3(side * (self.xe + te), b, top));
            if let Some(l) = self.port.filter(|l| i == 0 && !l.motor && l.link == Link::Belt && self.s.drive.kind == DriveKind::Screw) {
                // room for the idler of the long belt, on the way to the other axis
                let keep = self.s.drive.units().map_or(0.0, |u| 0.5 * u.1.flange.square + 1.0);
                let more = (parts::pulley_radii(&l.belt, l.teeth)[1] + 3.0).max(keep) + BRACKET + 1.0;
                let y = l.towards.y * self.k;
                if l.towards.z < -0.5 {
                    p.z = p.z.min(self.d.drive_z - more);
                } else if l.towards.z > 0.5 {
                    q.z = q.z.max(self.d.drive_z + more);
                } else if y > 0.5 {
                    q.y = q.y.max(self.screw_y() + more);
                } else if y < -0.5 {
                    p.y = p.y.min(self.screw_y() - more);
                }
            }
            let name = if side > 0.0 { "馬達端板" } else { "尾端板" };
            self.ends[i] = self.a.block(name, PLATE, V3::X, p, q, 0.0)?;
        }
        Ok(())
    }

    /// Screws from the inside of an end plate into a cheek that stands on its outside.
    /// `side`: 1 at the end with the motor; `at`: middle of the cheek on the end plate; `ts`: its ends along `t`.
    fn cheek_screws(&mut self, cheek: usize, side: f64, at: V3, t: V3, ts: [f64; 2], m: Metric) -> Done {
        let layers = [Layer::Clear(self.ends[if side > 0.0 { 1 } else { 0 }], V3::ZERO), Layer::Tap(cheek, 2.5 * m.d)];
        let mut count = 0;
        for (from, step) in [(ts[1] - 6.0, -1.0), (ts[0] + 6.0, 1.0)] {
            let n = (0.6 * (ts[1] - ts[0])) as i32;
            let points: Vec<V3> = (0..n).map(|i| at + V3::X * (side * self.xe) + t * (from + step * i as f64)).collect();
            count += self.a.bolt_first(m, &points, V3::X * side, &layers, Head::Flush)?.is_some() as u32;
        }
        if count < 2 {
            return Err("帶輪側板鎖不到端板上 (no room for the screws of the pulley brackets)".into());
        }
        Ok(())
    }

    /// `w` is the direction of the shafts, towards the motor, and `t` goes from one strand to the other: for a vertical belt they are Y and
    /// Z, for a horizontal one Z and Y.
    fn belt_drive(&mut self) -> Done {
        let tol = self.a.tol;
        let b = belt(self.s.drive.belt);
        let teeth = self.d.pulley_teeth;
        let [rp, rf, _] = parts::pulley_radii(&b, teeth);
        let (zc, te, xe, flat) = (self.d.drive_z, self.d.end_thickness, self.xe, self.flat());
        let (h, wide) = (0.5 * self.motor.size, 0.5 * parts::pulley_length(&b));
        let (direct, coupled) = (self.on_motor(), self.s.motor.coupled(DriveKind::Belt));
        let above = self.s.motor.level == Level::Above;
        let (w, t) = if flat { (V3::Z * if above { 1.0 } else { -1.0 }, V3::Y) } else { (V3::Y * self.fy, V3::Z) };
        // the shafts turn the other way if the motor is on the other side
        let turn = w.cross(t).x;
        let pt = |x: f64, along: f64, across: f64| v3(x, 0.0, zc) + w * along + t * across;
        // bottom of the base, seen from the middle of the belt
        let low = self.low() - zc;
        // the belt goes through both end plates
        let r = 2.0;
        let window = Bore { r, half: w * (0.5 * b.width + 2.0 - r), wide: t * (rp + b.back + 1.4 - r) };
        for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
            self.a.drill(self.ends[i], pt(side * xe, 0.0, 0.0), V3::X * side, &[(window, 0.0)], true)?;
        }
        let spin = turn / rp;
        let xp;
        let pulley_spec = |bore: f64| format!("{} {teeth}T 孔 {bore}", b.name);
        if direct {
            let tk = 10.0;
            let g = wide + b.hub + 1.0;
            // the screws of the side plate go in above and below the opening for the motor, or else beside it
            let pilot = 0.5 * self.motor.pilot[0];
            let beside = if h - 5.0 < pilot + 4.0 { pilot + 14.5 } else { 0.0 };
            xp = xe + te + (h + 1.5).max(rf + 2.0).max(beside);
            let (first, last) = if flat { (-h - 1.0, h + 1.0) } else { (low.min(-0.5 * self.motor.holes - 6.0), h + 1.0) };
            let name = if flat { "馬達座板" } else { "馬達側板" };
            let cheek = self.a.block(name, PLATE, w, pt(xe + te, g, first), pt(xp + h + 2.0, g + tk, last), 0.0)?;
            self.mount_motor(cheek, tk, Frame::new(pt(xp, g + tk, 0.0), -w, V3::X), V3::ZERO)?;
            self.cheek_screws(cheek, 1.0, pt(0.0, g + 0.5 * tk, 0.0), t, [if flat { first } else { low }, last], M5)?;
            let shaft = self.motor.shaft;
            if 2.0 * parts::pulley_radii(&b, teeth)[2] < shaft[0] + 3.0 {
                return Err(format!("{teeth} 齒的帶輪裝不下 Ø{} 的馬達軸，請增加齒數 (the pulley is too small for the motor shaft)", shaft[0]));
            }
            self.a.motion = Motion::Spin(-spin);
            let at = Frame::new(pt(xp, wide + b.hub, 0.0), -w, V3::X);
            self.a.bought("同步帶輪", &pulley_spec(shaft[0]), SILVER, &at, || parts::pulley(&b, teeth, shaft[0], true, tol))?;
            self.a.motion = Motion::Fixed;
            let held = (shaft[1] - tk - 1.0).min(2.0 * wide + b.hub);
            if held < 1.2 * shaft[0] {
                self.note(format!("馬達軸只插入帶輪 {} mm，建議換長軸馬達 (the motor shaft reaches only {} mm into the pulley)", plain(held, 1), plain(held, 1)));
            }
        } else {
            let k = b.shaft;
            let link = self.port;
            let (tk, rk) = (own_cheek(self.s, &b), 0.5 * k.outer);
            let g = [wide + 1.5, wide + b.hub + 1.5];
            let below = !flat && self.s.motor.offset == Offset::Below;
            let mut behind = (rk + 9.0).max(rf + 2.0);
            let mut before = behind;
            let mut gearing = None;
            let [_, za, zb] = self.standoffs;
            // a horizontal belt has as much room on one side as on the other
            let ts = if flat { [-0.6 * h, 0.6 * h] } else { [za - zc, zb - zc] };
            if coupled {
                behind = behind.max(self.mount_half());
                before = behind;
            } else {
                let g2 = self.gearing(if below { h + 2.0 - low } else { behind + h + 2.0 }, k.d)?;
                if below {
                    before = before.max(h + 3.0);
                }
                // the wheel next to the end plate must not touch it
                let reach = match (flat, above) {
                    (false, _) => self.end_half(),
                    (true, true) => self.plate_top() - zc,
                    (true, false) => -low,
                };
                // both axes of a long shaft need the same place for it
                if link.is_some_and(|q| q.link == Link::Shaft) || g[1] + tk + self.fold_plate() < reach + 1.0 {
                    before = before.max(g2.outer + 1.5);
                }
                gearing = Some(g2);
            }
            if let Some(q) = link.filter(|q| q.link == Link::Shaft) {
                before = before.max(0.5 * q.coupler.d + 2.0);
            }
            xp = xe + te + before;
            let top = if flat { (rk + 9.0).max(if coupled { ts[1] + 7.0 } else { 0.0 }) } else { self.cheek_top(&b) - zc };
            let ends = [if flat { -top } else { low }, top];
            let mut cheeks = [0; 2];
            for (i, s) in [-1.0, 1.0].into_iter().enumerate() {
                // the plate next to a long belt carries its idler as well
                let mut own = ends;
                if let Some(q) = link.filter(|q| q.link == Link::Belt && !q.motor && i == 1) {
                    let e = v3(q.towards.x * self.k, q.towards.y * self.k, q.towards.z).dot(t);
                    let more = parts::pulley_radii(&q.belt, q.teeth)[1] + 3.0 + BRACKET;
                    own = if e < 0.0 { [own[0].min(-more), own[1]] } else { [own[0], own[1].max(more)] };
                }
                cheeks[i] = self.a.block("主動輪側板", PLATE, w, pt(xe + te, s * g[i], own[0]), pt(xp + behind, s * (g[i] + tk), own[1]), 0.0)?;
                let at = pt(xp, s * g[i], 0.0);
                self.a.drill(cheeks[i], at, w * s, &[(round(rk), k.width), (round(rk - 2.0), 0.0)], true)?;
                self.a.bought("軸承", k.name, STEEL, &Frame::new(at, w * s, V3::X), || parts::ring(k.d, k.outer, k.width, tol))?;
            }
            let screws = |a: &mut Self| {
                [-1.0, 1.0].into_iter().enumerate().try_for_each(|(i, s)| a.cheek_screws(cheeks[i], 1.0, pt(0.0, s * (g[i] + 0.5 * tk), 0.0), t, ends, M5))
            };
            // the spacers of a motor behind a coupler cannot give way, the screws of an offset motor can
            if !coupled {
                screws(self)?;
            }
            let o = pt(xp, g[1] + tk, 0.0);
            // the strand at +t holds the carriage, so the wheels turn with it
            let omega = t.cross(V3::X) * (1.0 / rp);
            let mut first = 2.0;
            if let Some(q) = link.filter(|q| q.link == Link::Belt) {
                let clear = self.standoffs[0] - 7.0;
                let rf = parts::pulley_radii(&q.belt, q.teeth)[1];
                if q.motor && rf > clear {
                    return Err(format!("長皮帶的帶輪太大，會碰到馬達座（半徑 {} mm，最多 {} mm）。請減少連動帶輪的齒數或換小一點的皮帶 (link_teeth is too large)", plain(rf, 1), plain(clear, 1)));
                }
                first = 1.0 + self.link_pulley(q, o, w, V3::X, k.d, omega)?;
                self.tighten = Some(Tighten { mount: cheeks[1], o, w, side: V3::X, lift: 0.0, keep: 0.0 });
            }
            let reach = match &gearing {
                _ if !self.has_motor() => first - 1.0,
                None => self.inline(&Inline { mount: cheeks[1], thick: tk, o, w, v: V3::X, t, ts, start: first, bore: k.d, spin })?,
                Some(g2) => {
                    let u = if below { -V3::Z } else { V3::X };
                    let back = if below { rk + 9.0 } else { xp - xe - te - 0.5 };
                    self.fold(&Fold { mount: cheeks[1], lift: 0.0, keep: 0.0, o, w, u, back, half: rk + 9.0, opening: rk - 2.0, bore: k.d, spin }, g2)?
                }
            };
            if coupled {
                screws(self)?;
            }
            self.a.motion = Motion::Spin(spin);
            let mut start = -(g[0] + k.width);
            if let Some(q) = link.filter(|q| q.link == Link::Shaft) {
                // the shaft comes out at the inner side, where the long one is coupled to it
                let from = g[0] + tk + 2.0;
                self.port_at = Some(PortAt { at: pt(xp, -from, 0.0), dir: -w, omega, bore: k.d });
                start = -from - 0.5 * (q.coupler.l - q.coupler.gap) + 0.5;
            }
            let length = g[1] + tk + reach - start;
            let at = Frame::new(pt(xp, start, 0.0), w, V3::X);
            self.a.bought("傳動軸", &format!("Ø{} L={}", k.d, plain(length, 1)), BRIGHT, &at, || parts::turned(&[(k.d, length)], [None, None], tol))?;
            for from in [-g[0], g[1] - 1.5] {
                let at = Frame::new(pt(xp, from, 0.0), w, V3::X);
                self.a.bought("軸墊圈", &format!("{}×{}×1.5", k.d, k.d + 4.0), STEEL, &at, || parts::ring(k.d, k.d + 4.0, 1.5, tol))?;
            }
            self.a.motion = Motion::Spin(-spin);
            let at = Frame::new(pt(xp, wide + b.hub, 0.0), -w, V3::X);
            self.a.bought("同步帶輪", &pulley_spec(k.d), SILVER, &at, || parts::pulley(&b, teeth, k.d, true, tol))?;
            self.a.motion = Motion::Fixed;
        }
        // the other end, where the belt is tightened
        let (m, tk, g) = (b.idler_screw, IDLER_CHEEK, wide + 1.5);
        let xi = xe + te + (rf + 2.0).max(5.0 + m.head[0]) + 5.0;
        let top = (rf + 1.0).max(m.head[0] + 3.0).max(if flat { 14.0 } else { 0.0 });
        let ends = [if flat { -top } else { low }, top];
        let mut cheeks = [0; 2];
        for (i, s) in [-1.0, 1.0].into_iter().enumerate() {
            let far = -xi - 5.0 - (0.5 * m.clear + 5.0).max(rf);
            cheeks[i] = self.a.block("惰輪側板", PLATE, w, pt(-xe - te, s * g, ends[0]), pt(far, s * (g + tk), ends[1]), 0.0)?;
            self.cheek_screws(cheeks[i], -1.0, pt(0.0, s * (g + 0.5 * tk), 0.0), t, ends, M4)?;
        }
        let slot = V3::X * 5.0;
        let layers = [Layer::Clear(cheeks[0], slot), Layer::Own(2.0 * g), Layer::Clear(cheeks[1], slot), Layer::Nut];
        self.a.bolt(m, pt(-xi, -g - tk, 0.0), w, &layers, Head::Proud)?;
        for from in [-g, wide] {
            let at = Frame::new(pt(-xi, from, 0.0), w, V3::X);
            self.a.bought("惰輪墊圈", &format!("{}×{}×1.5", m.d, m.d + 4.0), STEEL, &at, || parts::ring(m.d + 0.1, m.d + 4.0, 1.5, tol))?;
        }
        self.a.motion = Motion::Spin(spin);
        let at = Frame::new(pt(-xi, -wide, 0.0), w, V3::X);
        self.a.bought("惰輪（含軸承）", &format!("{} {teeth}T 孔 {}", b.name, m.d), SILVER, &at, || parts::pulley(&b, teeth, m.d + 0.1, false, tol))?;
        self.a.motion = Motion::Fixed;
        let at = Frame::new(pt(0.0, -0.5 * b.width, 0.0), w, V3::X);
        let length = parts::belt_length(xp + xi, [rp, rp]);
        self.d.belt_length = length;
        let spec = format!("{} 開口 L={}", b.name, up_to(length + 40.0, 10.0));
        self.a.bought("同步帶（主傳動）", &spec, BELT, &at, || parts::belt_band(&b, [v2(-xi, 0.0), v2(xp, 0.0)], [rp, rp], tol))?;
        self.a.motion = Motion::Slide;
        self.belt_clamp(&b, rp)?;
        self.a.motion = Motion::Fixed;
        Ok(())
    }

    /// The rack lies on the side of the base with its teeth up. Motor and pinion hang on the edge of the carriage.
    fn rack_drive(&mut self) -> Done {
        let tol = self.a.tol;
        let r = rack_of(&self.s.drive);
        let q = self.pinion.ok_or("齒條沒有小齒輪 (no pinion)")?;
        let (n, zc, radius) = (V3::Y * self.fy, self.d.drive_z, r_pitch(self.s, q.teeth));
        let back = zc - radius - r.pitch_line;
        let (side, zh) = (0.5 * self.d.base_width + self.shim, back + r.hole);
        let (p, slant) = (r.pitch(), r.slant());
        let total = ((2.0 * self.xe - 1.0 - slant) / p).floor() as u32;
        // the nuts have to lie in their slots as a whole
        let nut = if self.s.base.kind == BaseKind::Extrusion { 0.5 * profile(self.s.base.series).nut[0] + 1.0 } else { 0.0 };
        let mut bars = rack_bars(&r, total, nut);
        let length = total as f64 * p;
        let base = if self.bases.len() > 1 && self.fy > 0.0 { self.bases[1] } else { self.bases[0] };
        let last = match (self.s.base.kind, self.s.base.series) {
            (BaseKind::Plate, _) => Layer::Tap(base, (2.0 * r.screw.d).max(10.0)),
            (_, series) => {
                let open = profile(series).open;
                if r.screw.d + 0.15 > open {
                    return Err(format!(
                        "{} 要用 M{} 螺絲，{} 的槽口只有 {} mm，裝不下；請換小一級的齒條或大一級的鋁擠型 (the slot of this profile is too narrow for the screws of the rack)",
                        r.name, r.screw.d, series.label_zh(), plain(open, 1)
                    ));
                }
                Layer::SlotNut(series)
            }
        };
        // racks may sit a bit to the left or right, so that their screws miss the other holes of the base
        let slack = self.xe - 0.5 * (length + slant);
        // the front of slanted ends lies a bit to one side
        let first = 0.5 * (self.fy * slant - length);
        let grip = r.width - r.sunk[1];
        let mut names = Vec::new();
        let mut plans = None;
        let mut strips = Vec::new();
        if self.shim > 0.0 {
            // a strip below every piece, no higher than the base
            let top = (back + r.pitch_line - 1.25 * r.module).min(0.0);
            // helical teeth: the back lies to one side of the front
            let mut x = first - self.fy * r.lean(r.width);
            for b in &bars {
                let to = x + b.teeth as f64 * p;
                strips.push(self.a.block("齒條墊條", PLATE, V3::Y, (n * (side - self.shim)).with_z(back) + V3::X * (x + slack.min(1.0)), (n * side).with_z(top) + V3::X * (to - slack.min(1.0)), 0.0)?);
                x = to;
            }
        }
        // with all screws at first, and with fewer of them if it has to be
        for (fewer, i) in [false, true].into_iter().flat_map(|f| (0..=2 * slack as i32).map(move |i| (f, i))) {
            let shift = 0.5 * ((i + 1) / 2) as f64 * if i % 2 == 0 { -1.0 } else { 1.0 };
            let mut found = Vec::new();
            let mut x = first + shift;
            for (k, b) in bars.iter().enumerate() {
                let bolts = |holes: &Vec<f64>| -> Option<Vec<_>> {
                    holes.iter().map(|h| {
                        let at = (n * (side + grip)).with_z(zh) + V3::X * (x + h);
                        let mut layers = vec![Layer::Own(grip)];
                        layers.extend(strips.get(k).map(|s| Layer::Clear(*s, V3::ZERO)));
                        layers.push(last);
                        self.a.plan(r.screw, at, -n, &layers, Head::Proud)
                    }).collect()
                };
                let most = b.options[0].len();
                let good = b.options.iter().filter(|h| fewer || h.len() == most).find_map(|h| Some((h.clone(), bolts(h)?)));
                let Some(good) = good else { break };
                found.push(good);
                x += b.teeth as f64 * p;
            }
            if found.len() == bars.len() {
                let mut screws = Vec::new();
                for (b, (holes, bolts)) in bars.iter_mut().zip(found) {
                    b.holes = holes;
                    screws.extend(bolts);
                }
                plans = Some((shift, screws));
                break;
            }
        }
        let (shift, screws) = plans.ok_or("齒條的固定螺絲會碰到底座上別的孔，請把底板加厚或加寬，或換一種模數 (the screws of the rack do not fit into the base)")?;
        screws.into_iter().try_for_each(|b| self.a.put(b))?;
        let mut x = first + shift;
        for b in &bars {
            // the profile of the rack has its counterbores outside
            let start = if self.fy > 0.0 { x + b.teeth as f64 * p } else { x };
            let holes: Vec<f64> = if self.fy > 0.0 { b.holes.iter().map(|h| b.teeth as f64 * p - h).collect() } else { b.holes.clone() };
            let at = Frame { o: (n * side).with_z(back) + V3::X * start, x: V3::X * -self.fy, y: V3::Z, z: n };
            let spec = b.spec(&r);
            // two pieces that are cut alike have their holes at the same places seen from either end
            let spec = if b.symmetric(p) { spec } else { format!("{spec}（{}）", if self.fy > 0.0 { "左起" } else { "右起" }) };
            self.a.bought("齒條", &spec, STEEL, &at, || parts::rack_body(&r, b.teeth, &holes, tol))?;
            names.push(spec);
            x += b.teeth as f64 * p;
        }
        if bars.iter().any(|b| b.drilled) {
            self.note("齒條裁短後孔距不夠，要在兩端另鑽固定孔 (the short rack needs holes of its own)".into());
        }

        // motor and pinion travel with the carriage
        self.a.motion = Motion::Slide;
        let (h, tk) = (motor_reach(&self.motor), motor_web(self.motor));
        let [lc, wc, tc] = self.d.carriage;
        let (inner, z) = (0.5 * wc, self.d.carriage_z);
        let wide = (h + 12.0).min(0.5 * lc);
        let plate = self.a.block("齒條馬達板", PLATE, V3::Y, (n * inner).with_z(zc - h) - V3::X * wide, (n * (inner + tk)).with_z(z + tc) + V3::X * wide, 0.0)?;
        // the holes are slots, so that the pinion can be set to the rack
        self.mount_motor(plate, tk, Frame::new((n * (inner + tk)).with_z(zc), -n, V3::X), V3::Z * RACK_SLOT)?;
        let m = if tc >= 12.0 { M5 } else { M4 };
        let layers = [Layer::Clear(plate, V3::ZERO), Layer::Tap(self.carriage, 14.0)];
        let mut count = 0;
        // beside the motor, and above it if there is room
        let above = z + 0.5 * tc - 0.5 * m.head[0] > zc + h;
        for side in [-1.0f64, 1.0] {
            let points: Vec<V3> = down_to(wide - 6.0, h + 4.0).into_iter().map(|x| (n * (inner + tk)).with_z(z + 0.5 * tc) + V3::X * (side * x)).collect();
            count += self.a.bolt_first(m, &points, -n, &layers, Head::Flush)?.is_some() as u32;
            if above {
                let points: Vec<V3> = down_to(0.6 * h, 6.0).into_iter().map(|x| (n * (inner + tk)).with_z(z + 0.5 * tc) + V3::X * (side * x)).collect();
                self.a.bolt_first(m, &points, -n, &layers, Head::Flush)?;
            }
        }
        if count < 2 {
            return Err("齒條馬達板鎖不到滑台邊緣，請把滑台加長或加厚 (no room for the screws between the motor plate and the carriage)".into());
        }
        // a tooth of the pinion points into the space of the rack that is closest below it, with the carriage in the middle of its travel
        let e = first + shift - self.k * self.d.travel_center;
        let e = e - (e / p).round() * p;
        let toward = V3::Z * -f64::cos(e / radius) + V3::X * f64::sin(e / radius);
        let (hub, _) = pinions_of(&self.s.drive);
        let [wide, back] = parts::pinion_teeth(&r);
        let bore = self.motor.shaft[0];
        let deep = side + r.width - back + hub;
        let rate = n.dot(V3::Y) * -1.0 / radius;
        self.a.motion = Motion::Roll(rate);
        let name = pinion_name(&r, &q, self.s.drive.pinion_hard, bore);
        let helix = if r.helix > 0.0 { format!("β{}° ", plain(r.helix, 2)) } else { String::new() };
        let spec = format!("{name} M{} {}T {helix}寬 {wide} 孔 {bore}", r.module, q.teeth);
        self.a.bought("小齒輪", &spec, STEEL, &Frame::new((n * deep).with_z(zc), -n, toward), || parts::pinion_body(&r, q.teeth, [q.hub, hub], bore, tol))?;
        self.a.motion = Motion::Fixed;
        let held = (self.motor.shaft[1] - tk - (inner - deep)).min(hub + wide);
        if held < 1.2 * bore {
            self.note(format!("馬達軸只插入小齒輪 {} mm，建議換長軸馬達 (the motor shaft reaches only {} mm into the pinion)", plain(held, 1), plain(held, 1)));
        }
        if r.custom {
            self.note(format!("{}齒條與小齒輪沒有現成型錄品，要訂製；外形沿用同模數的直齒型錄品，容許力是估計值 (made to order)", r.teeth.label_zh()));
        }
        if r.teeth == RackTeeth::Helical {
            self.note("斜齒會沿馬達軸推，請確認馬達型錄的容許軸向負荷；人字齒沒有這個力 (helical teeth push along the motor shaft)".into());
        }
        let stocked = r.custom || r.name == "SRFK1" && name.ends_with(['A', 'B', 'C']) || bore == q.bore;
        if !stocked {
            self.note(if bore < q.bore {
                format!("現貨 {} 的孔是 Ø{}，比馬達軸 Ø{bore} 大：要加襯套，或訂製孔徑 (the bore in stock is larger than the motor shaft)", name.trim_end_matches('H'), q.bore)
            } else {
                format!("小齒輪的孔要由 Ø{} 加工到 Ø{bore} (the bore of the pinion has to be enlarged)", q.bore)
            });
        }
        if self.s.guide.blocks == 1 {
            self.note("齒條在側面推，滑台會受到偏轉力矩；建議每支導軌用 2 個以上的滑塊 (the rack pushes at the side: use two or more blocks per rail)".into());
        }
        self.d.rack = Some(RackDims { module: r.module, tooth: r.teeth, helix: r.helix, pressure: r.pressure(), pinion: name, teeth: q.teeth, radius, length, bars: names, offset: side + 0.5 * r.width });
        Ok(())
    }

    /// The carriage holds on to one strand: to the upper one, or to the one at +Y of a horizontal belt.
    fn belt_clamp(&mut self, b: &Belt, rp: f64) -> Done {
        let (zc, z) = (self.d.drive_z, self.d.carriage_z);
        // back of the belt and bottom of the grooves for its teeth, seen from the middle between the strands
        let (back, teeth) = (rp + b.back, rp - b.inside - b.groove[1]);
        let gap = back - teeth;
        let flat = self.flat();
        let side = 0.5 * b.width + 8.0;
        let (seat, jaw) = if flat {
            let seat = self.a.block("皮帶夾座", PLATE, V3::X, v3(-20.0, back, zc - side), v3(20.0, back + CLAMP_SEAT, z), 0.0)?;
            (seat, self.a.block("皮帶壓板", PLATE, V3::Y, v3(-20.0, teeth - 5.0, zc - side), v3(20.0, teeth, zc + side), 0.0)?)
        } else {
            let seat = self.a.block("皮帶夾座", PLATE, V3::Z, v3(-20.0, -side, zc + back), v3(20.0, side, z), 0.0)?;
            (seat, self.a.block("皮帶壓板", PLATE, V3::Z, v3(-20.0, -side, zc + teeth - 5.0), v3(20.0, side, zc + teeth), 0.0)?)
        };
        for (x, s) in [(6.0, 1.0), (-6.0, 1.0), (-6.0, -1.0), (6.0, -1.0)] {
            let beside = s * (0.5 * b.width + 4.0);
            if flat {
                let layers = [Layer::Clear(seat, V3::ZERO), Layer::Own(gap), Layer::Tap(jaw, 5.0)];
                self.a.bolt(M3, v3(x, back + CLAMP_SEAT, zc + beside), -V3::Y, &layers, Head::LowFlush)?;
            } else {
                let layers = [Layer::Clear(jaw, V3::ZERO), Layer::Own(gap), Layer::Tap(seat, 6.0)];
                self.a.bolt(M3, v3(x, beside, zc + teeth - 5.0), V3::Z, &layers, Head::LowFlush)?;
            }
        }
        let places: Vec<(f64, f64)> =
            if flat { [15.0, -15.0].map(|x| (x, back + 0.5 * CLAMP_SEAT)).into() } else { [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].map(|(x, s)| (15.0 * x, s * (0.5 * b.width + 4.0))).into() };
        for (x, y) in places {
            let points = [0.0, 1.0, 2.0, -1.0].map(|d| v3(x - d * x.signum(), y, z + self.d.carriage[2]));
            let layers = [Layer::Clear(self.carriage, V3::ZERO), Layer::Tap(seat, 10.0)];
            if self.a.bolt_first(M4, &points, -V3::Z, &layers, Head::Flush)?.is_none() {
                return Err("皮帶夾座鎖不到滑台上 (no room for the screws of the belt clamp)".into());
            }
        }
        Ok(())
    }

    fn limits(&mut self) -> Done {
        let l = self.s.limits.clone();
        let tol = self.a.tol;
        let [lc, _, tc] = self.d.carriage;
        let sides = [(l.left, -self.k, "左"), (l.right, self.k, "右")];
        let ld = lc.min((16.0 + self.s.crash() - l.overtravel + 8.0).max(40.0));
        let zb = self.d.carriage_z - 6.0;
        let (y1, half) = (self.y1, 0.5 * self.d.base_width);
        // the dogs on the carriage
        self.a.motion = Motion::Slide;
        for fy in [-1.0, 1.0] {
            if !sides.iter().any(|s| s.0.enabled && self.face(s.0.face) == fy) {
                continue;
            }
            let (x, top) = (0.5 * ld, self.d.carriage_z + tc.min(12.0));
            let path = Path::polygon(&[v2(x - 8.0, zb), v2(x, zb + 5.0), v2(x, top), v2(-x, top), v2(-x, zb + 5.0), v2(8.0 - x, zb)]);
            let y = [fy * (y1 + 5.0), fy * (y1 + 10.0)];
            let body = Body::new(V3::Y, path, vec![], [y[0].min(y[1]), y[0].max(y[1])], tol)?;
            let spec = format!("鋼板 {}×{}×5", plain(ld, 1), plain(top - zb, 1));
            let dog = self.a.made("極限開關撞塊", spec, DOG, body);
            let mut count = 0;
            for s in [-1.0, 1.0] {
                let mut points = Vec::new();
                for z in [5.0, 4.5, 5.5, 4.0, 6.0] {
                    points.extend((0..12).map(|i| v3(s * (x - 6.0 - i as f64), y[1], self.d.carriage_z + z)));
                }
                let layers = [Layer::Clear(dog, V3::ZERO), Layer::Tap(self.carriage, DOG_TAP_DEPTH)];
                count += self.a.bolt_first(M3, &points, V3::Y * -fy, &layers, Head::LowProud)?.is_some() as u32;
            }
            if count < 2 {
                return Err("極限開關的撞塊鎖不到滑台上，請把滑台加長 (no room for the screws of the limit switch dog)".into());
            }
        }
        self.a.motion = Motion::Fixed;
        let zh = zb - parts::SWITCH_TOP - 0.2;
        let zm = if self.s.base.kind == BaseKind::Plate { 0.5 * self.low() } else { -0.5 * profile(self.s.base.series).grid };
        let zlow = (zm - 5.5).max(self.low() + 0.5);
        let xr = 0.5 * self.d.usable_travel + l.overtravel + 0.5 * ld - 8.0;
        let center = self.k * self.d.travel_center;
        let small = l.kind == SwitchKind::Microswitch;
        let base_of = |a: &Lay, fy: f64| if a.bases.len() == 1 || fy < 0.0 { a.bases[0] } else { a.bases[1] };
        for (i, (s, sx, zh_name)) in sides.iter().enumerate() {
            if !s.enabled {
                continue;
            }
            let fy = self.face(s.face);
            let other = sides[1 - i].0;
            let shared = other.enabled && other.face == s.face;
            // the screws of the bracket go to the middle of the axis if there is room, else to its end
            let place = [-sx, *sx].into_iter().find_map(|d| {
                let x = center + xr * sx + if small { parts::SWITCH_ROLLER * d } else { 0.0 };
                let ends = [x - 11.0 * d, x + 40.5 * d].map(|v| v * sx);
                (ends[0].max(ends[1]) <= self.xe - 0.5 && ends[0].min(ends[1]) >= -self.xe + 0.5
                    && (!shared || ends[0].min(ends[1]) >= center * sx + 0.5)).then_some((x, d))
            });
            let (x, d) = place.ok_or_else(|| {
                format!(
                    "{zh_name}極限開關放不下，請把兩個開關放在不同面、加長滑台，或加大行程餘量 (no room for the {} limit switch: use both faces, a longer carriage or a larger margin)",
                    if i == 0 { "left" } else { "right" }
                )
            })?;
            let depth = if small { 5.0 } else { 15.0 };
            let top = if small { zh + 3.5 } else { zb - 7.0 };
            let (a, b, c) = (half * fy, y1 * fy, (y1 + depth) * fy);
            let mut corners = vec![v2(a, zlow), v2(c, zlow), v2(c, top)];
            if y1 - half > 0.05 {
                corners.extend([v2(b, top), v2(b, -1.0), v2(a, -1.0)]);
            } else {
                corners.push(v2(a, top));
            }
            if fy < 0.0 {
                corners.reverse();
            }
            let ends = [x - 11.0 * d, x + 40.5 * d];
            let body = Body::new(V3::X, Path::polygon(&corners), vec![], [ends[0].min(ends[1]), ends[0].max(ends[1])], tol)?;
            let spec = format!("{} 51.5×{}×{}", self.a.plate_name(), plain(y1 + depth - half, 1), plain(top - zlow, 1));
            let bracket = self.a.made(if small { "極限開關座" } else { "近接開關座" }, spec, PLATE, body);
            let thick = y1 + depth - half;
            // the long nuts of large profiles need more space between them
            let nut = if self.s.base.kind == BaseKind::Extrusion { profile(self.s.base.series).nut[0] } else { 0.0 };
            let layers = [
                Layer::Clear(bracket, V3::X * if nut > 20.0 { 2.0 } else { 3.0 }),
                if self.s.base.kind == BaseKind::Plate { Layer::Tap(base_of(self, fy), 9.0) } else { Layer::SlotNut(self.s.base.series) },
            ];
            let head = if thick > 7.5 { Head::Flush } else { Head::LowProud };
            let mut centers = if nut > 20.0 { [11.5, 34.0] } else if nut > 14.0 { [12.5, 33.0] } else { [17.5, 32.5] };
            // An asymmetric stroke can put an SBR foot screw under a switch
            // mounting hole. Try translating the slot pair on the plate before
            // drilling either hole, keeping the roller and slot spacing fixed.
            if self.s.base.kind == BaseKind::Plate {
                let fits = |from: f64| self.a.plan(M4, v3(x + from * d, c, zm), V3::Y * -fy, &layers, head).is_some();
                if let Some(pair) = (0..=8).map(|shift| centers.map(|from| from - shift as f64)).find(|pair| pair.iter().copied().all(fits)) {
                    centers = pair;
                }
            }
            for from in centers {
                // the longest nuts may only move apart
                let out = if from < 20.0 { -d } else { d };
                let moves = if nut > 20.0 { [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 2.5].map(|v| v * out) } else { [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0] };
                let points = moves.map(|v| v3(x + from * d + v, c, zm));
                // the slot stays where it is in the bracket, so that it is the first point that has to fit
                if self.a.bolt_first(M4, &points[..1], V3::Y * -fy, &layers, head)?.is_none() {
                    self.a.bolt_first(M4, &points[1..], V3::Y * -fy, &layers, head)?.ok_or("極限開關座鎖不到底座側面 (no room for the screws of a limit switch bracket)")?;
                }
            }
            if small {
                let y = if d == fy { c } else { fy * (y1 + 5.0 + parts::SWITCH_WIDTH) };
                let at = Frame::new(v3(x, y, zh), V3::Y * d, V3::X * -d);
                self.a.bought("滾輪微動開關", "SS-5GL2", SWITCH, &at, || parts::switch_body(tol))?;
                self.a.bought("開關滾輪臂", "（含在微動開關內）", BRIGHT, &at, || parts::switch_lever(tol))?;
                for e in [-0.5, 0.5] {
                    let p = v3(x + e * parts::SWITCH_HOLES, fy * (y1 + 5.0 + parts::SWITCH_WIDTH), zh);
                    self.a.bolt(M2, p, V3::Y * -fy, &[Layer::Own(parts::SWITCH_WIDTH), Layer::Tap(bracket, 5.0)], Head::Proud)?;
                }
            } else {
                let y = fy * (y1 + 7.5);
                self.a.drill(bracket, v3(x, y, top), -V3::Z, &[(round(4.0), 0.0)], true)?;
                let at = Frame::new(v3(x, y, zb - 1.0 - 40.0), V3::Z, V3::X);
                self.a.bought("近接開關", "M8×1 電感式 NPN", BRASS, &at, || parts::turned(&[(8.0, 40.0)], [None, None], tol))?;
                let at = Frame::new(v3(x, y, top), V3::Z, V3::X);
                self.a.bought("近接開關螺帽", "M8×1", BRASS, &at, || parts::nut(13.0, 4.0, 8.0, tol))?;
            }
        }
        Ok(())
    }
}

/// The motor as it is ordered, with or without a brake.
/// Least teeth of a pulley that leave some material around its bore.
pub(crate) fn least_teeth(b: &Belt, bore: f64) -> u32 {
    (12..400).find(|z| 2.0 * parts::pulley_radii(b, *z)[2] >= bore + 3.0 && *z >= b.least).unwrap_or(b.least)
}

/// Shaft coupling along Z of its frame, for two shafts with the diameters `d`. The motion has to be set before.
pub(crate) fn put_coupler(a: &mut Asm, kind: CouplerKind, c: &CouplerSize, d: [f64; 2], f: &Frame) -> Done {
    let (tol, bore, hub) = (a.tol, d[0].max(d[1]), 0.5 * (c.l - c.gap));
    let at = |w: f64, z: V3, x: V3| Frame::new(f.o + f.z * w, z, x);
    let name = format!("聯軸器（{}）", kind.label_zh());
    let spec = format!("Ø{}×{} 孔 {}/{}", c.d, plain(c.l, 1), d[0], d[1]);
    let inner = format!("Ø{}×{}（含在聯軸器內）", c.d, plain(c.l, 1));
    match kind {
        CouplerKind::Rigid | CouplerKind::Beam => {
            a.bought(&name, &spec, SILVER, &at(0.0, f.z, f.x), || parts::coupler_body([c.d, c.l], d, kind == CouplerKind::Beam, tol))?;
        }
        CouplerKind::Jaw | CouplerKind::Disc => {
            let jaws = if kind == CouplerKind::Jaw { c.gap - 1.0 } else { 0.0 };
            a.bought(&name, &spec, SILVER, &at(0.0, f.z, f.x), || parts::coupler_hub(c.d, hub, d[0], [bore, jaws], tol))?;
            // the jaws of the second hub stand between those of the first one
            let half = inner.clone() + &format!(" 孔 {}", d[1]);
            // Its local Z points back toward the first hub. Reverse the
            // local rate so both halves and the spider rotate together.
            let drive = a.motion;
            if let Motion::Spin(rate) = drive { a.motion = Motion::Spin(-rate); }
            let second = a.bought("聯軸器輪轂", &half, SILVER, &at(c.l, -f.z, -f.x), || parts::coupler_hub(c.d, hub, d[1], [bore, jaws], tol));
            a.motion = drive;
            second?;
            if kind == CouplerKind::Jaw {
                a.bought("聯軸器梅花墊", &inner, SPIDER, &at(hub + c.s, f.z, f.x), || parts::coupler_spider(c.d, bore, c.gap - 2.0 * c.s, tol))?;
            } else {
                a.bought("聯軸器膜片", &inner, BRIGHT, &at(hub, f.z, f.x), || parts::coupler_disc(c.d, c.gap, tol))?;
            }
        }
    }
    Ok(())
}

pub fn chosen_motor(s: &AxisSpec) -> Result<MotorSize, String> {
    let mut m = motor(s.motor.model);
    if s.motor.brake && !m.stepper() {
        if m.brake[0] == 0.0 {
            return Err(format!("{} 沒有附煞車的型式，請換一顆馬達 (this motor has no version with a brake)", m.name));
        }
        [m.length, m.inertia, m.mass] = m.brake;
    }
    Ok(m)
}

/// Thickness of the plates that hold the idler, and of the belt clamp beside a horizontal belt.
const IDLER_CHEEK: f64 = 8.0;
const CLAMP_SEAT: f64 = 10.0;

fn motor_web(motor: MotorSize) -> f64 {
    if motor.size < 57.0 { 8.0 } else { 10.0 }
}

impl MotorBracket {
    /// Keep the inside of the wall 4.5 mm inboard of the original M5 center.
    fn outer(self, ys: f64) -> f64 {
        ys - 4.5 + self.wall
    }

    fn flange_center(self, ys: f64) -> f64 {
        self.outer(ys) + 0.5 * self.foot()[1]
    }
}

/// Thickness of the plates with the bearings of the pulley shaft.
fn own_cheek(s: &AxisSpec, b: &Belt) -> f64 {
    (b.shaft.width + 3.0).max(if s.motor.coupled(DriveKind::Belt) { 10.0 } else { 0.0 })
}

/// How far the plates around the pulleys of a horizontal belt reach from its middle, away from the motor and towards it.
fn flat_extent(s: &AxisSpec, b: &Belt) -> [f64; 2] {
    let wide = 0.5 * parts::pulley_length(b);
    let idler = wide + 1.5 + IDLER_CHEEK;
    if s.motor.coupling == Coupling::Direct && s.motor.pulley == PulleyDrive::MotorShaft {
        return [idler, idler.max(wide + b.hub + 11.0)];
    }
    let own = 1.5 + own_cheek(s, b);
    [idler.max(wide + own), idler.max(wide + b.hub + own)]
}

/// Half of the width of the nut housing.
fn nut_half(s: &Screw) -> f64 {
    (0.5 * s.flange[0]).max(15.0)
}

/// How far slots for setting the pinion to the rack reach to both sides, and from the shaft to the edge of the plate that carries the motor.
const RACK_SLOT: f64 = 1.5;

fn motor_reach(m: &MotorSize) -> f64 {
    // screws with nuts have their heads in the plate, which needs an edge around them
    let head = if m.thread > 0.0 { m.screw.d } else { m.screw.low[0] };
    (0.5 * m.size).max(0.5 * (m.holes + head) + RACK_SLOT + 2.5)
}

/// Whether there is a screw of the right length for a rack on a profile with a strip of this thickness.
fn rack_screw_fits(s: &AxisSpec, r: &Rack, shim: f64) -> bool {
    if s.base.kind == BaseKind::Plate {
        return true;
    }
    let k = profile(s.base.series);
    let grip = r.width - r.sunk[1] + shim;
    LENGTHS.iter().any(|l| *l >= grip + k.lip + 0.7 * k.nut[2] - 1e-9 && *l <= grip + 0.5 * k.grid - k.core - 0.4 + 1e-9)
}

/// What to do if the motor on a rack reaches below its base and is in the way there; empty for other drives.
pub(crate) fn rack_hint(s: &AxisSpec) -> &'static str {
    if s.drive.kind == DriveKind::Rack { "。齒輪齒條請換模數較大的齒條、齒數較多的小齒輪或較小的馬達，讓馬達高過底座底面 (use a larger rack, more teeth or a smaller motor)" } else { "" }
}

/// Radius of the pitch circle of the pinion on a rack.
fn r_pitch(s: &AxisSpec, teeth: u32) -> f64 {
    rack_of(&s.drive).radius(teeth)
}

fn down_to(from: f64, to: f64) -> Vec<f64> {
    (0..).map(|i| from - 0.5 * i as f64).take_while(|v| *v >= to - 1e-9).collect()
}

/// What pinion and motor shaft take up outside of the rack, up to 1 mm before the motor plate.
fn pinion_room(s: &AxisSpec, m: &MotorSize, r: &Rack) -> f64 {
    (r.width + pinions_of(&s.drive).0).max(m.shaft[1] - motor_web(*m) - 1.0)
}

/// Height of the pitch line of a rack on the side of the base. On a plate it is lifted a bit if the motor would reach below the base.
fn rack_back(s: &AxisSpec, m: &MotorSize, height: f64, teeth: u32) -> Result<f64, String> {
    let r = rack_of(&s.drive);
    if s.base.kind == BaseKind::Extrusion {
        let hole = -0.5 * profile(s.base.series).grid;
        if hole - r.hole < -height - 1e-9 {
            return Err(format!("{} 的背面會低於底座底面，請換小一級的齒條或大一級的鋁擠型 (the rack reaches below the profile)", r.name));
        }
        return Ok(hole - r.hole + r.pitch_line);
    }
    let least = r.least_plate();
    if height < least - 1e-9 {
        return Err(format!("{} 用 M{} 鎖在底板側面，底板至少要 {} mm 厚，目前 {height} mm (base.thickness must be at least {} mm for this rack)", r.name, r.screw.d, least, least));
    }
    let lift = (motor_reach(m) + 0.5 - r.pitch_line - r_pitch(s, teeth)).clamp(0.0, height - least);
    Ok(lift - height + r.pitch_line)
}

/// The pinion that is asked for, or the smallest one with 20 teeth or more that keeps the motor above the bottom of the base.
fn pick_pinion(s: &AxisSpec, m: &MotorSize, height: f64) -> Result<Pinion, String> {
    let (bore, module) = (m.shaft[0], rack(s.drive.rack).module);
    let all = pinions_of(&s.drive).1;
    let fits = |q: &&Pinion| q.largest_bore() >= bore;
    if s.drive.pinion_teeth > 0 {
        let list = || all.iter().map(|q| q.teeth.to_string()).collect::<Vec<_>>().join("、");
        let q = all.iter().find(|q| q.teeth == s.drive.pinion_teeth).ok_or_else(|| {
            format!("型錄的模數 {module} {}沒有 {} 齒的小齒輪可用，請改用 {} 齒 (drive.pinion_teeth is not in the catalog)", s.drive.rack_teeth.label_zh(), s.drive.pinion_teeth, list())
        })?;
        if !fits(&q) {
            let good: Vec<String> = all.iter().filter(fits).map(|q| q.teeth.to_string()).collect();
            let least = if good.is_empty() { "，請換大一級的齒條".into() } else { format!("，可用 {} 齒", good.join("、")) };
            return Err(format!("{} 齒小齒輪的輪轂 Ø{} 裝不下 Ø{bore} 的馬達軸{least} (the hub of the pinion is too small for the motor shaft)", q.teeth, q.hub));
        }
        return Ok(*q);
    }
    let high = |q: &&Pinion| rack_back(s, m, height, q.teeth).is_ok_and(|z| z + r_pitch(s, q.teeth) - motor_reach(m) >= -height);
    let usual = || all.iter().filter(|q| q.teeth >= 20).filter(fits);
    usual().find(high).or_else(|| usual().next()).copied().ok_or_else(|| format!("模數 {module} 的小齒輪裝不下 Ø{bore} 的馬達軸，請換大一級的齒條 (no pinion of this module fits the motor shaft)"))
}

/// Name in the catalog of KHK. The pinions of module 1 are in stock with small bores and a set screw.
fn pinion_name(r: &Rack, q: &Pinion, hard: bool, bore: f64) -> String {
    match r.teeth {
        _ if r.custom => return format!("訂製{}小齒輪{}", r.teeth.label_zh(), if hard { "（齒面淬硬）" } else { "" }),
        // a right hand rack needs a left hand pinion
        RackTeeth::Helical => return format!("KHK SH{}-{}L{}", r.module, q.teeth, if hard { "H" } else { "" }),
        _ => {}
    }
    let more = match (hard, q.teeth, bore) {
        (true, ..) => "H",
        (_, 20, 5.0) if r.module == 1.0 => "A",
        (_, 20, 6.0) if r.module == 1.0 => "B",
        (_, 20, 8.0) if r.module == 1.0 => "C",
        (_, 24, 6.0) if r.module == 1.0 => "A",
        (_, 25, 8.0) if r.module == 1.0 => "B",
        (_, 30, 6.0) if r.module == 1.0 => "A",
        (_, 30, 8.0) if r.module == 1.0 => "B",
        _ => "",
    };
    format!("KHK SS{}-{}{more}", r.module, q.teeth)
}

/// Piece of a rack: what it is cut from, its teeth, and its holes from the left end when its teeth look up and its counterbores to the front.
struct Bar {
    name: &'static str,
    teeth: u32,
    cut: bool,
    drilled: bool,
    /// Where the holes may be, the best first: other teeth can be cut off at the ends of a piece.
    options: Vec<Vec<f64>>,
    /// The chosen ones.
    holes: Vec<f64>,
}

impl Bar {
    fn spec(&self, r: &Rack) -> String {
        let length = plain(r.pitch() * self.teeth as f64, 2);
        if r.custom {
            return format!("訂製{}齒條 M{} β{}° 寬 {} 高 {} {} 齒 L={length}", r.teeth.label_zh(), r.module, plain(r.helix, 2), r.width, r.height, self.teeth);
        }
        let cut = if self.drilled { format!("裁成 {} 齒，另鑽孔 ", self.teeth) } else if self.cut { format!("裁成 {} 齒 ", self.teeth) } else { String::new() };
        format!("KHK {}-{} {cut}L={length}", r.name, self.name)
    }

    fn symmetric(&self, pitch: f64) -> bool {
        let l = pitch * self.teeth as f64;
        self.holes.first().zip(self.holes.last()).is_none_or(|(a, b)| (a - (l - b)).abs() < 0.05)
    }
}

/// Racks in a row with this many teeth together. Every piece is cut from the shortest one in the catalog that is long enough. `keep`: how
/// far the screws stay away from its ends at least.
fn rack_bars(r: &Rack, total: u32, keep: f64) -> Vec<Bar> {
    let p = r.pitch();
    let most = r.bars.iter().map(|b| b.1).max().unwrap_or(1);
    let count = total.div_ceil(most);
    let mut teeth = vec![most; count as usize];
    let rest = total - (count - 1) * most;
    let end = teeth.len() - 1;
    teeth[end] = rest;
    // a short rest has no room for two holes, so the last two pieces share
    if count > 1 && rest as f64 * p < 200.0 {
        teeth[end - 1] = (most + rest).div_ceil(2);
        teeth[end] = (most + rest) / 2;
    }
    teeth.into_iter().map(|z| {
        let RackBar(name, all, first, pitch, n) = *r.bars.iter().filter(|b| b.1 >= z).min_by_key(|b| b.1).expect("no piece is longer than the longest bar");
        let l = z as f64 * p;
        let edge = (0.5 * r.bore.max(r.sunk[0]) + 3.0 + r.slant()).max(keep);
        if z == all && (!r.custom || first >= edge) {
            return Bar { name, teeth: z, cut: false, drilled: false, options: vec![(0..n).map(|i| first + pitch * i as f64).collect()], holes: vec![] };
        }
        // whole teeth are cut off on both sides, as evenly as possible
        let cut = 0.5 * r.bore.max(r.sunk[0]) + r.slant() + 0.5;
        let mut options: Vec<Vec<f64>> = (0..=all - z).filter_map(|k| {
            // the holes that this piece really has: none of them may be cut open at an end
            let here = (0..n).map(|i| first - k as f64 * p + pitch * i as f64).filter(|h| *h > -cut && *h < l + cut).collect::<Vec<f64>>();
            let whole = here.len() >= 2 && here.iter().all(|h| *h >= edge && *h <= l - edge);
            // and no end may be loose
            (whole && here[0] <= 0.9 * pitch && l - here[here.len() - 1] <= 0.9 * pitch).then_some(here)
        }).collect();
        let aside = |h: &Vec<f64>| (h[0] - (l - h[h.len() - 1])).abs();
        options.sort_by(|a, b| b.len().cmp(&a.len()).then(aside(a).total_cmp(&aside(b))));
        let drilled = options.is_empty();
        if drilled {
            let end = (0.15 * l).max(edge.min(0.4 * l));
            options = (0..).map(|i| end + i as f64).take_while(|e| *e <= (0.3 * l).max(end)).map(|e| vec![e, l - e]).collect();
        }
        Bar { name, teeth: z, cut: z < all, drilled, options, holes: vec![] }
    }).collect()
}

/// Screw in the end of a shaft.
fn shaft_screw(d: f64) -> Metric {
    match d {
        d if d <= 6.0 => M3,
        d if d <= 10.0 => M4,
        d if d <= 13.0 => M5,
        d if d <= 20.0 => M6,
        _ => M8,
    }
}

/// Distances of two slots that are placed evenly around the middle of a profile.
fn slot_spacings(grid: f64, cells: u32) -> Vec<f64> {
    (1..cells).filter(|k| (cells - 1 - k) % 2 == 0).map(|k| grid * k as f64).collect()
}

/// Lays out an axis. `tol`: chord tolerance of the meshes [mm].
pub fn layout(s: &AxisSpec, tol: f64) -> Result<Layout, String> {
    layout_on(s, tol, &|_| Ok(Vec::new()), None)
}

/// The same with threads below the base at the places that `pads` gives for its dimensions.
pub fn layout_on(s: &AxisSpec, tol: f64, pads: &dyn Fn(&Dims) -> Result<Vec<Pad>, String>, port: Option<&Port>) -> Result<Layout, String> {
    s.check()?;
    if s.drive.kind == DriveKind::Screw && s.drive.ends == ScrewEnds::Units && s.drive.units().is_none() {
        return Err(format!(
            "{} 太細，車不出 FK／FF 支撐座要的軸頸；請改用「端板內裝軸承」或 Tr12 以上的螺桿 (this screw is too thin for support units: use drive.ends = plates or a thicker screw)",
            screw(s.drive.screw).name
        ));
    }
    let supported = s.guide.kind == GuideKind::Shaft && s.guide.shaft_mount == ShaftMount::Supported;
    let held = s.guide.kind == GuideKind::Shaft && !supported;
    if s.guide.kind == GuideKind::Rail && s.base.kind == BaseKind::Extrusion {
        let (m, open) = (rail(s.guide.rail).rail_screw, profile(s.base.series).open);
        if m.d + 0.15 > open {
            return Err(format!(
                "{} 的滑軌要用 M{} 螺絲，{} 的槽口只有 {} mm，裝不下；請換大一級的鋁擠型或小一級的滑軌 (the slot of this profile is too narrow for the screws of the rail)",
                s.guide.rail.label_zh(),
                m.d,
                s.base.series.label_zh(),
                plain(open, 1)
            ));
        }
    }
    if supported && s.base.kind == BaseKind::Extrusion {
        return Err("SBR 導軌只能裝在板材底座上。使用鋁擠型時請選「光軸」或「線性滑軌」 (SBR guides require a plate base)".into());
    }
    let block = match s.guide.kind {
        GuideKind::Rail => {
            let r = rail(s.guide.rail);
            Block { width: r.w, length: r.l, holes: [r.b, r.c], screw: r.screw, depth: parts::carriage_thread(&r), least: r.h, foot: 0.5 * r.wr }
        }
        GuideKind::Shaft => {
            let b = shaft_block(s.guide.shaft_diameter, s.guide.shaft_mount)?;
            let p = s.guide.sbr_support();
            let (least, foot) = if supported { (p.h + b.up, 0.5 * p.b) } else { (b.height + 1.5, 0.0) };
            Block { width: b.w, length: b.l, holes: [b.b, b.c], screw: b.screw, depth: b.depth, least, foot }
        }
    };
    let motor = chosen_motor(s)?;
    let any = s.limits.left.enabled || s.limits.right.enabled;
    let height = if s.base.kind == BaseKind::Plate { s.base.thickness } else { profile(s.base.series).grid * s.base.high as f64 };
    let on_motor = s.motor.coupling == Coupling::Direct && s.motor.pulley == PulleyDrive::MotorShaft;
    let direct = s.motor.coupling == Coupling::Direct;

    // heights and what the drive needs between the guides
    let (mut half, mut zc, mut under, length, teeth);
    let mut pinion = None;
    match s.drive.kind {
        DriveKind::Screw => {
            let k = screw(s.drive.screw);
            let (hh, r) = ((0.5 * k.flange[1]).max(12.0), 0.5 * k.bearing.outer);
            half = nut_half(&k);
            zc = (hh + 1.5).max(r + 1.5);
            under = hh.max(r + 1.5);
            // at both ends the heads of the flange screws come close to the bearing retainer with its screws
            length = (k.length - k.flange[2]).max(20.0) + k.flange[2] + 2.0 * (k.screw.head[1] + 6.0);
            teeth = 0;
        }
        DriveKind::Belt => {
            let b = belt(s.drive.belt);
            let bore = if on_motor { motor.shaft[0] } else { b.shaft.d };
            let least = (b.least..400).find(|z| 2.0 * parts::pulley_radii(&b, *z)[2] >= bore + 3.0).unwrap_or(b.least);
            teeth = if s.drive.pulley_teeth > 0 { s.drive.pulley_teeth } else { b.usual.max(least) };
            if teeth < least {
                return Err(format!("傳動帶輪只有 {teeth} 齒，Ø{bore} 的軸孔至少要 {least} 齒 (drive.pulley_teeth must be at least {least})"));
            }
            let rp = parts::pulley_radii(&b, teeth)[0];
            half = 0.5 * b.width + 8.0;
            zc = rp + b.back + 1.5;
            // a motor that would only just reach below the base is lifted
            let reach = 0.5 * motor.size + if on_motor { 0.5 } else if direct { 1.0 } else { 2.5 };
            if (direct || s.motor.offset == Offset::Beside) && reach > zc + height && reach - zc - height <= 5.0 {
                zc = reach - height;
            }
            under = rp + b.back + 8.0;
            length = 44.0;
            if s.drive.belt_plane == BeltPlane::Horizontal {
                half = rp + b.back + CLAMP_SEAT + 1.0;
                // all plates stay above the base, so that their screws can be reached
                let both = flat_extent(s, &b);
                // the axes at both ends of a long shaft have the same height
                let below = if port.is_some_and(|q| q.link == Link::Shaft) { both[0].max(both[1]) } else { both[if s.motor.level == Level::Above { 0 } else { 1 }] };
                zc = (0.5 * b.width + 9.0).max(below + 0.5);
                under = 0.5 * b.width + 8.5;
            }
        }
        DriveKind::Rack => {
            let q = pick_pinion(s, &motor, height)?;
            zc = rack_back(s, &motor, height, q.teeth)? + r_pitch(s, q.teeth);
            (half, under) = (15.0, (r_pitch(s, q.teeth) + rack(s.drive.rack).module + 1.0).max(motor_reach(&motor) - 10.0));
            // the screws of the motor plate stand beside the motor
            length = 2.0 * motor_reach(&motor) + 24.0;
            teeth = 0;
            pinion = Some(q);
        }
    }
    let mut z = (zc + under).max(block.least).max(if any { 23.0 } else { 0.0 });
    if !held && z > block.least + 0.1 {
        // the spacers need some thickness
        z = z.max(block.least + 3.0);
    }
    if s.drive.kind == DriveKind::Screw {
        zc = z - under;
    }

    // Keep the motor plate screws clear of FK supports. Both axes of a linked pair
    // need the same pulley spacing even on the side without a motor.
    let h = 0.5 * motor.size;
    let flange = s.drive.units().map_or(0.0, |u| 0.5 * u.0.flange.square + 7.0);
    let standoffs = [(h + 6.5).max(flange), (zc - 0.6 * h).max(7.0 - height), zc + 0.6 * h];
    let bracket = (s.motor.mount == MotorMount::OnePiece && s.motor.coupled(s.drive.kind)).then(|| {
        let mut b = s.motor.bracket;
        if b.wall == 0.0 {
            b.wall = 11.5;
        }
        if b.web == 0.0 {
            b.web = motor_web(motor);
        }
        b
    });

    // Keep clearance checks in terms of twice the distance from screw to guide.
    let scale = if s.low_load() { 2.0 } else { 1.0 };
    let specified = s.guide.spacing * scale;
    let dimension = if s.low_load() { "軌心至螺桿距離" } else { "導軌間距" };
    let rail_datum = if s.rail_shoulder_height() > 0.0 { s.base.shoulder_kind.width(s.base.shoulder_width, s.base.pin_diameter) } else { 0.0 };
    let rise = if s.base.shoulder_side == DatumSide::Inward { s.rail_shoulder_height() } else { 0.0 };
    let block_datum = if s.block_shoulder_height() > 0.0 { s.carriage.shoulder_kind.width(s.carriage.shoulder_width, s.carriage.pin_diameter) } else { 0.0 };
    let inboard = if s.carriage.shoulder_side == DatumSide::Inward { block_datum } else { 0.0 };

    // Resolve the rib before choosing the rail pitch. A long rib can extend
    // beyond the blocks and reach the screw bearing retainer at full overrun.
    let inset = if s.drive.kind == DriveKind::Screw { 5.5 } else { 2.0 };
    let n = s.guide.blocks as f64;
    // the heads of the screws in the middle of two blocks need some plate between them
    let apart = (block.holes[1] + block.screw.head[0] + 2.0 - block.length).max(1.0);
    let least = (n * block.length + 2.0 * inset + (n - 1.0) * apart).max(length);
    if s.carriage.length > 0.0 && s.carriage.length < least {
        return Err(format!(
            "滑台長度 {} mm 太短，放不下滑塊和傳動機構，至少要 {} mm (carriage.length must be at least {} mm)",
            s.carriage.length,
            plain(least, 1),
            plain(least, 1)
        ));
    }
    let lc = if s.carriage.length > 0.0 { s.carriage.length } else { up_to(least, 5.0) };

    let block_shift = if s.guide.blocks == 1 { 0.0 } else { 0.5 * (lc - block.length) - inset };
    let block_rib = if block_datum > 0.0 && s.carriage.shoulder_kind == DatumKind::Rib {
        let standard = (2.0 * block_shift + block.length).min(lc - 10.0);
        let rib = RibDims::resolve(s.carriage.rib, lc, standard, "滑台板")?;
        let [start, end] = rib.bounds(lc);
        let edge = block_shift - 0.5 * block.length;
        if end <= edge || start >= -edge {
            return Err("滑台凸邊必須貼到基準排的每個滑塊，請增加長度、減少退縮或調整偏移（carriage.rib）".into());
        }
        Some(rib)
    } else { None };
    let usable_travel = s.usable_travel();
    let cover = CoverDims::plan(s, usable_travel);
    let [tail, motor_extra] = cover.map_or([0.0; 2], |c| c.extra);

    let mut need = 2.0 * (half + 1.5 + 0.5 * block.width + inboard);
    // Wide inward shoulders still need separate faces and room for the base fasteners,
    // even if the nut is high enough to pass above both shoulders.
    if rise > 0.0 {
        let center = if s.base.mounting_holes && !s.machining.base.grid.replaces_auto() { 7.5 } else { 1.0 };
        need = need.max(2.0 * (block.foot + rail_datum + center));
    }
    // A high SBR carriage can put the drive well above the shoulders. Keep the
    // original rail pitch unless the strip actually reaches the drive's height.
    let under_nut = || zc - 0.5 * screw(s.drive.screw).flange[1];
    if rise > 0.0 && (s.drive.kind != DriveKind::Screw || rise + 0.5 > under_nut()) {
        need = need.max(2.0 * (half + 1.5 + block.foot + rail_datum));
    }
    if s.drive.kind == DriveKind::Screw {
        let keeper = match s.drive.units() {
            // only the holes in the end plates, which those for the shafts must not meet
            Some((u, _)) if held => (0.5 * u.flange.pilot[0]).max(0.36 * u.flange.circle + 0.5 * u.flange.screw.d) + 2.0,
            Some(_) => 0.0,
            None => 0.5 * screw(s.drive.screw).bearing.outer + 8.5,
        };
        let keeper_bottom = zc - 0.5 * screw(s.drive.screw).bearing.outer - 1.0;
        let own = if held {
            0.5 * s.guide.shaft_diameter + 1.0
        } else if rise > 0.0 && rise + 0.5 > keeper_bottom {
            block.foot + rail_datum
        } else {
            block.foot
        };
        need = need.max(2.0 * (keeper + own));
        if inboard > 0.0 && s.drive.units().is_none() {
            if let Some(rib) = block_rib {
                let gap = s.room() - s.crash() + motor_extra + rib.motor;
                if gap < 3.0 + M3.low[1] + 0.5 {
                    need = need.max(2.0 * (keeper + 0.5 * block.width + inboard));
                }
            }
        }
    }
    if specified > 0.0 && specified < need - 1e-9 {
        let least = plain(up_to(need / scale, 0.01), 2);
        return Err(format!(
            "{dimension} {} mm 太小，放不下傳動機構，至少要 {least} mm (guide.spacing must be at least {least} mm)",
            s.guide.spacing
        ));
    }
    let mut wanted = if specified > 0.0 { specified } else { up_to(need, 5.0) };
    // With end-supported shafts the backing plate also contains shaft pockets.
    if let Some(b) = bracket.filter(|b| b.flange && held && s.drive.kind == DriveKind::Screw) {
        let [ys, za, zb] = standoffs;
        let y = b.flange_center(ys);
        let d = s.guide.shaft_diameter;
        let shaft_z = z - shaft_block(d, ShaftMount::Ends)?.up;
        let clearance = 0.5 * d.max(shaft_screw(d).head[0] + 0.8) + 0.5 * M5.tap + 1.0;
        if [za, zb].iter().any(|row| (0.5 * wanted - y).hypot(row - shaft_z) < clearance) {
            let wider = up_to(2.0 * (y + clearance), 5.0);
            if specified > 0.0 {
                return Err(format!("馬達座法蘭的螺絲孔會碰到光軸端孔，請將{dimension}設為自動或加大至 {} mm (increase guide.spacing to clear the shaft ends)", wider / scale));
            }
            wanted = wider;
        }
    }
    let (mut spacing, mut cells, mut base_y) = (wanted, 0, vec![0.0]);
    let split = s.split_guide();
    let gap = 0.5 * wanted;
    // Balance the block and nut housing about the base center. At the ends,
    // a mechanical stop also needs a clear strip outside the bearing retainer.
    let drive_edge = if split && s.stops.kind != StopKind::None && s.drive.units().is_none() {
        let size = if s.stops.size > 0.0 { s.stops.size } else { 15.0_f64.max(s.stops.long()) };
        half.max(0.5 * screw(s.drive.screw).bearing.outer + 8.5 + size)
    } else {
        half
    };
    let mut rail_offset = (0.5 * (gap + drive_edge - 0.5 * block.width)).min(gap - 1.0);
    let envelope = |rail: f64| (rail + 0.5 * block.width).max(gap - rail + drive_edge);
    let mut width = 0.0;
    if s.base.kind == BaseKind::Extrusion {
        let g = profile(s.base.series).grid;
        let fixed = specified > 0.0;
        if split {
            let span = envelope(rail_offset);
            if held {
                // End-supported shafts need no slot along the guide itself.
                cells = if s.base.wide > 0 { s.base.wide } else if s.base.count == 2 { 1 } else { ((2.0 * span / g).ceil() as u32).clamp(2, 4) };
                if s.base.count == 2 {
                    let center = (span - 0.5 * g * cells as f64).max(0.5 * g * cells as f64);
                    base_y = vec![-center, center];
                }
            } else {
                // Pick a real negative-Y slot. Keep the screw on the opposite side
                // and prefer the narrowest combined base and carriage.
                let shaft_r = 0.5 * screw(s.drive.screw).d;
                let one = (2..=4)
                    .filter(|n| s.base.wide == 0 || *n == s.base.wide)
                    .flat_map(|n| slot_spacings(g, n).into_iter().map(move |dist| (n, 0.5 * dist)))
                    .filter(|(n, rail)| *rail < gap && gap - rail + shaft_r + 1.0 <= 0.5 * g * *n as f64)
                    .min_by(|(n, a), (m, b)| {
                        let reach = |n: u32, r: f64| (0.5 * g * n as f64).max(envelope(r) + 1.0);
                        reach(*n, *a).total_cmp(&reach(*m, *b)).then(n.cmp(m))
                    });
                if let Some(pair) = one.filter(|_| s.base.count != 2) {
                    (cells, rail_offset) = pair;
                } else if s.base.count == 1 || gap <= 0.5 * g {
                    return Err("鋁擠型的槽位無法讓滑軌與螺桿分置兩側，請調整軌心至螺桿距離或鋁擠型寬度 (no matching slot for the split guide)".into());
                } else {
                    cells = s.base.wide.max(1);
                    rail_offset = rail_offset.max(0.5 * g);
                    let away = rail_offset + 0.5 * g * (cells - 1) as f64;
                    base_y = vec![-away, away];
                }
            }
        } else if held {
            let count = s.base.count.max(1);
            cells = if s.base.wide > 0 { s.base.wide } else if count == 2 { 1 } else { ((spacing / g).round() as u32).clamp(2, 4) };
            if count == 2 {
                base_y = vec![-0.5 * spacing, 0.5 * spacing];
            }
        } else {
            let on = |n: u32| slot_spacings(g, n).into_iter().find(|v| if fixed { (v - spacing).abs() < 0.01 } else { *v >= need - 1e-9 });
            let one = match s.base.wide {
                0 => (2..=4).find_map(|n| on(n).map(|v| (n, v))),
                n => on(n).map(|v| (n, v)),
            };
            match one.filter(|_| s.base.count != 2) {
                Some((n, v)) => (cells, spacing) = (n, v),
                None if s.base.count == 1 => {
                    if s.low_load() {
                        return Err(format!("單支 {g} 系列鋁擠型的槽位無法配合{dimension}，請調整寬度或使用兩支鋁擠型 (no matching slot for the single guide)"));
                    }
                    return Err(format!(
                        "一支 {g} 系列鋁擠型的槽間距放不下這組滑軌（需要 {} mm），請改用更大的系列、加寬，或設為兩支 (one profile has no slots {} mm apart for the rails: use a larger series or base.count = 2)",
                        plain(if fixed { spacing } else { need }, 1),
                        plain(if fixed { spacing } else { need }, 1)
                    ));
                }
                None => {
                    cells = s.base.wide.max(1);
                    let away = 0.5 * spacing + 0.5 * g * (cells as f64 - 1.0);
                    spacing = spacing.max(g);
                    base_y = vec![-away, away];
                }
            }
        }
        width = base_y[base_y.len() - 1] * 2.0 + g * cells as f64;
        if cells as usize * base_y.len() < 2 {
            return Err("只有一格寬的單支鋁擠型鎖不住端板，請加寬或改用兩支 (a single profile must be at least two cells wide)".into());
        }
    }
    let screw_y = if split { gap - rail_offset } else { 0.0 };
    let outer = if split { envelope(rail_offset) } else { 0.5 * (spacing + block.width) };
    if s.base.kind == BaseKind::Plate {
        let edge = if s.base.shoulder_side == DatumSide::Outward { (rail_datum + 1.0).max(3.0) } else { 3.0 };
        let least = if split {
            2.0 * (rail_offset + block.foot + edge).max(screw_y + 0.5 * screw(s.drive.screw).d + 3.0)
        } else {
            spacing + 2.0 * (block.foot + edge)
        };
        width = if s.base.width > 0.0 { s.base.width } else {
            // large pulleys leave less room for the screws at the ends of the plate
            let ends = if s.drive.kind == DriveKind::Belt && belt(s.drive.belt).idler_screw.d > 7.0 { 80.0 } else { 0.0 };
            up_to((2.0 * outer + 2.0).max(least).max(ends), 5.0)
        };
        if width < least {
            return Err(format!("底板寬度 {width} mm 放不下導軌，至少要 {} mm (base.width must be at least {} mm)", plain(least, 1), plain(least, 1)));
        }
    }
    let mut y1 = (0.5 * width).max(outer + 1.0);
    let row = if split { rail_offset } else { 0.5 * spacing };
    let block_edge = if block_datum > 0.0 {
        row + 0.5 * block.width + 1.0 + block_datum - inboard
    } else { 0.0 };
    // The side switch brackets end 5 mm inboard of the edge of the carriage.
    y1 = y1.max(block_edge);
    let least = if any {
        2.0 * (y1 + 5.0)
    } else if split {
        2.0 * (rail_offset + 0.5 * block.holes[0] + 5.0).max(screw_y + half)
    } else {
        spacing + block.holes[0] + 10.0
    };
    let least = least.max(2.0 * block_edge);
    // Without limit switches the block outline alone can be too narrow for the counterbores.
    let mut wc = (2.0 * outer).max(least);
    // A flush outer rib needs the straight portion of the rounded carriage end.
    // Leave the specified rib length intact when the width is automatic.
    if s.carriage.width == 0.0 && inboard == 0.0 && let Some(rib) = block_rib {
        let outside = row + 0.5 * block.width + block_datum;
        let corner = s.machining.carriage.corner;
        if corner.clips(true, rib.tail.min(rib.motor), 0.5 * wc - outside) {
            wc = 2.0 * (outside + corner.size(true) + 0.5);
        }
    }
    if !any && s.low_load() {
        wc = up_to(wc, 5.0);
    }
    if s.carriage.width > 0.0 {
        if s.carriage.width < least - 1e-9 {
            return Err(format!("滑台寬度 {} mm 太小，至少要 {} mm (carriage.width must be at least {} mm)", s.carriage.width, plain(least, 1), plain(least, 1)));
        }
        wc = s.carriage.width;
        y1 = 0.5 * wc - 5.0;
    }
    // the plate of the motor is screwed to the edge of the carriage, just outside of the pinion
    let mut shim = 0.0;
    if let Some(q) = &pinion {
        let r = rack_of(&s.drive);
        // Keep the pinion clear of the blocks and any datum on the rack side.
        let rack_edge = outer + if s.block_datum_rail().face() == s.motor.face { block_datum - inboard } else { 0.0 };
        if rack_edge + 0.5 > 0.5 * width {
            shim = up_to(rack_edge + 0.5 - 0.5 * width, 1.0).max(3.0);
        }
        // screws come in certain lengths
        if !rack_screw_fits(s, &r, shim) {
            let from = shim.max(3.0);
            shim = (0..40).map(|i| from + 0.5 * i as f64).find(|v| rack_screw_fits(s, &r, *v)).unwrap_or(from);
        }
        let fill = |shim: f64, more: f64| {
            let least = if shim > 0.0 { shim } else { 3.0 };
            down_to(shim + more, least).into_iter().find(|v| rack_screw_fits(s, &r, *v)).unwrap_or(shim)
        };
        let need = 0.5 * width + shim + 1.0 + pinion_room(s, &motor, &r) + 1.0;
        if s.carriage.width > 0.0 {
            if wc < 2.0 * need - 1e-9 {
                let least = plain(2.0 * need, 1);
                return Err(format!("滑台寬度 {wc} mm 太小，小齒輪和馬達板要在齒條外側，至少要 {least} mm (carriage.width must be at least {least} mm)"));
            }
            shim = fill(shim, 0.5 * wc - need);
        } else {
            wc = wc.max(2.0 * need);
            shim = fill(shim, 0.5 * wc - need);
        }
        debug_assert!(q.teeth > 0);
        y1 = 0.5 * wc - 5.0;
    }
    let tc = if s.carriage.thickness > 0.0 {
        s.carriage.thickness
    } else {
        let standard: f64 = match block.screw.d {
            d if d < 3.5 => 10.0,
            d if d < 4.5 => 12.0,
            _ => 15.0,
        };
        if block_datum > 0.0 && s.carriage.shoulder_kind == DatumKind::Pin {
            standard.max(up_to(s.carriage.pin_depth + s.carriage.pin_clearance + WALL, 1.0))
        } else {
            standard
        }
    };
    // thickness of the end plates
    let mut te: f64 = 12.0;
    if s.base.kind == BaseKind::Extrusion && profile(s.base.series).screw.d > 6.0 {
        te = if profile(s.base.series).screw.d > 10.0 { 18.0 } else { 15.0 };
    }
    if s.drive.kind == DriveKind::Screw {
        // the pilots of support units end inside of the plates
        te = te.max(match s.drive.units() {
            Some((a, b)) => a.flange.pilot[1].max(b.flange.pilot[1]),
            None => 2.0 * screw(s.drive.screw).bearing.width + 3.0,
        });
    }
    if held {
        let m = shaft_screw(s.guide.shaft_diameter);
        te = te.max(m.head[1] + 3.8 + 0.6 * s.guide.shaft_diameter);
    }
    let te = [12.0, 15.0, 20.0, 25.0, 30.0].into_iter().find(|t| *t >= te - 1e-9).unwrap_or(30.0);

    let k = if s.motor.side == Side::Right { 1.0 } else { -1.0 };
    let cover_extra = tail + motor_extra;
    let travel_center = k * 0.5 * (tail - motor_extra);
    let mechanical_travel = if s.travel_mode == TravelMode::Mechanical { s.travel } else { usable_travel + 2.0 * s.room() + cover_extra };
    let base_length = mechanical_travel + lc;
    let d = Dims {
        usable_travel,
        mechanical_travel,
        cover_extra,
        travel_center,
        cover,
        bracket,
        base_length,
        base_width: width,
        base_height: height,
        spacing: spacing / scale,
        screw_y: k * screw_y,
        carriage: [lc, wc, tc],
        block_length: block.length,
        block_shift,
        block_rib,
        block_datum_drop: if block_datum > 0.0 { z - block.least + s.block_shoulder_height() } else { 0.0 },
        carriage_z: z,
        drive_z: zc,
        reach: 0.5 * usable_travel + s.crash(),
        end_thickness: te,
        pulley_teeth: teeth,
        ratio: 1.0,
        free_length: base_length,
        ..Dims::default()
    };
    let mut l = Lay {
        s,
        a: Asm::of(tol, s.plates),
        d,
        notes: Vec::new(),
        k,
        fy: k * if s.motor.face == Face::Front { -1.0 } else { 1.0 },
        block,
        motor,
        standoffs,
        xe: 0.5 * base_length,
        y1,
        bases: Vec::new(),
        base_y,
        cells,
        carriage: 0,
        ends: [0; 2],
        payload: Vec::new(),
        port,
        port_at: None,
        shim,
        pinion,
        tighten: None,
    };
    if rail_datum > 0.0 && s.base.shoulder_kind == DatumKind::Rib {
        l.d.rail_rib = Some(RibDims::resolve(s.base.rib, base_length, base_length, "底板")?);
    }
    if s.base.kind == BaseKind::Extrusion {
        (l.d.cells, l.d.profiles) = (l.cells, l.base_y.len());
    }
    let seat_pads = pads(&l.d)?;
    l.base()?;
    l.end_plates()?;
    l.a.motion = Motion::Slide;
    l.a.stock = s.carriage.material;
    l.carriage = l.carriage_plate()?;
    l.a.stock = s.plates;
    l.a.motion = Motion::Fixed;
    l.guides()?;
    l.a.motion = Motion::Slide;
    l.blocks()?;
    l.a.motion = Motion::Fixed;
    match s.drive.kind {
        DriveKind::Screw => l.screw_drive()?,
        DriveKind::Belt => l.belt_drive()?,
        DriveKind::Rack => l.rack_drive()?,
    }
    if any {
        l.limits()?;
    }
    l.end_screws()?;
    l.tightener()?;
    l.stops()?;
    l.mounting_holes()?;
    let seats = l.seats(&seat_pads)?;
    l.rail_pins()?;
    let grid = s.machining.carriage.grid;
    let manual = grid.drill(l.a.body_mut(l.carriage), "滑台板", [lc, wc], &[])?;
    // The dowels must touch the blocks. Let the adjustable payload grid avoid them.
    if let Err(error) = l.block_pins() {
        // Only widen if sliding the pins along X cannot clear the side screws.
        // A fixed width on the retry bounds this to a single extra layout.
        let same_side = [s.limits.left, s.limits.right].iter().any(|v| v.enabled && v.face == s.block_datum_rail().face());
        if same_side && s.carriage.shoulder_side == DatumSide::Outward && s.carriage.width == 0.0 {
            let clear = row + 0.5 * l.block.width + block_datum + DOG_TAP_DEPTH + WALL;
            if wc < 2.0 * clear {
                let mut wider = s.clone();
                wider.carriage.width = up_to(2.0 * clear, 1.0);
                return layout_on(&wider, tol, pads, port);
            }
        }
        return Err(error);
    }
    let mut payload_depth = (tc - 1.5).min(12.0);
    if !grid.replaces_auto() {
        l.payload_holes()?;
    } else if grid.can_connect() {
        l.payload = manual;
        payload_depth = if grid.tap_through { tc } else { grid.depth };
    }
    crate::cover::install(&mut l.a, s, &mut l.d, l.ends, l.carriage, &mut l.notes)?;
    if s.base.kind == BaseKind::Plate {
        s.machining.base.annotate(l.a.body_mut(l.bases[0]));
    }
    s.machining.carriage.annotate(l.a.body_mut(l.carriage));
    let (seat_screw, seat_layer) = l.seat();
    let own = |all: &[V3]| all.iter().map(|p| v3(k * p.x, k * p.y, p.z)).collect::<Vec<V3>>();
    let turned = |p: V3| v3(k * p.x, k * p.y, p.z);
    let port_at = l.port_at.map(|p| PortAt { at: turned(p.at) - V3::X * travel_center, dir: turned(p.dir), omega: turned(p.omega) * k, ..p });
    let seats = own(&seats).into_iter().map(|p| p - V3::X * travel_center).collect();
    let links = Links { payload: own(&l.payload), payload_depth, seats, seat_screw, seat_layer, port: port_at };
    if !l.has_motor() {
        l.d.bracket = None;
    }
    let Lay { a, d, mut notes, .. } = l;
    if s.low_load() {
        notes.push("低負載單軌的壽命估算未計滾轉力矩。請依負載重心核對滑塊的容許力矩，螺桿只提供軸向推力。".into());
        if s.guide.kind == GuideKind::Shaft {
            notes.push("單支圓軸需要另設防轉機構，避免滑台繞軸旋轉。".into());
        }
    }
    let plate = Some(s.base.material).filter(|_| s.base.kind == BaseKind::Plate);
    if [plate, Some(s.carriage.material), Some(s.plates)].into_iter().flatten().any(|m| matches!(m, Stock::Ss400 | Stock::S45c)) {
        notes.push("SS400 和 S45C 會生鏽，加工後要做染黑、鍍鋅或無電解鎳等表面處理".into());
    }
    let (mut parts, mut items) = a.finish(k < 0.0)?;
    // The working midpoint remains the machine origin. All fixed hardware
    // and covers were drawn from the base center, the carriage from its own.
    for item in &mut items {
        if !item.motion.rides() {
            item.place.x -= travel_center;
        }
    }
    if let Some(k) = Some(s).filter(|s| s.base.kind == BaseKind::Extrusion).and_then(|s| catalog_section(s.base.series, d.cells, s.base.high)) {
        parts.iter_mut().filter(|p| p.name == "鋁擠型底座").for_each(|p| p.weight = 1e-3 * k.mass * d.base_length);
    }
    let lowest = items
        .iter()
        .flat_map(|i| {
            let to = i.place.mover();
            parts[i.part].solid.vertices.iter().map(move |p| to(*p).z).collect::<Vec<f64>>()
        })
        .fold(f64::INFINITY, f64::min);
    let below = -d.base_height - lowest;
    if below > 0.05 {
        let v = up_to(below, 1.0);
        notes.push(format!("有零件低於底座底面 {v} mm，底座要墊高或讓那一端懸空 (parts reach {v} mm below the base)"));
    }
    Ok(Layout { parts, items, dims: d, notes, motor, links })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_screws_have_no_support_units() {
        let mut s = AxisSpec::default();
        (s.drive.kind, s.drive.ends) = (DriveKind::Screw, ScrewEnds::Units);
        for m in ScrewModel::ALL {
            s.drive.screw = *m;
            match layout(&s, 0.1) {
                Ok(l) => {
                    let count = |name: &str| l.parts.iter().filter(|p| p.name.contains(name)).count();
                    assert!(screw(*m).d > 11.0 && count("支撐座（") == 2 && count("軸承壓板") == 0, "{m:?}");
                }
                Err(e) => assert!(screw(*m).d < 11.0 && e.contains("支撐座"), "{m:?}: {e}"),
            }
        }
    }

    #[test]
    fn all_examples_can_be_built() {
        for e in Example::ALL {
            let l = layout(&e.spec(), 0.05).unwrap_or_else(|m| panic!("{e:?}: {m}"));
            let half = 0.5 * e.spec().travel;
            if let Some(dir) = std::env::var_os("CNC_PICTURES") {
                for (view, name) in [(crate::render::View::Iso, "iso"), (crate::render::View::IsoBack, "back"), (crate::render::View::Front, "front")] {
                    let png = crate::render::render_png(&l.parts, &l.items, [half, 0.0, 0.0], view, (1500, 820), [0.3 * half, 0.0, 0.0]).unwrap();
                    std::fs::write(std::path::Path::new(&dir).join(format!("{e:?}_{name}.png")), png).unwrap();
                }
            }
            println!("{e:?}: {} parts, {} items, {:?} {:?}", l.parts.len(), l.items.len(), l.dims, l.notes);
            for p in &l.parts {
                assert_eq!(p.mesh.open_edges(), 0, "{e:?} {} {}", p.name, p.spec);
                assert!(p.mesh.volume() > 0.0);
            }
        }
    }
}
