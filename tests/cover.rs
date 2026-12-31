//! Covers on the two ends of an axis, including their entries in the parts list.

use cnc_gen::asm::{Item, Motion, Source};
use cnc_gen::clash::clashes;
use cnc_gen::geom::V3;
use cnc_gen::layout::Dims;
use cnc_gen::machine::{Machine, Spec};
use cnc_gen::model::Model;
use cnc_gen::params::{AxisSpec, Cover, CoverKind, CoverSides, Example, MotorMount, Side, StopKind, TravelMode, limits};

fn is_cover(name: &str) -> bool {
    name.contains("護罩") || name.contains("風琴罩")
}

fn check_cover_orders(m: &Model, expected: usize) {
    let covers: Vec<_> = m.rows().into_iter().filter(|r| is_cover(&r.name) && r.source == Source::Bought).collect();
    assert_eq!(covers.iter().map(|r| r.count).sum::<usize>(), expected, "{covers:?}");
    assert!(covers.iter().all(|r| r.file.is_empty()));
    let mass = m.layout.items.iter().filter(|i| matches!(i.motion, Motion::Section(_) | Motion::Bellows(_))).map(|i| m.layout.parts[i.part].mass()).sum::<f64>();
    assert!((mass - covers.iter().map(|r| r.mass).sum::<f64>()).abs() < 1e-8);
}

fn check_pair(s: &AxisSpec) {
    let m = Model::build(s, 0.1).unwrap_or_else(|e| panic!("{:?} {:?}: {e}", s.cover.kind, s.motor.side));
    let d = m.layout.dims.cover.as_ref().expect("missing cover dimensions");
    assert!([d.closed, d.open, d.width, d.height].iter().all(|v| v.is_finite() && *v > 0.0));
    assert!(d.open - d.closed >= s.travel - 1e-6);
    check_cover_extremes(&m);
    check_cover_orders(&m, 2);
    for p in &m.layout.parts {
        assert_eq!(p.mesh.open_edges(), 0, "{} {}", p.name, p.spec);
        assert!(p.mesh.volume() > 0.0, "{} {}", p.name, p.spec);
    }
    assert!(m.clashes().is_empty(), "{:?} {:?}: {:?}", s.cover.kind, s.motor.side, m.clashes());
}

fn check_cover_extremes(m: &Model) {
    let (s, l) = (&m.spec, &m.layout);
    let d = &l.dims;
    let c = d.cover.unwrap();
    let half = 0.5 * d.carriage[0];
    let motor_dir = if s.motor.side == Side::Right { 1.0 } else { -1.0 };
    let over = m.half() + s.overrun();
    let crash = m.half() + s.crash();
    assert_eq!(c.count, c.counts[0].max(c.counts[1]));
    assert_eq!(c.closed, c.closed_lengths[0].max(c.closed_lengths[1]));
    assert_eq!(c.width, c.widths[0].max(c.widths[1]));
    assert_eq!(c.height, c.heights[0].max(c.heights[1]));
    assert!((c.open - c.openings[0].max(c.openings[1])).abs() < 1e-6);
    for i in 0..2 {
        let kind = s.cover.installed_kind(i);
        assert_eq!(s.cover.steel(i), matches!(kind, CoverKind::UShape | CoverKind::Roof));
        if s.cover.enabled(i) {
            assert_eq!(c.bottoms[i], s.cover.bottom_clearance_at(i));
            for (requested, actual) in [(s.cover.width_at(i), c.widths[i]), (s.cover.height_at(i), c.heights[i])] {
                assert!(requested == 0.0 || (actual - requested).abs() < 1e-6, "end {i}: {actual} instead of {requested}");
            }
        }
        if kind == CoverKind::None {
            assert_eq!(c.counts[i], 0);
            assert_eq!([c.closed_lengths[i], c.openings[i], c.extension[i], c.extra[i]], [0.0; 4]);
            assert_eq!([c.widths[i], c.heights[i], c.bottoms[i]], [0.0; 3]);
        } else if kind == CoverKind::Bellows {
            let (pitch, folds) = (s.cover.pitch_at(i), s.cover.folds_at(i));
            assert!(c.counts[i] >= 2 && c.openings[i] <= c.counts[i] as f64 * pitch + 1e-6);
            if folds == 0 {
                assert_eq!(c.counts[i], ((c.openings[i] / pitch - 1e-10).ceil() as u32).max(2));
            } else {
                assert_eq!(c.counts[i], folds);
            }
        } else if s.cover.sections_at(i) == 0 {
            assert!((2..=12).contains(&c.counts[i]));
        } else {
            assert_eq!(c.counts[i], s.cover.sections_at(i));
        }
    }
    for x in [-crash, -over, -m.half(), 0.0, 0.319 * m.half(), m.half(), over, crash] {
        for side in [-1.0, 1.0] {
            let index = usize::from(side == motor_dir);
            let kind = s.cover.installed_kind(index);
            let end = 0.5 * d.base_length - side * d.travel_center + c.extension[index];
            let mut spans = Vec::new();
            let mut layers = Vec::new();
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for i in &l.items {
                if !matches!(i.motion, Motion::Section(_) | Motion::Bellows(_)) || i.place.x * side <= 0.0 {
                    continue;
                }
                let to = i.mover([x, 0.0, 0.0]);
                if x == 0.0 {
                    assert_eq!(matches!(i.motion, Motion::Bellows(_)), kind == CoverKind::Bellows);
                    let part = &l.parts[i.part];
                    assert!(part.name.contains(kind.label_zh()), "{:?} at end {index}", part.name);
                    let (mut inner, mut outer) = (f64::INFINITY, f64::NEG_INFINITY);
                    for v in &part.solid.vertices {
                        let p = to(*v);
                        lo = [lo[0].min(p.y), lo[1].min(p.z)];
                        hi = [hi[0].max(p.y), hi[1].max(p.z)];
                        // The positive-Y skirt has two faces. Exclude the ridge at Y = 0.
                        if p.y > 1e-6 {
                            inner = inner.min(p.y);
                            outer = outer.max(p.y);
                        }
                    }
                    if s.cover.steel(index) {
                        assert!((outer - inner - s.cover.thickness_at(index)).abs() < 1e-6, "sheet at end {index}: {}", part.spec);
                        let points = part.solid.vertices.iter().map(|v| to(*v));
                        let top = |y: f64| points.clone().filter(|p| (p.y - y).abs() < 1e-6).map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
                        if kind == CoverKind::Roof {
                            assert!((top(0.0) - top(outer) - s.cover.rise_at(index)).abs() < 1e-6, "ridge at end {index}");
                        }
                        layers.push((inner, outer, top(inner), top(outer)));
                    }
                }
                let axial = l.parts[i.part].solid.vertices.iter().map(|v| to(*v).x * side);
                if kind == CoverKind::Bellows && x * side == -crash {
                    // A straight attachment hem at either end, plus one
                    // peak and one valley per fold.
                    let mut rings: Vec<_> = axial.clone().collect();
                    rings.sort_by(f64::total_cmp);
                    rings.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                    assert_eq!(rings.len(), 2 * c.counts[index] as usize + 3);
                    let end = rings.len() - 1;
                    assert!(rings[1] > rings[0] && rings[end] > rings[end - 1]);
                    let hems = [rings[1], rings[end - 1]];
                    rings.remove(end - 1);
                    rings.remove(1);
                    for fold in rings.windows(3).step_by(2) {
                        assert!(fold[2] - fold[0] <= s.cover.pitch_at(index) + 1e-6);
                    }
                    // Measure the positive-Y skirt and the horizontal top at the same X.
                    let corner = |at: f64| {
                        let points = l.parts[i.part].solid.vertices.iter().map(|v| to(*v)).filter(|p| (p.x * side - at).abs() < 1e-6 && p.y > 0.0);
                        let inner = points.clone().map(|p| p.y).fold(f64::INFINITY, f64::min);
                        let outer = points.clone().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
                        let top = |y: f64| points.clone().filter(|p| (p.y - y).abs() < 1e-6).map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
                        let skin = s.cover.skin_at(index);
                        assert!((outer - inner - skin).abs() < 1e-6);
                        assert!((top(outer) - top(inner) - skin).abs() < 1e-6);
                        (outer, top(outer))
                    };
                    let (valley, peak) = (corner(rings[0]), corner(rings[1]));
                    assert_eq!(hems.map(corner), [valley; 2]);
                    let depth = s.cover.resolved_depth(index);
                    assert!((peak.0 - valley.0 - depth).abs() < 1e-6);
                    assert!((peak.1 - valley.1 - depth).abs() < 1e-6);
                }
                spans.push((axial.clone().fold(f64::INFINITY, f64::min), axial.fold(f64::NEG_INFINITY, f64::max)));
            }
            if !s.cover.enabled(index) {
                assert!(spans.is_empty(), "unexpected cover at end {index}");
                continue;
            }
            assert_eq!(spans.len(), if kind == CoverKind::Bellows { 1 } else { c.counts[index] as usize });
            if x == 0.0 {
                assert!((lo[1] - c.bottoms[index]).abs() < 1e-6, "skirt bottom at end {index}");
                assert!((hi[0] - lo[0] - c.widths[index]).abs() < 1e-6);
                assert!((hi[1] - lo[1] - c.heights[index]).abs() < 1e-6);
                if s.cover.steel(index) {
                    layers.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let gap = s.cover.section_clearance_at(index);
                    let (inside, outside, eave, top) = layers[0];
                    // The steepest sheet sets the vertical step. Project its upper
                    // surface back to the inside wall before measuring the gap.
                    let slope = if kind == CoverKind::Roof { s.cover.rise_at(index) / outside } else { 0.0 };
                    let material = top - eave + slope * (outside - inside);
                    for pair in layers.windows(2) {
                        let [(_, outer, low, high), (inner, _, next, _)] = [pair[0], pair[1]];
                        assert!((inner - outer - gap).abs() < 1e-6, "side clearance at end {index}");
                        assert!((next - low - material - gap).abs() < 1e-6, "vertical clearance at end {index}");
                        assert!(next - high >= gap - 1e-6);
                    }
                }
            }
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert!((spans[0].0 - half - x * side).abs() < 1e-6);
            assert!((spans.last().unwrap().1 - end).abs() < 1e-6);
            for pair in spans.windows(2) {
                let overlap = pair[0].1 - pair[1].0;
                assert!(overlap >= s.cover.overlap_at(index) - 1e-6);
                if x * side == -crash {
                    assert!((overlap - s.cover.overlap_at(index)).abs() < 1e-6, "overlap at end {index}: {overlap}");
                }
            }
            let length = end - spans[0].0;
            assert!(c.closed_lengths[index] - 1e-6 <= length && length <= c.openings[index] + 1e-6);
            if x * side == -crash {
                assert!((length - c.openings[index]).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn covers_span_the_gap_even_at_the_mechanical_limits() {
    for kind in [CoverKind::UShape, CoverKind::Roof, CoverKind::Bellows] {
        let mut s = Example::PlateRailScrew.spec();
        s.motor.side = Side::Left;
        s.stops.kind = StopKind::Urethane;
        s.cover = Cover { kind, sections: 6, rise: 28.0, thickness: 2.0, ..Cover::default() };
        let m = Model::build(&s, 0.1).unwrap();
        let l = &m.layout;
        let d = &l.dims;
        assert_eq!(d.cover.unwrap().extension, [0.0; 2]);
        let half = 0.5 * d.carriage[0];
        let over = 0.5 * s.travel + s.overrun();
        assert_eq!(l.items.iter().filter(|i| l.parts[i.part].name == "擋塊延長柱").count(), 4);
        for i in &l.items {
            let p = &l.parts[i.part];
            if p.name == "優力膠擋塊" {
                let near = p.solid.vertices.iter().map(|v| i.place.apply(*v).x.abs()).fold(f64::INFINITY, f64::min);
                assert!((near - half - over).abs() < 1e-6);
            }
        }
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{kind:?} {:?}", m.clashes());
    }
}

#[test]
fn covers_can_be_switched_on_and_off_on_an_old_axis() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"travel":120,"guide":{"kind":"rail"}}"#).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!(s.cover, Cover::default());
    assert!(!s.cover.economy);
    assert_eq!(s.cover.sides, CoverSides::Both);
    assert_eq!((s.cover.closed_tail, s.cover.closed_motor), (None, None));
    assert_eq!((s.cover.extension_tail, s.cover.extension_motor), (None, None));
    assert_eq!(s.cover.kind, CoverKind::None);
    assert_eq!(s.cover.kind.label_zh(), "無護罩");
    assert_eq!((s.cover.sections, s.cover.thickness, s.cover.overlap, s.cover.rise, s.cover.pitch), (0, 1.0, 15.0, 8.0, 20.0));
    let original = Model::build(&s, 0.1).unwrap();
    assert!(original.layout.dims.cover.is_none());
    assert!(!original.rows().iter().any(|r| is_cover(&r.name)));
    for (kind, label) in [(CoverKind::UShape, "ㄇ型"), (CoverKind::Roof, "山形"), (CoverKind::Bellows, "風琴罩")] {
        s.cover.kind = kind;
        assert_eq!(kind.label_zh(), label);
        check_pair(&s);
    }
    s.cover.kind = CoverKind::None;
    let off = Model::build(&s, 0.1).unwrap();
    assert!(off.layout.dims.cover.is_none());
    assert_eq!(off.layout.dims.base_length, original.layout.dims.base_length);
    assert_eq!(off.layout.items.len(), original.layout.items.len());
    assert!(!off.rows().iter().any(|r| is_cover(&r.name)));
}

#[test]
fn covers_fit_split_guides_supported_shafts_and_belts() {
    for (example, side, kind) in [
        (Example::PlateSplitScrew, Side::Left, CoverKind::Roof),
        (Example::PlateSbrScrew, Side::Right, CoverKind::UShape),
        (Example::ExtrusionRailBelt, Side::Left, CoverKind::Bellows),
    ] {
        let mut s = example.spec();
        (s.travel, s.motor.side) = (150.0, side);
        if example == Example::PlateSbrScrew {
            s.motor.mount = MotorMount::OnePiece;
            s.motor.bracket.flange = true;
        }
        s.cover = Cover { kind, sections: 4, thickness: 1.2, overlap: 12.0, rise: 10.0, pitch: 16.0, ..Cover::default() };
        let saved = serde_json::to_string(&s).unwrap();
        assert_eq!(Spec::parse(&saved).unwrap(), Spec::Axis(s.clone()));
        check_pair(&s);
    }
}

#[test]
fn cover_parameter_limits_follow_the_selected_style() {
    for kind in [CoverKind::UShape, CoverKind::Roof] {
        let mut s = AxisSpec::default();
        s.cover.kind = kind;
        for (sections, thickness, overlap) in [(0, 1.0, 15.0), (2, 0.5, 3.0), (12, 2.0, 50.0)] {
            (s.cover.sections, s.cover.thickness, s.cover.overlap) = (sections, thickness, overlap);
            s.check().unwrap();
        }
        for (sections, thickness, overlap) in [(1, 1.0, 15.0), (13, 1.0, 15.0), (4, 0.4, 15.0), (4, 2.1, 15.0), (4, 1.0, 2.9), (4, 1.0, 51.0)] {
            (s.cover.sections, s.cover.thickness, s.cover.overlap) = (sections, thickness, overlap);
            assert!(s.check().is_err(), "{:?}", s.cover);
        }
    }
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::Roof;
    for rise in [1.9, 2.0, 40.0, 40.1] {
        s.cover.rise = rise;
        assert_eq!(s.check().is_ok(), (2.0..=40.0).contains(&rise));
    }
    s.cover = Cover { kind: CoverKind::Bellows, ..Cover::default() };
    for pitch in [7.9, 8.0, 40.0, 40.1] {
        s.cover.pitch = pitch;
        assert_eq!(s.check().is_ok(), (8.0..=40.0).contains(&pitch));
    }
}

fn travel_dims(s: &AxisSpec) -> Dims {
    let spec = Spec::Axis(s.clone());
    let m = Machine::build(&spec, 0.1).unwrap_or_else(|e| panic!("{:?} {} {:?}: {e}", s.travel_mode, s.travel, s.cover));
    let d = &m.axis().unwrap().layout.dims;
    let selected = if s.travel_mode == TravelMode::Mechanical { d.mechanical_travel } else { d.usable_travel };
    assert!((selected - s.travel).abs() < 1e-6);
    assert!((d.base_length - d.carriage[0] - d.mechanical_travel).abs() < 1e-6);
    assert!((d.mechanical_travel - d.usable_travel - 2.0 * s.room() - d.cover_extra).abs() < 1e-6);
    assert!((d.usable_travel - s.usable_travel()).abs() < 1e-6);
    assert!((2.0 * m.reach()[0] - d.usable_travel).abs() < 1e-6);
    assert_eq!(m.spec(), spec);
    if let Some(c) = d.cover {
        let motor_dir = if s.motor.side == Side::Right { 1.0 } else { -1.0 };
        assert!((d.cover_extra - c.extra.iter().sum::<f64>()).abs() < 1e-6);
        assert!((d.travel_center - 0.5 * motor_dir * (c.extra[0] - c.extra[1])).abs() < 1e-6);
        let shared = s.stops.long() * (1.0 - s.stops.most());
        for end in 0..2 {
            if !s.cover.enabled(end) {
                assert_eq!((c.extra[end], c.extension[end], c.openings[end]), (0.0, 0.0, 0.0));
                continue;
            }
            let packed = shared + c.extra[end] + c.extension[end];
            assert!(packed >= c.closed_lengths[end] - 1e-6);
            assert!((c.openings[end] - packed - d.usable_travel - 2.0 * s.crash()).abs() < 1e-6);
            if !s.cover.economy {
                assert!((packed - c.closed_lengths[end]).abs() < 1e-6);
            }
        }
        if !s.cover.economy {
            assert!(d.cover_extra > 0.0);
            assert_eq!(c.extension, [0.0; 2]);
            assert!((c.open - c.closed - d.usable_travel - 2.0 * s.crash()).abs() < 1e-6);
            if s.cover.active_sides() == Some(CoverSides::Both) {
                assert!((c.openings[0] + c.closed_lengths[1] - d.mechanical_travel).abs() < 1e-6);
            }
        }
    } else {
        assert_eq!(d.cover_extra, 0.0);
        assert_eq!(d.travel_center, 0.0);
    }
    d.clone()
}

#[test]
fn usable_travel_preserves_the_stroke_and_extends_the_base() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"travel":300}"#).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!(s.travel_mode, TravelMode::Usable);
    assert_eq!(s.travel_mode.label_zh(), "可用行程");
    assert_eq!(serde_json::to_string(&s.travel_mode).unwrap(), r#""usable""#);
    let plain = travel_dims(&s);
    assert_eq!((plain.base_length, plain.mechanical_travel), (425.0, 320.0));
    for kind in [CoverKind::Roof, CoverKind::UShape, CoverKind::Bellows] {
        s.cover.kind = kind;
        let d = travel_dims(&s);
        assert!((d.base_length - plain.base_length - d.cover_extra).abs() < 1e-6);
        if kind == CoverKind::Bellows {
            let c = d.cover.unwrap();
            assert_eq!(c.count, 18);
            assert!((c.closed - 340.0 / 9.0).abs() < 1e-6);
        } else {
            assert_eq!((d.base_length, d.mechanical_travel, d.cover_extra), (625.0, 520.0, 200.0));
        }
        // Reuse the unrounded result, including fractional bellows dimensions.
        let absolute = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s.clone() };
        let back = travel_dims(&absolute);
        assert!((back.usable_travel - 300.0).abs() < 1e-6);
        assert_eq!(back.cover.unwrap().count, d.cover.unwrap().count);
    }
}

#[test]
fn absolute_travel_preserves_the_base_and_reduces_the_stroke() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"travel":520,"travel_mode":"mechanical"}"#).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!(s.travel_mode, TravelMode::Mechanical);
    assert_eq!(s.travel_mode.label_zh(), "機械行程（絕對）");
    let plain = travel_dims(&s);
    assert_eq!((plain.base_length, plain.usable_travel), (625.0, 500.0));
    for kind in [CoverKind::UShape, CoverKind::Roof, CoverKind::Bellows] {
        s.cover.kind = kind;
        let d = travel_dims(&s);
        assert!((d.base_length - plain.base_length).abs() < 1e-6);
        assert!(d.usable_travel < plain.usable_travel);
        if kind != CoverKind::Bellows {
            assert!((d.usable_travel - 300.0).abs() < 1e-6);
        }
        assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    }
    s.stops.kind = StopKind::Urethane;
    let stopped = travel_dims(&s);
    assert!((stopped.base_length - plain.base_length).abs() < 1e-6);
}

#[test]
fn absolute_travel_is_exact_across_automatic_section_changes() {
    let mut s = AxisSpec { travel_mode: TravelMode::Mechanical, ..AxisSpec::default() };
    // An additional section or fold must not create a backwards jump or a gap in travel.
    // 18 open folds of 20 mm and a 38 mm pack give a 398 mm total gap.
    for (kind, transition) in [(CoverKind::Roof, 520.0), (CoverKind::Bellows, 398.0)] {
        s.cover.kind = kind;
        let [before, at, after] = [-0.1, 0.0, 0.1].map(|delta| {
            s.travel = transition + delta;
            travel_dims(&s)
        });
        assert!(before.usable_travel < at.usable_travel && at.usable_travel < after.usable_travel, "{kind:?}");
        assert!(before.cover.unwrap().count < after.cover.unwrap().count, "{kind:?}");
        let usable = AxisSpec { travel_mode: TravelMode::Usable, travel: after.usable_travel, ..s.clone() };
        assert!((travel_dims(&usable).mechanical_travel - after.mechanical_travel).abs() < 1e-6);
    }
}

#[test]
fn absolute_travel_checks_space_and_uses_its_own_input_range() {
    assert_eq!(limits::TRAVEL, 20.0..=3000.0);
    assert_eq!(limits::MECHANICAL_TRAVEL, 20.0..=10000.0);
    let mut s = AxisSpec { travel: 40.0, travel_mode: TravelMode::Mechanical, ..AxisSpec::default() };
    // Keep the switch brackets out of the minimum-travel check.
    (s.limits.left.enabled, s.limits.right.enabled) = (false, false);
    assert!((travel_dims(&s).usable_travel - 20.0).abs() < 1e-6);
    for kind in [CoverKind::UShape, CoverKind::Roof, CoverKind::Bellows] {
        s.cover.kind = kind;
        assert!(Model::build(&s, 0.1).is_err_and(|e| e.contains("機械行程")), "no room to pack {kind:?}");
    }
    s.cover = Cover { kind: CoverKind::Roof, sections: 2, ..Cover::default() };
    // Two sections at maximum usable travel need more than 3000 mm between the end plates.
    s.travel = 9094.0;
    s.check().unwrap();
    assert!((s.usable_travel() - 3000.0).abs() < 1e-6);
    for invalid in [19.9, 9094.1, 10000.1] {
        s.travel = invalid;
        assert!(s.check().is_err());
    }
    s.travel_mode = TravelMode::Usable;
    s.travel = 3000.1;
    assert!(s.check().is_err());
}

#[test]
fn one_supplied_closed_length_applies_at_each_end_and_can_be_reset() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"travel":300,"cover":{"kind":"roof","sections":0}}"#).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!(s.cover.closed, 0.0);
    let automatic = travel_dims(&s).cover.unwrap();
    assert_eq!(automatic.closed, 100.0);
    s.cover.closed = 60.0;
    for kind in [CoverKind::Roof, CoverKind::UShape, CoverKind::Bellows] {
        s.cover.kind = kind;
        let d = travel_dims(&s);
        let c = d.cover.unwrap();
        assert_eq!((c.closed, c.open), (60.0, 380.0));
        assert_eq!((d.cover_extra, d.mechanical_travel, d.base_length), (120.0, 440.0, 545.0));
        if kind != CoverKind::Bellows {
            assert!(c.count > automatic.count && c.count <= 12);
        }
        assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    }
    s.cover.kind = CoverKind::None;
    let bare = travel_dims(&s);
    assert!(bare.cover.is_none() && bare.base_length == 425.0);
    assert_eq!(s.cover.closed, 60.0);
    s.cover.kind = CoverKind::Roof;
    s.cover.closed = 0.0;
    let reset = travel_dims(&s).cover.unwrap();
    assert_eq!((reset.closed, reset.count), (automatic.closed, automatic.count));
}

#[test]
fn supplied_bellows_length_sets_the_stroke_and_the_actual_packed_extent() {
    let mut s = AxisSpec {
        travel_mode: TravelMode::Mechanical,
        travel: 520.0,
        cover: Cover { kind: CoverKind::Bellows, closed: 60.0, ..Cover::default() },
        ..AxisSpec::default()
    };
    // The second supplier's stack is shorter than the estimate from the default pitch.
    for (closed, usable) in [(60.0, 380.0), (25.5, 449.0)] {
        s.cover.closed = closed;
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        let c = d.cover.unwrap();
        assert_eq!((d.base_length, c.closed), (625.0, closed));
        assert!((2.0 * m.half() - usable).abs() < 1e-6);
        assert!((c.open - (520.0 - closed)).abs() < 1e-6);
        assert_eq!(c.count, (c.open / s.cover.pitch - 1e-9).ceil() as u32);
        let covers: Vec<_> = m.layout.items.iter().filter(|i| matches!(i.motion, Motion::Bellows(_))).collect();
        assert_eq!(covers.len(), 2);
        for i in covers {
            let x = i.place.x.signum() * (m.half() + s.crash());
            let to = i.mover([x, 0.0, 0.0]);
            let axial = m.layout.parts[i.part].solid.vertices.iter().map(|v| to(*v).x);
            let packed = axial.clone().fold(f64::NEG_INFINITY, f64::max) - axial.fold(f64::INFINITY, f64::min);
            assert!((packed - closed).abs() < 1e-6);
        }
        assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    }
    s.cover.closed = 60.0;
    s.stops.kind = StopKind::Urethane;
    let d = travel_dims(&s);
    let shared = s.stops.long() * (1.0 - s.stops.most());
    assert!((d.cover_extra - 2.0 * (60.0 - shared)).abs() < 1e-6);
    s.cover.closed = shared + 8.0;
    assert!(Model::build(&s, 0.1).is_err(), "not enough room for the stop extensions");
}

#[test]
fn supplied_closed_length_must_fit_the_selected_cover() {
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::Bellows;
    for closed in [-1.0, 0.0, 0.9, 1.0, 3400.0, 3400.1] {
        s.cover.closed = closed;
        assert_eq!(s.check().is_ok(), closed == 0.0 || limits::COVER_CLOSED.contains(&closed), "{closed}");
    }
    for kind in [CoverKind::UShape, CoverKind::Roof] {
        // At 320 mm of movement with 15 mm overlap, 11 sheets need 58 mm and 12 need just over 56 mm.
        s.cover = Cover { kind, closed: 57.0, ..Cover::default() };
        assert_eq!(travel_dims(&s).cover.unwrap().count, 12);
        s.cover.sections = 11;
        assert!(Model::build(&s, 0.1).is_err(), "a fixed count must not be silently increased");
        s.cover.sections = 0;
        s.cover.closed = 56.0;
        assert!(Model::build(&s, 0.1).is_err(), "even 12 sheets do not fit");
    }
}

#[test]
fn fixed_travel_checks_the_actual_sheet_count_including_close_boundaries() {
    let mut s = AxisSpec {
        travel_mode: TravelMode::Mechanical,
        travel: 441.0,
        cover: Cover { kind: CoverKind::Roof, closed: 56.76923076, ..Cover::default() },
        ..AxisSpec::default()
    };
    assert!(s.check().unwrap_err().contains("56.77"));
    s.cover.closed = 56.77;
    assert_eq!(travel_dims(&s).cover.unwrap().count, 12);
    s.travel = 80.0;
    s.cover.closed = 20.0;
    assert!(s.check().unwrap_err().contains("加長機械行程"));
}

#[test]
fn largest_automatic_and_manual_stacks_allow_switching_travel_modes() {
    let mut s = AxisSpec { travel: *limits::TRAVEL.end(), margin: *limits::MARGIN.end(), ..AxisSpec::default() };
    s.cover = Cover { kind: CoverKind::Roof, sections: 2, overlap: *limits::COVER_OVERLAP.end(), ..Cover::default() };
    let automatic = s.mechanical_for(s.travel);
    let closed = (automatic - s.travel) * 0.5 - s.crash();
    assert_eq!(closed, 3252.0);
    for value in [closed, *limits::COVER_CLOSED.end()] {
        s.cover.closed = value;
        s.check().unwrap();
        let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: s.mechanical_for(s.travel), ..s.clone() };
        fixed.check().unwrap();
        assert_eq!(fixed.usable_travel(), s.travel);
    }
}

#[test]
fn economy_covers_keep_the_uncovered_base_and_stroke() {
    for (mode, travel, closed, stops, side) in [
        (TravelMode::Usable, 300.0, 60.0, StopKind::None, Side::Right),
        (TravelMode::Mechanical, 520.0, 0.0, StopKind::Urethane, Side::Left),
    ] {
        let mut s = AxisSpec { travel_mode: mode, travel, ..AxisSpec::default() };
        (s.stops.kind, s.motor.side) = (stops, side);
        let bare = travel_dims(&s);
        let shared = s.stops.long() * (1.0 - s.stops.most());
        for kind in [CoverKind::UShape, CoverKind::Roof, CoverKind::Bellows] {
            s.cover = Cover { kind, economy: true, closed, ..Cover::default() };
            let m = Model::build(&s, 0.1).unwrap_or_else(|e| panic!("{mode:?} {kind:?}: {e}"));
            let l = &m.layout;
            let d = &l.dims;
            let c = d.cover.unwrap();
            assert_eq!(d.cover_extra, 0.0);
            assert_eq!(d.base_length, bare.base_length);
            assert_eq!(d.mechanical_travel, bare.mechanical_travel);
            assert_eq!(d.usable_travel, bare.usable_travel);
            assert_eq!(s.mechanical_for(bare.usable_travel), bare.mechanical_travel);
            assert_eq!(m.reach()[0], 0.5 * bare.usable_travel);
            assert_eq!(d.travel_center, 0.0);
            assert_eq!(c.extra, [0.0; 2]);
            assert_eq!(c.openings, [c.open; 2]);
            assert!(c.extension.iter().all(|v| (v - (c.closed - shared).max(0.0)).abs() < 1e-6));
            assert!((c.open + c.closed - d.mechanical_travel - c.extension.iter().sum::<f64>()).abs() < 1e-6);
            assert!(!l.parts.iter().any(|p| p.name == "擋塊延長柱"));
            if stops == StopKind::Urethane {
                assert_eq!(l.items.iter().filter(|i| l.parts[i.part].name == "優力膠擋塊").count(), 4);
            }
            if closed == 60.0 {
                assert_eq!(c.extension, [60.0; 2]);
                for side in [-1.0, 1.0] {
                    let brackets: Vec<_> = l.items.iter().filter(|i| i.place.x * side > 0.0 && l.parts[i.part].name.contains("護罩延伸支架")).collect();
                    assert!(!brackets.is_empty(), "missing bracket for {kind:?} at {side}");
                    for i in brackets {
                        assert_eq!(i.motion, Motion::Fixed);
                        let mesh = &l.parts[i.part].mesh;
                        assert!(mesh.open_edges() == 0 && mesh.volume() > 0.0);
                    }
                }
            }
            check_cover_extremes(&m);
            assert!(m.clashes().is_empty(), "{mode:?} {kind:?}: {:?}", m.clashes());
            assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
        }
    }
}

#[test]
fn economy_can_be_toggled_on_an_existing_cover_or_disabled_with_it() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"travel_mode":"mechanical","travel":520,"cover":{"kind":"bellows","closed":60}}"#).unwrap() else {
        panic!("expected an axis");
    };
    assert!(!s.cover.economy);
    let original = travel_dims(&s);
    assert_eq!(original.cover.unwrap().extension, [0.0; 2]);
    assert_eq!(original.usable_travel, 380.0);
    s.cover.economy = true;
    let m = Model::build(&s, 0.1).unwrap();
    let d = &m.layout.dims;
    assert_eq!((d.base_length, d.mechanical_travel, d.usable_travel, d.cover_extra), (625.0, 520.0, 500.0, 0.0));
    let c = d.cover.unwrap();
    assert_eq!((c.closed, c.open, c.extension), (60.0, 580.0, [60.0; 2]));
    check_cover_extremes(&m);
    s.cover.kind = CoverKind::None;
    let off = Model::build(&s, 0.1).unwrap();
    assert!(off.layout.dims.cover.is_none());
    assert_eq!(off.layout.dims.usable_travel, 500.0);
    assert!(!off.rows().iter().any(|r| is_cover(&r.name)));
    assert!(off.spec.cover.economy && off.spec.cover.closed == 60.0);
    s.cover.kind = CoverKind::Bellows;
    s.cover.economy = false;
    assert_eq!(travel_dims(&s).usable_travel, original.usable_travel);
}

#[test]
fn economy_does_not_require_stop_extension_space() {
    let mut s = AxisSpec::default();
    s.stops.kind = StopKind::Urethane;
    let bare = travel_dims(&s);
    let shared = s.stops.long() * (1.0 - s.stops.most());
    for closed in [shared + 8.0, shared - 1.0] {
        s.cover = Cover { kind: CoverKind::Bellows, economy: true, closed, ..Cover::default() };
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        assert_eq!(d.cover.unwrap().extension, [(closed - shared).max(0.0); 2]);
        assert_eq!(d.base_length, bare.base_length);
        assert!(!m.layout.parts.iter().any(|p| p.name == "擋塊延長柱"));
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    }
}

#[test]
fn short_extensions_fit_thin_plates_and_ignore_roundoff_at_contact() {
    let mut s = Example::ExtrusionRailBelt.spec();
    s.cover = Cover { kind: CoverKind::Bellows, economy: true, closed: 6.0, ..Cover::default() };
    let m = Model::build(&s, 0.1).unwrap();
    assert_eq!(m.layout.dims.end_thickness, 12.0);
    assert_eq!(m.layout.dims.cover.unwrap().extension, [6.0; 2]);
    assert_eq!(m.rows().iter().filter(|r| r.name == "護罩延伸支架" && r.source == Source::Made).map(|r| r.count).sum::<usize>(), 4);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    let mut s = AxisSpec::default();
    s.stops.kind = StopKind::Urethane;
    s.stops.length = 11.2;
    s.cover = Cover { kind: CoverKind::Bellows, economy: true, closed: 8.4, ..Cover::default() };
    let m = Model::build(&s, 0.1).unwrap();
    assert_eq!(m.layout.dims.cover.unwrap().extension, [0.0; 2]);
    assert!(!m.rows().iter().any(|r| r.name == "護罩延伸支架"));
}

#[test]
fn economy_brackets_clear_an_offset_motor_on_both_ends() {
    let mut s = Example::HeavyBallScrew.spec();
    s.cover.economy = true;
    for (kind, side) in [(CoverKind::Bellows, Side::Right), (CoverKind::Roof, Side::Left)] {
        (s.cover.kind, s.motor.side) = (kind, side);
        let m = Model::build(&s, 0.1).unwrap();
        assert!(m.layout.notes.iter().any(|note| note.contains("改鎖在端板頂面")));
        assert_eq!(m.layout.items.iter().filter(|i| m.layout.parts[i.part].name == "護罩延伸支架").count(), 4);
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    }
}

#[test]
fn economy_steel_sheets_must_cover_the_full_fixed_stroke() {
    let mut s = AxisSpec {
        travel_mode: TravelMode::Mechanical,
        travel: 440.0,
        cover: Cover { kind: CoverKind::Roof, closed: 60.0, ..Cover::default() },
        ..AxisSpec::default()
    };
    // Normally the two stacks occupy 120 mm of the 440 mm gap. With both stacks
    // outside, 12 sheets must span all 440 mm, requiring 15 + 12 + 440/11 mm.
    s.check().unwrap();
    s.cover.economy = true;
    assert!(s.check().is_err());
    s.cover.closed = 67.0;
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.count, c.extension, c.open), (12, [67.0; 2], 507.0));
    assert_eq!(m.layout.dims.usable_travel, 420.0);
    check_cover_extremes(&m);
}

#[test]
fn manual_extensions_distinguish_zero_from_auto_and_survive_toggling() {
    let raw = r#"{"cover":{"kind":"bellows","closed":60,"economy":true,"extension_tail":0,"extension_motor":null}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!((s.cover.extension_tail, s.cover.extension_motor), (Some(0.0), None));
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    let c = travel_dims(&s).cover.unwrap();
    assert_eq!((c.extension, c.extra), ([0.0, 60.0], [60.0, 0.0]));
    s.cover.economy = false;
    let c = travel_dims(&s).cover.unwrap();
    assert_eq!((c.extension, c.extra), ([0.0; 2], [60.0; 2]));
    s.cover.economy = true;
    s.cover.kind = CoverKind::None;
    assert_eq!(travel_dims(&s).base_length, 425.0);
    s.cover.kind = CoverKind::Bellows;
    assert_eq!(limits::COVER_EXTENSION, 0.0..=3400.0);
    for value in [-0.01, 0.0, 3400.0, 3400.01] {
        for pair in [(Some(value), None), (None, Some(value))] {
            (s.cover.extension_tail, s.cover.extension_motor) = pair;
            assert_eq!(s.check().is_ok(), limits::COVER_EXTENSION.contains(&value), "{pair:?}");
        }
    }
}

#[test]
fn a_short_motor_extension_shifts_the_base_but_keeps_the_carriage_at_zero() {
    let mut s = AxisSpec {
        cover: Cover { kind: CoverKind::Bellows, economy: true, closed: 60.0, extension_motor: Some(20.0), ..Cover::default() },
        ..AxisSpec::default()
    };
    for (side, sign) in [(Side::Right, 1.0), (Side::Left, -1.0)] {
        s.motor.side = side;
        let m = Model::build(&s, 0.1).unwrap();
        let l = &m.layout;
        let d = &l.dims;
        let c = d.cover.unwrap();
        assert_eq!((c.extension, c.extra, c.openings), ([60.0, 20.0], [0.0, 40.0], [380.0; 2]));
        assert_eq!((d.usable_travel, d.mechanical_travel, d.base_length), (300.0, 360.0, 465.0));
        assert_eq!((d.cover_extra, d.travel_center), (40.0, -20.0 * sign));
        let center = |name: &str| {
            let i = l.items.iter().find(|i| l.parts[i.part].name == name).unwrap();
            let xs = l.parts[i.part].solid.vertices.iter().map(|v| i.place.apply(*v).x);
            0.5 * (xs.clone().fold(f64::INFINITY, f64::min) + xs.fold(f64::NEG_INFINITY, f64::max))
        };
        assert!(center("滑台板").abs() < 1e-6);
        assert!((center("底板") + d.travel_center).abs() < 1e-6);
        let plate_center = 0.5 * (d.base_length + d.end_thickness);
        assert!((center("尾端板") + d.travel_center + sign * plate_center).abs() < 1e-6);
        assert!((center("馬達端板") + d.travel_center - sign * plate_center).abs() < 1e-6);
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{side:?}: {:?}", m.clashes());
    }
    let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: 360.0, ..s };
    assert_eq!(travel_dims(&fixed).usable_travel, 300.0);
}

#[test]
fn spare_tail_extension_cannot_recover_space_at_the_motor() {
    let mut s = AxisSpec { travel_mode: TravelMode::Mechanical, travel: 520.0, ..AxisSpec::default() };
    s.cover = Cover { kind: CoverKind::Bellows, economy: true, closed: 60.0, extension_tail: Some(100.0), extension_motor: Some(0.0), ..Cover::default() };
    for (side, sign) in [(Side::Right, 1.0), (Side::Left, -1.0)] {
        s.motor.side = side;
        let m = Model::build(&s, 0.1).unwrap();
        let l = &m.layout;
        let d = &l.dims;
        let c = d.cover.unwrap();
        assert_eq!((c.extension, c.extra), ([100.0, 0.0], [0.0, 60.0]));
        assert_eq!((c.openings, c.open, c.count), ([560.0, 520.0], 560.0, 28));
        assert_eq!(c.counts, [28, 26]);
        assert_eq!((d.cover_extra, d.travel_center), (60.0, -30.0 * sign));
        assert_eq!((d.base_length, d.mechanical_travel, d.usable_travel), (625.0, 520.0, 440.0));
        assert_eq!(m.reach()[0], 220.0);
        let brackets: Vec<_> = l.items.iter().filter(|i| l.parts[i.part].name == "護罩延伸支架").collect();
        assert_eq!(brackets.len(), 2);
        assert!(brackets.iter().all(|i| i.place.x * sign < 0.0 && i.motion == Motion::Fixed));
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{side:?}: {:?}", m.clashes());
    }
    s.cover.extension_tail = Some(0.0);
    let m = Model::build(&s, 0.1).unwrap();
    assert_eq!(m.layout.dims.usable_travel, 380.0);
    assert!(!m.rows().iter().any(|r| r.name == "護罩延伸支架"));
    check_cover_extremes(&m);
    s.travel = 159.9;
    assert!(s.check().is_err(), "two internal stacks leave less than 20 mm of usable travel");
}

#[test]
fn automatic_steel_stacks_allow_unequal_openings_in_both_travel_modes() {
    let mut s = AxisSpec {
        cover: Cover { kind: CoverKind::UShape, economy: true, extension_tail: Some(20.0), extension_motor: Some(145.0), ..Cover::default() },
        ..AxisSpec::default()
    };
    let m = Model::build(&s, 0.1).unwrap();
    let d = &m.layout.dims;
    let c = d.cover.unwrap();
    // At 320 mm of movement, the long bracket holds the motor cover partly open.
    assert!(c.openings[1] > c.openings[0]);
    assert_eq!(c.openings[1], 465.0);
    assert_eq!(c.extra, [c.closed_lengths[0] - 20.0, 0.0]);
    assert_eq!(d.cover_extra, c.extra[0]);
    check_cover_extremes(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s.clone() };
    let inverse = travel_dims(&fixed);
    assert!((inverse.usable_travel - 300.0).abs() < 1e-6);
    assert!((inverse.travel_center - d.travel_center).abs() < 1e-6);
    assert_eq!(inverse.cover.unwrap().count, c.count);
    // A 60 mm stack can span 320 mm, but cannot cover the additional 85 mm.
    s.cover.closed = 60.0;
    assert!(s.check().is_err());
    s.cover.extension_motor = None;
    s.check().unwrap();
}

#[test]
fn stop_posts_and_shims_fill_only_the_remaining_gap_at_each_end() {
    let mut s = AxisSpec { travel: 180.0, ..AxisSpec::default() };
    s.motor.side = Side::Left;
    s.stops.kind = StopKind::Urethane;
    s.cover = Cover { kind: CoverKind::Roof, economy: true, closed: 80.0, extension_tail: Some(20.0), ..Cover::default() };
    let m = Model::build(&s, 0.1).unwrap();
    let l = &m.layout;
    let d = &l.dims;
    let c = d.cover.unwrap();
    // The compressed 15 mm PU stop accounts for 11.25 mm at each end.
    assert_eq!((c.extension, c.extra), ([20.0, 68.75], [48.75, 0.0]));
    assert_eq!((d.cover_extra, d.travel_center), (48.75, -24.375));
    assert_eq!(c.openings, [275.5; 2]);
    let posts: Vec<_> = l.items.iter().filter(|i| l.parts[i.part].name == "擋塊延長柱").collect();
    assert_eq!(posts.len(), 2);
    assert!(posts.iter().all(|i| i.place.x > 0.0));
    let stops: Vec<_> = l.items.iter().filter(|i| l.parts[i.part].name == "優力膠擋塊").collect();
    assert_eq!(stops.len(), 4);
    for i in stops {
        let near = l.parts[i.part].solid.vertices.iter().map(|v| i.place.apply(*v).x.abs()).fold(f64::INFINITY, f64::min);
        assert!((near - 0.5 * d.carriage[0] - m.half() - s.overrun()).abs() < 1e-6);
    }
    check_cover_extremes(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());

    s.cover.extension_motor = Some(60.75);
    let m = Model::build(&s, 0.1).unwrap();
    let l = &m.layout;
    assert_eq!(l.dims.cover.unwrap().extra, [48.75, 8.0]);
    let shims: Vec<_> = l.items.iter().filter(|i| l.parts[i.part].name == "擋塊間隔墊片").collect();
    assert_eq!(shims.len(), 2);
    assert!(shims.iter().all(|i| i.place.x < 0.0));
    assert_eq!(l.items.iter().filter(|i| l.parts[i.part].name == "擋塊延長柱").count(), 2);
    check_cover_extremes(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
}

#[test]
fn missing_or_null_stack_preferences_inherit_the_legacy_value_but_zero_is_auto() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"cover":{"kind":"bellows","closed":60,"closed_motor":null}}"#).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!(s.cover.sides, CoverSides::Both);
    assert_eq!([s.cover.closed_at(0), s.cover.closed_at(1)], [60.0; 2]);
    for (sides, json) in [(CoverSides::Both, "both"), (CoverSides::Tail, "tail"), (CoverSides::Motor, "motor")] {
        assert_eq!(serde_json::to_value(sides).unwrap(), json);
    }
    s.cover.closed_tail = Some(0.0);
    assert_eq!([s.cover.closed_at(0), s.cover.closed_at(1)], [0.0, 60.0]);
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    let d = travel_dims(&s);
    let c = d.cover.unwrap();
    assert!((c.closed_lengths[0] - 340.0 / 9.0).abs() < 1e-6);
    assert_eq!(c.closed_lengths[1], 60.0);
    assert_eq!(c.counts, [18, 19]);
    let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s.clone() };
    assert!((travel_dims(&fixed).usable_travel - 300.0).abs() < 1e-6);

    for value in [-1.0, 0.0, 0.9, 1.0, 3400.0, 3400.1] {
        for pair in [(Some(value), None), (None, Some(value))] {
            (s.cover.closed_tail, s.cover.closed_motor) = pair;
            assert_eq!(s.check().is_ok(), value == 0.0 || limits::COVER_CLOSED.contains(&value), "{pair:?}");
        }
    }
}

#[test]
fn a_single_roof_cover_keeps_the_switch_bracket_clear_of_sbr_foot_screws() {
    let mut s = Example::PlateSbrScrew.spec();
    s.cover = Cover { kind: CoverKind::Roof, sides: CoverSides::Tail, ..Cover::default() };
    for side in [Side::Right, Side::Left] {
        s.motor.side = side;
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        assert_eq!((d.usable_travel, d.mechanical_travel, d.travel_center.abs()), (300.0, 420.0, 50.0));
        assert_eq!(m.layout.items.iter().filter(|i| m.layout.parts[i.part].name == "極限開關座").count(), 2);
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{side:?} {:?}", m.clashes());
    }
}

#[test]
fn single_bellows_and_its_brackets_follow_the_selected_end_after_motor_reversal() {
    let mut s = AxisSpec {
        cover: Cover {
            kind: CoverKind::Bellows,
            economy: true,
            closed_tail: Some(60.0),
            closed_motor: Some(80.0),
            extension_tail: Some(20.0),
            ..Cover::default()
        },
        ..AxisSpec::default()
    };
    for (sides, end, stack, extension) in [(CoverSides::Tail, 0, 60.0, 20.0), (CoverSides::Motor, 1, 80.0, 80.0)] {
        s.cover.sides = sides;
        assert!(s.cover.enabled(end) && !s.cover.enabled(1 - end));
        for (motor, sign) in [(Side::Left, -1.0), (Side::Right, 1.0)] {
            s.motor.side = motor;
            let m = Model::build(&s, 0.1).unwrap();
            let l = &m.layout;
            let d = &l.dims;
            let c = d.cover.unwrap();
            let dir = if end == 0 { -sign } else { sign };
            let deficit = stack - extension;
            assert_eq!((c.closed_lengths[end], c.openings[end]), (stack, 320.0 + stack));
            assert_eq!((c.extension[end], c.extra[end]), (extension, deficit));
            assert_eq!((d.cover_extra, d.travel_center), (deficit, -0.5 * dir * deficit));
            assert_eq!((d.mechanical_travel, d.base_length), (320.0 + deficit, 425.0 + deficit));
            let arms: Vec<_> = l.items.iter().filter(|i| l.parts[i.part].name == "護罩延伸支架").collect();
            assert_eq!(arms.len(), 2);
            assert!(arms.iter().all(|i| i.place.x * dir > 0.0 && i.motion == Motion::Fixed));
            check_cover_orders(&m, 1);
            check_cover_extremes(&m);
            assert!(m.clashes().is_empty(), "{sides:?} {motor:?}: {:?}", m.clashes());
        }
        let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: 320.0 + stack - extension, ..s.clone() };
        assert_eq!(travel_dims(&fixed).usable_travel, 300.0);
    }
}

#[test]
fn inactive_end_preserves_its_stack_and_extension_without_affecting_validation() {
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::Bellows;
    s.cover.sides = CoverSides::Motor;
    s.cover.economy = true;
    s.cover.closed_motor = Some(45.0);
    s.cover.closed_tail = Some(0.5);
    s.cover.extension_tail = Some(3401.0);
    let saved = serde_json::to_string(&s).unwrap();
    assert_eq!(Spec::parse(&saved).unwrap(), Spec::Axis(s.clone()));
    let c = travel_dims(&s).cover.unwrap();
    assert_eq!((c.closed_lengths, c.extension, c.extra), ([0.0, 45.0], [0.0, 45.0], [0.0; 2]));
    s.cover.sides = CoverSides::Both;
    assert!(s.check().is_err());
    s.cover.closed_tail = Some(25.0);
    assert!(s.check().is_err());
    s.cover.extension_tail = Some(0.0);
    let c = travel_dims(&s).cover.unwrap();
    assert_eq!((c.closed_lengths, c.extra), ([25.0, 45.0], [25.0, 0.0]));
}

#[test]
fn independent_steel_stacks_have_their_own_sheet_counts_and_extremes() {
    let check_end_plates = |m: &Model| {
        check_cover_extremes(m);
        // No compressible stops in these cases. Check right up to plate contact.
        let hits = clashes(&m.layout.parts, &m.layout.items, [m.half() + m.spec.crash(), 0.0, 0.0]);
        assert!(hits.is_empty(), "{:?}: {hits:?}", m.spec.cover);
    };
    for (kind, motor) in [(CoverKind::UShape, Side::Right), (CoverKind::Roof, Side::Left)] {
        let mut s = AxisSpec::default();
        s.motor.side = motor;
        s.cover = Cover { kind, closed: 60.0, closed_tail: Some(57.0), closed_motor: Some(0.0), ..Cover::default() };
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        let c = d.cover.unwrap();
        assert_eq!((c.counts, c.closed_lengths, c.openings), ([12, 5], [57.0, 100.0], [377.0, 420.0]));
        assert_eq!((d.cover_extra, d.mechanical_travel, d.base_length), (157.0, 477.0, 582.0));
        check_cover_orders(&m, 2);
        check_end_plates(&m);
        let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: 477.0, ..s.clone() };
        assert!((travel_dims(&fixed).usable_travel - 300.0).abs() < 1e-6);
        s.cover.sections = 5;
        assert!(s.check().is_err(), "five sheets cannot fit the tail stack");
        s.cover.sides = CoverSides::Motor;
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        assert_eq!(d.cover.unwrap().counts, [0, 5]);
        assert_eq!((d.cover_extra, d.mechanical_travel), (100.0, 420.0));
        check_cover_orders(&m, 1);
        check_end_plates(&m);
    }
}

#[test]
fn roof_and_bellows_without_a_shared_kind_follow_the_motor_and_round_trip_travel() {
    let raw = r#"{"cover":{"kind_tail":"roof","kind_motor":"bellows"}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!(s.cover.kind, CoverKind::None);
    assert_eq!(s.cover.active_sides(), Some(CoverSides::Both));
    assert!(s.cover.mixed() && s.cover.has(CoverKind::Roof) && s.cover.has(CoverKind::Bellows));
    assert!(!s.cover.has(CoverKind::UShape));
    let folds = 340.0 / 9.0;
    for (motor, sign) in [(Side::Right, 1.0), (Side::Left, -1.0)] {
        s.motor.side = motor;
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        let c = d.cover.unwrap();
        assert_eq!(c.counts, [5, 18]);
        assert_eq!((c.closed_lengths[0], c.openings[0]), (100.0, 420.0));
        assert!((c.closed_lengths[1] - folds).abs() < 1e-6);
        assert!((c.openings[1] - 320.0 - folds).abs() < 1e-6);
        assert!((d.mechanical_travel - 420.0 - folds).abs() < 1e-6);
        assert!((d.travel_center - sign * 0.5 * (100.0 - folds)).abs() < 1e-6);
        assert!(c.heights[0] > c.heights[1]);
        check_cover_orders(&m, 2);
        for kind in [CoverKind::Roof, CoverKind::Bellows] {
            assert_eq!(m.rows().iter().filter(|r| r.source == Source::Bought && r.name.contains(kind.label_zh())).map(|r| r.count).sum::<usize>(), 1);
        }
        check_cover_extremes(&m);
        let hits = clashes(&m.layout.parts, &m.layout.items, [m.half() + s.crash(), 0.0, 0.0]);
        assert!(hits.is_empty(), "{motor:?}: {hits:?}");
        let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s.clone() };
        let back = travel_dims(&fixed);
        assert!((back.usable_travel - 300.0).abs() < 1e-6);
        assert!((back.travel_center - d.travel_center).abs() < 1e-6);
        assert_eq!(back.cover.unwrap().counts, c.counts);
    }
}

#[test]
fn explicit_none_and_hidden_types_are_inactive_while_null_restores_the_shared_type() {
    let raw = r#"{"cover":{"kind":"bellows","kind_tail":"u_shape","kind_motor":"none"}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!([s.cover.kind_at(0), s.cover.kind_at(1)], [CoverKind::UShape, CoverKind::None]);
    assert_eq!(s.cover.active_sides(), Some(CoverSides::Tail));
    assert!(!s.cover.mixed() && !s.cover.has(CoverKind::Bellows));
    (s.cover.pitch, s.cover.rise) = (7.0, 1.0);
    let m = Model::build(&s, 0.1).unwrap();
    check_cover_orders(&m, 1);
    check_cover_extremes(&m);
    assert_eq!(travel_dims(&s).cover_extra, 100.0);
    s.cover.kind_motor = None;
    assert!(s.cover.mixed() && s.check().is_err(), "the inherited bellows now needs a valid pitch");
    s.cover.pitch = 20.0;
    s.check().unwrap();
    s.cover.kind_tail = Some(CoverKind::Roof);
    assert!(s.check().is_err(), "the roof needs a valid rise");
    s.cover.sides = CoverSides::Motor;
    (s.cover.sections, s.cover.thickness, s.cover.overlap) = (1, 0.1, 1.0);
    assert_eq!((s.cover.kind_at(0), s.cover.installed_kind(0)), (CoverKind::Roof, CoverKind::None));
    assert_eq!(s.cover.active_sides(), Some(CoverSides::Motor));
    assert!(!s.cover.mixed() && !s.cover.has(CoverKind::Roof));
    let m = Model::build(&s, 0.1).unwrap();
    check_cover_orders(&m, 1);
    check_cover_extremes(&m);
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    s.cover.kind_motor = Some(CoverKind::None);
    assert_eq!(s.cover.active_sides(), None);
    assert!(travel_dims(&s).cover.is_none());
    s.cover.sides = CoverSides::Both;
    s.cover.kind_tail = Some(CoverKind::None);
    assert!(travel_dims(&s).cover.is_none());
    let inherited: Cover = serde_json::from_str(r#"{"kind":"bellows","kind_tail":null}"#).unwrap();
    assert_eq!([inherited.kind_at(0), inherited.kind_at(1)], [CoverKind::Bellows; 2]);
    assert!(!inherited.mixed());
}

#[test]
fn mixed_economy_brackets_clear_the_offset_drive_and_flanged_motor_mount() {
    for (example, motor) in [(Example::HeavyBallScrew, Side::Left), (Example::PlateSplitScrew, Side::Right)] {
        let mut s = example.spec();
        s.motor.side = motor;
        if example == Example::PlateSplitScrew {
            s.motor.mount = MotorMount::OnePiece;
            s.motor.bracket.flange = true;
        }
        s.cover = Cover {
            kind_tail: Some(CoverKind::Bellows),
            kind_motor: Some(CoverKind::Roof),
            economy: true,
            closed_tail: Some(25.0),
            closed_motor: Some(95.0),
            extension_tail: Some(20.0),
            ..Cover::default()
        };
        let m = Model::build(&s, 0.1).unwrap_or_else(|e| panic!("{example:?}: {e}"));
        let l = &m.layout;
        let d = &l.dims;
        let c = d.cover.unwrap();
        assert_eq!((c.closed_lengths, c.extension, c.extra), ([25.0, 95.0], [20.0, 95.0], [5.0, 0.0]));
        assert_eq!((d.usable_travel, d.mechanical_travel), (s.travel, s.travel + 25.0));
        assert_eq!(l.items.iter().filter(|i| l.parts[i.part].name == "護罩延伸支架").count(), 4);
        if example == Example::HeavyBallScrew {
            assert!(l.notes.iter().any(|note| note.contains("改鎖在端板頂面")));
        }
        check_cover_orders(&m, 2);
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{example:?}: {:?}", m.clashes());
        let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s };
        assert_eq!(travel_dims(&fixed).usable_travel, d.usable_travel);
    }
}

#[test]
fn steel_end_settings_inherit_legacy_values_and_allow_zero_for_auto_sections() {
    let raw = r#"{"cover":{"kind":"roof","sections":6,"thickness":1.25,"overlap":12,
                         "sections_tail":null,"thickness_motor":null,"overlap_tail":null}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    for i in 0..2 {
        assert_eq!((s.cover.sections_at(i), s.cover.thickness_at(i), s.cover.overlap_at(i)), (6, 1.25, 12.0));
    }
    let legacy = travel_dims(&s).cover.unwrap();
    assert_eq!((legacy.counts, legacy.closed_lengths), ([6; 2], [82.0; 2]));
    s.cover.kind_motor = Some(CoverKind::UShape);
    (s.cover.sections_tail, s.cover.sections_motor) = (Some(0), Some(9));
    (s.cover.thickness_tail, s.cover.thickness_motor) = (Some(0.7), Some(1.9));
    (s.cover.overlap_tail, s.cover.overlap_motor) = (Some(9.0), Some(24.0));
    assert_eq!((s.cover.sections_at(0), s.cover.thickness_at(0), s.cover.overlap_at(0)), (0, 0.7, 9.0));
    assert_eq!((s.cover.sections_at(1), s.cover.thickness_at(1), s.cover.overlap_at(1)), (9, 1.9, 24.0));
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    for (motor, sign) in [(Side::Left, -1.0), (Side::Right, 1.0)] {
        s.motor.side = motor;
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        let c = d.cover.unwrap();
        // 320 mm of movement across four gaps on the tail and eight on the motor.
        assert_eq!((c.counts, c.closed_lengths, c.openings), ([5, 9], [94.0, 73.0], [414.0, 393.0]));
        assert_eq!((d.mechanical_travel, d.travel_center), (487.0, 10.5 * sign));
        check_cover_orders(&m, 2);
        check_cover_extremes(&m);
        let hits = clashes(&m.layout.parts, &m.layout.items, [m.half() + s.crash(), 0.0, 0.0]);
        assert!(hits.is_empty(), "{motor:?}: {hits:?}");
        let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s.clone() };
        let back = travel_dims(&fixed);
        assert!((back.usable_travel - 300.0).abs() < 1e-6);
        assert!((back.travel_center - d.travel_center).abs() < 1e-6);
        assert_eq!(back.cover.unwrap().counts, c.counts);
    }
    s.cover.closed_tail = Some(57.0);
    s.cover.overlap_tail = Some(15.0);
    s.cover.closed_motor = Some(73.0);
    assert_eq!(travel_dims(&s).cover.unwrap().counts, [12, 9]);
    s.cover.sections_tail = Some(11);
    assert!(s.check().is_err(), "the short tail stack needs twelve sheets");
    s.cover.sections_tail = Some(0);
    s.cover.overlap_motor = Some(25.0);
    assert!(s.check().is_err(), "the motor stack needs one more mm of overlap space");
    s.cover.sections_motor = Some(0);
    assert_eq!(travel_dims(&s).cover.unwrap().counts, [12, 10]);
}

#[test]
fn steel_orders_and_solids_remain_distinct_even_when_display_values_round_alike() {
    let mut s = AxisSpec {
        cover: Cover { kind: CoverKind::UShape, sections: 5, closed: 120.0, ..Cover::default() },
        ..AxisSpec::default()
    };
    // Isolate thickness and overlap in turn. Both kits otherwise share the same name,
    // section count, packed length and opening, including the displayed dimensions.
    for (thickness, overlap) in [(1.0000001, 15.0), (1.0, 15.0000001)] {
        s.cover.thickness_motor = Some(thickness);
        s.cover.overlap_motor = Some(overlap);
        let m = Model::build(&s, 0.1).unwrap();
        let c = m.layout.dims.cover.unwrap();
        assert_eq!((c.counts, c.closed_lengths, c.openings), ([5; 2], [120.0; 2], [440.0; 2]));
        let orders: Vec<_> = m.rows().into_iter().filter(|r| is_cover(&r.name) && r.source == Source::Bought).collect();
        assert_eq!(orders.len(), 2, "{orders:?}");
        assert_ne!(orders[0].spec, orders[1].spec);
        assert!(orders.iter().all(|r| r.count == 1));
        let sheets = m.layout.items.iter().filter(|i| matches!(i.motion, Motion::Section(_)));
        let ids: std::collections::HashSet<_> = sheets.map(|i| i.part).collect();
        assert_eq!(ids.len(), 10, "different kits must not reuse a sheet solid");
        check_cover_orders(&m, 2);
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    }
}

#[test]
fn only_installed_steel_ends_validate_their_section_thickness_and_overlap() {
    let mut s = AxisSpec::default();
    for end in 0..2 {
        for (sections, thickness, overlap) in [
            (0, 0.5, 3.0), (2, 2.0, 50.0), (12, 1.0, 15.0), (1, 1.0, 15.0), (13, 1.0, 15.0),
            (5, 0.49, 15.0), (5, 2.01, 15.0), (5, 1.0, 2.99), (5, 1.0, 50.01),
        ] {
            let mut c = Cover { kind: CoverKind::Roof, ..Cover::default() };
            let values = (Some(sections), Some(thickness), Some(overlap));
            if end == 0 {
                (c.sections_tail, c.thickness_tail, c.overlap_tail) = values;
            } else {
                (c.sections_motor, c.thickness_motor, c.overlap_motor) = values;
            }
            s.cover = c;
            let valid = (sections == 0 || (2..=12).contains(&sections)) && (0.5..=2.0).contains(&thickness) && (3.0..=50.0).contains(&overlap);
            assert_eq!(s.check().is_ok(), valid, "{c:?}");
            s.cover.sides = if end == 0 { CoverSides::Motor } else { CoverSides::Tail };
            assert!(!s.cover.steel(end) && s.cover.steel(1 - end));
            s.check().unwrap();
        }
    }
    s.cover = Cover {
        kind_tail: Some(CoverKind::Bellows),
        kind_motor: Some(CoverKind::UShape),
        sections_tail: Some(1),
        thickness_tail: Some(0.0),
        overlap_tail: Some(55.0),
        sections_motor: Some(4),
        thickness_motor: Some(1.6),
        overlap_motor: Some(22.0),
        ..Cover::default()
    };
    let m = Model::build(&s, 0.1).unwrap();
    assert_eq!(m.layout.dims.cover.unwrap().counts, [18, 4]);
    check_cover_extremes(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    s.cover.kind_tail = Some(CoverKind::Roof);
    assert!(s.check().is_err(), "switching back to steel must revalidate the retained settings");
}

#[test]
fn roof_ridges_follow_each_end_and_its_outboard_brackets() {
    let mut s = Example::HeavyBallScrew.spec();
    s.cover = Cover { kind: CoverKind::Roof, economy: true, rise: 12.0, rise_tail: Some(3.0), rise_motor: Some(25.0), ..Cover::default() };
    for side in [Side::Right, Side::Left] {
        s.motor.side = side;
        let m = Model::build(&s, 0.1).unwrap();
        let c = m.layout.dims.cover.unwrap();
        assert_eq!([s.cover.rise_at(0), s.cover.rise_at(1)], [3.0, 25.0]);
        assert_eq!(c.counts[0], c.counts[1]);
        assert_eq!(c.closed_lengths[0], c.closed_lengths[1]);
        assert_eq!(c.widths[0], c.widths[1]);
        assert!(c.heights[1] > c.heights[0] + 20.0);
        assert!(m.layout.notes.iter().any(|note| note.contains("改鎖在端板頂面")));
        check_cover_orders(&m, 2);
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{side:?}: {:?}", m.clashes());
    }
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
}

#[test]
fn automatic_and_manual_folds_round_trip_with_independent_pitch_and_stack_lengths() {
    let raw = r#"{"cover":{"kind":"bellows","pitch":22,"pitch_motor":null,"rise":14,"rise_tail":null,"folds":16,"folds_motor":null}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    for i in 0..2 {
        assert_eq!((s.cover.pitch_at(i), s.cover.rise_at(i), s.cover.folds_at(i)), (22.0, 14.0, 16));
    }
    s.cover.folds_tail = Some(0);
    s.cover.pitch_tail = Some(20.0);
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    for (side, sign) in [(Side::Left, -1.0), (Side::Right, 1.0)] {
        s.motor.side = side;
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        let c = d.cover.unwrap();
        assert_eq!(c.counts, [18, 16]);
        assert!((c.closed_lengths[0] - 340.0 / 9.0).abs() < 1e-6);
        assert_eq!((c.closed_lengths[1], c.openings[1]), (32.0, 352.0));
        assert!((d.travel_center - sign * 0.5 * (340.0 / 9.0 - 32.0)).abs() < 1e-6);
        assert!(c.widths[1] > c.widths[0]);
        check_cover_extremes(&m);
        check_cover_orders(&m, 2);
        assert!(m.clashes().is_empty(), "{side:?}: {:?}", m.clashes());
        let mut fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s.clone() };
        let back = travel_dims(&fixed);
        assert!((back.usable_travel - 300.0).abs() < 1e-6);
        assert_eq!(back.cover.unwrap().counts, [18, 16]);
        fixed.travel += 0.01;
        assert!(fixed.check().is_err(), "16 folds of 22 mm cannot span more than 352 mm");
    }
    s.cover.folds_motor = Some(15);
    assert!(s.check().is_err(), "the automatic 30 mm stack would need 350 mm of opening");
    s.cover.closed_motor = Some(10.0);
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.counts[1], c.closed_lengths[1], c.openings[1]), (15, 10.0, 330.0));
    check_cover_extremes(&m);
    s.cover.closed_motor = None;
    s.cover.folds_motor = Some(0);
    assert_eq!(travel_dims(&s).cover.unwrap().counts, [18, 17]);
}

#[test]
fn matching_bellows_envelopes_do_not_merge_different_supplier_pitches() {
    let s = AxisSpec {
        cover: Cover {
            kind: CoverKind::Bellows,
            closed: 30.0,
            pitch_tail: Some(31.0),
            pitch_motor: Some(31.0000001),
            folds_tail: Some(12),
            folds_motor: Some(0),
            ..Cover::default()
        },
        ..AxisSpec::default()
    };
    // Both pitches give the maximum pleat depth, so geometry alone cannot identify the order.
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.counts, c.closed_lengths, c.openings), ([12; 2], [30.0; 2], [350.0; 2]));
    assert_eq!((c.widths[0], c.heights[0]), (c.widths[1], c.heights[1]));
    let orders: Vec<_> = m.rows().into_iter().filter(|r| r.name == "風琴罩").collect();
    assert_eq!(orders.len(), 2, "{orders:?}");
    assert_ne!(orders[0].spec, orders[1].spec);
    check_cover_orders(&m, 2);
    check_cover_extremes(&m);
}

#[test]
fn manual_fold_capacity_includes_the_actual_extension_and_compressed_stops() {
    let mut s = AxisSpec::default();
    s.stops.kind = StopKind::Urethane;
    s.cover = Cover { kind: CoverKind::Bellows, economy: true, folds: 18, extension_tail: Some(33.25), ..Cover::default() };
    // Full travel with overrun is 315.5 mm. The tail gap adds a compressed
    // 11.25 mm stop plus a 33.25 mm bracket, exactly 18 folds at 20 mm.
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.closed_lengths, c.extension, c.openings), ([36.0; 2], [33.25, 24.75], [360.0, 351.5]));
    check_cover_extremes(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    s.cover.extension_tail = Some(33.26);
    assert!(s.check().is_err());
    s.cover.sides = CoverSides::Motor;
    s.check().unwrap();
    // An internal stack must also make room for the stop and its post.
    s.travel = 20.0;
    s.cover = Cover { kind: CoverKind::Bellows, folds: 2, pitch: 31.375, ..Cover::default() };
    s.check().unwrap();
    assert_eq!(s.mechanical_for(20.0), 90.0);
    s.cover.pitch_motor = Some(31.37);
    assert!(s.check().is_err(), "the minimum 27.25 mm pack requires a 62.75 mm opening");
}

#[test]
fn only_installed_roofs_and_bellows_validate_their_own_settings() {
    let mut s = AxisSpec { travel: 20.0, ..AxisSpec::default() };
    assert_eq!(limits::COVER_FOLDS, 2..=1000);
    for count in [0, 1, 2, 1000, 1001] {
        s.cover = Cover { kind: CoverKind::Bellows, pitch: 40.0, folds_tail: Some(count), ..Cover::default() };
        assert_eq!(s.check().is_ok(), count == 0 || limits::COVER_FOLDS.contains(&count), "{count}");
    }
    s.cover = Cover {
        kind_tail: Some(CoverKind::Roof),
        kind_motor: Some(CoverKind::Bellows),
        rise_tail: Some(40.0),
        rise_motor: Some(41.0),
        pitch_tail: Some(7.0),
        pitch_motor: Some(8.0),
        folds_tail: Some(1001),
        ..Cover::default()
    };
    s.check().unwrap();
    s.cover.pitch_motor = Some(7.99);
    assert!(s.check().is_err());
    s.cover.sides = CoverSides::Tail;
    s.check().unwrap();
    s.cover.rise_tail = Some(1.99);
    assert!(s.check().is_err());
    s.cover.kind_tail = Some(CoverKind::UShape);
    s.check().unwrap();
    s.cover.sides = CoverSides::Motor;
    s.cover.kind_motor = Some(CoverKind::Roof);
    assert!(s.check().is_err());
    s.cover.rise_motor = Some(2.0);
    s.check().unwrap();
}

#[test]
fn per_fold_thickness_sizes_manual_and_automatic_stacks_and_inverts_travel() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"cover":{"kind":"bellows","packed_pitch_tail":null}}"#).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!([s.cover.packed_pitch_at(0), s.cover.packed_pitch_at(1)], [2.0; 2]);
    s.cover.packed_pitch = 3.0;
    s.cover.packed_pitch_motor = Some(4.0);
    s.cover.folds_motor = Some(20);
    assert!(s.cover.uses_packed_pitch(0) && s.cover.uses_packed_pitch(1));
    assert_eq!([s.cover.packed_pitch_at(0), s.cover.packed_pitch_at(1)], [3.0, 4.0]);
    // Tail reserves one fold for rounding. Motor uses exactly 20 folds at 4 mm.
    let d = travel_dims(&s);
    let c = d.cover.unwrap();
    assert_eq!((c.counts, c.closed_lengths, c.openings), ([19, 20], [60.0, 80.0], [380.0, 400.0]));
    assert_eq!((d.cover_extra, d.mechanical_travel), (140.0, 460.0));
    let fixed = AxisSpec { travel_mode: TravelMode::Mechanical, travel: d.mechanical_travel, ..s.clone() };
    assert!((travel_dims(&fixed).usable_travel - 300.0).abs() < 1e-6);
    s.cover.packed_pitch_motor = Some(4.01);
    assert!(s.check().is_err(), "the 20-fold motor cover cannot exceed 400 mm");

    s.cover.sides = CoverSides::Tail;
    s.cover.economy = true;
    s.cover.extension_tail = Some(100.0);
    assert!(!s.cover.uses_packed_pitch(1));
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.counts, c.closed_lengths, c.openings), ([21, 0], [66.0, 0.0], [420.0, 0.0]));
    assert_eq!((c.extension, c.extra), ([100.0, 0.0], [0.0; 2]));
    assert!(m.rows().iter().any(|r| r.name == "風琴罩" && r.spec.contains("每褶收合厚度 3 mm")));
    check_cover_extremes(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
}

#[test]
fn supplied_closed_lengths_preserve_but_ignore_packed_pitch_in_calculations_and_orders() {
    let mut s = AxisSpec {
        cover: Cover { kind: CoverKind::Bellows, closed: 40.0, folds_tail: Some(18), ..Cover::default() },
        ..AxisSpec::default()
    };
    let orders = |m: &Model| m.rows().into_iter().filter(|r| r.name == "風琴罩").map(|r| (r.spec, r.count)).collect::<Vec<_>>();
    let original = Model::build(&s, 0.1).unwrap();
    s.cover.packed_pitch_tail = Some(20.0);
    s.cover.packed_pitch_motor = Some(-0.5);
    assert!(!s.cover.uses_packed_pitch(0) && !s.cover.uses_packed_pitch(1));
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.closed_lengths, c.counts, c.openings), ([40.0; 2], [18; 2], [360.0; 2]));
    assert_eq!(orders(&m), orders(&original));
    assert!(orders(&m).iter().all(|(spec, _)| !spec.contains("每褶收合厚度")));
    assert_eq!(m.layout.notes, original.layout.notes);
    s.cover.closed_motor = Some(0.0);
    assert!(s.cover.uses_packed_pitch(1) && s.check().is_err());
    s.cover.kind_motor = Some(CoverKind::Roof);
    assert!(!s.cover.uses_packed_pitch(1));
    s.check().unwrap();
}

#[test]
fn packed_pitch_limits_use_the_active_end_and_bound_estimated_stacks() {
    assert_eq!(limits::COVER_PACKED_PITCH, 0.5..=40.0);
    let mut s = AxisSpec {
        cover: Cover { kind: CoverKind::Bellows, sides: CoverSides::Tail, pitch_tail: Some(8.0), ..Cover::default() },
        ..AxisSpec::default()
    };
    for (thickness, valid) in [(0.49, false), (0.5, true), (7.0, true), (8.0, false), (8.1, false), (40.01, false)] {
        s.cover.packed_pitch_tail = Some(thickness);
        assert_eq!(s.check().is_ok(), valid, "{thickness}");
    }
    // Check large stacks numerically only, without constructing their geometry.
    s.cover.pitch_tail = None;
    for (folds, thickness, valid) in [(0, 18.0, true), (0, 19.0, false), (1000, 3.4, true), (1000, 3.401, false)] {
        s.cover.folds_tail = Some(folds);
        s.cover.packed_pitch_tail = Some(thickness);
        assert_eq!(s.check().is_ok(), valid, "{folds} folds, {thickness} mm");
    }
}

#[test]
fn bellows_profiles_inherit_defaults_and_follow_each_end_without_changing_travel() {
    let Spec::Axis(mut s) = Spec::parse(r#"{"cover":{"kind":"bellows","skin_motor":null,"depth_tail":null}}"#).unwrap() else {
        panic!("expected an axis");
    };
    for end in 0..2 {
        assert_eq!((s.cover.skin_at(end), s.cover.depth_at(end), s.cover.resolved_depth(end)), (0.6, 0.0, 8.0));
    }
    (s.cover.pitch_tail, s.cover.pitch_motor) = (Some(8.0), Some(40.0));
    assert_eq!([s.cover.resolved_depth(0), s.cover.resolved_depth(1)], [4.0, 12.0]);
    let original = travel_dims(&s);
    let baseline = original.cover.unwrap();
    (s.cover.skin, s.cover.skin_tail) = (1.5, Some(0.75));
    (s.cover.depth, s.cover.depth_motor) = (16.0, Some(0.0));
    assert_eq!((s.cover.skin_at(0), s.cover.depth_at(0), s.cover.resolved_depth(0)), (0.75, 16.0, 16.0));
    assert_eq!((s.cover.skin_at(1), s.cover.depth_at(1), s.cover.resolved_depth(1)), (1.5, 0.0, 12.0));
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    for side in [Side::Left, Side::Right] {
        s.motor.side = side;
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        let c = d.cover.unwrap();
        assert_eq!((d.mechanical_travel, d.base_length), (original.mechanical_travel, original.base_length));
        assert_eq!((c.closed_lengths, c.openings, c.counts), (baseline.closed_lengths, baseline.openings, baseline.counts));
        assert!((c.widths[0] - c.widths[1] - 6.5).abs() < 1e-6);
        assert!((c.heights[0] - c.heights[1] - 3.25).abs() < 1e-6);
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{side:?}: {:?}", m.clashes());
    }
}

#[test]
fn equal_bellows_envelopes_keep_distinct_skins_and_pleat_depths() {
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::Bellows;
    (s.cover.skin_tail, s.cover.depth_tail) = (Some(0.5), Some(9.5));
    (s.cover.skin_motor, s.cover.depth_motor) = (Some(1.0), Some(9.0));
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.widths[0], c.heights[0]), (c.widths[1], c.heights[1]));
    let orders: Vec<_> = m.rows().into_iter().filter(|r| r.name == "風琴罩").collect();
    assert_eq!(orders.len(), 2, "{orders:?}");
    assert_ne!(orders[0].spec, orders[1].spec);
    assert!(orders.iter().all(|r| r.count == 1));
    check_cover_orders(&m, 2);
    check_cover_extremes(&m);
}

#[test]
fn only_installed_bellows_validate_skin_and_manual_depth() {
    assert_eq!(limits::COVER_SKIN, 0.1..=3.0);
    assert_eq!(limits::COVER_DEPTH, 1.0..=50.0);
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::Bellows;
    for (skin, depth, valid) in [(0.1, 0.0, true), (3.0, 1.0, true), (0.6, 50.0, true), (0.09, 5.0, false), (3.01, 5.0, false), (0.6, 0.99, false), (0.6, 50.01, false)] {
        (s.cover.skin_tail, s.cover.depth_tail) = (Some(skin), Some(depth));
        assert_eq!(s.check().is_ok(), valid, "{skin} mm skin, {depth} mm depth");
    }
    s.cover.kind_tail = Some(CoverKind::Roof);
    s.check().unwrap();
    s.cover.skin_motor = Some(0.0);
    assert!(s.check().is_err());
    s.cover.sides = CoverSides::Tail;
    s.check().unwrap();
    s.cover.kind_tail = Some(CoverKind::Bellows);
    assert!(s.check().is_err(), "restoring the tail bellows must revalidate its retained depth");
}

fn check_bracket_contact(m: &Model) {
    let l = &m.layout;
    let d = &l.dims;
    let motor = if m.spec.motor.side == Side::Right { 1.0 } else { -1.0 };
    // Two triangles on the same X plane share area when their projections overlap
    // strictly on all six edge normals in YZ. This also works for a pitched roof.
    let overlaps = |a: &[V3; 3], b: &[V3; 3]| {
        [a, b].into_iter().all(|t| (0..3).all(|i| {
            let edge = t[(i + 1) % 3] - t[i];
            let range = |tri: &[V3; 3]| {
                let v = tri.map(|p| edge.z * p.y - edge.y * p.z);
                (v.into_iter().fold(f64::INFINITY, f64::min), v.into_iter().fold(f64::NEG_INFINITY, f64::max))
            };
            let ((lo, hi), (p, q)) = (range(a), range(b));
            hi.min(q) - lo.max(p) > 1e-8
        }))
    };
    for (i, dir) in [-motor, motor].into_iter().enumerate() {
        let x = dir * (0.5 * d.base_length + d.cover.unwrap().extension[i]) - d.travel_center;
        let faces = |item: &Item| {
            l.parts[item.part].mesh.triangles().map(|t| t.map(|p| item.place.apply(p))).filter(|t| t.iter().all(|p| (p.x - x).abs() < 1e-6)).collect::<Vec<_>>()
        };
        let rim: Vec<_> = l.items.iter().filter(|i| matches!(i.motion, Motion::Section(_) | Motion::Bellows(_))).flat_map(faces).collect();
        let arms: Vec<_> = l.items.iter().filter(|i| i.place.x * dir > 0.0 && l.parts[i.part].name == "護罩延伸支架").collect();
        assert_eq!(arms.len(), 2);
        for arm in arms {
            assert!(faces(arm).iter().any(|a| rim.iter().any(|b| overlaps(a, b))), "bracket misses cover at end {i}, X = {x}");
        }
    }
}

#[test]
fn manual_cover_envelopes_resize_the_profiles_and_brackets_only() {
    for kind in [CoverKind::UShape, CoverKind::Roof, CoverKind::Bellows] {
        // The offset drive puts a bracket on top. Other brackets reach the side walls.
        let mut s = if kind == CoverKind::Roof { Example::HeavyBallScrew.spec() } else { AxisSpec::default() };
        s.cover = Cover { kind, economy: true, ..Cover::default() };
        let original = travel_dims(&s);
        let auto = original.cover.unwrap();
        s.cover.width = auto.width + 88.25;
        s.cover.height = auto.height + 44.5;
        s.cover.width_motor = Some(auto.width + 120.75);
        s.cover.height_tail = Some(auto.height + 70.25);
        for side in [Side::Right, Side::Left] {
            s.motor.side = side;
            let m = Model::build(&s, 0.1).unwrap_or_else(|e| panic!("{kind:?} {side:?}: {e}"));
            let d = &m.layout.dims;
            let c = d.cover.unwrap();
            assert_eq!((d.usable_travel, d.mechanical_travel, d.base_length), (original.usable_travel, original.mechanical_travel, original.base_length));
            assert_eq!((c.counts, c.openings, c.closed_lengths, c.extension), (auto.counts, auto.openings, auto.closed_lengths, auto.extension));
            assert!(c.widths[1] > c.widths[0] && c.heights[0] > c.heights[1]);
            let orders: Vec<_> = m.rows().into_iter().filter(|r| is_cover(&r.name) && r.source == Source::Bought).collect();
            assert_eq!(orders.len(), 2, "{orders:?}");
            assert_ne!(orders[0].spec, orders[1].spec);
            check_cover_orders(&m, 2);
            check_cover_extremes(&m);
            check_bracket_contact(&m);
            assert!(m.clashes().is_empty(), "{kind:?} {side:?}: {:?}", m.clashes());
        }
    }
}

#[test]
fn zero_overrides_shared_dimensions_and_roof_width_changes_minimum_height() {
    let raw = r#"{"cover":{"kind":"roof","width_tail":null,"height_motor":null,"rise":32}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!((s.cover.width, s.cover.height), (0.0, 0.0));
    let auto = travel_dims(&s).cover.unwrap();
    (s.cover.width, s.cover.height) = (auto.width + 100.0, auto.height + 20.0);
    (s.cover.width_motor, s.cover.height_tail) = (Some(0.0), Some(0.0));
    assert_eq!((s.cover.width_at(0), s.cover.height_at(0)), (s.cover.width, 0.0));
    assert_eq!((s.cover.width_at(1), s.cover.height_at(1)), (0.0, s.cover.height));
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert!((c.widths[1] - auto.widths[1]).abs() < 1e-6);
    assert!(c.heights[0] < auto.heights[0], "a wider roof needs less lift between sheets");
    check_cover_extremes(&m);
    s.cover.height_tail = Some(c.heights[0]);
    s.cover.width_motor = Some(c.widths[1]);
    Model::build(&s, 0.1).unwrap();
    s.cover.height_tail = Some(c.heights[0] - 0.1);
    let error = Model::build(&s, 0.1).err().expect("tail height below the minimum");
    assert!(error.contains("尾端") && error.contains("cover.height_tail"), "{error}");
    s.cover.height_tail = None;
    s.cover.width_motor = Some(c.widths[1] - 0.1);
    let error = Model::build(&s, 0.1).err().expect("motor width below the minimum");
    assert!(error.contains("馬達端") && error.contains("cover.width_motor"), "{error}");
}

#[test]
fn inactive_dimensions_are_retained_and_excluded_from_the_envelope() {
    assert_eq!(limits::COVER_WIDTH, 1.0..=5000.0);
    assert_eq!(limits::COVER_HEIGHT, 1.0..=5000.0);
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::Bellows;
    for v in [0.0, 0.99, 1.0, 5000.0, 5000.01] {
        (s.cover.width_tail, s.cover.height_motor) = (Some(v), Some(v));
        assert_eq!(s.check().is_ok(), v == 0.0 || (1.0..=5000.0).contains(&v));
    }
    (s.cover.width_tail, s.cover.height_motor) = (Some(5001.0), None);
    s.cover.height_tail = Some(0.5);
    s.cover.sides = CoverSides::Motor;
    let m = Model::build(&s, 0.1).unwrap();
    check_cover_extremes(&m);
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    s.cover.sides = CoverSides::Both;
    assert!(s.check().is_err());
}

// Measure the inner walls and the bottom of the roof at the fixed end, where
// only the first steel sheet or a single valley of the bellows reaches the rim.
fn inner_cover_rim(m: &Model, end: usize) -> [f64; 3] {
    let l = &m.layout;
    let d = &l.dims;
    let dir = if (m.spec.motor.side == Side::Right) == (end == 1) { 1.0 } else { -1.0 };
    let x = dir * (0.5 * d.base_length + d.cover.unwrap().extension[end]) - d.travel_center;
    let mut rim = Vec::new();
    for item in &l.items {
        if matches!(item.motion, Motion::Section(_) | Motion::Bellows(_)) {
            rim.extend(l.parts[item.part].solid.vertices.iter().map(|p| item.place.apply(*p)).filter(|p| (p.x - x).abs() < 1e-6));
        }
    }
    let wall = |sign: f64| rim.iter().map(|p| sign * p.y).filter(|y| *y > 1e-6).fold(f64::INFINITY, f64::min);
    let right = wall(1.0);
    let eave = rim.iter().filter(|p| (p.y - right).abs() < 1e-6).map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
    [wall(-1.0), right, eave]
}

#[test]
fn per_end_clearances_move_both_skirts_and_the_eave_and_keep_the_brackets_in_contact() {
    for side in [Side::Right, Side::Left] {
        let mut s = Example::HeavyBallScrew.spec();
        s.motor.side = side;
        s.cover = Cover { kind_tail: Some(CoverKind::Bellows), kind_motor: Some(CoverKind::Roof), economy: true, ..Cover::default() };
        let original = Model::build(&s, 0.1).unwrap();
        let old = &original.layout.dims;
        (s.cover.side_clearance, s.cover.top_clearance) = (9.5, 11.5);
        (s.cover.side_clearance_motor, s.cover.top_clearance_tail) = (Some(21.5), Some(26.5));
        let m = Model::build(&s, 0.1).unwrap();
        let d = &m.layout.dims;
        assert_eq!((d.usable_travel, d.mechanical_travel, d.base_length), (old.usable_travel, old.mechanical_travel, old.base_length));
        assert_eq!(d.cover.unwrap().openings, old.cover.unwrap().openings);
        for (end, side_delta, top_delta) in [(0, 8.0, 25.0), (1, 20.0, 10.0)] {
            let before = inner_cover_rim(&original, end);
            let after = inner_cover_rim(&m, end);
            // Integral increases preserve the original rounding to whole mm.
            for (i, delta) in [side_delta, side_delta, top_delta].into_iter().enumerate() {
                assert!((after[i] - before[i] - delta).abs() < 1e-6, "{side:?} end {end}: {before:?} -> {after:?}");
            }
        }
        check_cover_extremes(&m);
        check_bracket_contact(&m);
        assert!(m.clashes().is_empty(), "{side:?}: {:?}", m.clashes());
    }
}

#[test]
fn old_cover_clearances_default_to_one_and_a_half_and_explicit_zero_overrides_inheritance() {
    let raw = r#"{"cover":{"kind":"u_shape","side_clearance_motor":null,"top_clearance_tail":null}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    for i in 0..2 {
        assert_eq!((s.cover.side_clearance_at(i), s.cover.top_clearance_at(i)), (1.5, 1.5));
    }
    let old = travel_dims(&s).cover.unwrap();
    (s.cover.side_clearance, s.cover.top_clearance) = (20.0, 30.0);
    (s.cover.side_clearance_tail, s.cover.top_clearance_motor) = (Some(0.0), Some(0.0));
    assert_eq!((s.cover.side_clearance_at(0), s.cover.top_clearance_at(0)), (0.0, 30.0));
    assert_eq!((s.cover.side_clearance_at(1), s.cover.top_clearance_at(1)), (20.0, 0.0));
    assert_eq!(Spec::parse(&serde_json::to_string(&s).unwrap()).unwrap(), Spec::Axis(s.clone()));
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert!((c.widths[1] - c.widths[0] - 40.0).abs() < 1e-6);
    assert!((c.heights[0] - c.heights[1] - 30.0).abs() < 1e-6);
    assert!(old.widths[0] > c.widths[0] && old.heights[1] > c.heights[1]);
    check_cover_extremes(&m);
    check_cover_orders(&m, 2);
}

#[test]
fn larger_clearances_require_the_corresponding_manual_envelope_to_fit() {
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::UShape;
    let original = travel_dims(&s).cover.unwrap();
    s.cover.width_tail = Some(original.widths[0]);
    s.cover.side_clearance_tail = Some(2.5);
    let error = Model::build(&s, 0.1).err().expect("tail needs one more mm on each side");
    assert!(error.contains("cover.width_tail"), "{error}");
    s.cover.width_tail = Some(original.widths[0] + 2.0);
    s.cover.height_motor = Some(original.heights[1]);
    s.cover.top_clearance_motor = Some(2.5);
    let error = Model::build(&s, 0.1).err().expect("motor end needs one more mm above");
    assert!(error.contains("cover.height_motor"), "{error}");
    s.cover.height_motor = Some(original.heights[1] + 1.0);
    check_cover_extremes(&Model::build(&s, 0.1).unwrap());

    assert_eq!(limits::COVER_CLEARANCE, 0.0..=500.0);
    for v in [-0.01, 0.0, 500.0, 500.01] {
        (s.cover.side_clearance_motor, s.cover.top_clearance_motor) = (Some(v), Some(0.0));
        assert_eq!(s.check().is_ok(), limits::COVER_CLEARANCE.contains(&v));
        (s.cover.side_clearance_motor, s.cover.top_clearance_motor) = (Some(0.0), Some(v));
        assert_eq!(s.check().is_ok(), limits::COVER_CLEARANCE.contains(&v));
    }
    s.cover.sides = CoverSides::Tail;
    let m = Model::build(&s, 0.1).unwrap();
    check_cover_extremes(&m);
    check_cover_orders(&m, 1);
}

#[test]
fn independent_skirt_bottoms_preserve_the_top_of_automatic_covers() {
    let raw = r#"{"cover":{"kind":"u_shape","bottom_clearance_motor":null}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!([s.cover.bottom_clearance_at(0), s.cover.bottom_clearance_at(1)], [1.0; 2]);
    for kind in [CoverKind::UShape, CoverKind::Roof, CoverKind::Bellows] {
        s.cover.kind = kind;
        let original = Model::build(&s, 0.1).unwrap();
        let base = &original.layout.dims;
        let old = base.cover.unwrap();
        assert_eq!(old.bottoms, [1.0; 2]);
        let mut changed = s.clone();
        changed.cover.bottom_clearance = 7.25;
        changed.cover.bottom_clearance_tail = Some(0.0);
        assert_eq!(Spec::parse(&serde_json::to_string(&changed).unwrap()).unwrap(), Spec::Axis(changed.clone()));
        for side in [Side::Left, Side::Right] {
            changed.motor.side = side;
            let m = Model::build(&changed, 0.1).unwrap();
            let d = &m.layout.dims;
            let c = d.cover.unwrap();
            assert_eq!(c.bottoms, [0.0, 7.25]);
            assert_eq!((d.base_length, d.usable_travel, d.mechanical_travel), (base.base_length, base.usable_travel, base.mechanical_travel));
            assert_eq!((c.closed_lengths, c.openings), (old.closed_lengths, old.openings));
            for i in 0..2 {
                assert!((c.bottoms[i] + c.heights[i] - old.bottoms[i] - old.heights[i]).abs() < 1e-6);
                assert!((inner_cover_rim(&m, i)[2] - inner_cover_rim(&original, i)[2]).abs() < 1e-6);
            }
            check_cover_extremes(&m);
            assert!(m.clashes().is_empty(), "{kind:?} {side:?}: {:?}", m.clashes());
        }
    }
}

#[test]
fn fixed_height_covers_rise_with_their_bottoms_and_still_touch_the_bracket_ears() {
    let mut s = AxisSpec::default();
    s.motor.side = Side::Left;
    s.cover = Cover { kind_tail: Some(CoverKind::Bellows), kind_motor: Some(CoverKind::Roof), economy: true, height: 150.0, ..Cover::default() };
    let original = Model::build(&s, 0.1).unwrap();
    (s.cover.bottom_clearance_tail, s.cover.bottom_clearance_motor) = (Some(29.0), Some(20.0));
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.bottoms, c.heights), ([29.0, 20.0], [150.0; 2]));
    assert_eq!(c.extension, original.layout.dims.cover.unwrap().extension);
    for (i, rise) in [28.0, 19.0].into_iter().enumerate() {
        assert!((inner_cover_rim(&m, i)[2] - inner_cover_rim(&original, i)[2] - rise).abs() < 1e-6);
    }
    check_cover_extremes(&m);
    check_bracket_contact(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
}

#[test]
fn only_active_skirt_bottoms_must_be_in_range_and_below_the_inner_eave() {
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::UShape;
    let original = Model::build(&s, 0.1).unwrap();
    s.cover.bottom_clearance_tail = Some(inner_cover_rim(&original, 0)[2]);
    let error = Model::build(&s, 0.1).err().expect("skirt has zero height");
    assert!(error.contains("cover.bottom_clearance_tail"), "{error}");
    s.cover.bottom_clearance_tail = Some(4.0);
    s.cover.bottom_clearance_motor = Some(inner_cover_rim(&original, 1)[2] + 1.0);
    let error = Model::build(&s, 0.1).err().expect("skirt starts above the eave");
    assert!(error.contains("cover.bottom_clearance_motor"), "{error}");
    for v in [-0.01, 0.0, 500.0, 500.01] {
        s.cover.bottom_clearance_motor = Some(v);
        assert_eq!(s.check().is_ok(), limits::COVER_CLEARANCE.contains(&v));
    }
    s.cover.sides = CoverSides::Tail;
    let m = Model::build(&s, 0.1).unwrap();
    assert_eq!(m.layout.dims.cover.unwrap().bottoms, [4.0, 0.0]);
    check_cover_extremes(&m);
    check_cover_orders(&m, 1);
}

#[test]
fn independent_sheet_clearances_change_the_envelope_without_changing_overlap_or_stroke() {
    let raw = r#"{"cover":{"kind":"roof","sections":5,"thickness":1.4,"overlap":12,"section_clearance_motor":null}}"#;
    let Spec::Axis(mut s) = Spec::parse(raw).unwrap() else {
        panic!("expected an axis");
    };
    assert_eq!([s.cover.section_clearance_at(0), s.cover.section_clearance_at(1)], [0.6; 2]);
    for (kind, side) in [(CoverKind::UShape, Side::Left), (CoverKind::Roof, Side::Right)] {
        (s.cover.kind, s.motor.side) = (kind, side);
        let original = travel_dims(&s);
        let old = original.cover.unwrap();
        let mut changed = s.clone();
        changed.cover.section_clearance = 1.6;
        changed.cover.section_clearance_tail = Some(0.0);
        assert_eq!([changed.cover.section_clearance_at(0), changed.cover.section_clearance_at(1)], [0.0, 1.6]);
        assert_eq!(Spec::parse(&serde_json::to_string(&changed).unwrap()).unwrap(), Spec::Axis(changed.clone()));
        let m = Model::build(&changed, 0.1).unwrap();
        let d = &m.layout.dims;
        let c = d.cover.unwrap();
        assert_eq!((d.base_length, d.mechanical_travel, d.usable_travel), (original.base_length, original.mechanical_travel, original.usable_travel));
        assert_eq!((c.counts, c.closed_lengths, c.openings), (old.counts, old.closed_lengths, old.openings));
        // Four spaces on each side of the five-sheet stack.
        assert!((c.widths[0] - old.widths[0] + 4.8).abs() < 1e-6);
        assert!((c.widths[1] - old.widths[1] - 8.0).abs() < 1e-6);
        if kind == CoverKind::UShape {
            assert!((c.heights[0] - old.heights[0] + 2.4).abs() < 1e-6);
            assert!((c.heights[1] - old.heights[1] - 4.0).abs() < 1e-6);
        }
        check_cover_extremes(&m);
        assert!(m.clashes().is_empty(), "{kind:?}: {:?}", m.clashes());
    }
}

#[test]
fn different_sheet_clearances_require_distinct_kits_even_at_equal_fixed_dimensions() {
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::Roof;
    let auto = travel_dims(&s).cover.unwrap();
    (s.cover.width, s.cover.height) = (auto.width + 80.0, auto.height + 40.0);
    (s.cover.section_clearance_tail, s.cover.section_clearance_motor) = (Some(1.25), Some(3.5));
    let m = Model::build(&s, 0.1).unwrap();
    let c = m.layout.dims.cover.unwrap();
    assert_eq!((c.widths, c.heights), ([s.cover.width; 2], [s.cover.height; 2]));
    assert_eq!((c.closed_lengths, c.openings, c.counts), (auto.closed_lengths, auto.openings, auto.counts));
    let orders: Vec<_> = m.rows().into_iter().filter(|r| is_cover(&r.name) && r.source == Source::Bought).collect();
    assert_eq!(orders.len(), 2, "{orders:?}");
    assert_ne!(orders[0].spec, orders[1].spec);
    check_cover_orders(&m, 2);
    check_cover_extremes(&m);
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());

    s.cover.width_tail = Some(auto.widths[0]);
    let error = Model::build(&s, 0.1).err().expect("increased spacing needs wider sheets");
    assert!(error.contains("cover.width_tail"), "{error}");
    s.cover.width_tail = None;
    s.cover.height_motor = Some(auto.heights[1]);
    let error = Model::build(&s, 0.1).err().expect("increased spacing needs more height");
    assert!(error.contains("cover.height_motor"), "{error}");
}

#[test]
fn bellows_and_uninstalled_ends_ignore_retained_sheet_clearances() {
    assert_eq!(limits::COVER_SECTION_CLEARANCE, 0.0..=50.0);
    let mut s = AxisSpec::default();
    s.cover.kind = CoverKind::UShape;
    for v in [-0.01, 0.0, 50.0, 50.01] {
        s.cover.section_clearance_motor = Some(v);
        assert_eq!(s.check().is_ok(), limits::COVER_SECTION_CLEARANCE.contains(&v));
    }
    s.cover.kind_motor = Some(CoverKind::Bellows);
    let m = Model::build(&s, 0.1).unwrap();
    check_cover_extremes(&m);
    s.cover.kind_motor = None;
    s.cover.sides = CoverSides::Tail;
    s.check().unwrap();
    s.cover.sides = CoverSides::Both;
    assert!(s.check().is_err());
}
