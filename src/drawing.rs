//! Orthographic part drawings shared by SVG and PDF. Coordinates on a
//! sheet are millimeters in the A4 layout, with positive y down the page.
//! A3 magnifies all views, text, margins and line weights alike.
use crate::asm::Part;
use crate::geom::{V3, plain, v2, v3};
use crate::machine::Machine;
use crate::office::escape;
use crate::solids::{Body, Cut};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type Edge = [V3; 2];
type Triangle = [V3; 3];
type Color = [u8; 3];
const INK: Color = [24, 44, 64];
const BLUE: Color = [20, 93, 155];
const TEAL: Color = [3, 112, 105];
const FAINT: Color = [154, 170, 187];
const GRID: Color = [213, 224, 233];
const ICE: Color = [239, 245, 249];
const WHITE: Color = [255; 3];

fn ll(x: f64, y: f64, a: f64, b: f64) -> Edge {
    [v2(x, y), v2(a, b)]
}
fn num(a: f64) -> String {
    plain(a, 4)
}
fn paper(a3: bool) -> (f64, f64) {
    if a3 { (420.0, 297.0) } else { (297.0, 210.0) }
}
fn ratio(a3: bool) -> f64 {
    paper(a3).1 / 210.0
}
fn hex([r, g, b]: Color) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn rgb([r, g, b]: Color) -> String {
    format!("{:.3} {:.3} {:.3}", r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

struct Label {
    x: f64,
    y: f64,
    h: f64,
    width: f64,
    color: Color,
    text: String,
}

#[derive(Default)]
struct Page {
    lines: String,
    pdf: String,
    labels: Vec<Label>,
    outlines: Vec<Edge>,
}

impl Page {
    fn fill(&mut self, x: f64, y: f64, w: f64, h: f64, color: Color) {
        let _ = writeln!(self.lines, r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{}"/>"#, hex(color));
        let _ = writeln!(self.pdf, "{} rg {x} {y} {w} {h} re f", rgb(color));
    }

    fn draw(&mut self, edges: &[Edge], color: Color, width: f64, dashed: bool) {
        if edges.is_empty() {
            return;
        }
        let dash = if dashed { " stroke-dasharray=\"1.3 0.8\"" } else { "" };
        let _ = write!(self.lines, r#"<path stroke="{}" stroke-width="{width}"{dash} d=""#, hex(color));
        let _ = writeln!(self.pdf, "{} RG {width} w [{}] 0 d", rgb(color), if dashed { "1.3 0.8" } else { "" });
        for [a, b] in edges {
            let _ = write!(self.lines, "M{:.3} {:.3}L{:.3} {:.3}", a.x, a.y, b.x, b.y);
            let _ = writeln!(self.pdf, "{:.3} {:.3} m {:.3} {:.3} l", a.x, a.y, b.x, b.y);
        }
        self.lines.push_str("\"/>\n");
        self.pdf.push_str("S\n");
    }

    fn label(&mut self, x: f64, y: f64, h: f64, max: f64, color: Color, text: impl AsRef<str>) {
        let text = text.as_ref();
        if text.is_empty() {
            return;
        }
        let span: f64 = text
            .chars()
            .map(|c| {
                if !c.is_ascii() {
                    1.0
                } else if "iI.,:; !".contains(c) {
                    0.31
                } else {
                    0.58
                }
            })
            .sum();
        let width = max.min(span * h);
        self.labels.push(Label { x, y, h, width, color, text: text.to_owned() });
    }

    fn svg(&self, a3: bool) -> String {
        let (w, h) = paper(a3);
        let mut out = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 297 210">
<rect width="297" height="210" fill="white"/>
<g fill="none" stroke-linecap="round" stroke-linejoin="round">
{}</g>
<g font-family="Microsoft JhengHei, PingFang TC, Noto Sans CJK TC, Arial, sans-serif">
"#,
            self.lines
        );
        for Label { x, y, h, width, color, text } in &self.labels {
            let _ = writeln!(
                out,
                r#"<text x="{x}" y="{y}" font-size="{h}" fill="{}" textLength="{width}" lengthAdjust="spacingAndGlyphs">{}</text>"#,
                hex(*color),
                escape(text)
            );
        }
        out.push_str("</g>\n</svg>\n");
        out
    }

    fn dim(&mut self, a: V3, b: V3, value: f64, vertical: bool) {
        let dir = if vertical { V3::Y } else { V3::X };
        let out = if vertical { V3::X } else { V3::Y };
        let [p, q] = [a, b].map(|c| c + out * 5.0);
        let mut lines = vec![[a + out, p + out], [b + out, q + out], [p, q]];
        let small = p.dist(q) < 8.0;
        for (at, side) in [(p, 1.0), (q, -1.0)] {
            let arrow = if small { at - dir * (side * 1.8) } else { at + dir * (side * 1.8) };
            lines.extend([[at, arrow + out * 0.5], [at, arrow - out * 0.5]]);
            if small {
                lines.push([at, at - dir * (side * 3.0)]);
            }
        }
        self.draw(&lines, BLUE, 0.16, false);
        let mid = (p + q) * 0.5;
        if vertical {
            self.label(mid.x + 1.4, mid.y + 0.9, 2.6, 14.0, BLUE, num(value));
        } else {
            let text = num(value);
            let width = (text.len() as f64 * 1.4).min(20.0);
            self.label(mid.x - 0.5 * width, mid.y + 3.8, 2.6, 20.0, BLUE, text);
        }
    }
}

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

struct View {
    origin: V3,
    scale: f64,
}

impl View {
    fn at(&self, p: V3) -> V3 {
        self.origin + v2(p.x * self.scale, -p.y * self.scale)
    }

    fn new(page: &mut Page, area: Rect, lo: V3, hi: V3, caption: &str, a3: bool) -> Self {
        let size = hi - lo;
        let fit = ((area.w - 28.0) / size.x).min((area.h - 26.0) / size.y) * ratio(a3);
        let mut d = 1.0;
        while 1.0 / d > fit {
            d *= 10.0;
        }
        let choices = [10., 5., 4., 2.5, 2., 1.];
        let actual = choices.into_iter().map(|v| v / d).find(|s| *s <= fit).unwrap_or(1.0 / d);
        let scale = actual / ratio(a3);
        let mid = v2(area.x + area.w * 0.5 - 7.5, area.y + area.h * 0.5 - 1.0);
        let view = Self { scale, origin: mid - v2(hi.x + lo.x, -hi.y - lo.y) * (scale * 0.5) };
        let text = if actual < 1.0 { format!("1 : {}", num(1.0 / actual)) } else { format!("{} : 1", num(actual)) };
        page.label(area.x + 3.0, area.y + 5.0, 2.75, area.w - 25.0, TEAL, caption);
        page.label(area.x + area.w - 19.0, area.y + 5.0, 2.55, 16.0, BLUE, text);
        let p = view.at(lo);
        let q = view.at(hi);
        let corner = v2(q.x, p.y);
        page.dim(p, corner, size.x, false);
        page.dim(q, corner, size.y, true);
        view
    }
}

fn bounds(points: impl Iterator<Item = V3>) -> (V3, V3) {
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for p in points {
        lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    (lo, hi)
}

/// Clip the parameter interval of an edge to a positive linear half-space.
fn clip(range: &mut [f64; 2], a: f64, b: f64) -> bool {
    if a < 0.0 && b < 0.0 {
        return false;
    }
    if a < 0.0 {
        range[0] = range[0].max(a / (a - b));
    }
    if b < 0.0 {
        range[1] = range[1].min(a / (a - b));
    }
    range[0] < range[1] - 1e-9
}

// Each front triangle hides only the part of a projected line which is
// both inside the triangle boundary and strictly behind its plane.
fn hidden([p, q]: Edge, [a, b, c]: Triangle) -> Option<[f64; 2]> {
    let normal = (b - a).cross(c - a);
    let mut range = [0.0, 1.0];
    let depth = |v| (a - v).dot(normal) - 1e-6 * normal.norm();
    if !clip(&mut range, depth(p), depth(q)) {
        return None;
    }
    for (r, s) in [(a, b), (b, c), (c, a)] {
        let side = |v| (s - r).cross(v - r).z;
        if !clip(&mut range, side(p), side(q)) {
            return None;
        }
    }
    Some(range)
}

type Key = [i64; 3];
fn key(v: V3) -> Key {
    [v.x, v.y, v.z].map(|q| (q * 1e6).round() as i64)
}

/// Project creases and silhouettes, including the tangent generators of
/// cylindrical surfaces. A small tile index limits the hidden-line tests.
fn orthographic(page: &mut Page, tris: &[Triangle], area: Rect, caption: &str, project: fn(V3) -> V3, a3: bool) -> View {
    const N: usize = 22;
    let tris: Vec<Triangle> = tris.iter().map(|t| t.map(project)).collect();
    let (lo, hi) = bounds(tris.iter().flatten().copied());
    let view = View::new(page, area, lo, hi, caption, a3);
    let cells = |a: V3, b: V3| {
        let x = |v: f64| (((v - lo.x) / (hi.x - lo.x) * N as f64) as usize).min(N - 1);
        let y = |v: f64| (((v - lo.y) / (hi.y - lo.y) * N as f64) as usize).min(N - 1);
        let (y0, y1) = (y(a.y), y(b.y));
        (x(a.x)..=x(b.x)).flat_map(move |i| (y0..=y1).map(move |j| N * i + j))
    };
    let mut tiles = vec![Vec::new(); N * N];
    let mut adjacent = BTreeMap::new();
    let mut edges = Vec::new();
    for (i, &[a, b, c]) in tris.iter().enumerate() {
        let normal = (b - a).cross(c - a).normalized();
        if normal.z > 1e-8 {
            let (l, h) = bounds([a, b, c].into_iter());
            for tile in cells(l, h) {
                tiles[tile].push(i);
            }
        }
        for (p, q) in [(a, b), (b, c), (c, a)] {
            if (p - q).xy_norm() < 1e-7 {
                continue;
            }
            let (l, h) = (key(p), key(q));
            let pair = if l < h { (l, h) } else { (h, l) };
            if let Some(other) = adjacent.remove(&pair) {
                let other: V3 = other;
                if (other.z > 1e-8) != (normal.z > 1e-8) || other.dot(normal) < 0.98 {
                    edges.push([p, q]);
                }
            } else {
                adjacent.insert(pair, normal);
            }
        }
    }
    let mut seen = vec![usize::MAX; tris.len()];
    let mut solid = Vec::new();
    let mut dashed = Vec::new();
    let mut segments = Vec::new();
    for (id, &edge) in edges.iter().enumerate() {
        let (l, h) = bounds(edge.into_iter());
        segments.clear();
        for tile in cells(l, h) {
            for &i in &tiles[tile] {
                if seen[i] == id {
                    continue;
                }
                seen[i] = id;
                if let Some(uv) = hidden(edge, tris[i]) {
                    segments.push(uv);
                }
            }
        }
        segments.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
        let at = |t| view.at(edge[0].lerp(edge[1], t));
        let mut t = 0.0;
        for &[u, v] in &segments {
            if u > t {
                solid.push([at(t), at(u)]);
            }
            if v > t {
                dashed.push([at(u.max(t)), at(v)]);
            }
            t = v.max(t);
        }
        if t < 1.0 {
            solid.push([at(t), at(1.0)]);
        }
    }
    page.draw(&dashed, FAINT, 0.12, true);
    page.draw(&solid, INK, 0.26, false);
    page.outlines.extend(solid);
    view
}

/// Intersect the actual solid at a transverse plane, including blind holes,
/// seating shoulders and undercuts. Pair hatch crossings by even/odd parity
/// so internal voids stay white without having to reconstruct face loops.
fn section(page: &mut Page, tris: &[Triangle], area: Rect, plane: f64, a3: bool) {
    let mut outline = Vec::new();
    for &[a, b, c] in tris {
        let mut previous = None;
        for (p, q) in [(a, b), (b, c), (c, a)] {
            if (p.x < plane) != (q.x < plane) {
                let r = p.lerp(q, (plane - p.x) / (q.x - p.x));
                let at = v2(r.y, r.z);
                if let Some(from) = previous {
                    outline.push([from, at]);
                }
                previous = Some(at);
            }
        }
    }
    let (lo, hi) = bounds(outline.iter().flatten().copied());
    if lo.x >= hi.x || lo.y >= hi.y {
        page.label(area.x + 4.0, area.y + 6.0, 2.8, area.w - 8.0, TEAL, "A–A 剖切面未穿過材料");
        return;
    }
    let view = View::new(page, area, lo, hi, &format!("A–A  剖面   X = {}", num(plane)), a3);
    for pair in &mut outline {
        *pair = pair.map(|p| view.at(p));
    }
    let mut hatch = Vec::new();
    let mut y = area.x + area.y;
    while y < area.x + area.y + area.w + area.h {
        let mut line = Vec::new();
        for &[a, b] in &outline {
            let (p, q) = (a.x + a.y, b.x + b.y);
            if (p < y) != (q < y) {
                line.push(a.lerp(b, (y - p) / (q - p)));
            }
        }
        line.sort_unstable_by(|p, q| p.x.total_cmp(&q.x));
        for w in line.chunks_exact(2) {
            hatch.push([w[0], w[1]]);
        }
        y += 2.5;
    }
    page.draw(&hatch, FAINT, 0.14, false);
    page.draw(&outline, INK, 0.26, false);
}

fn local(b: &Body, point: V3) -> V3 {
    let f = &b.frame;
    let a = point - f.o;
    v3(a.dot(f.x), a.dot(f.y), a.dot(f.z) - b.z[0])
}

struct Hole {
    at: V3,
    dir: V3,
    face: String,
    detail: String,
    radius: f64,
}

fn hole(body: &Body, cut: &Cut) -> Hole {
    let d = cut.dir;
    let dir = v3(d.dot(body.frame.x), d.dot(body.frame.y), d.dot(body.frame.z));
    let face = if dir.z < -0.999999 {
        "正面  -Z".to_string()
    } else if dir.z > 0.999999 {
        "背面  +Z".to_string()
    } else if dir.x < -0.999999 {
        "右側  -X".to_string()
    } else if dir.x > 0.999999 {
        "左側  +X".to_string()
    } else if dir.y < -0.999999 {
        "上側  -Y".to_string()
    } else if dir.y > 0.999999 {
        "下側  +Y".to_string()
    } else {
        format!("({},{},{})", num(dir.x), num(dir.y), num(dir.z))
    };
    let detail = cut
        .steps
        .iter()
        .enumerate()
        .map(|(i, (b, z))| {
            let last = i + 1 == cut.steps.len();
            let diameter = num(2.0 * b.r);
            let kind = if last && let Some(mt) = cut.thread_mm {
                format!("M{} 攻牙  底孔 Ø{}", num(mt), diameter)
            } else if cut.locating_pin {
                format!("PIN Ø{diameter}")
            } else if b.wide != V3::ZERO {
                format!("窗口 {} × {} R{}", num(2.0 * (b.r + b.half.norm())), num(2.0 * (b.r + b.wide.norm())), num(b.r))
            } else if b.half != V3::ZERO {
                format!("長孔 {} × {}", diameter, num(2.0 * (b.r + b.half.norm())))
            } else if !last {
                format!("沉孔 Ø{diameter}")
            } else {
                format!("Ø{diameter}")
            };
            if last && cut.through { format!("{kind} 貫穿") } else { format!("{kind} 深 {}", num(z[1])) }
        })
        .collect::<Vec<_>>()
        .join("  /  ");
    let radius = cut.steps.iter().map(|(b, _)| b.r + b.half.norm() + b.wide.norm()).fold(0.0, f64::max);
    Hole { at: local(body, cut.at), dir, face, detail, radius }
}

fn tags(page: &mut Page, holes: &[Hole], area: Rect, view: &View, z: usize, project: fn(V3) -> V3) {
    let mut occupied: Vec<V3> = Vec::new();
    let mut marks = Vec::new();
    for (i, hole) in holes.iter().enumerate() {
        if [hole.dir.x, hole.dir.y, hole.dir.z][z].abs() < 0.999999 {
            continue;
        }
        let at = view.at(project(hole.at));
        let size = (hole.radius * view.scale + 0.5).clamp(0.8, 3.8);
        for dir in [V3::X, V3::Y] {
            marks.push([at - dir * size, at + dir * size]);
        }
        let start = hole.radius * view.scale + 0.6;
        let width = (1.044 * format!("H{:02}", i + 1).len() as f64).min(5.4);
        let left = -start - width;
        let choices = [
            v2(start, -0.8), v2(start, 2.4), v2(left, -0.8), v2(left, 2.4),
            v2(start, 0.8), v2(left, 0.8),
        ];
        let mut chosen = None;
        for delta in choices {
            let p = at + delta;
            if p.x < area.x + 1.0 || p.x > area.x + area.w - 7.0 || p.y < area.y + 8.0 || p.y > area.y + area.h - 7.0 {
                continue;
            }
            if occupied.iter().any(|q| (p.x - q.x).abs() < 6.1 && (p.y - q.y).abs() < 2.4) {
                continue;
            }
            // Prefer clear space, retaining a label even in crowded projections.
            let crosses = page.outlines.iter().any(|[a, b]| {
                a.x.max(b.x) >= p.x - 0.25 && a.x.min(b.x) <= p.x + width + 0.25
                    && a.y.max(b.y) >= p.y - 1.85 && a.y.min(b.y) <= p.y + 0.35
            });
            if !crosses {
                chosen = Some(p);
                break;
            }
            chosen.get_or_insert(p);
        }
        if let Some(p) = chosen {
            page.label(p.x, p.y, 1.8, 5.4, TEAL, format!("H{:02}", i + 1));
            occupied.push(p);
        }
    }
    page.draw(&marks, TEAL, 0.11, false);
}

const PER_PAGE: usize = 20;

fn frame(page: &mut Page, p: &Part, stem: &str, count: usize, no: usize, total: usize, a3: bool) {
    page.fill(7.0, 7.0, 283.0, 13.0, INK);
    page.fill(7.0, 7.0, 1.8, 13.0, TEAL);
    page.label(11.0, 15.4, 4.4, 110.0, WHITE, &p.name);
    page.label(130.0, 15.0, 3.2, 107.0, WHITE, format!("圖號   {stem}"));
    page.label(249.0, 15.0, 3.2, 37.0, WHITE, format!("{}   /   {:02} – {:02}", if a3 { "A3" } else { "A4" }, no, total));
    page.fill(7.0, 183.0, 283.0, 8.0, ICE);
    page.draw(
        &[
            ll(7., 7., 290., 7.),
            ll(7., 7., 7., 203.),
            ll(290., 7., 290., 203.),
            ll(7., 203., 290., 203.),
            ll(7., 20., 290., 20.),
            ll(7., 183., 290., 183.),
            ll(7., 191., 290., 191.),
            ll(139., 183., 139., 203.),
            ll(199., 183., 199., 203.),
            ll(237., 183., 237., 203.),
        ],
        INK,
        0.28,
        false,
    );
    for (x, title) in [(10., "規格  /  mm"), (142., "材料"), (202., "數量及單重"), (240., "版次  /  校核")] {
        page.label(x, 188.5, 2.8, 40.0, BLUE, title);
    }
    page.label(10., 198.1, 2.75, 125., INK, &p.spec);
    page.label(142., 198.1, 3.0, 54., INK, p.material.label_zh());
    page.label(202., 198.1, 2.75, 32., INK, format!("{count} 件   {} kg", num(p.mass())));
    page.label(240., 198.1, 2.85, 46., INK, "______    /    __________");
}

fn view_page(page: &mut Page, part: &Part, body: &Body, holes: &[Hole], a3: bool) {
    // The STEP part was recentered using B-rep vertices in Assembly::finish.
    // Recover its machining frame, also used for all DXF coordinates.
    let (a, b) = bounds(body.solid.vertices.iter().copied());
    let center = (a + b) * 0.5;
    let tris: Vec<_> = part.mesh.triangles().map(|t| t.map(|p| local(body, p + center))).collect();
    let (lo, hi) = bounds(tris.iter().flatten().copied());
    let size = hi - lo;
    let plan = Rect { x: 7., y: 20., w: 188., h: 85. };
    let side = Rect { x: 195., y: 20., w: 95., h: 85. };
    let front = Rect { x: 7., y: 105., w: 188., h: 49. };
    let cut = Rect { x: 195., y: 105., w: 95., h: 49. };
    page.draw(&[ll(7., 105., 290., 105.), ll(195., 20., 195., 154.), ll(7., 154., 290., 154.)], GRID, 0.23, false);
    let center_x = (lo.x + hi.x) * 0.5;
    let x = holes
        .iter()
        .filter(|h| h.dir.z.abs() > 0.999 && (h.at.x - center_x).abs() < size.x * 0.40)
        .map(|h| h.at.x)
        .min_by(|a, b| (a - center_x).abs().total_cmp(&(b - center_x).abs()))
        .unwrap_or(center_x);
    let xy = orthographic(page, &tris, plan, "01  上視圖    X / Y    自 +Z 看", |p| p, a3);
    let yz = orthographic(page, &tris, side, "02  右視圖    Y / Z    自 +X 看", |p| v3(p.y, p.z, p.x), a3);
    let xz = orthographic(page, &tris, front, "03  前視圖    X / Z    自 -Y 看", |p| v3(p.x, p.z, -p.y), a3);
    section(page, &tris, cut, x, a3);
    tags(page, holes, plan, &xy, 2, |p| p);
    tags(page, holes, side, &yz, 0, |p| v2(p.y, p.z));
    tags(page, holes, front, &xz, 1, |p| v2(p.x, p.z));
    let p = xy.at(v2(x, hi.y)) - V3::Y * 1.6;
    let q = xy.at(v2(x, lo.y)) + V3::Y * 1.6;
    page.draw(&[[p, q]], TEAL, 0.2, true);
    for point in [p, q] {
        page.label(point.x + 0.65, point.y + 0.7, 2.2, 4., TEAL, "A");
        page.draw(&[[point, point - v2(1.5, 0.5)], [point, point - v2(1.5, -0.5)]], TEAL, 0.2, false);
    }
    page.draw(&[ll(105., 154., 105., 183.)], GRID, 0.2, false);
    page.label(10., 159.3, 2.85, 92., BLUE, "尺寸基準   /   單位 mm");
    page.label(10., 165.4, 2.85, 92., INK, format!("外包尺寸   {} × {} × {}", num(size.x), num(size.y), num(size.z)));
    page.label(10., 171.3, 2.7, 92., INK, format!("左下角   X = {}    Y = {}", num(lo.x), num(lo.y)));
    page.label(10., 177.4, 2.7, 92., INK, format!("背面 Z = 0    正面 Z = {}    孔位 {} 處", num(body.z[1] - body.z[0]), holes.len()));
    page.label(108., 159.3, 2.85, 178., BLUE, "加工註記   /   各視圖獨立比例，以標註、孔位表及 STEP 為準");
    if body.machining_notes.is_empty() {
        page.label(108., 165.4, 2.65, 176., INK, "深度自進刀面起算。螺牙規格依孔位表，孔徑為底孔尺寸。未指定公差請於加工前確認。");
        page.label(108., 171.3, 2.65, 176., INK, "座標沿用加工件圖面方向，正面及背面共用原點。虛線表示遮蔽邊。");
    } else {
        for (i, note) in body.machining_notes.iter().enumerate() {
            page.label(108., 164. + 4.0 * i as f64, 2.65, 176., INK, note);
        }
    }
}

fn table(page: &mut Page, holes: &[Hole], first: usize) {
    page.label(11., 27., 3.45, 50., TEAL, "孔位表   /   mm");
    page.label(65., 27., 2.65, 218., INK, "X、Y 依上視圖，Z 從背面起算。各列為孔口座標，正負方向表示鑽入方向。各階深度從同一孔口起算。");
    page.fill(7., 31., 283., 8., ICE);
    let columns = [7., 28., 63., 96., 129., 162., 290.];
    for (i, s) in ["編號", "進刀面 / 鑽向", "X", "Y", "Z", "孔型、牙規、直徑與深度"].iter().enumerate() {
        page.label(columns[i] + 2.6, 36.4, 2.9, columns[i + 1] - columns[i] - 5.0, BLUE, s);
    }
    let mut rules = Vec::new();
    for (i, h) in holes.iter().enumerate() {
        let y = 39.0 + i as f64 * 7.0;
        if i % 2 == 1 {
            page.fill(7.0, y, 283., 7., [247, 249, 251]);
        }
        let cells = [format!("H{:02}", first + i + 1), h.face.clone(), num(h.at.x), num(h.at.y), num(h.at.z), h.detail.clone()];
        for (k, s) in cells.iter().enumerate() {
            page.label(columns[k] + 2.6, y + 4.7, 2.85, columns[k + 1] - columns[k] - 5.0, if k == 0 { TEAL } else { INK }, s);
        }
        rules.push(ll(7., y, 290., y));
    }
    let bottom = 39.0 + 7.0 * holes.len() as f64;
    rules.push(ll(7., bottom, 290., bottom));
    for &x in &columns[1..6] {
        rules.push(ll(x, 31., x, bottom));
    }
    page.draw(&rules, GRID, 0.18, false);
}

// Write the paths for just the glyphs used on these pages. A Type 3
// subset with a ToUnicode table keeps the dimensions and hole list
// searchable and printable on machines with no Chinese font installed.
#[derive(Default)]
struct Outline {
    path: String,
    last: (f32, f32),
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let _ = writeln!(self.path, "{x} {y} m");
        self.last = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let _ = writeln!(self.path, "{x} {y} l");
        self.last = (x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b) = self.last;
        self.curve_to((a + 2. * x1) / 3., (b + 2. * y1) / 3., (x + 2. * x1) / 3., (y + 2. * y1) / 3., x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let _ = writeln!(self.path, "{x1:.2} {y1:.2} {x2:.2} {y2:.2} {x:.2} {y:.2} c");
        self.last = (x, y);
    }
    fn close(&mut self) {
        self.path.push_str("h\n");
    }
}

#[derive(Default)]
struct Pdf(Vec<String>);

impl Pdf {
    fn object(&mut self, data: String) -> usize {
        self.0.push(data);
        self.0.len()
    }

    fn stream(&mut self, data: String) -> usize {
        self.object(format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len()))
    }

    fn finish(self) -> Vec<u8> {
        let mut out = "%PDF-1.4\n".to_string();
        let mut xref = Vec::new();
        for (i, object) in self.0.iter().enumerate() {
            xref.push(out.len());
            let _ = writeln!(out, "{} 0 obj\n{object}\nendobj", i + 1);
        }
        let begin = out.len();
        let n = xref.len() + 1;
        let _ = writeln!(out, "xref\n0 {n}\n0000000000 65535 f ");
        for x in xref {
            let _ = writeln!(out, "{x:010} 00000 n ");
        }
        let _ = writeln!(out, "trailer\n<< /Root 1 0 R /Size {n} >>\nstartxref\n{begin}\n%%EOF");
        out.into_bytes()
    }
}

fn utf16(c: char) -> String {
    c.encode_utf16(&mut [0; 2]).iter().map(|n| format!("{n:04X}")).collect()
}

struct Fonts {
    resources: String,
    chars: BTreeMap<char, (usize, usize, f64)>,
}

impl Fonts {
    fn new(pdf: &mut Pdf, pages: &[Page]) -> Self {
        let mut resources = String::new();
        let mut chars = BTreeMap::new();
        // Named PDF fallback for missing glyphs and hosts without local CJK fonts.
        let fallback = pdf.object("<< /Type /Font /Subtype /Type0 /BaseFont /MSung-Light /Encoding /UniCNS-UCS2-H /DescendantFonts [<< /Type /Font /Subtype /CIDFontType0 /BaseFont /MSung-Light /FontDescriptor << /Type /FontDescriptor /FontName /MSung-Light /Flags 6 /FontBBox [-160 -249 1015 1071] /Ascent 880 /Descent -120 /CapHeight 880 /ItalicAngle 0 /StemV 93 >> /CIDSystemInfo << /Registry (Adobe) /Ordering (CNS1) /Supplement 3 >> >>] >>".into());
        let _ = write!(resources, "/F0 {fallback} 0 R ");
        if let Some(face) = system_font() {
            let used: BTreeSet<char> = pages.iter().flat_map(|p| p.labels.iter().flat_map(|l| l.text.chars())).collect();
            let used: Vec<_> = used.into_iter().filter_map(|c| face.glyph_index(c).map(|id| (c, id))).collect();
            let em = face.units_per_em() as f64;
            for (f, chunk) in used.chunks(96).enumerate() {
                let font = f + 1;
                let mut widths = String::new();
                let mut glyphs = String::new();
                let mut names = String::new();
                let mut cmap = String::from(
                    "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /CNC-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00><FF>\nendcodespacerange\n",
                );
                let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
                for (i, &(c, id)) in chunk.iter().enumerate() {
                    let n = i + 1;
                    let width = face.glyph_hor_advance(id).unwrap_or(face.units_per_em());
                    let mut glyph = Outline::default();
                    let command = if let Some(b) = face.outline_glyph(id, &mut glyph) {
                        format!("{width} 0 {} {} {} {} d1\n{}f", b.x_min, b.y_min, b.x_max, b.y_max, glyph.path)
                    } else {
                        format!("{width} 0 0 0 0 0 d1")
                    };
                    let index = pdf.stream(command);
                    let _ = write!(widths, "{width} ");
                    let _ = write!(glyphs, "/g{n} {index} 0 R ");
                    let _ = write!(names, "/g{n} ");
                    let _ = writeln!(cmap, "<{n:02X}> <{}>", utf16(c));
                    chars.insert(c, (font, n, width as f64 / em));
                }
                cmap.push_str("endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
                let unicode = pdf.stream(cmap);
                let k = 1.0 / em;
                let b = face.global_bounding_box();
                let idx = pdf.object(format!("<< /Type /Font /Subtype /Type3 /Name /F{font} /FontBBox [{} {} {} {}] /FontMatrix [{k:.10} 0 0 {k:.10} 0 0] /CharProcs << {glyphs} >> /Encoding << /Type /Encoding /Differences [1 {names}] >> /FirstChar 1 /LastChar {} /Widths [{widths}] /ToUnicode {unicode} 0 R /Resources << >> >>",b.x_min,b.y_min,b.x_max,b.y_max,chunk.len()));
                let _ = write!(resources, "/F{font} {idx} 0 R ");
            }
        }
        Self { resources, chars }
    }

    fn put(&self, out: &mut String, line: &Label) {
        let glyph = |c: char| self.chars.get(&c).copied().unwrap_or((0, 0, if c.is_ascii() { 0.50 } else { 1.0 }));
        let span = line.text.chars().map(|c| glyph(c).2).sum::<f64>() * line.h;
        let scale = line.width / span.max(0.001);
        let _ = writeln!(out, "{} rg BT {scale:.5} 0 0 -1 {:.3} {:.3} Tm", rgb(line.color), line.x, line.y);
        let mut prior = None;
        for c in line.text.chars() {
            let (f, n, _) = glyph(c);
            if prior != Some(f) {
                if prior.is_some() {
                    out.push_str("> Tj ");
                }
                let _ = write!(out, "/F{f} {:.3} Tf <", line.h);
                prior = Some(f);
            }
            if f == 0 {
                out.push_str(&utf16(c));
            } else {
                let _ = write!(out, "{n:02X}");
            }
        }
        out.push_str("> Tj ET\n");
    }
}

fn document(pages: &[Page], a3: bool) -> Vec<u8> {
    let mut pdf = Pdf::default();
    pdf.object("<< /Type /Catalog /Pages 2 0 R >>".into());
    pdf.object(String::new());
    let fonts = Fonts::new(&mut pdf, pages);
    let (w, h) = paper(a3);
    let pt = 72.0 / 25.4;
    let k = ratio(a3) * pt;
    let (width, height) = (w * pt, h * pt);
    let mut kids = String::new();
    for page in pages {
        let shift = (width - k * 297.0) * 0.5;
        let mut data = format!("q {k:.8} 0 0 -{k:.8} {shift:.5} {height:.5} cm 1 J 1 j\n{}", page.pdf);
        for label in &page.labels {
            fonts.put(&mut data, label);
        }
        data.push_str("Q\n");
        let stream = pdf.stream(data);
        let index = pdf.object(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.5} {height:.5}] /Resources << /Font << {} >> >> /Contents {stream} 0 R >>",
            fonts.resources
        ));
        let _ = write!(kids, "{index} 0 R ");
    }
    pdf.0[1] = format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len());
    pdf.finish()
}

/// One multipage PDF per machined part and one standalone SVG per page.
/// Paths use the same occurrence counts and suffixes as the associated STEP.
pub fn sheets(m: &Machine, folder: &Path, a3: bool) -> Result<Vec<PathBuf>, String> {
    let dir = folder.join("工程圖");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files = Vec::new();
    let mut save = |name: String, data: &[u8]| -> Result<(), String> {
        let path = dir.join(name);
        std::fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))?;
        files.push(path);
        Ok(())
    };
    for (i, stem) in crate::export::made_names(m.parts(), m.items()).into_iter().enumerate() {
        let Some(stem) = stem else { continue };
        let p = &m.parts()[i];
        let Some(body) = &p.body else { continue };
        let count = m.items().iter().filter(|t| t.part == i).count();
        let holes = body.cuts.iter().map(|c| hole(body, c)).collect::<Vec<_>>();
        let total = 1 + holes.len().div_ceil(PER_PAGE);
        let mut pages = Vec::with_capacity(total);
        for no in 1..=total {
            let mut page = Page::default();
            frame(&mut page, p, &stem, count, no, total, a3);
            if no == 1 {
                view_page(&mut page, p, body, &holes, a3);
            } else {
                let first = (no - 2) * PER_PAGE;
                table(&mut page, &holes[first..holes.len().min(first + PER_PAGE)], first);
            }
            save(format!("{stem}_{no:02}.svg"), page.svg(a3).as_bytes())?;
            pages.push(page);
        }
        save(format!("{stem}.pdf"), &document(&pages, a3))?;
    }
    Ok(files)
}

fn system_font() -> Option<ttf_parser::Face<'static>> {
    static DATA: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let data = DATA.get_or_init(|| {
        let base = PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
        let names = [
            "msjh.ttc",
            "msyh.ttc",
            "mingliu.ttc",
            "kaiu.ttf",
            "/System/Library/Fonts/PingFang.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        ];
        names.into_iter().find_map(|name| {
            let bytes = std::fs::read(base.join(name)).ok()?;
            let face = ttf_parser::Face::parse(&bytes, 0).ok()?;
            let allowed = matches!(
                face.permissions(),
                Some(ttf_parser::Permissions::Installable | ttf_parser::Permissions::PreviewAndPrint | ttf_parser::Permissions::Editable)
            ) && face.is_subsetting_allowed()
                && face.is_outline_embedding_allowed();
            if allowed { Some(bytes) } else { None }
        })
    });
    ttf_parser::Face::parse(data.as_deref()?, 0).ok()
}
