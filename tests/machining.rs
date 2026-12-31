use cnc_gen::asm::Part;
use cnc_gen::dxf::drawing;
use cnc_gen::geom::V3;
use cnc_gen::machining::{Edge, HoleKind, Spacing};
use cnc_gen::model::Model;
use cnc_gen::params::{AxisSpec, DatumRail, RibMode, Side};
use cnc_gen::solids::Seg;

fn sample() -> AxisSpec {
    serde_json::from_str(include_str!("../docs/範例/加工_清角槽與孔陣.json")).unwrap()
}

fn part<'a>(m: &'a Model, name: &str) -> &'a Part {
    m.layout.parts.iter().find(|p| p.name == name).unwrap()
}

#[test]
fn srfd3_rack_side_drills_have_explicit_m10_threads() {
    let spec = serde_json::from_str(r#"{"drive":{"kind":"rack","rack":"srfd3"},"base":{"thickness":30},"motor":{"face":"back"}}"#).unwrap();
    let m = Model::build(&spec, 0.1).unwrap();
    let base = part(&m, "底板");
    let holes = &base.body.as_ref().unwrap().cuts;
    let count = holes.iter().filter(|c| c.thread_mm == Some(10.0) && c.dir.y.abs() > 0.9 && c.steps[0].0.r == 4.25).count();
    assert_eq!(count, 3);
    assert_eq!(drawing(base).unwrap().matches("M10 ").count(), count);
    assert!(m.rows().iter().any(|p| p.spec == "M10×35" && p.count == count));
}

#[test]
fn plate_grids_set_counterbores_taps_position_and_corner_profiles() {
    let s = sample();
    let encoded = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<AxisSpec>(&encoded).unwrap(), s);
    let m = Model::build(&s, 0.1).unwrap();
    let base = part(&m, "底板");
    let b = base.body.as_ref().unwrap();
    assert_eq!(b.outline.0.len(), 8);
    assert!(b.outline.0.iter().all(|seg| matches!(seg, Seg::Line { .. })));
    let mounting: Vec<_> = b.cuts.iter().filter(|c| c.through && c.dir == -V3::Z && c.steps.len() == 2).collect();
    assert_eq!(mounting.len(), 6);
    for cut in mounting {
        assert!([-92.0, 0.0, 92.0].contains(&cut.at.x));
        assert_eq!(cut.at.y.abs(), 15.0);
        assert_eq!(cut.steps[0].0.r, 5.5);
        assert_eq!(cut.steps[0].1, [0.0, 6.4]);
        assert_eq!(cut.steps[1].0.r, 3.3);
    }
    let slide = part(&m, "滑台板");
    assert_eq!(slide.body.as_ref().unwrap().outline.0.iter().filter(|s| matches!(s, Seg::Arc { r, .. } if *r == 3.5)).count(), 4);
    assert_eq!(m.layout.links.payload.len(), 4);
    assert_eq!(m.layout.links.payload_depth, 7.0);
    assert!(m.layout.links.payload.iter().all(|p| p.x.abs() == 38.0 && p.y.abs() == 10.0));
    let dxf = drawing(slide).unwrap();
    assert_eq!(dxf.matches("CIRCLE\n8\nTAP_M5_7\n").count(), 4);
    assert!(dxf.contains("0.015") && dxf.contains("Ra 0.8"));
    assert!(m.clashes().is_empty(), "{:?}", m.clashes());
}

#[test]
fn root_reliefs_remove_the_expected_volume_on_each_plate_and_face() {
    let mut s = sample();
    for (row, motor, flush) in [(DatumRail::Right, Side::Right, false), (DatumRail::Left, Side::Left, true)] {
        s.carriage.datum_rail = row;
        s.motor.side = motor;
        if flush {
            s.base.rib.tail = 0.0;
            s.carriage.rib.mode = RibMode::Ends;
            s.carriage.rib.tail = 0.0;
            s.carriage.rib.motor = 12.0;
        }
        let mut plain = s.clone();
        plain.machining.base.root.enabled = false;
        plain.machining.carriage.root.enabled = false;
        let (a, b) = (Model::build(&plain, 0.1).unwrap(), Model::build(&s, 0.1).unwrap());
        for (name, n, layer) in [("底板", 2, "RELIEF_0_35"), ("滑台板", 1, "RELIEF_0_45_BACK")] {
            let pa = part(&a, name);
            let pb = part(&b, name);
            assert_eq!(pb.mesh.open_edges(), 0);
            let reliefs = &pb.body.as_ref().unwrap().reliefs;
            assert_eq!(reliefs.len(), n);
            let volume: f64 = reliefs.iter().map(|r| (r.x[1] - r.x[0]) * (r.y[1] - r.y[0]).abs() * r.height).sum();
            assert!((pa.mesh.volume() - pb.mesh.volume() - volume).abs() < 0.01, "{name} {volume}");
            assert!(drawing(pb).unwrap().contains(layer));
        }
    }
}

#[test]
fn plain_and_pin_drills_are_never_inferred_as_threads() {
    let mut s = sample();
    for kind in [HoleKind::Blind, HoleKind::Pin, HoleKind::Through] {
        let grid = &mut s.machining.carriage.grid;
        grid.spacing = Spacing::Edge;
        grid.edge = [14.5, 40.0];
        grid.kind = kind;
        grid.diameter = 4.2;
        s.machining.carriage.corner.kind = Edge::Square;
        let m = Model::build(&s, 0.1).unwrap();
        let p = part(&m, "滑台板");
        let dxf = drawing(p).unwrap();
        let cuts: Vec<_> = p.body.as_ref().unwrap().cuts.iter().filter(|c| c.at.x.abs() == 38.0 && c.at.y.abs() == 10.0).collect();
        assert_eq!(cuts.len(), 4);
        assert!(cuts.iter().all(|c| c.thread_mm.is_none() && c.locating_pin == (kind == HoleKind::Pin)));
        if kind == HoleKind::Pin {
            assert!(dxf.contains("PIN_7") && dxf.contains("H7 /"));
        }
    }
}

#[test]
fn invalid_machining_dimensions_fail_instead_of_relocating_holes() {
    for bad in [
        r#"{"machining":{"base":{"grid":{"enabled":true,"thread":9}}}}"#,
        r#"{"machining":{"base":{"grid":{"enabled":true,"pitch":[0.5,10]}}}}"#,
        r#"{"machining":{"base":{"grid":{"enabled":true,"count":[0,2]}}}}"#,
        r#"{"machining":{"carriage":{"grid":{"enabled":true,"depth":48}}}}"#,
        r#"{"machining":{"carriage":{"grid":{"enabled":true,"offset":[100,50]}}}}"#,
        r#"{"base":{"rail_shoulder":true},"machining":{"base":{"root":{"enabled":true,"inset":3}}}}"#,
        r#"{"machining":{"base":{"corner":{"kind":"round","size":80}}}}"#,
    ] {
        let spec = serde_json::from_str(bad).unwrap();
        assert!(Model::build(&spec, 0.1).is_err(), "{bad}");
    }
    assert!(serde_json::to_value(AxisSpec::default()).unwrap().get("machining").is_none());
}

#[test]
fn sbr_supplier_pattern_moves_foot_bores_base_taps_and_screws_together() {
    let mut s: AxisSpec = serde_json::from_str(include_str!("../docs/範例/加工_SBR25橫距40與縱距160.json")).unwrap();
    for (spacing, pitch, width) in [(40.0, 160.0, 55.0), (35.0, 200.0, 55.0), (44.0, 150.0, 64.0)] {
        let g = &mut s.guide;
        (g.sbr_hole_spacing, g.sbr_hole_pitch, g.sbr_width) = if spacing == 35.0 { (0.0, 0.0, 0.0) } else { (spacing, pitch, width) };
        let p = g.sbr_support();
        assert_eq!((p.c, p.pitch, p.b), (spacing, pitch, width));
        let m = Model::build(&s, 0.1).unwrap();
        let base = part(&m, "底板");
        let d = &m.layout.dims;
        let n = ((d.base_length - 21.0) / pitch).floor() as usize;
        let holes: Vec<_> = base.body.as_ref().unwrap().cuts.iter().filter(|c| c.thread_mm == Some(6.0) && c.dir == -V3::Z).collect();
        assert_eq!(holes.len(), 4 * (n + 1));
        let foot = part(&m, "光軸支撐座");
        let entries: Vec<_> = foot
            .solid
            .faces
            .iter()
            .filter_map(|f| match &f.surface {
                cnc_gen::brep::Surface::Cylinder { origin, axis, radius, .. } if axis.z.abs() > 0.999 && (*radius - p.hole / 2.0).abs() < 1e-6 => {
                    Some(origin)
                }
                _ => None,
            })
            .collect();
        assert!(!entries.is_empty() && entries.iter().all(|o| (o.y.abs() - spacing / 2.0).abs() < 1e-6));
        let screws: Vec<_> = m
            .layout
            .items
            .iter()
            .filter(|i| {
                let b = &m.layout.parts[i.part];
                b.name == "內六角螺絲" && b.spec.starts_with("M6×") && (i.place.z - p.t).abs() < 1e-6
            })
            .collect();
        for i in 0..=n {
            let x = (i as f64 - n as f64 / 2.0) * pitch;
            for rail in [-0.5, 0.5] {
                for row in [-0.5, 0.5] {
                    let y = rail * d.spacing + row * spacing;
                    assert!(holes.iter().any(|h| (h.at.x - x).abs() < 1e-6 && (h.at.y - y).abs() < 1e-6));
                    assert!(screws.iter().any(|h| (h.place.x - x).abs() < 1e-6 && (h.place.y - y).abs() < 1e-6));
                }
            }
        }
        assert_eq!(drawing(base).unwrap().matches("CIRCLE\n8\nTAP_M6_").count(), holes.len());
        assert!(m.clashes().is_empty(), "{:?}", m.clashes());
    }
    s.guide.sbr_hole_spacing = 60.0;
    assert!(s.check().unwrap_err().contains("sbr_hole_spacing"));
    s.guide.sbr_hole_spacing = 0.0;
    s.guide.sbr_hole_pitch = 5.0;
    assert!(s.check().unwrap_err().contains("sbr_hole_pitch"));
    s.guide.kind = cnc_gen::params::GuideKind::Rail;
    assert!(s.check().is_ok());
}
