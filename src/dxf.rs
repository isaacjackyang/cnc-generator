//! Drawings of the machined plates as DXF files (R12), one plate per file, in mm.
//!
//! Every depth has a layer of its own, so that a CAM program can take them apart: OUTLINE, THRU, `BLIND_<depth>` and `CBORE_<depth>`,
//! with `_BACK` for holes from the lower side.

use crate::asm::Part;
use crate::catalog::*;
use crate::geom::*;
use crate::solids::*;
use std::collections::BTreeMap;
use std::fmt::Write;

struct Dxf {
    entities: String,
    layers: BTreeMap<String, u8>,
}

impl Dxf {
    fn layer(&mut self, name: &str) {
        let color = match name {
            "OUTLINE" => 7,
            "THRU" => 1,
            "NOTES" => 8,
            n if n.starts_with("CBORE") => 5,
            _ => 3,
        };
        self.layers.insert(name.into(), color);
    }

    fn num(v: f64) -> String {
        fixed(v, 5)
    }

    fn path(&mut self, layer: &str, path: &Path) {
        self.layer(layer);
        let n = Self::num;
        if let [Seg::Arc { c, r, .. }, Seg::Arc { c: d, r: q, .. }] = path.0[..]
            && c == d
            && r == q
        {
            let _ = write!(self.entities, "0\nCIRCLE\n8\n{layer}\n10\n{}\n20\n{}\n40\n{}\n", n(c.x), n(c.y), n(r));
            return;
        }
        for s in &path.0 {
            match s {
                Seg::Arc { c, r, from, to } => {
                    let (a, b) = if to > from { (from, to) } else { (to, from) };
                    let [a, b] = [a, b].map(|v| v.to_degrees().rem_euclid(360.0));
                    let _ = write!(self.entities, "0\nARC\n8\n{layer}\n10\n{}\n20\n{}\n40\n{}\n50\n{}\n51\n{}\n", n(c.x), n(c.y), n(*r), n(a), n(b));
                }
                _ => {
                    for w in s.points(0.01).windows(2) {
                        let (a, b) = (w[0], w[1]);
                        let _ = write!(self.entities, "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", n(a.x), n(a.y), n(b.x), n(b.y));
                    }
                }
            }
        }
    }

    fn text(&mut self, at: V3, height: f64, text: &str) {
        self.layer("NOTES");
        let mut coded = String::new();
        for c in text.chars() {
            match c {
                'Ø' => coded.push_str("%%c"),
                ' '..='~' => coded.push(c),
                _ => {
                    let _ = write!(coded, "\\U+{:04X}", c as u32);
                }
            }
        }
        let n = Self::num;
        let _ = write!(self.entities, "0\nTEXT\n8\nNOTES\n10\n{}\n20\n{}\n40\n{}\n1\n{coded}\n", n(at.x), n(at.y), n(height));
    }

    fn finish(self) -> String {
        let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n");
        let _ = write!(out, "70\n{}\n", self.layers.len());
        for (name, color) in &self.layers {
            let _ = write!(out, "0\nLAYER\n2\n{name}\n70\n0\n62\n{color}\n6\nCONTINUOUS\n");
        }
        out + "0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n" + &self.entities + "0\nENDSEC\n0\nEOF\n"
    }
}

/// What a hole is for, from its diameter: a thread or a plain hole.
fn meaning(r: f64) -> String {
    let d = 2.0 * r;
    match [M2, M3, M4, M5, M6, M8].iter().find(|m| (m.tap - d).abs() < 1e-6) {
        Some(m) => format!("M{}", m.d),
        None => format!("Ø{}", plain(d, 2)),
    }
}

/// Drawing of a machined plate. Nothing for parts that are only cut to length.
pub fn drawing(part: &Part) -> Option<String> {
    let b = part.body.as_ref().filter(|b| !b.outline.0.is_empty() && b.inner.is_empty())?;
    let mut d = Dxf { entities: String::new(), layers: BTreeMap::new() };
    d.path("OUTLINE", &b.outline);
    let mut notes: BTreeMap<String, usize> = BTreeMap::new();
    for c in &b.cuts {
        let along = c.dir.dot(b.frame.z);
        let last = c.steps.len() - 1;
        let describe = |i: usize, (bore, z): &(Bore, [f64; 2])| {
            let deep = z[1];
            let what = if bore.wide != V3::ZERO {
                format!("{}×{} R{}", plain(2.0 * (bore.half.norm() + bore.r), 2), plain(2.0 * (bore.wide.norm() + bore.r), 2), bore.r)
            } else if bore.half != V3::ZERO {
                format!("長孔 {}×{}", plain(2.0 * bore.r, 2), plain(2.0 * (bore.half.norm() + bore.r), 2))
            } else {
                meaning(bore.r)
            };
            if i == last && c.through { format!("{what} 貫穿") } else { format!("{what} 深 {}", plain(deep, 2)) }
        };
        let text = c.steps.iter().enumerate().map(|(i, s)| describe(i, s)).collect::<Vec<_>>().join(" ＋ ");
        let side = if along < -0.5 { "" } else if along > 0.5 { "（背面）" } else { "（側面，位置見 STEP）" };
        *notes.entry(format!("{text}{side}")).or_default() += 1;
        if along.abs() < 0.5 {
            continue;
        }
        let at = c.at - b.frame.o;
        let at = v2(at.dot(b.frame.x), at.dot(b.frame.y));
        let back = if along > 0.0 { "_BACK" } else { "" };
        for (i, (bore, z)) in c.steps.iter().enumerate() {
            let layer = if i == last && c.through {
                "THRU".into()
            } else {
                format!("{}_{}{back}", if i == last { "BLIND" } else { "CBORE" }, plain(z[1], 2).replace('.', "_"))
            };
            d.path(&layer, &bore.path(&b.frame).moved(at));
        }
    }
    let points = b.outline.polyline(0.5);
    let left = points.iter().map(|p| p.x).fold(f64::MAX, f64::min);
    let low = points.iter().map(|p| p.y).fold(f64::MAX, f64::min);
    let h = 3.5;
    let title = format!("{}  {}  厚 {}", part.name, part.spec, plain(b.z[1] - b.z[0], 2));
    let lines = std::iter::once(title).chain(notes.iter().map(|(t, n)| format!("{n}× {t}")));
    for (i, line) in lines.enumerate() {
        d.text(v2(left, low - (i as f64 + 2.0) * 1.7 * h), h, &line);
    }
    Some(d.finish())
}
