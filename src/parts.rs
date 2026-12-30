//! Solids of bought parts and of profiles, wheels and belts, each in a frame of its own.

use crate::bspline::BSpline;
use crate::brep::Solid;
use crate::catalog::*;
use crate::geom::*;
use crate::params::{MotorBracket, RackTeeth, Series};
use crate::solids::*;
use std::f64::consts::{PI, TAU};

type Made = Result<Solid, String>;

fn disc(d: f64) -> Path {
    Path::circle(V3::ZERO, 0.5 * d)
}

/// Mirrors a list of corners given for the right half, from the bottom to the top.
fn symmetric(right: &[(f64, f64)]) -> Path {
    let left = right.iter().rev().map(|(x, y)| v2(-x, *y));
    Path::polygon(&right.iter().map(|(x, y)| v2(*x, *y)).chain(left).collect::<Vec<_>>())
}

/// Socket head cap screw. The lower side of the head is at the origin and the shank points along -Z. `slim`: with the core of the
/// thread only, which has to fit into the holes when parts are checked for collisions.
pub fn cap_screw(m: Metric, low: bool, length: f64, slim: bool, tol: f64) -> Made {
    let [dk, k, socket] = if low { m.low } else { m.head };
    let shank = if slim { m.tap - 0.1 } else { m.d };
    let mut s = stack(&[(disc(shank), length), (disc(dk), k)], None, tol)?;
    if !slim {
        let top = Frame::new(v3(0.0, 0.0, length + k), -V3::Z, V3::X);
        s = with_pocket(s, &top, &[(Path::hexagon(socket), 0.55 * k)], tol)?;
    }
    Ok(s.mapped(&Frame { o: V3::Z * -length, ..across(V3::Z) }))
}

/// Hexagon nut that stands on the origin along Z.
pub fn nut(across_flats: f64, height: f64, hole: f64, tol: f64) -> Made {
    plate(&Path::hexagon(across_flats), &[disc(hole)], [0.0, height], tol)
}

/// Slot nut: its upper side at the origin, X along the slot.
pub fn slot_nut(size: [f64; 3], m: Metric, tol: f64) -> Made {
    plate(&Path::rounded(size[0], size[1], 0.5), &[disc(m.tap)], [-size[2], 0.0], tol)
}

/// Ring between the heights 0 and `length`: bearings, spacers and collars.
pub fn ring(inner: f64, outer: f64, length: f64, tol: f64) -> Made {
    plate(&disc(outer), &[disc(inner)], [0.0, length], tol)
}

/// Turned part along Z from (diameter, length), with threaded holes in its lower and upper end.
pub fn turned(steps: &[(f64, f64)], threads: [Option<(Metric, f64)>; 2], tol: f64) -> Made {
    let mut joined: Vec<(f64, f64)> = Vec::new();
    for &(d, l) in steps.iter().filter(|s| s.1 > 1e-6) {
        match joined.last_mut() {
            Some(last) if last.0 == d => last.1 += l,
            _ => joined.push((d, l)),
        }
    }
    let sections: Vec<(Path, f64)> = joined.iter().map(|&(d, l)| (disc(d), l)).collect();
    let length: f64 = joined.iter().map(|s| s.1).sum();
    let mut b = Body::of(stack(&sections, None, tol)?, tol);
    for (thread, at, dir) in [(threads[0], 0.0, V3::Z), (threads[1], length, -V3::Z)] {
        if let Some((m, depth)) = thread {
            b.drill(V3::Z * at, dir, &[(round(0.5 * m.tap), depth)], false)?;
        }
    }
    b.finished()
}

/// Places of the screws of a motor.
pub fn motor_corners(m: &MotorSize) -> Vec<(f64, f64)> {
    let h = 0.5 * m.holes;
    if m.two_holes { vec![(h, h), (-h, -h)] } else { vec![(h, h), (-h, h), (-h, -h), (h, -h)] }
}

/// U section seen from above. The integral flanges and the walls share one continuous outline.
pub fn motor_mount_path(face: f64, inner: f64, r: f64, b: MotorBracket) -> Path {
    let x = face - b.web;
    let [thick, extension] = b.foot();
    let outer = inner + b.wall;
    let edge = outer + extension;
    let root = if b.flange { thick + 2.0 } else { 0.0 };
    // A flat seat under the long M5 heads even on the thinnest unflanged walls.
    let k = if b.flange { 2.0 } else { (b.wall - 9.0).min(2.0) };
    let mut path = Vec::new();
    if b.flange {
        path.extend([
            Seg::Line { a: v2(0.0, -edge), b: v2(thick, -edge) },
            Seg::Line { a: v2(thick, -edge), b: v2(thick, -outer - 2.0) },
            Seg::Arc { c: v2(root, -outer - 2.0), r: 2.0, from: PI, to: 0.5 * PI },
        ]);
    }
    path.extend([
        Seg::Line { a: v2(root, -outer), b: v2(face - k, -outer) },
        Seg::Arc { c: v2(face - k, k - outer), r: k, from: -0.5 * PI, to: 0.0 },
        Seg::Line { a: v2(face, k - outer), b: v2(face, outer - k) },
        Seg::Arc { c: v2(face - k, outer - k), r: k, from: 0.0, to: 0.5 * PI },
        Seg::Line { a: v2(face - k, outer), b: v2(root, outer) },
    ]);
    if b.flange {
        path.extend([
            Seg::Arc { c: v2(root, outer + 2.0), r: 2.0, from: -0.5 * PI, to: -PI },
            Seg::Line { a: v2(thick, outer + 2.0), b: v2(thick, edge) },
            Seg::Line { a: v2(thick, edge), b: v2(0.0, edge) },
        ]);
    }
    path.extend([
        Seg::Line { a: v2(0.0, edge), b: v2(0.0, inner) },
        Seg::Line { a: v2(0.0, inner), b: v2(x - r, inner) },
        Seg::Arc { c: v2(x - r, inner - r), r, from: 0.5 * PI, to: 0.0 },
        Seg::Line { a: v2(x, inner - r), b: v2(x, r - inner) },
        Seg::Arc { c: v2(x - r, r - inner), r, from: 0.0, to: -0.5 * PI },
        Seg::Line { a: v2(x - r, -inner), b: v2(0.0, -inner) },
        Seg::Line { a: v2(0.0, -inner), b: v2(0.0, -edge) },
    ]);
    Path(path)
}

/// Motor: mounting face at z = 0, shaft along +Z.
pub fn motor_body(m: &MotorSize, length: f64, tol: f64) -> Made {
    let face = |z: f64, up: V3| Frame::new(V3::Z * z, up, V3::X);
    let flanged = m.thread == 0.0;
    let mut b = Body::new(V3::Z, Path::chamfered(m.size, m.size, if flanged { 0.06 } else { 0.1 } * m.size), vec![], [-if flanged { m.flange } else { length }, 0.0], tol)?;
    for (x, y) in motor_corners(m) {
        let hole = if flanged { m.hole } else { m.screw.tap };
        b.drill(v2(x, y), -V3::Z, &[(round(0.5 * hole), if flanged { 0.0 } else { m.thread + 0.5 })], flanged)?;
    }
    let mut s = b.finished()?;
    if flanged {
        // the corners leave room for nuts and heads
        let w = m.size - 1.5;
        let c = (w - m.holes + 1.6 * m.screw.nut[0]).max(0.1 * w);
        s = with_boss(s, &face(-m.flange, -V3::Z), &[(Path::chamfered(w, w, c), length - m.flange)], tol)?;
    }
    with_boss(s, &face(0.0, V3::Z), &[(disc(m.pilot[0]), m.pilot[1]), (disc(m.shaft[0]), m.shaft[1] - m.pilot[1])], tol)
}

/// Outline of a clamp hub: a circle with a slit that does not reach the bore.
fn clamp_path(d: f64, bore: f64) -> Path {
    let (r, w) = (0.5 * d, 0.6);
    let low = 0.5 * bore + 1.2;
    let a = (w / r).asin();
    let x = (r * r - w * w).sqrt();
    Path(vec![
        Seg::Arc { c: V3::ZERO, r, from: a, to: TAU - a },
        Seg::Line { a: v2(x, -w), b: v2(low, -w) },
        Seg::Line { a: v2(low, -w), b: v2(low, w) },
        Seg::Line { a: v2(low, w), b: v2(x, w) },
    ])
}

/// Coupling in one piece from z = 0 (bore `d[0]`) to its length (`d[1]`). `slits`: a beam coupling with cuts around its middle.
pub fn coupler_body([outer, length]: [f64; 2], d: [f64; 2], slits: bool, tol: f64) -> Made {
    let largest = d[0].max(d[1]);
    let mut b = if slits {
        let core = largest + 0.45 * (outer - largest);
        let (cut, land) = (1.0, 0.07 * length);
        let mut rings = vec![(disc(outer), 0.5 * (length - 4.0 * cut - 3.0 * land))];
        for i in 0..4 {
            rings.push((disc(core), cut));
            rings.push((disc(outer), if i < 3 { land } else { rings[0].1 }));
        }
        Body::of(stack(&rings, None, tol)?, tol)
    } else {
        Body::of(plate(&clamp_path(outer, largest), &[], [0.0, length], tol)?, tol)
    };
    if d[0] >= d[1] {
        let steps = [(round(0.5 * d[0]), 0.5 * length), (round(0.5 * d[1]), 0.0)];
        b.drill(V3::ZERO, V3::Z, if d[0] == d[1] { &steps[1..] } else { &steps }, true)?;
    } else {
        b.drill(V3::Z * length, -V3::Z, &[(round(0.5 * d[1]), 0.5 * length), (round(0.5 * d[0]), 0.0)], true)?;
    }
    b.finished()
}

/// Hub of a coupling in two halves, from z = 0 to its inner face. The three jaws on it have a length (0 = none) and stay outside of the
/// larger bore of both hubs, `free`.
pub fn coupler_hub(outer: f64, length: f64, bore: f64, [free, jaws]: [f64; 2], tol: f64) -> Made {
    let mut s = plate(&clamp_path(outer, bore), &[disc(bore)], [0.0, length], tol)?;
    if jaws > 0.0 {
        // the slit is at 0°
        let (r, q, half) = (0.5 * outer - 0.7, 0.25 * outer + 0.25 * free + 0.6, 19f64.to_radians());
        for k in 0..3 {
            let a = PI / 3.0 + k as f64 * TAU / 3.0;
            let at = |r: f64, a: f64| V3::X.rot_z(a) * r;
            let path = Path(vec![
                Seg::Arc { c: V3::ZERO, r, from: a - half, to: a + half },
                Seg::Line { a: at(r, a + half), b: at(q, a + half) },
                Seg::Arc { c: V3::ZERO, r: q, from: a + half, to: a - half },
                Seg::Line { a: at(q, a - half), b: at(r, a - half) },
            ]);
            s = with_boss(s, &Frame::new(V3::Z * length, V3::Z, V3::X), &[(path, jaws)], tol)?;
        }
    }
    Ok(s)
}

/// Elastic star between the jaws, from z = 0.
pub fn coupler_spider(outer: f64, bore: f64, length: f64, tol: f64) -> Made {
    let (r, q, half) = (0.5 * outer - 0.7, 0.25 * outer + 0.25 * bore + 0.2, 8f64.to_radians());
    let step = PI / 3.0;
    let at = |r: f64, a: f64| V3::X.rot_z(a) * r;
    let mut segs = Vec::new();
    for k in 0..6 {
        // the jaws stand at multiples of 60°
        let a = (k as f64 + 0.5) * step;
        segs.push(Seg::Arc { c: V3::ZERO, r, from: a - half, to: a + half });
        segs.push(Seg::Line { a: at(r, a + half), b: at(q, a + half) });
        segs.push(Seg::Arc { c: V3::ZERO, r: q, from: a + half, to: a + step - half });
        segs.push(Seg::Line { a: at(q, a + step - half), b: at(r, a + step - half) });
    }
    plate(&Path(segs), &[disc(0.5 * bore)], [0.0, length], tol)
}

/// Steel disc between two rings, from z = 0.
pub fn coupler_disc(outer: f64, length: f64, tol: f64) -> Made {
    let ring = (disc(0.62 * outer), 0.5 * (length - 1.0));
    let across = 0.9 * outer;
    stack(&[ring.clone(), (Path::chamfered(across, across, across * (1.0 - 0.5f64.sqrt())), 1.0), ring], Some(disc(0.35 * outer)), tol)
}

/// Outline of a pulley with simplified round grooves.
pub fn pulley_path(b: &Belt, teeth: u32) -> Path {
    let tip = b.pitch * teeth as f64 / TAU - b.inside;
    let [g, depth] = b.groove;
    let (open, step) = ((g / tip).asin(), TAU / teeth as f64);
    let x = (tip * tip - g * g).sqrt();
    let inner = tip - depth + g;
    let mut segs = Vec::new();
    for k in 0..teeth {
        let a = k as f64 * step;
        let at = |x: f64, y: f64| v2(x, y).rot_z(a);
        segs.push(Seg::Line { a: at(x, -g), b: at(inner, -g) });
        segs.push(Seg::Arc { c: at(inner, 0.0), r: g, from: a - 0.5 * PI, to: a - 1.5 * PI });
        segs.push(Seg::Line { a: at(inner, g), b: at(x, g) });
        segs.push(Seg::Arc { c: V3::ZERO, r: tip, from: a + open, to: a + step - open });
    }
    Path(segs)
}

/// Radii of a pulley: pitch circle, flange and bottom of the grooves.
pub fn pulley_radii(b: &Belt, teeth: u32) -> [f64; 3] {
    let r = b.pitch * teeth as f64 / TAU;
    [r, r + b.flange, r - b.inside - b.groove[1]]
}

/// Length of the part with teeth and both flanges.
pub fn pulley_length(b: &Belt) -> f64 {
    b.width + 3.0
}

/// Pulley along Z: first the hub if there is one, then the teeth between two flanges.
pub fn pulley(b: &Belt, teeth: u32, bore: f64, hub: bool, tol: f64) -> Made {
    let flange = 2.0 * pulley_radii(b, teeth)[1];
    let mut sections = vec![(disc(flange), 1.0), (pulley_path(b, teeth), b.width + 1.0), (disc(flange), 1.0)];
    if hub {
        sections.insert(0, (disc((flange - 0.8).min(bore + 12.0)), b.hub));
    }
    stack(&sections, Some(disc(bore)), tol)
}

/// Band around two circles with the middles `c`, as the outline at a distance from their pitch radii `r`.
fn loop_path(c: [V3; 2], r: [f64; 2], off: f64) -> Path {
    let d = c[1] - c[0];
    let (along, phi) = (d.angle(), ((r[0] - r[1]) / d.norm()).acos());
    let at = |i: usize, a: f64| c[i] + V3::X.rot_z(along + a) * (r[i] + off);
    Path(vec![
        Seg::Arc { c: c[1], r: r[1] + off, from: along - phi, to: along + phi },
        Seg::Line { a: at(1, phi), b: at(0, phi) },
        Seg::Arc { c: c[0], r: r[0] + off, from: along + phi, to: along + TAU - phi },
        Seg::Line { a: at(0, -phi), b: at(1, -phi) },
    ])
}

/// Length of the pitch line of a belt around two pulleys.
pub fn belt_length(distance: f64, r: [f64; 2]) -> f64 {
    let phi = ((r[0] - r[1]) / distance).clamp(-1.0, 1.0).acos();
    2.0 * distance * phi.sin() + 2.0 * phi * r[1] + (TAU - 2.0 * phi) * r[0]
}

/// Belt around two pulleys in the XY plane, its width from z = 0, without its teeth.
pub fn belt_band(b: &Belt, c: [V3; 2], r: [f64; 2], tol: f64) -> Made {
    plate(&loop_path(c, r, b.back), &[loop_path(c, r, -b.inside)], [0.0, b.width], tol)
}

/// Involute gear with 20° pressure angle; the middle of a tooth points along X.
pub fn gear_path(m: f64, teeth: u32) -> Path {
    gear_section(m, teeth, 0.0)
}

/// The same for helical teeth in the section across the axis. `m`: module in the section across the teeth, `helix` [°].
pub fn gear_section(m: f64, teeth: u32, helix: f64) -> Path {
    let z = teeth as f64;
    let cos = helix.to_radians().cos();
    let alpha = (20f64.to_radians().tan() / cos).atan();
    let inv = |a: f64| a.tan() - a;
    let (r, tip) = (0.5 * m * z / cos, 0.5 * m * z / cos + m);
    let (base, root) = (r * alpha.cos(), r - 1.25 * m);
    // a bit thinner than half of the pitch, for the backlash
    let half = PI / (2.0 * z) - 0.03 / (r * cos);
    let roll = |radius: f64| ((radius / base).powi(2) - 1.0).max(0.0).sqrt();
    let from = roll(root.max(base));
    let to = roll(tip);
    let side = |t: f64| half + inv(alpha) - (t - t.atan());
    let flank = BSpline::fit_fn(
        |u| {
            let t = from + (to - from) * u;
            V3::X.rot_z(-side(t)) * (base * (1.0 + t * t).sqrt())
        },
        1e-4,
    );
    let back = flank.reversed().map(|p| v3(p.x, -p.y, p.z));
    let step = TAU / z;
    let (foot, top) = (flank.start().angle().abs(), flank.end().angle().abs());
    let mut segs = Vec::new();
    for k in 0..teeth {
        let a = k as f64 * step;
        let at = |angle: f64, radius: f64| V3::X.rot_z(a + angle) * radius;
        if root < base {
            segs.push(Seg::Line { a: at(-foot, root), b: at(-foot, base) });
        }
        segs.push(Seg::Curve(flank.map(|p| p.rot_z(a))));
        segs.push(Seg::Arc { c: V3::ZERO, r: tip, from: a - top, to: a + top });
        segs.push(Seg::Curve(back.map(|p| p.rot_z(a))));
        if root < base {
            segs.push(Seg::Line { a: at(foot, base), b: at(foot, root) });
        }
        segs.push(Seg::Arc { c: V3::ZERO, r: root.max(flank.start().xy_norm().min(root)), from: a + foot, to: a + step - foot });
    }
    Path(segs)
}

/// Gear along Z behind its hub.
pub fn gear(m: f64, teeth: u32, width: f64, hub: f64, bore: f64, tol: f64) -> Made {
    let root = m * (teeth as f64 - 2.5);
    stack(&[(disc((root - 0.6).min(bore + 12.0)), hub), (gear_path(m, teeth), width)], Some(disc(bore)), tol)
}

/// Outline of a rack along X with its back on y = 0, in the section along the travel. It begins and ends in the middle of a tooth space, so
/// that racks can follow each other. The space is that of the generating tooth in gear-generator (`CutterTooth` and `RackOutline`): 20°,
/// addendum 1.0 and dedendum 1.25 modules, rounded with 0.38 modules or as much as fits; helical teeth stretch it along X.
pub fn rack_path(r: &Rack, teeth: u32) -> Path {
    let (m, high, pitch, a) = (r.module, r.pitch_line, r.pitch(), 20f64.to_radians());
    let stretch = 1.0 / r.helix.to_radians().cos();
    // half of a space at the pitch line, with the same play as the gears
    let half = 0.25 * PI * m + 0.03;
    let deep = 1.25 * m;
    let k = 1.0 / a.cos() - a.tan();
    let rho = (0.38 * m).min((half - deep * a.tan() - 0.02 * m) / k);
    let (depth, root) = (deep - rho, high - deep);
    let offset = (half - depth * a.tan() - rho / a.cos()) * stretch;
    let (tip, length) = ((half + m * a.tan()) * stretch, pitch * teeth as f64);
    // `side`: 1 for the fillet on the right of a space, from its bottom to the flank
    let fillet = |middle: f64, side: f64, upwards: bool| {
        let c = v2(middle + side * offset, high - depth);
        if stretch == 1.0 {
            let (bottom, flank) = (-0.5 * PI, if side > 0.0 { -a } else { a - PI });
            return Seg::Arc { c, r: rho, from: if upwards { bottom } else { flank }, to: if upwards { flank } else { bottom } };
        }
        let end = 0.5 * PI - a;
        Seg::Curve(BSpline::fit_fn(|t| {
            let (sin, cos) = (end * if upwards { t } else { 1.0 - t }).sin_cos();
            c + v2(side * rho * stretch * sin, -rho * cos)
        }, FIT))
    };
    let mut segs = vec![Seg::Line { a: V3::ZERO, b: v2(length, 0.0) }, Seg::Line { a: v2(length, 0.0), b: v2(length, root) }];
    let mut last = v2(length, root);
    for i in (0..teeth).rev() {
        // the spaces on both sides of a tooth
        let [left, right] = [i as f64 * pitch, (i + 1) as f64 * pitch];
        let (up, down) = (fillet(right, -1.0, true), fillet(left, 1.0, false));
        let tips = [v2(right - tip, high + m), v2(left + tip, high + m)];
        segs.push(Seg::Line { a: last, b: up.start() });
        let (from, to) = (up.end(), down.start());
        last = down.end();
        segs.extend([up, Seg::Line { a: from, b: tips[0] }, Seg::Line { a: tips[0], b: tips[1] }, Seg::Line { a: tips[1], b: to }, down]);
    }
    segs.extend([Seg::Line { a: last, b: v2(0.0, root) }, Seg::Line { a: v2(0.0, root), b: V3::ZERO }]);
    Path(segs)
}

/// Rack whose front with the counterbores looks along +Z, with holes at the distances `holes` from the left end of the front. The ends of
/// helical and herringbone racks follow the teeth, as they do at KHK.
pub fn rack_body(r: &Rack, teeth: u32, holes: &[f64], tol: f64) -> Made {
    let outline = rack_path(r, teeth);
    let solid = if r.teeth == RackTeeth::Straight {
        plate(&outline, &[], [0.0, r.width], tol)?
    } else {
        let mut z = vec![0.0, r.width];
        if r.teeth == RackTeeth::Herringbone {
            z.insert(1, 0.5 * r.width);
        }
        let stations: Vec<(f64, f64)> = z.into_iter().map(|z| (z, r.lean(r.width - z))).collect();
        let mut s = Solid::default();
        let [low, high] = swept(&mut s, &outline, Sweep::Shift, &stations, tol);
        flat(&mut s, 0.0, false, vec![low]);
        flat(&mut s, r.width, true, vec![high]);
        finished(s)?
    };
    let mut b = Body::of(solid, tol);
    let mut steps = vec![(round(0.5 * r.bore), 0.0)];
    if r.sunk[0] > 0.0 {
        steps.insert(0, (round(0.5 * r.sunk[0]), r.sunk[1]));
    }
    for x in holes {
        b.drill(v3(*x, r.hole, r.width), -V3::Z, &steps, true)?;
    }
    b.finished()
}

/// Width of the teeth of a pinion, and how far they stand back behind the front of its rack at the side of the hub: 1 mm of room to the base.
pub fn pinion_teeth(r: &Rack) -> [f64; 2] {
    // both halves of herringbone teeth have to meet those of the rack
    if r.teeth == RackTeeth::Herringbone { [r.width - 2.0, 1.0] } else { [r.width, -1.0] }
}

/// Pinion along Z behind its hub, the rack below it with its front towards the hub.
pub fn pinion_body(r: &Rack, teeth: u32, hub: [f64; 2], bore: f64, tol: f64) -> Made {
    let [width, back] = pinion_teeth(r);
    let outline = gear_section(r.module, teeth, r.helix);
    if r.teeth == RackTeeth::Straight {
        return stack(&[(disc(hub[0]), hub[1]), (outline, width)], Some(disc(bore)), tol);
    }
    let top = hub[1] + width;
    let mut z = vec![hub[1], top];
    if r.teeth == RackTeeth::Herringbone {
        z.insert(1, hub[1] + 0.5 * width);
    }
    let stations: Vec<(f64, f64)> = z.into_iter().map(|z| (z, -r.lean(z - hub[1] + back) / r.radius(teeth))).collect();
    let mut s = Solid::default();
    let [foot, shoulder] = walls(&mut s, &disc(hub[0]), [0.0, hub[1]], true, tol);
    let [low, high] = swept(&mut s, &outline, Sweep::Turn, &stations, tol);
    let [inlet, outlet] = walls(&mut s, &disc(bore), [0.0, top], false, tol);
    flat(&mut s, 0.0, false, vec![foot, inlet]);
    flat(&mut s, hub[1], false, vec![low, shoulder]);
    flat(&mut s, top, true, vec![high, outlet]);
    finished(s)
}

/// Rail along X from x = 0, standing on z = 0.
pub fn rail_body(r: &Rail, length: f64, holes: &[f64], tol: f64) -> Made {
    let (w, h, n) = (0.5 * r.wr, r.hr, 0.08 * r.wr);
    let path = symmetric(&[(w, 0.0), (w, 0.4 * h), (w - n, 0.52 * h), (w - n, 0.66 * h), (w, 0.78 * h), (w, h)]);
    let mut b = Body::new(V3::X, path, vec![], [0.0, length], tol)?;
    for x in holes {
        b.drill(v3(*x, 0.0, h), -V3::Z, &[(round(0.5 * r.bore[0]), r.bore[1]), (round(0.5 * r.bore[2]), 0.0)], true)?;
    }
    b.finished()
}

/// Depth of the threads as they are drawn: the walls of the smallest carriages are thin.
pub fn carriage_thread(r: &Rail) -> f64 {
    r.depth.min(r.h - r.hr - 0.4 - 0.65)
}

/// Carriage of a rail, its middle at x = 0 and the lower side of the rail at z = 0.
pub fn rail_carriage(r: &Rail, tol: f64) -> Made {
    let (w, x) = (0.5 * r.w, 0.5 * r.wr + 0.5);
    let c = 0.025 * r.w;
    let path = symmetric(&[(x, r.h1), (w, r.h1), (w, r.h - c), (w - c, r.h)]);
    // the slot for the rail goes in from below
    let mut segs = path.0;
    segs.pop();
    segs.extend([(v2(-x, r.h1), v2(-x, r.hr + 0.4)), (v2(-x, r.hr + 0.4), v2(x, r.hr + 0.4)), (v2(x, r.hr + 0.4), v2(x, r.h1))].map(|(a, b)| Seg::Line { a, b }));
    let mut b = Body::new(V3::X, Path(segs), vec![], [-0.5 * r.l, 0.5 * r.l], tol)?;
    for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        b.drill(v3(0.5 * x * r.c, 0.5 * y * r.b, r.h), -V3::Z, &[(round(0.5 * r.screw.tap), carriage_thread(r))], false)?;
    }
    b.finished()
}

/// Bearing block around the axis X. `open`: with a gap below for the support of the shaft.
pub fn shaft_block_body(k: &ShaftBlock, shaft: f64, open: bool, tol: f64) -> Made {
    let (w, low) = (0.5 * k.w, k.up - k.height);
    let ends = [-0.5 * k.l, 0.5 * k.l];
    let mut b = if open {
        let r = 0.5 * shaft + 0.3;
        let a = 32f64.to_radians();
        let (x, z) = (r * a.sin(), -r * a.cos());
        let line = |p: V3, q: V3| Seg::Line { a: p, b: q };
        let corners = [v2(x, z), v2(x, low), v2(w, low), v2(w, k.up), v2(-w, k.up), v2(-w, low), v2(-x, low), v2(-x, z)];
        let mut segs: Vec<Seg> = corners.windows(2).map(|c| line(c[0], c[1])).collect();
        segs.push(Seg::Arc { c: V3::ZERO, r, from: 1.5 * PI - a, to: a - 0.5 * PI });
        Body::new(V3::X, Path(segs), vec![], ends, tol)?
    } else {
        Body::new(V3::X, Path::rounded_box(v2(-w, low), v2(w, k.up), 2.0), vec![disc(k.bearing)], ends, tol)?
    };
    for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        b.drill(v3(0.5 * x * k.c, 0.5 * y * k.b, k.up), -V3::Z, &[(round(0.5 * k.screw.tap), k.depth)], false)?;
    }
    b.finished()
}

/// Support of a shaft along X from x = 0, standing on z = 0.
pub fn support_body(p: &Support, shaft: f64, length: f64, holes: &[f64], tol: f64) -> Made {
    let (r, neck) = (0.5 * shaft, 0.5 * p.neck[1]);
    let a = (neck / r).asin();
    let top = p.h - r * a.cos();
    let right = [(0.5 * p.b, 0.0), (0.5 * p.b, p.t), (0.5 * p.neck[0], p.t), (neck, p.neck[2]), (neck, top)];
    let mut segs = symmetric(&right).0;
    // between the last corner on the right and the first one on the left
    segs[right.len() - 1] = Seg::Arc { c: v2(0.0, p.h), r, from: a - 0.5 * PI, to: -a - 0.5 * PI };
    let mut b = Body::new(V3::X, Path(segs), vec![], [0.0, length], tol)?;
    for x in holes {
        for y in [-0.5, 0.5] {
            b.drill(v3(*x, y * p.c, p.t), -V3::Z, &[(round(0.5 * p.hole), 0.0)], true)?;
        }
    }
    b.finished()
}

/// Nut of a screw: its flange from z = 0, the body behind it, a boss in front of some. The flats of a flange lie above and below (Y).
pub fn screw_nut(s: &Screw, tol: f64) -> Made {
    let [d, high, t] = s.flange;
    let r = 0.5 * d;
    let flange = if high < d {
        let a = (high / d).asin();
        let p = |a: f64| V3::X.rot_z(a) * r;
        Path(vec![
            Seg::Arc { c: V3::ZERO, r, from: -a, to: a },
            Seg::Line { a: p(a), b: p(PI - a) },
            Seg::Arc { c: V3::ZERO, r, from: PI - a, to: PI + a },
            Seg::Line { a: p(PI + a), b: p(-a) },
        ])
    } else {
        disc(d)
    };
    let mut solid = stack(&[(flange, t), (disc(s.body), s.length - t)], None, tol)?;
    if s.boss > 0.0 {
        solid = with_boss(solid, &Frame::new(V3::ZERO, -V3::Z, V3::X), &[(disc(s.body), s.boss)], tol)?;
    }
    let mut b = Body::of(solid, tol);
    b.drill(-V3::Z * s.boss, V3::Z, &[(round(0.5 * s.d + 0.2), 0.0)], true)?;
    for a in s.angles {
        b.drill(V3::X.rot_z(a.to_radians()) * (0.5 * s.circle), V3::Z, &[(round(0.5 * s.hole), 0.0)], true)?;
    }
    b.finished()
}

/// Housing of a support unit: the front of its flange at z = 0, the pilot behind it. `bore`: for the shaft; `recess`: a wider bore from the
/// end of the pilot, with its diameter and depth.
pub fn flange_unit(f: &Flange, bore: f64, recess: Option<[f64; 2]>, tol: f64) -> Made {
    let (s, r) = (0.5 * f.square, 0.5 * f.corners);
    let q = (r * r - s * s).sqrt();
    let a = q.atan2(s);
    let side = |k: usize| {
        let turn = 0.5 * PI * k as f64;
        let p = |x: f64, y: f64| v2(x, y).rot_z(turn);
        [Seg::Line { a: p(s, -q), b: p(s, q) }, Seg::Arc { c: V3::ZERO, r, from: turn + a, to: turn + 0.5 * PI - a }]
    };
    let mut b = Body::of(stack(&[(Path((0..4).flat_map(side).collect()), f.thick), (disc(f.pilot[0]), f.pilot[1])], None, tol)?, tol);
    let mut steps = vec![(round(0.5 * bore), 0.0)];
    if let Some([d, deep]) = recess {
        steps.insert(0, (round(0.5 * d), deep));
    }
    b.drill(V3::Z * f.length(), -V3::Z, &steps, true)?;
    for k in 0..4 {
        let at = V3::X.rot_z(PI * (0.25 + 0.5 * k as f64)) * (0.5 * f.circle);
        b.drill(at, V3::Z, &[(round(0.5 * f.head[0]), f.head[1]), (round(0.5 * f.hole), 0.0)], true)?;
    }
    b.finished()
}

/// Outline of the profiles in a frame with Z up, the middle of the top at the origin. Also returns the closed chambers and core holes.
pub fn profile_path(series: Series, wide: u32, high: u32) -> (Path, Vec<Path>) {
    let s = profile(series);
    let g = s.grid;
    let (w, h) = (0.5 * g * wide as f64, g * high as f64);
    let deep = 0.5 * g - s.core;
    let mut pts = Vec::new();
    // around the outside, counter-clockwise from the lower left corner
    for (start, along, cells) in [(v2(-w, -h), V3::X, wide), (v2(w, -h), V3::Y, high), (v2(w, 0.0), -V3::X, wide), (v2(-w, 0.0), -V3::Y, high)] {
        let inward = V3::Z.cross(along);
        pts.push(start);
        for k in 0..cells {
            let mid = start + along * (g * (k as f64 + 0.5));
            let half = [(0.5 * s.open, 0.0), (0.5 * s.open, s.lip), (s.half, s.lip), (s.half, s.bend), (s.foot, deep)];
            pts.extend(half.iter().map(|(x, d)| mid - along * *x + inward * *d));
            pts.extend(half.iter().rev().map(|(x, d)| mid + along * *x + inward * *d));
        }
    }
    let cell = |i: u32, k: u32| v2(-w + g * (i as f64 + 0.5), -g * (k as f64 + 0.5));
    let mut inner = Vec::new();
    for i in 0..wide {
        for k in 0..high {
            inner.push(Path::circle(cell(i, k), 0.5 * s.hole));
            if s.pocket > 0.0 {
                let (c, r) = (0.5 * (s.half + 0.5 * g), 0.5 * s.pocket);
                for (x, y) in [(-c, -c), (c, -c), (c, c), (-c, c)] {
                    inner.push(Path::polygon(&[(-r, -r), (r, -r), (r, r), (-r, r)].map(|(u, v)| cell(i, k) + v2(x + u, y + v))));
                }
            }
            for (more, along) in [(i + 1 < wide, V3::X), (k + 1 < high, -V3::Y)] {
                if more {
                    let (mid, side) = (cell(i, k) + along * (0.5 * g), V3::Z.cross(along));
                    let corners = [(-deep, -s.foot), (-s.bend, -s.half), (s.bend, -s.half), (deep, -s.foot), (deep, s.foot), (s.bend, s.half), (-s.bend, s.half), (-deep, s.foot)];
                    inner.push(Path::polygon(&corners.map(|(x, y)| mid + along * x + side * y)));
                }
            }
        }
    }
    (Path::polygon(&pts), inner)
}

/// From the middle of the holes of the small switch to the top of its roller when it switches.
pub const SWITCH_TOP: f64 = 14.5;
/// Roller beside the middle of the switch.
pub const SWITCH_ROLLER: f64 = 6.0;
pub const SWITCH_WIDTH: f64 = 6.4;
pub const SWITCH_HOLES: f64 = 9.5;

/// Small switch: X along the body, Y up, Z across it; the origin is in the middle between the holes.
pub fn switch_body(tol: f64) -> Made {
    let mut b = Body::new(V3::Z, Path::polygon(&[v2(-9.9, -2.9), v2(9.9, -2.9), v2(9.9, 7.3), v2(-9.9, 7.3)]), vec![], [0.0, SWITCH_WIDTH], tol)?;
    for x in [-0.5, 0.5] {
        b.drill(v2(x * SWITCH_HOLES, 0.0), V3::Z, &[(round(1.2), 0.0)], true)?;
    }
    let mut s = b.solid;
    for x in [-7.5, 0.0, 7.5] {
        s = with_boss(s, &Frame::new(v3(x, -2.9, 0.5 * SWITCH_WIDTH), -V3::Y, V3::X), &[(Path::rounded(0.6, 3.2, 0.0), 3.9)], tol)?;
    }
    finished(s)
}

/// Lever and roller of the switch in the same frame.
pub fn switch_lever(tol: f64) -> Made {
    let (c, r) = (v2(SWITCH_ROLLER, SWITCH_TOP - 2.4), 2.4);
    let at = |deg: f64| c + V3::X.rot_z(deg.to_radians()) * r;
    let path = Path(vec![
        Seg::Line { a: v2(-8.0, 7.5), b: at(235.0) },
        Seg::Arc { c, r, from: 235f64.to_radians(), to: 560f64.to_radians() },
        Seg::Line { a: at(200.0), b: v2(-8.0, 8.4) },
        Seg::Line { a: v2(-8.0, 8.4), b: v2(-8.0, 7.5) },
    ]);
    plate(&path, &[], [1.2, 5.2], tol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::mesh_solid;
    use crate::params::*;

    /// The nuts weigh what the maker says; the model has a plain hole instead of the thread and is a little lighter.
    #[test]
    fn trapezoidal_screws_match_their_catalog() {
        use ScrewModel::*;
        for (m, kg, root) in [(Tr10x2, 0.164, 7.5), (Tr12x3, 0.266, 8.5), (Tr14x3, 0.258, 10.5), (Tr16x4, 0.244, 11.5), (Tr20x4, 0.346, 15.5), (Tr24x5, 0.304, 18.5)] {
            let s = screw(m);
            let share = 8.8e-6 * volume(screw_nut(&s, 0.02)) / kg;
            assert!((0.88..1.0).contains(&share), "{m:?} {share}");
            assert_eq!(s.root, root);
            assert!(!s.turned() || (s.journal < s.root && s.stub < s.journal), "{m:?}");
        }
        for m in ScrewModel::ALL.iter().map(|m| screw(*m)).filter(|s| !s.ball) {
            // a square thread of 2 mm on 20 mm is hardly inclined at all
            let least = if m.kind == ThreadKind::Square { 0.13 } else { 0.2 };
            assert!(m.name.ends_with(&format!("×{}", m.lead)) && m.efficiency > least && m.efficiency < 0.7, "{} {}", m.name, m.efficiency);
        }
    }

    fn volume(s: Made) -> f64 {
        let m = mesh_solid(&mut s.unwrap()).unwrap();
        assert_eq!(m.open_edges(), 0);
        assert!(m.volume() > 0.0);
        m.volume()
    }

    /// The sizes of the units and of the shaft ends come from different tables of the maker and have to agree.
    #[test]
    fn support_units_fit_their_shaft_ends() {
        for m in ScrewModel::ALL {
            let s = screw(*m);
            let Some((a, b)) = units(*m) else {
                assert!(s.d < 11.0, "{m:?}");
                continue;
            };
            // the thread reaches to the end of the nut, but not into the bearings
            let nut = a.flange.length() + a.nut[1];
            assert!(a.journal[1] >= nut && a.journal[1] - nut < 6.0, "{m:?}");
            assert!(a.journal[1] - a.thread.1 < nut - 2.0, "{m:?}");
            assert!(a.stub[0] < a.journal[0] && b.journal[0] < s.d && s.d < b.bearing[0], "{m:?}");
            assert!(s.ball || (a.journal[0] < s.root && b.journal[0] < s.root), "{m:?}");
            // the groove for the ring lies between the bearing and the end
            assert!(b.bearing[1] + b.groove[1] < b.journal[1] && b.ring[0] < b.groove[1] && b.bearing[1] < b.flange.length(), "{m:?}");
            for f in [a.flange, b.flange] {
                assert!(f.head[0] > f.screw.head[0] && f.hole > f.screw.d && f.head[1] < f.thick, "{m:?}");
            }
        }
        for mount in [ShaftMount::Ends, ShaftMount::Supported] {
            for d in shaft_sizes(mount) {
                let b = shaft_block(*d, mount).unwrap();
                assert!(b.inside < b.l || mount == ShaftMount::Supported, "{d}");
            }
        }
        let t8 = screw(ScrewModel::T8x8);
        assert_eq!(t8.length + t8.boss, 15.0);
    }

    /// Everything in the catalog can be built and is closed.
    #[test]
    fn the_whole_catalog() {
        for m in MotorModel::ALL {
            volume(motor_body(&motor(*m), motor(*m).length, 0.02));
        }
        for m in RailModel::ALL {
            volume(rail_carriage(&rail(*m), 0.02));
            volume(rail_body(&rail(*m), 200.0, &[20.0, 20.0 + rail(*m).pitch], 0.02));
        }
        for d in shaft_sizes(ShaftMount::Ends).iter().copied() {
            volume(shaft_block_body(&shaft_block(d, ShaftMount::Ends).unwrap(), d, false, 0.02));
        }
        for d in shaft_sizes(ShaftMount::Supported).iter().copied() {
            volume(shaft_block_body(&shaft_block(d, ShaftMount::Supported).unwrap(), d, true, 0.02));
            volume(support_body(&support(d), d, 300.0, &[75.0, 225.0], 0.02));
        }
        for m in ScrewModel::ALL {
            volume(screw_nut(&screw(*m), 0.02));
            let Some((a, b)) = units(*m) else { continue };
            volume(flange_unit(&a.flange, a.journal[0], None, 0.02));
            volume(flange_unit(&b.flange, b.journal[0], Some([b.bearing[0], b.flange.length() - b.bearing[1]]), 0.02));
        }
        for m in RackModel::ALL {
            let r = rack(*m);
            let (hub, all) = pinions(*m);
            for p in all {
                volume(pinion_body(&r, p.teeth, [p.hub, hub], p.bore, 0.02));
            }
            for (teeth, helix) in [(RackTeeth::Helical, 0.0), (RackTeeth::Herringbone, 0.0), (RackTeeth::Helical, 30.0), (RackTeeth::Herringbone, 8.0)] {
                let d = Drive { rack: *m, rack_teeth: teeth, helix, ..AxisSpec::default().drive };
                let (r, (hub, all)) = (rack_of(&d), pinions_of(&d));
                for p in [all[0], all[all.len() - 1]] {
                    let v = volume(pinion_body(&r, p.teeth, [p.hub, hub], p.bore, 0.02));
                    let disc = PI * (r.radius(p.teeth).powi(2) - 0.25 * p.bore * p.bore) * pinion_teeth(&r)[0] + 0.25 * PI * (p.hub * p.hub - p.bore * p.bore) * hub;
                    assert!((0.93..1.02).contains(&(v / disc)), "{m:?} {teeth:?} {helix}: {}", v / disc);
                }
                // teeth fill half of the pitch; the ones in stock weigh what the catalog says
                let RackBar(_, z, first, pitch, n) = r.bars[0];
                let length = r.pitch() * z as f64;
                // without those that the slanted ends would cut
                let edge = r.slant() + 0.5 * r.bore.max(r.sunk[0]) + 3.0;
                let holes: Vec<f64> = (0..n).map(|i| first + pitch * i as f64).filter(|x| *x > edge && *x < length - edge).collect();
                let share = volume(rack_body(&r, z, &holes, 0.02)) * 7.85e-6 / (1e-3 * length * r.mass);
                // made to order: the weight of the straight one, which has more teeth and other ends
                assert!((share - 1.0).abs() < if r.custom { 0.03 } else { 0.02 }, "{m:?} {teeth:?} {helix}: {share}");
                if !r.custom {
                    assert!((length - 995.24).abs() < 0.01 && (length - first - holes[holes.len() - 1]).abs() < 0.02, "{m:?} {length}");
                }
            }
            // the racks weigh what the catalog says
            let RackBar(_, teeth, first, pitch, n) = r.bars[1];
            let holes: Vec<f64> = (0..n).map(|i| first + pitch * i as f64).collect();
            let length = PI * r.module * teeth as f64;
            assert!((length - first - holes[holes.len() - 1]).abs() < 0.02, "{m:?}");
            let share = volume(rack_body(&r, teeth, &holes, 0.02)) * 7.85e-6 / (1e-3 * length * r.mass);
            assert!((share - 1.0).abs() < 0.02, "{m:?}: {share}");
        }
        for m in BeltModel::ALL {
            let b = belt(*m);
            volume(pulley(&b, b.usual, 5.0, true, 0.02));
            volume(belt_band(&b, [V3::ZERO, v2(90.0, 0.0)], [20.0, 9.0], 0.02));
        }
        for m in [M2, M3, M4, M5, M6, M8, M10] {
            for low in [true, false] {
                assert!(volume(cap_screw(m, low, 20.0, true, 0.02)) < volume(cap_screw(m, low, 20.0, false, 0.02)));
            }
            volume(nut(m.nut[0], m.nut[1], m.tap, 0.02));
        }
        volume(switch_body(0.02));
        volume(switch_lever(0.02));
        for kind in CouplerKind::ALL {
            for c in couplers(*kind) {
                for d in [[0.6 * c.bore, c.bore], [c.bore, 0.6 * c.bore], [c.bore, c.bore]] {
                    match kind {
                        CouplerKind::Rigid | CouplerKind::Beam => drop(volume(coupler_body([c.d, c.l], d, *kind == CouplerKind::Beam, 0.02))),
                        CouplerKind::Jaw => {
                            volume(coupler_hub(c.d, 0.5 * (c.l - c.gap), d[0], [c.bore, c.gap - 1.0], 0.02));
                            volume(coupler_spider(c.d, c.bore, c.gap - 2.0 * c.s, 0.02));
                        }
                        CouplerKind::Disc => {
                            volume(coupler_hub(c.d, 0.5 * (c.l - c.gap), d[0], [c.bore, 0.0], 0.02));
                            volume(coupler_disc(c.d, c.gap, 0.02));
                        }
                    }
                }
            }
        }
    }

    /// The drawn profiles weigh about what the catalogs say.
    #[test]
    fn profiles_weigh_what_they_should() {
        for series in Series::ALL {
            let (path, inner) = profile_path(*series, 1, 1);
            let kg = volume(plate(&path, &inner, [0.0, 1000.0], 0.02)) * 2.7e-6;
            let share = kg / crate::catalog::catalog_section(*series, 1, 1).unwrap().mass;
            assert!((0.85..1.25).contains(&share), "{series:?}: {share}");
        }
    }

    /// Compared with the area from a calculation of its own, the tooth thickness summed up over the radius.
    #[test]
    fn gears_have_their_size() {
        for (m, z, exact) in [(1.0, 17, 0.9601), (1.0, 44, 0.9885), (1.5, 60, 0.9930), (2.0, 120, 0.9970)] {
            let r = 0.5 * m * z as f64;
            let ratio = volume(plate(&gear_path(m, z), &[], [0.0, 10.0], 0.01)) / (PI * r * r * 10.0);
            assert!((ratio - exact).abs() < 0.002, "{m} {z}: {ratio}");
        }
    }

    #[test]
    fn belts_have_the_length_of_the_formula() {
        let equal = belt_length(100.0, [10.0, 10.0]);
        assert!((equal - 200.0 - 20.0 * PI).abs() < 1e-9);
        // approximation from textbooks
        let (c, r, s) = (80.0, 30.0, 10.0);
        let usual = 2.0 * c + PI * (r + s) + (r - s) * (r - s) / c;
        assert!((belt_length(c, [r, s]) - usual).abs() < 0.05);
        assert!((belt_length(c, [s, r]) - belt_length(c, [r, s])).abs() < 1e-9);
    }
}
