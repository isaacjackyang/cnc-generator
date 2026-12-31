//! One independently sized cover at each installed end of the axis.
//! Local X is across the way, Y is up and Z points from the end plate to the carriage.

use crate::asm::{Asm, Head, Layer, Look, Material, Motion, PLATE, STEEL};
use crate::brep::{FaceMesh, Solid, Surface};
use crate::catalog::{Metric, M3, M4};
use crate::geom::*;
use crate::layout::Dims;
use crate::params::{AxisSpec, Cover, CoverKind, Side, TravelMode, limits::{COVER_CLOSED, COVER_SECTIONS, TRAVEL}};
use crate::solids::{Body, Frame, Path, finished, flat, plate, revolve};

/// One paired clearance hole and tap, in the assembled axis at mid-stroke.
#[derive(Clone, Copy, Debug)]
pub struct CoverBolt {
    pub at: V3,
    pub dir: V3,
    pub diameter: f64,
    pub clearance: f64,
    pub length: f64,
    pub depth: f64,
    pub through: bool,
}

/// Per-end dimensions include overrun and full stop compression. Pairs are
/// ordered [tail, motor] before any rotation. Uninstalled ends contribute zero.
#[derive(Clone, Copy, Debug, Default)]
pub struct CoverDims {
    /// [tail / motor][fixed / moving][A1, A2 on the first tab, B1, B2 on the second].
    pub mounts: [[[Option<CoverBolt>; 4]; 2]; 2],
    /// Largest count, packed length and opening among installed ends.
    pub count: u32,
    pub closed: f64,
    pub open: f64,
    pub counts: [u32; 2],
    pub closed_lengths: [f64; 2],
    /// Offset of each fixed end from the inside face of its end plate.
    pub extension: [f64; 2],
    /// Space still required inside each end plate after the extension.
    pub extra: [f64; 2],
    /// Required full lengths at the opposite mechanical limits.
    pub openings: [f64; 2],
    /// Per-end outer envelopes. Overall width and height can come from different ends.
    pub widths: [f64; 2],
    pub heights: [f64; 2],
    /// Skirt elevations above the local base top, independent of outer height.
    pub bottoms: [f64; 2],
    /// Hole spacing of a full synchronizer link. Zero when no linkage is installed.
    pub scissors_length: [f64; 2],
    pub width: f64,
    pub height: f64,
}

/// The tips of successive sheets stay staggered even when fully nested.
const LINK_STEP: f64 = 5.0;
const LINK_DEPTH: f64 = 7.0;
const LINK_RADIUS: f64 = 1.6;
const OPEN_SPREAD: f64 = 16.0;
const TARGET: f64 = 80.0;

fn compressed_stop(s: &AxisSpec) -> f64 {
    s.stops.long() * (1.0 - s.stops.most())
}

/// In economy mode a short deficit can use a plain shim in place of a tapped post.
fn stop_min(s: &AxisSpec) -> f64 {
    if !s.cover.economy && s.stops.long() > 0.0 { compressed_stop(s) + 16.0 } else { 0.0 }
}

/// A bracket longer than the stack keeps this end partly open at full overrun.
/// Spread that additional length across the sheets to preserve their overlap.
fn steel_stack(way: f64, gaps: f64, overlap: f64, fixed_gap: f64, scissors: bool) -> f64 {
    let step = if scissors { LINK_STEP } else { 1.0 };
    let packed = overlap + (gaps + 1.0) * step + way / gaps;
    packed + (fixed_gap - packed).max(0.0) / (gaps + 1.0)
}

const ENDS: [&str; 2] = ["尾端", "馬達端"];

/// Validate stacks and fold counts at the actual working stroke.
/// Hypothetical strokes used to invert mechanical travel need not be buildable.
pub(crate) fn check_fit(s: &AxisSpec) -> Result<(), String> {
    let c = s.cover;
    if !(0..2).any(|i| c.enabled(i) && (c.closed_at(i) != 0.0 || c.uses_packed_pitch(i))) { return Ok(()); }
    let usable = s.usable_travel();
    let plan = CoverDims::plan(s, usable).expect("installed cover");
    let up = |v: f64| (v * 100.0 - 1e-8).ceil() / 100.0;
    for (i, end) in ENDS.into_iter().enumerate() {
        if !c.enabled(i) { continue; }
        if c.uses_packed_pitch(i) && plan.closed_lengths[i] > *COVER_CLOSED.end() + 1e-8 {
            return Err(format!("{end}風琴罩估算收合長度 {} mm 超過上限 {} mm。請核對每褶收合厚度、褶數及最大褶距 ({})",
                up(plan.closed_lengths[i]), COVER_CLOSED.end(), c.packed_pitch_key(i)));
        }
        if c.installed_kind(i) == CoverKind::Bellows && c.folds_at(i) != 0 {
            let (folds, pitch) = (c.folds_at(i), c.pitch_at(i));
            let capacity = folds as f64 * pitch;
            let opening = plan.openings[i];
            if opening > capacity + 1e-8 {
                return Err(format!("{end}風琴罩褶數不足，{folds} 褶 × 最大褶距 {pitch} mm 只能展開 {} mm，需展開 {} mm。請改用自動褶數、增加褶數或調整最大褶距 ({})",
                    plain(capacity, 6), up(opening), c.folds_key(i)));
            }
        }
        let closed = c.closed_at(i);
        if closed == 0.0 { continue; }
        let key = c.closed_key(i);
        if closed + 1e-8 < stop_min(s) {
            return Err(format!("{end}收合長度 {closed} mm 容不下擋塊和固定柱，至少需要 {} mm。請核對護罩或調整擋塊尺寸 ({key})", up(stop_min(s))));
        }
        if !c.steel(i) { continue; }
        let (sections, overlap) = (c.sections_at(i), c.overlap_at(i));
        let fixed_gap = compressed_stop(s) + c.extension_at(i).unwrap_or(0.0);
        let counts = if sections == 0 { COVER_SECTIONS } else { sections..=sections };
        let minimum = |usable: f64| {
            let way = usable + 2.0 * s.crash();
            counts.clone().map(|n| (n, steel_stack(way, (n - 1) as f64, overlap, fixed_gap, c.scissors_at(i))))
                .min_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
        };
        let (mut n, mut required) = minimum(usable);
        if closed + 1e-8 >= required { continue; }
        if s.travel_mode == TravelMode::Mechanical {
            // Increasing the offending stack may shorten the working stroke and
            // therefore resize an automatic cover at the opposite end. In legacy
            // files both ends can still inherit the same supplier dimension.
            let mut trial = s.clone();
            let (mut lo, mut hi) = (closed, required);
            for _ in 0..56 {
                let x = 0.5 * (lo + hi);
                match i {
                    0 if c.closed_tail.is_some() => trial.cover.closed_tail = Some(x),
                    1 if c.closed_motor.is_some() => trial.cover.closed_motor = Some(x),
                    _ => trial.cover.closed = x,
                }
                let (count, needed) = minimum(trial.usable_travel().max(*TRAVEL.start()));
                if needed <= x { hi = x; n = count; } else { lo = x; }
            }
            if trial.mechanical_for(*TRAVEL.start()) > s.travel + 1e-8 {
                return Err(format!("目前的{end}護罩節數與搭接長度無法在機械行程 {} mm 內保留 {} mm 可用行程，請加長機械行程或調整護罩規格 ({key})", s.travel, TRAVEL.start()));
            }
            required = hi;
        }
        let hint = if sections == 0 { "請核對收合長度、搭接長度或行程" } else { "請將該端節數改為自動，或核對收合長度、搭接長度及行程" };
        return Err(format!("{end}收合長度 {closed} mm 不足，{n} 節搭接 {overlap} mm 時至少需要 {} mm。{hint} ({key})", up(required)));
    }
    Ok(())
}

impl CoverDims {
    pub(crate) fn plan(s: &AxisSpec, usable: f64) -> Option<Self> {
        let c = s.cover;
        c.active_sides()?;
        let way = usable + 2.0 * s.crash();
        let shared = compressed_stop(s);
        let floor = if c.economy { shared } else { stop_min(s) };
        let mut d = Self::default();
        for i in 0..2 {
            let input = c.closed_at(i);
            let offset = c.extension_at(i);
            let fixed_gap = shared + offset.unwrap_or(0.0);
            let stack = |estimate: f64| if input > 0.0 { input } else { estimate.max(floor) };
            let (count, closed) = match c.installed_kind(i) {
                CoverKind::None => continue,
                CoverKind::Bellows => {
                    let (pitch, count) = (c.pitch_at(i), c.folds_at(i));
                    // A supplied length bypasses the estimate entirely, including
                    // any saved per-fold settings for a different bellows.
                    let closed = if input > 0.0 {
                        input
                    } else {
                        let packed = c.packed_pitch_at(i);
                        let folds = if count != 0 {
                            count as f64
                        } else {
                            // Each fold adds pitch - packed to the usable span.
                            // Reserve room for rounding while keeping the stack
                            // continuous for the inverse travel calculation.
                            ((way + pitch) / (pitch - packed)).max((way + fixed_gap + pitch) / pitch).max(2.0)
                        };
                        (packed * folds).max(floor)
                    };
                    let actual = if count != 0 { count } else {
                        (((way + closed.max(fixed_gap)) / pitch - 1e-10).ceil() as u32).max(2)
                    };
                    (actual, closed)
                }
                CoverKind::UShape | CoverKind::Roof => {
                    let (sections, overlap) = (c.sections_at(i), c.overlap_at(i));
                    let gaps = if sections == 0 { (way.max(fixed_gap) / TARGET).clamp(2.0, 11.0) } else { (sections - 1) as f64 };
                    let closed = stack(steel_stack(way, gaps, overlap, fixed_gap, c.scissors_at(i)));
                    let target = 1 + (gaps - 1e-10).ceil() as u32;
                    let count = if input > 0.0 && sections == 0 {
                        COVER_SECTIONS.filter(|&n| steel_stack(way, (n - 1) as f64, overlap, fixed_gap, c.scissors_at(i)) <= closed + 1e-8)
                            .min_by_key(|n| n.abs_diff(target)).unwrap_or(target)
                    } else { target };
                    (count, closed)
                }
            };
            let needed = if closed - shared > 1e-8 { closed - shared } else { 0.0 };
            let extension = offset.unwrap_or(needed);
            d.extension[i] = extension;
            d.extra[i] = if needed - extension > 1e-8 { needed - extension } else { 0.0 };
            d.openings[i] = way + if shared + extension > closed + 1e-8 { shared + extension } else { closed };
            if c.steel(i) && c.scissors_at(i) {
                // Full opening = one sheet + (count-1) pitches. Keep the two
                // rows of knee pins apart even at maximum mechanical travel.
                let max_pitch = (d.openings[i] - c.overlap_at(i)) / count as f64;
                d.scissors_length[i] = max_pitch.hypot(OPEN_SPREAD);
            }
            d.closed_lengths[i] = closed;
            d.counts[i] = count;
            d.closed = d.closed.max(closed);
            d.open = d.open.max(d.openings[i]);
            d.count = d.count.max(count);
        }
        Some(d)
    }
}

/// Counterclockwise outline of a bent sheet. `half` and `eave` are inside dimensions.
fn section(half: f64, eave: f64, rise: f64, t: f64) -> Vec<V3> {
    let outer = half + t;
    let slope = rise / outer;
    let top = eave + t * (1.0_f64.hypot(slope) + slope);
    let mut p = vec![v2(half, 0.0), v2(outer, 0.0), v2(outer, top - slope * t)];
    if rise > 0.0 {
        p.push(v2(0.0, top + slope * half));
    }
    p.extend([v2(-outer, top - slope * t), v2(-outer, 0.0), v2(-half, 0.0), v2(-half, eave)]);
    if rise > 0.0 {
        p.push(v2(0.0, eave + slope * half));
    }
    p.push(v2(half, eave));
    p
}

/// Inside dimensions of the first layer and the offsets to the last layer.
/// Adjusting the envelope leaves the material, folds and ridge intact.
#[derive(Clone, Copy, Default)]
struct Profile {
    half: f64,
    eave: f64,
    out: f64,
    lift: f64,
    rise: f64,
    t: f64,
    width: f64,
    height: f64,
}

impl Profile {
    fn resolve(c: Cover, i: usize, dims: &CoverDims, occupied_half: f64, occupied_top: f64) -> Result<Self, String> {
        let kind = c.installed_kind(i);
        if kind == CoverKind::None { return Ok(Self::default()); }
        // Each end crosses the same drive envelope. Reserve its own gaps at
        // the innermost layer before adding the nested sheets or fold peaks.
        // The side gap applies to each skirt, so it goes into the half width.
        let side = c.side_clearance_at(i);
        let top = c.top_clearance_at(i);
        let link = dims.scissors_length[i];
        let space = if link > 0.0 { LINK_DEPTH } else { 0.0 };
        // The outboard pivots never reach beyond half a link plus its rim.
        let sweep = if link > 0.0 { 0.5 * link + LINK_RADIUS + 1.0 } else { 0.0 };
        let min_half = (occupied_half + side).max(sweep).ceil();
        let bottom = c.bottom_clearance_at(i);
        let eave_z = (occupied_top + top).ceil();
        if c.height_at(i) == 0.0 && bottom >= eave_z - 1e-8 {
            return Err(format!("{}護罩底部間隙須小於自動計算的內側簷口高度 {eave_z} mm，請降低底部間隙或提高上方間隙（{}）", ENDS[i], c.bottom_clearance_key(i)));
        }
        // A supplier's fixed height may put the eave above the calculated
        // minimum. Moving the skirt then translates the complete profile.
        let min_eave = (eave_z - bottom).max(0.0) + space;
        let dimension = |label: &str, key: &str, input: f64, minimum: f64, gap: &str, value: f64| {
            if input > 0.0 && input < minimum - 1e-8 {
                // Round up to the editor's precision so the suggestion fits.
                let hint = ((minimum - 1e-8) * 100.0).ceil() / 100.0;
                return Err(format!("{}護罩{label}不足，預留{gap}間隙 {value} mm 時，請設為至少 {} mm 或改用自動（{key}）", ENDS[i], plain(hint, 2)));
            }
            Ok(input.max(minimum))
        };
        let flexible = kind == CoverKind::Bellows;
        let t = if flexible { c.skin_at(i) } else { c.thickness_at(i) };
        let rise = if kind == CoverKind::Roof { c.rise_at(i) } else { 0.0 };
        let gaps = (dims.counts[i] - 1) as f64;
        let gap = c.section_clearance_at(i);
        let out = if flexible { c.resolved_depth(i) } else { gaps * (t + gap) };
        let min_width = 2.0 * (min_half + out + t);
        let width = dimension("外寬", c.width_key(i), c.width_at(i), min_width, "側邊", side)?;
        let half = min_half + 0.5 * (width - min_width);
        // Widening a roof changes its slope and therefore the clearance
        // needed between successive sheets. Resolve height at the final width.
        let slope = rise / (half + t);
        let lift = if flexible { out } else { gaps * (t * (1.0_f64.hypot(slope) + slope) + gap) };
        let outer = section(half + out, min_eave + lift, rise, t);
        let min_height = outer.iter().map(|p| p.y).fold(0.0, f64::max);
        let height = dimension("外高", c.height_key(i), c.height_at(i), min_height, "上方", top)?;
        let eave = min_eave + (height - min_height);
        if eave <= 1e-8 {
            return Err(format!("{}護罩外高不足以形成裙邊，請增加外高（{}）", ENDS[i], c.height_key(i)));
        }
        Ok(Self { half, eave, out, lift, rise, t, width, height })
    }
}

/// Loft consecutive rectangular U sections out and in. Each pair shares the same rim,
/// so the roof and both skirts, including the folds, are a single closed STEP solid.
fn bellows(half: f64, eave: f64, skin: f64, depth: f64, length: f64, folds: u32) -> Result<Solid, String> {
    let mut s = Solid::default();
    let mut last = Vec::new();
    let mut rim = Vec::new();
    // Leave a straight fabric hem inside each terminal half-fold so an
    // inward-facing tab bears on an area, not just the edge of the valley.
    let half_pitch = length / (2 * folds) as f64;
    let hem = (0.25 * half_pitch).min(1.0);
    let end = 2 * folds + 2;
    for k in 0..=end {
        let (z, d) = match k {
            0 => (-0.5 * length, 0.0),
            1 => (-0.5 * length + hem, 0.0),
            _ if k == end - 1 => (0.5 * length - hem, 0.0),
            _ if k == end => (0.5 * length, 0.0),
            _ => (half_pitch * (k - 1) as f64 - 0.5 * length, if k % 2 == 0 { depth } else { 0.0 }),
        };
        let pts: Vec<_> = section(half + d, eave + d, 0.0, skin).into_iter().map(|p| s.vertex(p.with_z(z))).collect();
        let n = pts.len();
        let edges: Vec<_> = (0..n).map(|i| (s.line(pts[i], pts[(i + 1) % n]), true)).collect();
        if k == 0 {
            flat(&mut s, z, false, vec![edges.clone()]);
        } else {
            let links: Vec<_> = (0..n).map(|i| s.line(last[i], pts[i])).collect();
            for i in 0..n {
                let j = (i + 1) % n;
                let origin = s.vertices[last[i]];
                let xdir = (s.vertices[last[j]] - origin).normalized();
                let normal = xdir.cross(s.vertices[pts[i]] - origin).normalized();
                let outline = vec![rim[i], (links[j], true), (edges[i].0, false), (links[i], false)];
                s.face(Surface::Plane { origin, normal, xdir }, true, vec![outline], FaceMesh::Planar);
            }
        }
        if k == end {
            flat(&mut s, z, true, vec![edges.clone()]);
        }
        (last, rim) = (pts, edges);
    }
    finished(s)
}

/// Horizontal lazy tongs below the inner roof. The center pivots sit under
/// the exposed leading lips. Each outside joint connects opposite layers
/// on adjacent sheets. The first and last sheets use half links.
fn scissors(a: &mut Asm, p: Profile, count: u32, length: f64, sheet: f64, mid: f64, first: Frame) -> Result<(), String> {
    let gaps = (count - 1) as f64;
    let pitch = (mid - sheet) / gaps;
    let spread = (length * length - pitch * pitch).sqrt();
    let tol = a.tol;
    let pin = Look { material: Material::Steel, color: [0.27, 0.31, 0.37] };
    let saddle = Look { material: Material::Steel, color: [0.56, 0.60, 0.66] };
    // Both types of shoulder pin pass through the two plates with clearance.
    let rivet = || revolve(&[(1.5, 0.0), (1.5, 0.5), (0.8, 0.5), (0.8, 3.7), (1.5, 3.7), (1.5, 4.2)], tol);
    let pin_spec = "軸徑 1.6，頭徑 3，總長 4.2 mm";
    for k in 0..count {
        let follow = k as f64 / gaps;
        let center = first.at(v3(k as f64 * pitch, 0.0, 0.0));
        a.motion = Motion::Section(follow);
        a.bought("剪刀中心銷", pin_spec, pin, &center, rivet)?;

        // Bonded saddle: the two top faces follow the underside of this
        // particular sheet, including its own slope when the roof is pitched.
        let half = p.half + p.out * follow;
        let slope = p.rise / (half + p.t);
        let peak = LINK_DEPTH + follow * p.lift + slope * half;
        let edge = peak - 1.7 * slope;
        let foot = Frame::new(center.o, first.x, first.y);
        let spec = format!("3.4 × 3.4，高 {} mm，頂面斜率 {}", plain(peak - 4.2, 6), plain(slope, 8));
        a.bought("剪刀固定座", &spec, saddle, &foot, || {
            let mut outline = vec![v2(-1.7, 4.2), v2(1.7, 4.2), v2(1.7, edge)];
            if slope > 0.0 { outline.push(v2(0.0, peak)); }
            outline.push(v2(-1.7, edge));
            plate(&Path::polygon(&outline), &[], [-1.7, 1.7], tol)
        })?;

        let (name, lo, hi) = if k == 0 {
            ("剪刀連桿（固定端半桿）", 0.0, 0.5 * length)
        } else if k + 1 == count {
            ("剪刀連桿（滑台端半桿）", -0.5 * length, 0.0)
        } else {
            ("剪刀連桿", -0.5 * length, 0.5 * length)
        };
        let spec = format!("孔距 {} mm，寬 3.2，厚 1.2，孔徑 1.8 mm", plain(hi - lo, 8));
        for branch in [-1.0, 1.0] {
            let direction = (first.x * pitch + first.y * (branch * spread)) / length;
            let (z, color) = if branch < 0.0 { (0.75, [0.16, 0.46, 0.63]) } else { (2.25, [0.87, 0.49, 0.16]) };
            let at = Frame::new(center.o + first.z * z, first.z, direction);
            a.motion = Motion::Scissor { follow, pitch, length, gaps, branch, joint: false };
            a.bought(name, &spec, Look { material: Material::Steel, color }, &at, || {
                let outline = Path::slot(hi - lo, LINK_RADIUS).moved(v2(lo, 0.0));
                let mut holes = vec![Path::circle(v2(lo, 0.0), 0.9), Path::circle(v2(hi, 0.0), 0.9)];
                if lo < 0.0 && hi > 0.0 { holes.push(Path::circle(V3::ZERO, 0.9)); }
                plate(&outline, &holes, [0.0, 1.2], tol)
            })?;
            if k + 1 < count {
                let at = center.at(v3(0.5 * pitch, 0.5 * branch * spread, 0.0));
                a.motion = Motion::Scissor { follow: (k as f64 + 0.5) / gaps, pitch, length, gaps, branch, joint: true };
                a.bought("剪刀關節銷", pin_spec, pin, &at, rivet)?;
            }
        }
    }
    Ok(())
}

const TAB_NAMES: [&str; 2] = ["護罩固定端鎖片", "護罩滑台端鎖片"];
const RETURN: f64 = 0.8;

/// Check both parallel fasteners before cutting anything. Their spacing
/// also has to leave clearance between the two low heads.
fn attach(a: &mut Asm, host: usize, moving: bool, m: Metric, corners: [V3; 2], holes: [V3; 2], dir: V3) -> Result<Option<[CoverBolt; 2]>, String> {
    let grip = (corners[1] - corners[0]).dot(dir).abs();
    let thread = Layer::Tap(host, 2.0 * m.d);
    if (holes[1] - holes[0]).norm() < m.low[0] + 0.5 || holes.iter().any(|&at|
        a.plan(m, at - dir * grip, dir, &[Layer::Own(grip), thread], Head::LowProud).is_none()
    ) { return Ok(None); }
    let tab = a.block(TAB_NAMES[moving as usize], STEEL, dir, corners[0], corners[1], 0.0)?;
    let layers = [Layer::Clear(tab, V3::ZERO), thread];
    let mut drill = |at| -> Result<CoverBolt, String> {
        let length = a.bolt_with_length(m, at - dir * grip, dir, &layers, Head::LowProud)?;
        let cut = a.body(host).cuts.last().expect("tapped cover screw");
        Ok(CoverBolt { at, dir, length, diameter: m.d, clearance: m.clear, depth: cut.steps[0].1[1], through: cut.through })
    };
    Ok(Some([drill(holes[0])?, drill(holes[1])?]))
}

/// Find a pair of accessible seats on the real end plate or carriage. The
/// rigid tabs never stretch with the bellows. Use the last (outer) steel
/// sheet on the carriage and the first sheet on the stationary plate.
struct MountFace {
    host: usize,
    moving: bool,
    side: f64,
    p: Profile,
    bottom: f64,
    flexible: bool,
    linkage: bool,
    short_stack: bool,
    center: f64,
    stroke: f64,
}

impl MountFace {
    fn tab(&self, a: &mut Asm, boxes: &[(Motion, V3, V3)], sign: f64) -> Result<[CoverBolt; 2], String> {
        let (_, mut lo, hi) = boxes[self.host];
        // The locating rib below a slide does not extend the plate's end face.
        if self.moving { lo.z = a.body(self.host).z[0]; }
        let into = if self.moving { -self.side } else { self.side };
        let x = if into > 0.0 { lo.x } else { hi.x };
        let wall = if sign > 0.0 { hi.y } else { -lo.y };
        let p = self.p;
        let outer = self.moving && !self.flexible;
        let rim = p.half + if outer { p.out } else { 0.0 };
        let eave = self.bottom + p.eave + if outer { p.lift } else { 0.0 };
        let point = |u: f64, y: f64, z: f64| v3(x + into * u, sign * y, z);
        let clear = |l: V3, h: V3| !boxes.iter().enumerate().any(|(i, &(motion, b, c))| {
            if i == self.host { return false; }
            // The carriage starts in its own coordinate frame. Shift only
            // obstacles on the other frame, including asymmetric overrun.
            let relative = f64::from(u8::from(motion.rides())) - f64::from(u8::from(self.moving));
            let dx = relative * self.center;
            let sweep = relative.abs() * self.stroke;
            let overlaps = |u: f64, v: f64, lo, hi| u.max(v) > lo + 1e-6 && u.min(v) < hi - 1e-6;
            overlaps(l.x, h.x, b.x + dx - sweep, c.x + dx + sweep) && overlaps(l.y, h.y, b.y, c.y) && overlaps(l.z, h.z, b.z, c.z)
        });
        let pair = |a: &mut Asm, m: Metric, rect: [V3; 2], holes: [V3; 2], dir: V3| {
            if !clear(rect[0], rect[1]) { return Ok(None); }
            let grip = (rect[1] - rect[0]).dot(dir).abs();
            let r = (v3(1.0, 1.0, 1.0) - dir * dir.dot(v3(1.0, 1.0, 1.0))) * (0.5 * m.low[0] + 0.2);
            for at in holes {
                let seat = at - dir * grip;
                if !clear(seat - r, seat + r - dir * m.low[1]) { return Ok(None); }
            }
            attach(a, self.host, self.moving, m, rect, holes, dir)
        };
        for m in [M4, M3] {
            let r = 0.5 * m.low[0] + 0.5;
            let pitches = [10.0, 2.0 * r, 12.0, 16.0];
            let min_z = (lo.z + r).max(self.bottom + r);
            // At full compression the last pair of links sweeps under the
            // carriage-side roof, even when the screw clears the sheet.
            let keep = if self.linkage && self.moving { LINK_DEPTH } else { 0.0 };
            let max_z = (hi.z - r).min(self.bottom + p.eave - keep - r);
            // A thin return at the rim keeps even the one-millimetre terminal
            // step free to telescope. The head lies inside the smallest skin.
            for n in 0..=((max_z - min_z) * 2.0).floor() as i32 {
                let z = if self.short_stack && !self.moving { min_z + 0.5 * n as f64 } else { max_z - 0.5 * n as f64 };
                let edge = (wall - r - if self.moving { 4.0 } else { 0.5 }).min(p.half - r - 0.5);
                for j in 0..=(edge - r - 2.0).floor() as i32 {
                    let y = edge - j as f64;
                    for pitch in pitches {
                        // In a narrow plate a vertical pair may be the only
                        // way past the bearing or motor pilot.
                        for (y2, z2) in [(y - pitch, z), (y, z - pitch)] {
                            if y2 < r + 2.0 || z2 < min_z { continue; }
                            let holes = [point(0.0, y, z), point(0.0, y2, z2)];
                            let corner = point(-RETURN, y2 - r, z2 - r);
                            let rect = [corner, point(0.0, rim, z + r)];
                            if let Some(b) = pair(a, m, rect, holes, V3::X * into)? { return Ok(b); }
                            if self.flexible {
                                let rect = [corner, point(0.0, y + r, eave)];
                                if let Some(b) = pair(a, m, rect, holes, V3::X * into)? { return Ok(b); }
                            }
                        }
                    }
                }
            }
            // A low skirt may finish below the carriage plate. A side shoe
            // then picks up the skirt on its end face, behind the fold line.
            if rim + p.t > wall + 0.05 {
                // A short shoe can bear on the end of the roof instead of
                // spanning the full width of an oversize cover.
                let wide = (rim + p.t - wall).clamp(1.5, 6.0);
                let reach_skirt = wall + wide > rim + 1e-6;
                let roof = eave + p.rise * (rim - wall - wide * 0.5) / (rim + p.t);
                // Allow the screw to pass the first row of payload holes,
                // keeping the two ends on their own halves of the carriage.
                let room = if self.moving { 0.5 * (hi.x - lo.x) } else { hi.x - lo.x };
                for n in 0..=(hi.z - lo.z - 2.0 * r).floor() as i32 {
                    let z = hi.z - r - n as f64;
                    let contact = if reach_skirt { z.clamp(self.bottom, eave) } else { roof };
                    for j in 0..=(room - 2.0 * r - 1.0).floor() as i32 {
                        let u = r + 1.0 + j as f64;
                        for pitch in pitches {
                            if u + pitch + r > room { continue; }
                            let holes = [point(u, wall, z), point(u + pitch, wall, z)];
                            let rect = [point(0.0, wall, (z - r).min(contact - 1.0)), point(u + pitch + r, wall + wide, (z + r).max(contact + 1.0))];
                            if let Some(b) = pair(a, m, rect, holes, -V3::Y * sign)? { return Ok(b); }
                        }
                    }
                }
            }
            // When both skirts are inboard of the plate, use the upper or
            // lower rim instead. Keep the footprint near the end, off the payload holes.
            for up in [-1.0, 1.0] {
                let surface = if up > 0.0 { hi.z } else { lo.z };
                for j in 0..=(wall.min(rim) - 2.0 * r - 6.0).floor() as i32 {
                    let y = (wall.min(rim) - r - 4.0) - j as f64;
                    let height = eave + p.rise * (rim - y) / (rim + p.t);
                    let reach = if up > 0.0 { height + p.t - surface } else { surface - height };
                    if reach < 0.05 { continue; }
                    let u = r + 0.5;
                    for pitch in pitches {
                        if y - pitch < r + 2.0 { continue; }
                        let holes = [point(u, y, surface), point(u, y - pitch, surface)];
                        let rect = [point(0.0, y - pitch - r, surface), point(u + r, y + r, surface + up * reach.max(1.5))];
                        if let Some(b) = pair(a, m, rect, holes, -V3::Z * up)? { return Ok(b); }
                    }
                }
            }
        }
        Err("找不到可避開既有螺孔及傳動件的鎖付位置，請調整護罩外寬或外高 (no free tapping position for the cover)".into())
    }
}

// Each end has two arms. Where an offset motor blocks a side, rotate that
// arm onto the top face. The outward ears carry the fixed end of the cover.
const ARM: f64 = 8.0;
const EAR: f64 = 8.0;

struct Arm {
    plate: usize,
    side: f64,
    front: f64,
    wall: f64,
    inner: f64,
    on_top: bool,
    band: [f64; 2],
    /// Limit screw locations to the original mounting face even for a tall ear.
    bolt_top: f64,
}

impl Arm {
    fn mount(&self, a: &mut Asm, d: &Dims, extension: f64, profile: Profile, skirt: f64) -> Result<[CoverBolt; 2], String> {
        let (te, xe) = (d.end_thickness, 0.5 * d.base_length);
        let (clearance, rise) = if self.on_top { (skirt + profile.eave, profile.rise) } else { (profile.half, 0.0) };
        // Rebate the ear behind the skin's terminal plane. The tab bears on
        // the rim while the head stays beyond even the outermost fold/sheet.
        let outer = self.inner + ARM;
        let span = if self.on_top { profile.lift } else { profile.out };
        let slope = rise / (profile.half + profile.t);
        let nearest = self.band[0].abs().min(self.band[1].abs());
        let land = clearance + (rise - slope * (nearest + profile.t)).max(0.0) + 0.5 * profile.t;
        // A short offset puts the arm-to-plate screws through the ear.
        // Keep the two cover holes between those screws in that case.
        let radial = extension < 9.0 || self.band[1] - self.band[0] < 19.0;
        let tip = clearance + rise + span + profile.t + if radial { 19.0 } else { 9.0 };
        let seat = extension + if te < 15.0 && extension < 6.0 { RETURN } else { 1.2 };
        let length = (extension + EAR).max(te);
        let xy = |x: f64, y: f64| v2(self.side * (xe + x), self.front * y);
        let point = |x, y, z| {
            let p = xy(x, y);
            if self.on_top { v3(p.x, z, p.y) } else { p.with_z(z) }
        };
        let mut poly = vec![xy(0.0, self.wall)];
        if self.inner > self.wall {
            poly.extend([xy(te - 0.5, self.wall), xy(te - 0.5, self.inner)]);
        }
        poly.extend([xy(length, self.inner), xy(length, tip), xy(seat, tip), xy(seat, land),
            xy(extension, land), xy(extension, outer), xy(0.0, outer)]);
        if self.side * self.front < 0.0 {
            poly.reverse();
        }
        let axis = if self.on_top { V3::Y } else { V3::Z };
        let body = Body::new(axis, Path::polygon(&poly), Vec::new(), self.band, a.tol)?;
        let [bottom, top] = self.band;
        let stock = format!("{} {}×{}×{}，外移 {} mm，護罩固定孔 2×M4", a.plate_name(), plain(length, 3), plain(tip - self.wall, 3), plain(top - bottom, 2), plain(extension, 3));
        let arm = a.made("護罩延伸支架", stock, Look { color: [0.36, 0.54, 0.65], ..PLATE }, body);
        let center = 0.5 * (bottom + top);
        let holes = if radial {
            [14.5, 4.5].map(|offset| point(seat, tip - offset, center))
        } else {
            [-5.0, 5.0].map(|offset| point(seat, tip - 4.5, center + offset))
        };
        let tab = [point(extension, land, bottom), point(seat, tip, top)];
        let mount = attach(a, arm, false, M4, tab, holes, V3::X * self.side)?
            .ok_or("延伸支架的端耳放不下護罩鎖片（cover.economy）")?;

        // Keep the heads below the skirt. Probe existing holes for the motor,
        // bearings and stops before drilling two separated fasteners per arm.
        let layers = [Layer::Clear(arm, V3::ZERO), Layer::Tap(self.plate, 9.0)];
        let dir = if self.on_top { -V3::Z } else { -V3::Y * self.front };
        let top = self.bolt_top;
        for (from, step) in [(top, -1.0), (bottom, 1.0)] {
            let mut found = false;
            for (m, head) in [(M4, Head::Flush), (M3, Head::Flush), (M3, Head::LowProud)] {
                // On thin plates a short offset can split the mounting face
                // in two. A low head avoids needing room for a counterbore.
                let proud = head == Head::LowProud;
                let edge = if proud { 0.5 * m.low[0] + 0.05 } else { 0.5 * m.head[0] + 1.0 };
                let pitch = if proud { 0.2 } else { 0.5 };
                let mut candidates = Vec::new();
                for i in 0..=((te - 2.0 * edge) / pitch + 1e-8).floor() as i32 {
                    let x = edge + i as f64 * pitch;
                    if (x > extension - edge + 1e-8 && x < seat + edge - 1e-8) || x > te - 0.5 - 0.5 * m.clear - 0.6 + 1e-8 {
                        continue;
                    }
                    if proud && x < extension && outer + m.low[1] + 1.0 > clearance {
                        continue;
                    }
                    for dz in 0..=((top - bottom) * 0.5 - edge - 1.0) as i32 {
                        let y = if x < extension { outer } else { tip };
                        candidates.push(point(x, y, from + step * (edge + dz as f64)));
                    }
                }
                if a.bolt_first(m, &candidates, dir, &layers, head)?.is_some() {
                    found = true;
                    break;
                }
            }
            if !found {
                let end = if self.side > 0.0 { "馬達端" } else { "尾端" };
                return Err(format!("{end}護罩延伸支架無法避開端板既有孔位，請調整護罩收合長度或端板配置 (cover.economy)"));
            }
        }
        Ok(mount)
    }
}

/// Install after the drive, switches and stops so the inner skin clears their actual extents.
pub(crate) fn install(a: &mut Asm, s: &AxisSpec, d: &mut Dims, ends: [usize; 2], slide: usize, notes: &mut Vec<String>) -> Result<(), String> {
    let Some(mut dims) = d.cover else { return Ok(()) };
    let (c, carriage) = (s.cover, 0.5 * d.carriage[0]);
    dims.bottoms = [0, 1].map(|i| if c.enabled(i) { c.bottom_clearance_at(i) } else { 0.0 });
    let anchors = dims.extension.map(|v| 0.5 * d.base_length + v);
    let mut half = 0.5 * d.base_width;
    let mut high = 0.0_f64;
    let boxes = a.boxes();
    let mut arms = Vec::new();
    if dims.extension.iter().any(|&v| v > 0.0) {
        // The end plates may be asymmetric on split-guide machines. Measure each
        // actual side, allowing a step to go around outboard drive components.
        for (i, (plate, side)) in ends.into_iter().zip([-1.0, 1.0]).enumerate() {
            let extension = dims.extension[i];
            if extension == 0.0 { continue; }
            let end = anchors[i];
            let (_, p, q) = boxes[plate];
            let top = (q.z - 1.0).min(28.0);
            // Leave material around the M4 attachment, even when the skirt
            // starts above the usual side arm. Probe the full raised body.
            let z = [(top - 26.0).max(p.z + 1.0), top.max(dims.bottoms[i] + 9.0)];
            let xe = 0.5 * d.base_length;
            let axial = |lo: V3, hi: V3| if side > 0.0 { (lo.x, hi.x) } else { (-hi.x, -lo.x) };
            for face in [-1.0, 1.0] {
                let lateral = |lo: V3, hi: V3| if face > 0.0 { hi.y } else { -lo.y };
                let on_top = boxes.iter().any(|&(_, lo, hi)| {
                    let (near, far) = axial(lo, hi);
                    near < xe + d.end_thickness - 1e-5 && far > xe + 1e-5 && hi.z > z[0] && lo.z < z[1] && lateral(lo, hi) > lateral(p, q) + 1e-5
                });
                let (front, band) = if on_top {
                    let width = (0.5 * (q.y - p.y) - 2.0).min(26.0);
                    let center = 0.5 * (p.y + q.y) + face * (0.5 * width + 1.0);
                    (1.0, [center - 0.5 * width, center + 0.5 * width])
                } else { (face, z) };
                let edge = |lo: V3, hi: V3| if on_top { hi.z } else { lateral(lo, hi) };
                let wall = edge(p, q);
                let mut inner = wall;
                for &(_, lo, hi) in &boxes {
                    let (near, far) = axial(lo, hi);
                    let (lower, upper) = if on_top { (lo.y, hi.y) } else { (lo.z, hi.z) };
                    if far > xe + d.end_thickness + 1e-5 && near < end + EAR && upper > band[0] && lower < band[1] {
                        // The bracket itself still has to clear the drive.
                        // The user's cover-to-bracket gap is added in Profile.
                        inner = inner.max(edge(lo, hi) + 1.5);
                    }
                }
                if inner > wall { inner = inner.ceil().max(wall + 1.0); }
                let room = if d.end_thickness < 15.0 && extension < 7.5 { M3.low[1] } else { 0.0 };
                if on_top { high = high.max(inner + ARM + room); } else { half = half.max(inner + ARM + room); }
                let bolt_top = if on_top { band[1] } else { top };
                arms.push(Arm { plate, side, front, wall, inner, on_top, band, bolt_top });
            }
        }
    }
    for &(motion, lo, hi) in &boxes {
        // Protect the whole drive above the base, independent of where
        // each skirt ends. Raising a skirt must not move the roof down.
        if lo.x >= anchors[1] - 1e-5 || hi.x <= -anchors[0] + 1e-5 || hi.z <= 0.0 {
            continue;
        }
        if motion.rides() && lo.x >= -carriage - 1e-5 && hi.x <= carriage + 1e-5 {
            continue;
        }
        half = half.max(hi.y).max(-lo.y);
        high = high.max(hi.z);
    }
    let kinds = [c.installed_kind(0), c.installed_kind(1)];
    let profile = |i| Profile::resolve(c, i, &dims, half, high);
    let profiles = [profile(0)?, profile(1)?];
    a.motion = Motion::Fixed;
    for arm in &arms {
        let i = usize::from(arm.side > 0.0);
        let k = if dims.mounts[i][0][0].is_some() { 2 } else { 0 };
        let holes = arm.mount(a, d, dims.extension[i], profiles[i], dims.bottoms[i])?;
        dims.mounts[i][0][k..k + 2].copy_from_slice(&holes.map(Some));
    }
    if arms.iter().any(|b| b.on_top) {
        notes.push("為避開側面傳動件，受阻的護罩延伸支架改鎖在端板頂面。".into());
    }
    let tol = a.tol;
    let geometry = |i: usize| {
        let sheet = c.steel(i).then(|| (c.thickness_at(i), c.overlap_at(i), c.section_clearance_at(i), c.scissors_at(i)));
        // Equal outer envelopes can hide different membrane thicknesses.
        let pleat = (kinds[i] == CoverKind::Bellows).then(|| {
            let packed = c.uses_packed_pitch(i).then(|| c.packed_pitch_at(i));
            (c.pitch_at(i), packed, c.skin_at(i), c.resolved_depth(i))
        });
        let p = profiles[i];
        (kinds[i], dims.closed_lengths[i], dims.openings[i], dims.counts[i], sheet, p.rise, pleat, p.width, p.height)
    };
    let distinct = geometry(0) != geometry(1);
    let k = if s.motor.side == Side::Right { 1.0 } else { -1.0 };
    // Fit both pairs before adding any moving sheets. The bounding box of
    // the opposite bellows includes empty space inside its folded profile.
    for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
        let kind = kinds[i];
        if kind == CoverKind::None { continue; }
        let flexible = kind == CoverKind::Bellows;
        // If two proud heads can meet, stagger their heights and include
        // the fixed screws and tabs in the carriage's swept clearance test.
        let short_stack = dims.closed_lengths[i] < 2.0 * (RETURN + M4.low[1]);
        for (joint, host) in [ends[i], slide].into_iter().enumerate() {
            if joint == 0 && dims.extension[i] > 0.0 { continue; }
            let moving = joint == 1;
            a.motion = if moving { Motion::Slide } else { Motion::Fixed };
            let fitted = (moving && short_stack && dims.extension[i] == 0.0).then(|| a.boxes());
            let mounting = MountFace { host, moving, side, p: profiles[i], bottom: dims.bottoms[i], flexible, short_stack,
                linkage: dims.scissors_length[i] > 0.0, center: d.travel_center * k, stroke: 0.5 * d.usable_travel + s.crash() };
            for (k, sign) in [-1.0, 1.0].into_iter().enumerate() {
                let holes = mounting.tab(a, fitted.as_deref().unwrap_or(&boxes), sign)
                    .map_err(|e| format!("{}{}：{e}", ENDS[i], TAB_NAMES[joint]))?;
                dims.mounts[i][joint][2 * k..2 * k + 2].copy_from_slice(&holes.map(Some));
            }
        }
    }
    for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
        let kind = kinds[i];
        if kind == CoverKind::None { continue; }
        let flexible = kind == CoverKind::Bellows;
        let unit = if flexible { "褶" } else { "節" };
        let Profile { half, eave, out, lift, rise, t, width, height } = profiles[i];
        let count = dims.counts[i];
        let gaps = (count - 1) as f64;
        dims.widths[i] = width;
        dims.heights[i] = height;
        dims.width = dims.width.max(width);
        dims.height = dims.height.max(height);
        // Bought parts are cached by specification, including the side for
        // distinct stacks even when the displayed dimensions round alike.
        let mut spec = if distinct { format!("{}，", ENDS[i]) } else { String::new() };
        spec += &format!("{count}{unit}，寬 {} 高 {}，收合 {} 展開 {} mm", plain(width, 6), plain(height, 6), plain(dims.closed_lengths[i], 6), plain(dims.openings[i], 6));
        if flexible {
            spec += &format!("，最大褶距 {}", c.pitch_at(i));
            if c.uses_packed_pitch(i) {
                spec += &format!("，每褶收合厚度 {} mm", c.packed_pitch_at(i));
            }
            spec += &format!("，膜厚 {t} mm，褶深 {out} mm");
        } else {
            spec += &format!("，板厚 {t}，搭接 ≥ {}，節間間隙 {} mm", c.overlap_at(i), c.section_clearance_at(i));
            if c.scissors_at(i) { spec += "，配剪刀機構"; }
            if rise > 0.0 {
                spec += &format!("，屋脊高 {rise}");
            }
        }
        let end = anchors[i];
        // At the working midpoint each cover has half the full motion left.
        // This holds even with a deliberately overlong bracket on one side.
        let mid = dims.openings[i] - 0.5 * d.usable_travel - s.crash();
        let frame = |x| Frame::new(v3(side * (end - x), 0.0, dims.bottoms[i]), -V3::X * side, -V3::Y * side);
        if flexible {
            a.motion = Motion::Bellows(mid);
            let look = Look { material: Material::Rubber, color: [0.21, 0.25, 0.31] };
            a.bought("風琴罩", &spec, look, &frame(0.5 * mid), || bellows(half, eave, t, out, mid, count))?;
        } else {
            // At full extension n sheets minus n-1 overlaps span this end's opening.
            let sheet = (dims.openings[i] + gaps * c.overlap_at(i)) / count as f64;
            if c.scissors_at(i) {
                let first = frame(sheet - 0.5 * LINK_STEP);
                let origin = first.o + V3::Z * (eave - LINK_DEPTH);
                let start = Frame::new(origin, V3::Z, first.z);
                scissors(a, profiles[i], count, dims.scissors_length[i], sheet, mid, start)?;
                notes.push(format!("{}剪刀機構由 {} 組交叉連桿同步伸縮，收合時每節至少錯開 5 mm，頂板下方預留 7 mm。連桿、肩銷與固定座為參考外形，請核對固定方式、強度與耐磨性。", ENDS[i], count - 1));
            }
            let name = format!("{}伸縮護罩", kind.label_zh());
            for k in 0..count {
                let f = k as f64 / gaps;
                a.motion = Motion::Section(f);
                let profile = section(half + f * out, eave + f * lift, rise, t);
                let at = frame(f * (mid - sheet));
                let look = Look { material: Material::Steel, color: if k % 2 == 0 { [0.55, 0.63, 0.70] } else { [0.68, 0.74, 0.80] } };
                let label = if k == 0 { spec.clone() } else { format!("{spec}（含在護罩內，第 {} 節）", k + 1) };
                a.bought(&name, &label, look, &at, || plate(&Path::polygon(&profile), &[], [0.0, sheet], tol))?;
            }
        }
    }
    a.motion = Motion::Fixed;
    let highest = (0..2).map(|i| dims.bottoms[i] + dims.heights[i]).fold(0.0, f64::max);
    let excess = highest - d.carriage_z - d.carriage[2];
    if excess > 0.0 {
        notes.push(format!("護罩頂部高出滑台面 {} mm，負載若伸出滑台端面，請預留避讓空間。", plain(excess, 2)));
    }
    let change = if s.travel_mode == TravelMode::Usable { "機械行程增加" } else { "可用行程減少" };
    let effect = if c.economy {
        let mut msg = String::from("節省模式由端板內面起算。");
        for (i, end) in ENDS.into_iter().enumerate() {
            if c.enabled(i) {
                msg += &format!("{end}外移 {} mm，內預留 {} mm。", plain(dims.extension[i], 3), plain(dims.extra[i], 3));
            }
        }
        if d.cover_extra > 0.0 {
            msg += &format!("{change} {} mm。", plain(d.cover_extra, 3));
        } else { msg += "保留原底座與行程。"; }
        if arms.is_empty() { msg += "無須延伸支架。"; }
        else { msg += "請核對支架外部空間、懸臂剛性與廠商固定孔位。"; }
        msg
    } else {
        let sides = c.active_sides().expect("installed cover").label_zh();
        format!("{sides}加裝護罩後，{change} {} mm，可用行程為 {} mm。", plain(d.cover_extra, 2), plain(d.usable_travel, 2))
    };
    let mut check = String::new();
    for (i, end) in ENDS.into_iter().enumerate() {
        if c.enabled(i) {
            let mode = if c.closed_at(i) > 0.0 { "手動" } else { "自動" };
            check += &format!("{end}{}收合 {} mm（{mode}），所需展開 {} mm。", kinds[i].label_zh(), plain(dims.closed_lengths[i], 3), plain(dims.openings[i], 3));
        }
    }
    notes.push(format!("{effect}每組護罩的固定端及滑台端各有 4 孔，每端兩片鎖片，每片 2 孔。鎖片須與罩端接合，請依廠商端框核對接合方式、孔距及導引阻力。{check}"));
    for pair in &mut dims.mounts {
        for (joint, tabs) in pair.iter_mut().enumerate() {
            for b in tabs.iter_mut().flatten() {
                b.dir = v3(k * b.dir.x, k * b.dir.y, b.dir.z);
                b.at = v3(k * b.at.x, k * b.at.y, b.at.z);
                if joint == 0 { b.at.x -= d.travel_center; }
            }
        }
    }
    d.cover = Some(dims);
    Ok(())
}
