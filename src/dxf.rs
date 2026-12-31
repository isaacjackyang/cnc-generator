//! Drawings of the machined plates as DXF files (R12), one plate per file, in mm.
//!
//! Every depth has a layer of its own, so that a CAM program can take them apart: OUTLINE, THRU, `BLIND_<depth>` and `CBORE_<depth>`,
//! with `_BACK` for holes from the lower side. Taps and dowels use TAP_M… and PIN_… layers.
//! Raised guide datums have projection lines on `SHOULDER_<height>`, root clearance on
//! `RELIEF_<height>` and a separate YZ end view on `SECTION`.
//! Edge drilling is located on NOTES, never projected as a face cut.

use crate::asm::Part;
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
            "SECTION" => 6,
            n if n.starts_with("SHOULDER_") => 4,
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

/// Entry coordinates in the drawing's own axes, including plates drawn on YZ or XZ.
fn side_entry(frame: Frame, back: f64, at: V3, dir: V3) -> String {
    let p = at - frame.o;
    let (dx, dy) = (dir.dot(frame.x), dir.dot(frame.y));
    let side = if dx.abs() > 1.0 - 1e-8 {
        if dx > 0.0 { "左側" } else { "右側" }.to_string()
    } else if dy.abs() > 1.0 - 1e-8 {
        if dy > 0.0 { "下側" } else { "上側" }.to_string()
    } else {
        format!("鑽向 ({}, {}, {})", plain(dx, 5), plain(dy, 5), plain(dir.dot(frame.z), 5))
    };
    format!("{side}  X={}  Y={}  Z={}", plain(p.dot(frame.x), 5), plain(p.dot(frame.y), 5), plain(p.dot(frame.z) - back, 5))
}

/// Drawing of a machined plate. Nothing for parts that are only cut to length.
pub fn drawing(part: &Part) -> Option<String> {
    let b = part.body.as_ref().filter(|b| !b.outline.0.is_empty() && b.inner.is_empty())?;
    let mut d = Dxf { entities: String::new(), layers: BTreeMap::new() };
    d.path("OUTLINE", &b.outline);
    let mut notes: BTreeMap<String, usize> = BTreeMap::new();
    let mut side_holes = Vec::new();
    for c in &b.cuts {
        let along = c.dir.dot(b.frame.z);
        let last = c.steps.len() - 1;
        let describe = |i: usize, (bore, z): &(Bore, [f64; 2])| {
            let deep = z[1];
            let what = if c.locating_pin {
                format!("定位銷 PIN Ø{}", plain(2.0 * bore.r, 3))
            } else if i == last && let Some(thread) = c.thread_mm {
                format!("M{} 攻牙，底孔 Ø{}", plain(thread, 3), plain(2.0 * bore.r, 4))
            } else if bore.wide != V3::ZERO {
                format!("{}×{} R{}", plain(2.0 * (bore.half.norm() + bore.r), 2), plain(2.0 * (bore.wide.norm() + bore.r), 2), bore.r)
            } else if bore.half != V3::ZERO {
                format!("長孔 {}×{}", plain(2.0 * bore.r, 2), plain(2.0 * (bore.half.norm() + bore.r), 2))
            } else {
                format!("Ø{}", plain(2.0 * bore.r, 4))
            };
            if i == last && c.through { format!("{what} 貫穿") } else { format!("{what} 深 {}", plain(deep, 4)) }
        };
        let text = c.steps.iter().enumerate().map(|(i, s)| describe(i, s)).collect::<Vec<_>>().join(" ＋ ");
        if along.abs() < 0.5 {
            let entry = side_entry(b.frame, b.z[0], c.at, c.dir);
            side_holes.push(format!("{entry}  {text}"));
            continue;
        }
        let side = if along > 0.5 { "（背面）" } else { "" };
        *notes.entry(format!("{text}{side}")).or_default() += 1;
        let at = c.at - b.frame.o;
        let at = v2(at.dot(b.frame.x), at.dot(b.frame.y));
        let back = if along > 0.0 { "_BACK" } else { "" };
        for (i, (bore, z)) in c.steps.iter().enumerate() {
            let layer = if c.locating_pin {
                format!("PIN_{}{back}", plain(z[1], 4).replace('.', "_"))
            } else if i == last && let Some(thread) = c.thread_mm {
                let depth = if c.through { "THRU".into() } else { plain(z[1], 4).replace('.', "_") };
                format!("TAP_M{thread}_{depth}{back}")
            } else if i == last && c.through {
                "THRU".into()
            } else {
                format!("{}_{}{back}", if i == last { "BLIND" } else { "CBORE" }, plain(z[1], 4).replace('.', "_"))
            };
            d.path(&layer, &bore.path(&b.frame).moved(at));
        }
    }
    let points = b.outline.polyline(0.5);
    let left = points.iter().map(|p| p.x).fold(f64::MAX, f64::min);
    let low = points.iter().map(|p| p.y).fold(f64::MAX, f64::min);
    let h = 3.5;
    if let Some(section) = &b.end_section {
        let right = points.iter().map(|p| p.x).fold(f64::MIN, f64::max);
        let [start, end] = b.rib_x.unwrap_or([left, right]);
        let high = points.iter().map(|p| p.y).fold(f64::MIN, f64::max);
        let top = section.0.iter().map(|s| s.start().y).fold(0.0, f64::max);
        let layer = format!("SHOULDER_{}", plain(top, 3).replace('.', "_"));
        // Project each full raised span. An undercut narrows the foot, not the visible shoulder.
        let profile: Vec<_> = section.0.iter().map(Seg::start).collect();
        for raised in profile.split(|p| p.y <= 0.0).filter(|span| !span.is_empty()) {
            let (a, b) = raised.iter().fold((high, low), |(a, b), p| (a.min(p.x), b.max(p.x)));
            for y in [a, b] {
                d.path(&layer, &Path(vec![Seg::Line { a: v2(start, y), b: v2(end, y) }]));
            }
            for x in [start, end] {
                if (x - left).abs() < 1e-8 || (x - right).abs() < 1e-8 { continue; }
                d.path(&layer, &Path(vec![Seg::Line { a: v2(x, a), b: v2(x, b) }]));
            }
        }
        let datum = high + 15.0 - b.z[0];
        d.path("SECTION", &section.clone().moved(v2(0.0, datum)));
        d.text(v2(low, datum + top + 4.0), h, "底板端面 Y-Z（孔省略）  承靠邊保留凸起，正面孔深自導軌安裝面起算");
    }
    if let Some((rib, drop)) = &b.back_rib {
        let layer = format!("SHOULDER_{}_BACK", plain(*drop, 3).replace('.', "_"));
        d.path(&layer, rib);
        let high = points.iter().map(|p| p.y).fold(f64::MIN, f64::max);
        let y = high + 15.0 + drop;
        let top = y + b.z[1] - b.z[0];
        let (a, c) = rib.0.iter().map(|s| s.start().y).fold((high, low), |(a, b), v| (a.min(v), b.max(v)));
        let mut section = vec![v2(low, y)];
        if let Some(relief) = b.reliefs.first() {
            let [contact, root] = relief.y;
            let far = if root > contact { c } else { a };
            let mut profile = [v2(root, y), v2(root, y - relief.height), v2(contact, y - relief.height),
                v2(contact, y - drop), v2(far, y - drop), v2(far, y)];
            if root < contact { profile.reverse(); }
            section.extend(profile);
        } else {
            section.extend([v2(a, y), v2(a, y - drop), v2(c, y - drop), v2(c, y)]);
        }
        section.extend([v2(high, y), v2(high, top), v2(low, top)]);
        d.path("SECTION", &Path::polygon(&section));
        d.text(v2(low, top + 4.0), h, "滑台板 Y-Z 剖面（孔省略）  背面保留滑塊承靠凸邊，背面孔深自滑台底面起算");
    }
    for relief in &b.reliefs {
        let back = if relief.back { "_BACK" } else { "" };
        let layer = format!("RELIEF_{}{back}", plain(relief.height, 4).replace('.', "_"));
        let [start, end] = relief.x;
        let [a, c] = relief.y;
        d.path(&layer, &Path::polygon(&[v2(start, a), v2(start, c), v2(end, c), v2(end, a)]));
    }
    let thickness = if b.end_section.is_some() { "安裝面以下厚" } else if b.back_rib.is_some() { "本體厚" } else { "厚" };
    let title = format!("{}  {}  {thickness} {}", part.name, part.spec, plain(b.z[1] - b.z[0], 2));
    let datum = (!side_holes.is_empty()).then(|| "側孔入口（mm）  X、Y 採圖面座標，Z 從背面朝正面量".to_string());
    let lines = std::iter::once(title).chain(b.machining_notes.iter().cloned())
        .chain(notes.iter().map(|(t, n)| format!("{n}× {t}"))).chain(datum).chain(side_holes);
    for (i, line) in lines.enumerate() {
        d.text(v2(left, low - (i as f64 + 2.0) * 1.7 * h), h, &line);
    }
    Some(d.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_tap_entries_use_the_drawing_axes_and_the_back_as_depth_datum() {
        let xy = across(V3::Z);
        assert_eq!(side_entry(xy, 38.0, v3(-52.5, -21.25, 43.0), V3::X), "左側  X=-52.5  Y=-21.25  Z=5");
        assert_eq!(side_entry(xy, 38.0, v3(52.5, 21.25, 43.0), -V3::X), "右側  X=52.5  Y=21.25  Z=5");
        let yz = across(V3::X);
        assert_eq!(side_entry(yz, -220.0, v3(-214.0, -16.0, 40.5), -V3::Z), "上側  X=-16  Y=40.5  Z=6");
    }
}
