//! Software 3D renderer (multi-threaded z-buffer rasterizer, no GPU needed).
//! Smooth shading inside every B-rep face, feature edges drawn on top.
//! Used by the GUI preview and by the `render` CLI command / MCP tool.

use crate::brep::Surface;
use crate::asm::{Item, Part, Spot};
use crate::geom::{Placement, V3};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Tri {
    p: [[f32; 3]; 3],
    n: [[f32; 3]; 3],
}

/// Colour of what fails first.
const MARKED: [f32; 3] = [0.92, 0.10, 0.08];

/// Triangles and visible edges of a part in its own frame.
struct Body {
    tris: Vec<Tri>,
    edges: Vec<[[f32; 3]; 2]>,
    color: [f32; 3],
    cover_panel: bool,
    center: [f32;3],
}

/// What is needed to draw a machine with its carriages at any place.
pub struct Scene {
    bodies: Vec<Body>,
    items: Vec<Item>,
    /// Corners of everything, at both ends of the travel.
    around: Vec<[f32; 3]>,
    center: [f32; 3],
    pub radius: f32,
}

fn f3(v: V3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 0.0 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
}

impl Scene {
    /// `half`: how far the carriages move to both sides.
    pub fn new(parts: &[Part], items: &[Item], half: Spot) -> Scene {
        let body = |part: &Part| {
            let mut tris = Vec::new();
            let mut edges = Vec::new();
            // edges of the first of their two triangles, with its face and its unit normal
            let mut open: HashMap<([u64; 3], [u64; 3]), (usize, [f32; 3])> = HashMap::new();
            let key = |v: V3| [v.x, v.y, v.z].map(|c| (c + 0.0).to_bits());
            for (fi, f) in part.mesh.faces.iter().enumerate() {
                let face = &part.solid.faces[fi];
                let round = if let Surface::Cylinder { origin, axis, .. } = &face.surface { Some((*origin, *axis)) } else { None };
                let mut vn = vec![V3::default(); f.pts.len()];
                let mut tn = Vec::with_capacity(f.tris.len());
                for t in &f.tris {
                    let [a, b, c] = t.map(|i| f.pts[i as usize]);
                    let n = (b - a).cross(c - a);
                    for &i in t {
                        vn[i as usize] += n;
                    }
                    tn.push(n.normalized());
                }
                // long triangles around a cylinder would leave streaks
                if let Some((origin, axis)) = round {
                    for (n, p) in vn.iter_mut().zip(&f.pts) {
                        let out = *p - origin;
                        let out = out - axis * out.dot(axis);
                        *n = if face.same_sense { out } else { -out };
                    }
                }
                for (t, n) in f.tris.iter().zip(&tn) {
                    tris.push(Tri { p: t.map(|i| f3(f.pts[i as usize])), n: t.map(|i| f3(vn[i as usize].normalized())) });
                    for k in 0..3 {
                        let (a, b) = (f.pts[t[k] as usize], f.pts[t[(k + 1) % 3] as usize]);
                        let (ka, kb) = (key(a), key(b));
                        match open.remove(&if ka < kb { (ka, kb) } else { (kb, ka) }) {
                            None => {
                                open.insert(if ka < kb { (ka, kb) } else { (kb, ka) }, (fi, f3(*n)));
                            }
                            // a visible edge between two faces
                            Some((other, m)) if other != fi && dot(m, f3(*n)) < 0.93 => edges.push([f3(a), f3(b)]),
                            Some(_) => {}
                        }
                    }
                }
            }
            let (lo,hi)=part.mesh.bbox();
            Body { tris, edges, color: part.color, center: f3((lo+hi)*0.5), cover_panel: part.name.ends_with("伸縮護罩") }
        };
        let bodies = parts.iter().map(body).collect();
        let boxes: Vec<(V3, V3)> = parts.iter().map(|p| p.mesh.bbox()).collect();
        let mut around = Vec::new();
        for i in items {
            let (lo, hi) = boxes[i.part];
            let corners = (0..8).map(|k| [0, 1, 2].map(|c| if k >> c & 1 == 0 { -half[c] } else { half[c] }));
            for to in corners.map(|p| i.mover(p)) {
                around.extend((0..8).map(|k| {
                    let pick = |bit: usize, a: f64, b: f64| if k & bit == 0 { a } else { b };
                    f3(to(V3 { x: pick(1, lo.x, hi.x), y: pick(2, lo.y, hi.y), z: pick(4, lo.z, hi.z) }))
                }));
            }
        }
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &around {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let center = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let radius = (dot(sub(hi, lo), sub(hi, lo)).sqrt() / 2.0).max(1e-3);
        Scene { bodies, items: items.to_vec(), around, center, radius }
    }

    pub fn triangle_count(&self) -> usize {
        self.bodies.iter().map(|b| b.tris.len()).sum()
    }
}

/// Orbit camera. Z points up.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera {
    /// 0 = looking at the front (from -Y), 90 deg = from +X.
    pub yaw: f32,
    /// Height of the viewer above the horizontal plane.
    pub pitch: f32,
    /// Scale relative to a view that shows the bounding sphere.
    pub zoom: f32,
    /// View-plane offset [mm].
    pub pan: [f32; 2],
}

impl Default for Camera {
    fn default() -> Self {
        View::Iso.camera()
    }
}

impl Camera {
    fn looking(yaw_deg: f32, pitch_deg: f32) -> Self {
        Camera { yaw: yaw_deg.to_radians(), pitch: pitch_deg.to_radians(), zoom: 1.0, pan: [0.0, 0.0] }
    }
    /// (right, up, toward-viewer) basis.
    pub fn basis(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (d, right) = ([cp * sy, -cp * cy, sp], [cy, sy, 0.0]);
        (right, cross(d, right), d)
    }
}

/// Named view directions for the command line and the MCP server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// 3D view of the front from above.
    #[default]
    Iso,
    /// The same from the back.
    IsoBack,
    /// 3D view of the front from below.
    Below,
    Front,
    Back,
    Left,
    Right,
    Top,
}

impl View {
    pub fn camera(self) -> Camera {
        match self {
            View::Iso => Camera::looking(32.0, 28.0),
            View::IsoBack => Camera::looking(212.0, 28.0),
            View::Below => Camera::looking(32.0, -28.0),
            View::Front => Camera::looking(0.0, 0.0),
            View::Back => Camera::looking(180.0, 0.0),
            View::Left => Camera::looking(-90.0, 0.0),
            View::Right => Camera::looking(90.0, 0.0),
            View::Top => Camera::looking(0.0, 90.0),
        }
    }
}

impl Scene {
    /// Same view direction, with zoom and pan chosen so that the axis fills a `w x h` picture wherever the carriage is.
    pub fn fitted(&self, cam: Camera, w: f32, h: f32) -> Camera {
        self.fitted_exploded(cam, w, h, 0.0)
    }

    pub(crate) fn fitted_exploded(&self, cam: Camera, w: f32, h: f32, explode: f32) -> Camera {
        let (right, up, _) = cam.basis();
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        // Each group is an occurrence's bounding box at one end of travel.
        // Translate it by the same center offset as transform(), keeping its size.
        for corners in self.around.chunks_exact(8) {
            let center = std::array::from_fn(|k| (corners[0][k] + corners[7][k]) * 0.5);
            let shift = sub(center, self.center).map(|d| d * explode);
            for p in corners {
                let v = std::array::from_fn(|k| p[k] - self.center[k] + shift[k]);
                for (k, a) in [right, up].into_iter().enumerate() {
                    let q = dot(v, a);
                    lo[k] = lo[k].min(q);
                    hi[k] = hi[k].max(q);
                }
            }
        }
        let s = (w / (hi[0] - lo[0]).max(1e-6)).min(h / (hi[1] - lo[1]).max(1e-6)) * 0.88;
        Camera { zoom: s * 2.2 * self.radius / w.min(h), pan: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], ..cam }
    }
}

/// A placement for single-precision points.
struct Mover {
    axes: [[f32; 3]; 3],
    to: [f32; 3],
    stretch: f32,
}

impl Mover {
    fn new(p: &Placement, stretch: f32) -> Mover {
        Mover { axes: [V3::X, V3::Y, V3::Z].map(|a| f3(p.apply_dir(a))), to: [p.x as f32, p.y as f32, p.z as f32], stretch }
    }
    fn dir(&self, d: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|k| self.axes[0][k] * d[0] + self.axes[1][k] * d[1] + self.axes[2][k] * d[2])
    }
    fn point(&self, p: [f32; 3]) -> [f32; 3] {
        let d = self.dir([p[0], p[1], p[2] * self.stretch]);
        [d[0] + self.to[0], d[1] + self.to[1], d[2] + self.to[2]]
    }
    fn normal(&self, n: [f32; 3]) -> [f32; 3] {
        if self.stretch == 1.0 { self.dir(n) } else { norm(self.dir([n[0], n[1], n[2] / self.stretch])) }
    }
}

/// Inspection state is independent of the geometry used by CAD and calculations.
#[derive(Default,Clone,PartialEq)]
pub struct Inspection {
    pub hidden: Vec<usize>,
    pub ghost: Vec<usize>,
    pub isolated: Option<usize>,
    pub slice: Option<(usize, f32, bool)>,
    pub explode: f32,
}
impl Inspection {
    fn keep(&self,id:usize) -> bool {
        self.isolated.map_or_else(|| !self.hidden.contains(&id),|only|only==id)
    }
    fn depth(&self,p:[f32;3]) -> f32 {
        self.slice.map_or(-1.,|(k,z,flip)| (p[k]-z)*if flip{-1.}else{1.})
    }
}
impl Scene {
    fn transform(&self,i:&Item,pos:Spot,inspect:&Inspection)->Mover {
        let mut mat=Mover::new(&i.placed(pos),i.stretch(pos) as f32);
        if inspect.explode > 0. {
            let offset=sub(mat.point(self.bodies[i.part].center),self.center);
            for (v,d) in mat.to.iter_mut().zip(offset){*v+=inspect.explode*d;}
        }
        mat
    }
    pub fn bounds(&self,k:usize)->[f32;2] {
        self.around.iter().fold([f32::MAX,f32::MIN],|[a,b],p|[a.min(p[k]),b.max(p[k])])
    }
    pub fn screen(&self,cam:&Camera,size:[f32;2],p:[f32;3])->[f32;2]{
        let (r,u,_)=cam.basis();
        let s=cam.zoom*size[0].min(size[1])/(2.2*self.radius);
        let d=sub(p,self.center);
        [size[0]*0.5+(dot(d,r)-cam.pan[0])*s,size[1]*0.5-(dot(d,u)-cam.pan[1])*s]
    }
    /// Ray cast in assembly coordinates. Both picking and rendering apply identical transforms.
    pub fn pick(&self,cam:&Camera,size:[f32;2],pt:[f32;2],pos:Spot,inspect:&Inspection,panels:bool)->Option<(usize,[f32;3])> {
        let (r,u,n)=cam.basis();
        let s=cam.zoom*size[0].min(size[1])/(2.2*self.radius);
        let x=(pt[0]-size[0]*0.5)/s+cam.pan[0];
        let y=(size[1]*0.5-pt[1])/s+cam.pan[1];
        let o=[0,1,2].map(|j|self.center[j]+x*r[j]+y*u[j]);
        let mut best=None;
        let mut depth=f32::MIN;
        for (id,i) in self.items.iter().enumerate(){
            let b=&self.bodies[i.part];
            if !inspect.keep(id) || (panels && b.cover_panel) || inspect.ghost.contains(&id) {continue}
            let mat=self.transform(i,pos,inspect);
            for t in &b.tris {
                let [a,b,c]=t.p.map(|p|mat.point(p));
                let (e,f,g)=(sub(b,a),sub(c,a),sub(o,a));
                let (h,q)=(cross(n,f),cross(g,e));
                let det=dot(e,h);
                // The uncut renderer culls the back faces too.
                if det.abs() < 1e-9 || (det > 0.0 && inspect.slice.is_none()) { continue; }
                let (s,t)=(dot(g,h)/det,dot(n,q)/det);
                if s<0. || t<0. || s+t>1. {continue}
                let z=dot(f,q)/det;
                if z<=depth {continue}
                let hit=[0,1,2].map(|j|o[j]+z*n[j]);
                if inspect.depth(hit)>0. {continue}
                best=Some((id,hit));
                depth=z;
            }
        }
        best
    }
}

struct Proj {
    clip: [f32;3],
    ghost: bool,
    x: [f32; 3],
    y: [f32; 3],
    z: [f32; 3],
    c: [[f32; 3]; 3],
    area: f32,
    y0: i32,
    y1: i32,
}

impl Proj {
    /// First and last pixel that the triangle can cover in a row at the height `y`, with a bit of room.
    fn span(&self, y: f32) -> [i32; 2] {
        let (mut from, mut to) = (f32::MAX, f32::MIN);
        for i in 0..3 {
            let (a, b) = (i, (i + 1) % 3);
            let (ya, yb) = (self.y[a] - y, self.y[b] - y);
            // the pixels at the ends reach a bit further than their centers
            if ya.min(yb) > 1.0 || ya.max(yb) < -1.0 {
                continue;
            }
            for t in [-1.0, 1.0].map(|d| if ya == yb { 0.5 + 0.5 * d } else { ((ya - d) / (ya - yb)).clamp(0.0, 1.0) }) {
                let x = self.x[a] + (self.x[b] - self.x[a]) * t;
                (from, to) = (from.min(x), to.max(x));
            }
        }
        // far too large numbers are cut off
        [from.floor() as i32, to.ceil() as i32]
    }
}

/// Renders the scene with the carriages at `pos` into an RGB image (row-major, `w * h` pixels).
pub fn render(scene: &Scene, pos: Spot, cam: &Camera, w: usize, h: usize, ss: f32, edges: bool, dark: bool) -> Vec<[u8; 3]> {
    render_preview(scene, pos, cam, [w, h], ss, edges, dark, false, &[])
}

/// `marked` items are red and show through everything in front of them.
/// Omit steel panels from both faces and edges without changing the scene or the camera fit.
pub(crate) fn render_preview(scene: &Scene, pos: Spot, cam: &Camera, [w, h]: [usize; 2], ss: f32, edges: bool, dark: bool, hide_cover_panels: bool, marked: &[usize]) -> Vec<[u8; 3]> {
    render_inspected(scene,pos,cam,[w,h],ss,edges,dark,hide_cover_panels,marked,&Inspection::default(),true)
}

pub(crate) fn render_inspected(scene:&Scene,pos:Spot,cam:&Camera,[w,h]:[usize;2],ss:f32,edges:bool,dark:bool,hide_cover_panels:bool,marked:&[usize],inspect:&Inspection,through:bool) -> Vec<[u8;3]> {
    let (right, up, d) = cam.basis();
    let s = cam.zoom * (w.min(h) as f32) / (2.2 * scene.radius);
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let c = scene.center;
    let proj = |p: [f32; 3]| -> (f32, f32, f32) {
        let v = sub(p, c);
        (cx + (dot(v, right) - cam.pan[0]) * s, cy - (dot(v, up) - cam.pan[1]) * s, dot(v, d))
    };
    // lights in view space (x right, y up, z toward the viewer)
    let key_l = norm([-0.35, 0.55, 0.75]);
    let half = norm([key_l[0], key_l[1], key_l[2] + 1.0]);
    let shade = |n: [f32; 3], col: [f32; 3]| -> [f32; 3] {
        let nv = [dot(n, right), dot(n, up), dot(n, d)];
        let nv = if nv[2] < 0.0 { [nv[0], nv[1], -nv[2] * 0.2] } else { nv };
        let diff = dot(nv, key_l).max(0.0);
        let fill = nv[2].max(0.0);
        let spec = dot(nv, half).max(0.0).powi(48) * 0.35;
        let k = 0.24 + 0.58 * diff + 0.22 * fill;
        [col[0] * k + spec, col[1] * k + spec, col[2] * k + spec]
    };
    let w_i = w as i32;
    let h_i = h as i32;
    let bodies: Vec<(&Body, Mover, bool, bool)> = scene.items.iter().enumerate()
        .filter(|(id, i)| inspect.keep(*id) && (!hide_cover_panels || !scene.bodies[i.part].cover_panel))
        .map(|(n, i)| (&scene.bodies[i.part],scene.transform(i,pos,inspect),marked.contains(&n), inspect.ghost.contains(&n)))
        .collect();
    let mut projs: Vec<Proj> = Vec::with_capacity(scene.triangle_count() / 2);
    // When picking, the displayed surface must coincide with the nearest ray hit.
    let front = if through { 4.0 * scene.radius * (1.0 + inspect.explode) } else { 0.0 };
    for (t, body, mover, mark, ghost) in bodies.iter().flat_map(|(b, m, k,g)| b.tris.iter().map(move |t| (t, b, m, *k,*g))) {
        let world=t.p.map(|p|mover.point(p));
        let clip=world.map(|p|inspect.depth(p));
        if clip.iter().all(|v| *v>0.) {continue}
        let [a,b,cc]=world.map(proj);
        // screen y points down: front faces have negative signed area
        let area = (b.0 - a.0) * (cc.1 - a.1) - (cc.0 - a.0) * (b.1 - a.1);
        if area == 0.0 || (area>0. && inspect.slice.is_none()) {
            continue;
        }
        let xs = [a.0, b.0, cc.0];
        let ys = [a.1, b.1, cc.1];
        let minx = xs[0].min(xs[1]).min(xs[2]);
        let maxx = xs[0].max(xs[1]).max(xs[2]);
        let miny = ys[0].min(ys[1]).min(ys[2]);
        let maxy = ys[0].max(ys[1]).max(ys[2]);
        if maxx < 0.0 || minx >= w as f32 || maxy < 0.0 || miny >= h as f32 {
            continue;
        }
        projs.push(Proj {
            clip, ghost, x: xs,
            y: ys,
            z: [a.2, b.2, cc.2].map(|z| if mark { z + front } else { z }),
            c: t.n.map(|n| shade(mover.normal(n), if mark { MARKED } else { body.color })),
            area,
            y0: (miny.floor() as i32).max(0),
            y1: (maxy.ceil() as i32).min(h_i - 1),
        });
    }

    let (top, bot) = if dark { ([0.24, 0.25, 0.27], [0.13, 0.14, 0.15]) } else { ([0.95, 0.96, 0.97], [0.80, 0.83, 0.87]) };
    let mut color = vec![[0f32; 3]; w * h];
    let mut zbuf = vec![f32::MIN; w * h];
    for y in 0..h {
        let t = y as f32 / h.max(1) as f32;
        let bg = [top[0] + (bot[0] - top[0]) * t, top[1] + (bot[1] - top[1]) * t, top[2] + (bot[2] - top[2]) * t];
        color[y * w..(y + 1) * w].fill(bg);
    }

    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let band = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (bi, (cband, zband)) in color.chunks_mut(band * w).zip(zbuf.chunks_mut(band * w)).enumerate() {
            let projs = &projs;
            sc.spawn(move || {
                let y_lo = (bi * band) as i32;
                let y_hi = y_lo + (cband.len() / w) as i32 - 1;
                for p in projs.iter() {
                    if p.y1 < y_lo || p.y0 > y_hi {
                        continue;
                    }
                    let x0 = (p.x[0].min(p.x[1]).min(p.x[2]).floor() as i32).max(0);
                    let x1 = (p.x[0].max(p.x[1]).max(p.x[2]).ceil() as i32).min(w_i - 1);
                    let inv = 1.0 / p.area;
                    for py in p.y0.max(y_lo)..=p.y1.min(y_hi) {
                        let fy = py as f32 + 0.5;
                        let row = (py - y_lo) as usize * w;
                        // long slanted triangles fill only little of their frame
                        let [from, to] = p.span(fy);
                        for px in x0.max(from)..=x1.min(to) {
                            let fx = px as f32 + 0.5;
                            let w0 = ((p.x[2] - p.x[1]) * (fy - p.y[1]) - (fx - p.x[1]) * (p.y[2] - p.y[1])) * inv;
                            let w1 = ((p.x[0] - p.x[2]) * (fy - p.y[2]) - (fx - p.x[2]) * (p.y[0] - p.y[2])) * inv;
                            let w2 = 1.0 - w0 - w1;
                            if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                                continue;
                            }
                            if p.ghost && ((px+py*3)&3)!=0 {continue}
                            if w0*p.clip[0]+w1*p.clip[1]+w2*p.clip[2] > 0. {continue}
                            let z = w0 * p.z[0] + w1 * p.z[1] + w2 * p.z[2];
                            let i = row + px as usize;
                            if z > zband[i] {
                                zband[i] = z;
                                cband[i] = [
                                    w0 * p.c[0][0] + w1 * p.c[1][0] + w2 * p.c[2][0],
                                    w0 * p.c[0][1] + w1 * p.c[1][1] + w2 * p.c[2][1],
                                    w0 * p.c[0][2] + w1 * p.c[1][2] + w2 * p.c[2][2],
                                ];
                            }
                        }
                    }
                }
            });
        }
    });

    if edges {
        let ink = if dark { [0.92, 0.93, 0.95] } else { [0.10, 0.11, 0.13] };
        let alpha = 0.75;
        let bias = 2.5 * ss / s + scene.radius * 2e-4;
        let width = if ss >= 2.0 { 2 } else { 1 };
        for (e, mover, mark) in bodies.iter().flat_map(|(b, m, k,_)| b.edges.iter().map(move |e| (e, m, *k))) {
            let ep = e.map(|p|mover.point(p));
            let cuts=ep.map(|p|inspect.depth(p));
            let [a,b]=ep.map(proj).map(|p| (p.0, p.1, if mark { p.2 + front } else { p.2 }));
            let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as usize).clamp(1, 4096);
            let steep = (b.1 - a.1).abs() > (b.0 - a.0).abs();
            for k in 0..=n {
                let t = k as f32 / n as f32;
                if (1.-t)*cuts[0]+t*cuts[1]>0. {continue}
                let x = a.0 + (b.0 - a.0) * t;
                let y = a.1 + (b.1 - a.1) * t;
                let z = a.2 + (b.2 - a.2) * t;
                for o in 0..width {
                    let (xi, yi) = if steep { (x as i32 + o, y as i32) } else { (x as i32, y as i32 + o) };
                    if xi < 0 || yi < 0 || xi >= w_i || yi >= h_i {
                        continue;
                    }
                    let i = yi as usize * w + xi as usize;
                    if z + bias >= zbuf[i] && zbuf[i] > f32::MIN {
                        let c = &mut color[i];
                        for ch in 0..3 {
                            c[ch] = c[ch] * (1.0 - alpha) + ink[ch] * alpha;
                        }
                    }
                }
            }
        }
    }

    color
        .iter()
        .map(|c| {
            let q = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 1.15) * 255.0 + 0.5) as u8;
            [q(c[0]), q(c[1]), q(c[2])]
        })
        .collect()
}

/// Renders with 2x2 supersampling and averages down to `w x h`.
pub fn render_aa(scene: &Scene, pos: Spot, cam: &Camera, w: usize, h: usize, edges: bool, dark: bool) -> Vec<[u8; 3]> {
    let big = render(scene, pos, cam, 2 * w, 2 * h, 2.0, edges, dark);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = big[(2 * y + dy) * 2 * w + 2 * x + dx];
                for k in 0..3 {
                    acc[k] += p[k] as u32;
                }
            }
            out.push([(acc[0] / 4) as u8, (acc[1] / 4) as u8, (acc[2] / 4) as u8]);
        }
    }
    out
}

/// PNG encoding of an 8-bit RGB or RGBA image.
pub fn encode_png(w: usize, h: usize, data: &[u8], rgba: bool) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w as u32, h as u32);
        enc.set_color(if rgba { png::ColorType::Rgba } else { png::ColorType::Rgb });
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(data).map_err(|e| e.to_string())?;
    }
    Ok(buf)
}

/// Renders a machine with its carriages at `pos` to PNG bytes.
pub fn render_png(parts: &[Part], items: &[Item], half: Spot, view: View, (w, h): (usize, usize), pos: Spot) -> Result<Vec<u8>, String> {
    let (w, h) = (w.clamp(64, 4096), h.clamp(64, 4096));
    let scene = Scene::new(parts, items, half);
    let cam = scene.fitted(view.camera(), w as f32, h as f32);
    let px = render_aa(&scene, pos, &cam, w, h, true, false);
    encode_png(w, h, px.as_flattened(), false)
}

#[cfg(test)]
mod inspection_tests {
    use super::*;
    use crate::asm::Motion;

    #[test]
    fn fit_contains_both_exploded_ends_and_restores_the_scale() {
        let mut around = Vec::new();
        for x in [-10., 10.] {
            for k in 0..8 {
                around.push([x + if k & 1 == 0 { -1. } else { 1. }, 0., if k & 4 == 0 { -1. } else { 1. }]);
            }
        }
        let scene = Scene { bodies: vec![], items: vec![], around, center: [0.; 3], radius: 12. };
        let initial = scene.fitted(View::Front.camera(), 320., 240.);
        let expanded = scene.fitted_exploded(initial, 320., 240., 2.);
        for x in [-31., 31.] {
            let [u, _] = scene.screen(&expanded, [320., 240.], [x, 0., 0.]);
            assert!((0.0..320.0).contains(&u));
        }
        assert_eq!(scene.fitted_exploded(expanded, 320., 240., 0.), initial);
    }

    #[test]
    fn picking_uses_the_visible_depth_even_with_a_marked_part_behind_it() {
        let tri = Tri { p: [[-1., 0., -1.], [1., 0., -1.], [0., 0., 1.]], n: [[0., -1., 0.]; 3] };
        let body = Body { tris: vec![tri], edges: vec![], color: [0.5; 3], cover_panel: false, center: [0.; 3] };
        let items = [-2., 2.].map(|y| Item::new(0, Placement::upright(0., y, 0., 0.), Motion::Fixed)).to_vec();
        let scene = Scene { bodies: vec![body], items, around: vec![], center: [0.; 3], radius: 3. };
        let (cam, inspect) = (View::Front.camera(), Inspection::default());
        let center = |through| render_inspected(&scene, [0.; 3], &cam, [33, 33], 1., false, false, false, &[1], &inspect, through)[16 * 33 + 16];
        let [r, g, _] = center(true);
        assert!(r > g);
        let [r, g, _] = center(false);
        assert_eq!(r, g);
        let (id, point) = scene.pick(&cam, [33., 33.], [16.5, 16.5], [0.; 3], &inspect, false).unwrap();
        assert_eq!(id, 0);
        assert_eq!(point[1], -2.);
    }
}
