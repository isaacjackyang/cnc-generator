//! 3D preview widget: the software renderer drawn into an egui texture, with orbit / pan / zoom.

use crate::asm::Spot;
use crate::render::{Camera, Scene, View, dot, render_inspected, Inspection};
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Sense, TextureHandle, TextureOptions, Vec2};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq)]
struct RenderKey {
    w: usize,
    h: usize,
    cam: Camera,
    edges: bool,
    hide_cover_panels: bool,
    marked: Vec<usize>,
    through: bool,
    inspect: Inspection,
    /// Places of the carriages.
    pos: Spot,
    ss: u32,
    scene: u64,
    dark: bool,
}

pub struct View3D {
    cam: Camera,
    pub show_edges: bool,
    /// Only available when the displayed machine includes a scissor mechanism.
    pub hide_cover_panels: Option<bool>,
    /// Items that are red.
    pub marked: Vec<usize>,
    pub inspect: Inspection,
    pub points: Vec<[f32;3]>,
    pub picking: bool,
    pub measuring: bool,
    pub marker: Option<[f32; 3]>,
    pub selected: Option<usize>,
    /// Restore the state preceding the first click of a double-click.
    before_pick: Option<(Option<usize>, Vec<[f32; 3]>)>,
    /// Keep the model fitted to the view until the user zooms or pans.
    auto_fit: bool,
    fitted_size: Vec2,
    fitted_explode: f32,
    scene: Option<Scene>,
    scene_gen: u64,
    fitted_gen: u64,
    tex: Option<TextureHandle>,
    rendered: Option<RenderKey>,
    /// Duration of the last full quality picture.
    full_cost: Duration,
}

impl Default for View3D {
    fn default() -> Self {
        View3D {
            cam: Camera::default(),
            show_edges: true,
            hide_cover_panels: None,
            marked: Vec::new(),
            inspect: Inspection::default(), points: Vec::new(), picking: false, measuring: false,
            marker: None, selected: None, before_pick: None,
            auto_fit: true,
            fitted_size: Vec2::ZERO,
            fitted_explode: 0.0,
            scene: None,
            scene_gen: 0,
            fitted_gen: 0,
            tex: None,
            rendered: None,
            full_cost: Duration::ZERO,
        }
    }
}

impl View3D {
    pub fn set_scene(&mut self, scene: Scene, reset_camera: bool) {
        self.inspect=Inspection::default();
        self.points.clear();
        self.marker = None;
        self.before_pick = None;
        self.selected=None;
        self.scene = Some(scene);
        self.scene_gen += 1;
        if reset_camera {
            self.look(View::Iso);
        }
    }

    /// Draws the picture again: it was in the memory of a window that does not exist any more.
    pub fn forget_picture(&mut self) {
        (self.tex, self.rendered) = (None, None);
    }

    /// Turn to a view direction and fit the model.
    pub fn look(&mut self, view: View) {
        self.cam = view.camera();
        self.auto_fit = true;
        self.fitted_gen = 0;
    }

    pub fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    /// Fits the model again if the user has not zoomed or moved it.
    pub fn refit(&mut self) {
        self.fitted_gen = 0;
    }

    /// Draws the view in the given size and handles orbit / pan / zoom. `pos`: places of the carriages; `moving`: the next picture
    /// follows at once.
    pub fn ui(&mut self, ui: &mut egui::Ui, size: Vec2, pos: Spot, moving: bool) -> egui::Response {
        let size = size.max(Vec2::splat(64.0));
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let picking = self.picking || self.measuring;
        if !picking {
            self.before_pick = None;
        }
        if resp.double_clicked() {
            if let Some((id, points)) = self.before_pick.take() {
                self.selected = id;
                self.points = points;
            }
            self.look(View::Iso);
            ui.ctx().request_repaint();
        }
        if let Some(scene) = &self.scene {
            if self.auto_fit && (self.fitted_gen != self.scene_gen || self.fitted_size != size || self.fitted_explode != self.inspect.explode) {
                self.cam = scene.fitted_exploded(self.cam, size.x, size.y, self.inspect.explode);
                self.fitted_gen = self.scene_gen;
                self.fitted_size = size;
                self.fitted_explode = self.inspect.explode;
            }
        }
        let radius = self.scene.as_ref().map(|s| s.radius).unwrap_or(1.0);
        let s_log = self.cam.zoom * rect.width().min(rect.height()) / (2.2 * radius);
        let mut interacting = moving;
        if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            self.cam.yaw -= d.x * 0.008;
            self.cam.pitch = (self.cam.pitch + d.y * 0.008).clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
            if self.auto_fit && self.inspect.explode > 0.0 && let Some(scene) = &self.scene {
                self.cam = scene.fitted_exploded(self.cam, size.x, size.y, self.inspect.explode);
            }
            interacting = true;
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            self.cam.pan[0] -= d.x / s_log;
            self.cam.pan[1] += d.y / s_log;
            self.auto_fit = false;
            interacting = true;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let old = self.cam.zoom;
                let new = (old * (scroll * 0.0025).exp()).clamp(0.05, 200.0);
                // keep the point under the cursor fixed
                if let Some(m) = resp.hover_pos() {
                    let c = rect.center();
                    let s_old = s_log;
                    let s_new = s_log * new / old;
                    let q = [self.cam.pan[0] + (m.x - c.x) / s_old, self.cam.pan[1] - (m.y - c.y) / s_old];
                    self.cam.pan = [q[0] - (m.x - c.x) / s_new, q[1] + (m.y - c.y) / s_new];
                }
                self.cam.zoom = new;
                self.auto_fit = false;
                interacting = true;
            }
        }
        let painter = ui.painter_at(rect);
        let dark = ui.visuals().dark_mode;
        if let Some(scene) = &self.scene {
            let ppp = ui.ctx().pixels_per_point();
            // drop the antialiasing while moving only if the full picture is slow
            let ss: u32 = if interacting && self.full_cost > Duration::from_millis(22) { 1 } else { 2 };
            // the card limits the size of a picture: a larger one becomes coarser
            let most = ui.input(|i| i.max_texture_side) as f32;
            let scale = (ppp * ss as f32).min(most / rect.width().max(rect.height()).max(1.0));
            let w = ((rect.width() * scale).floor() as usize).max(8);
            let h = ((rect.height() * scale).floor() as usize).max(8);
            let hide_cover_panels = self.hide_cover_panels.unwrap_or(false);
            let key = RenderKey { w, h, cam: self.cam, edges: self.show_edges, hide_cover_panels, inspect:self.inspect.clone(), marked: self.marked.clone(), through: !picking, pos, ss, scene: self.scene_gen, dark };
            if self.rendered.as_ref() != Some(&key) {
                let t0 = Instant::now();
                let px = render_inspected(scene, pos, &self.cam, [w, h], ss as f32, self.show_edges, dark, hide_cover_panels, &self.marked, &self.inspect, key.through);
                let img = ColorImage::new([w, h], px.into_iter().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect());
                match &mut self.tex {
                    Some(t) => t.set(img, TextureOptions::LINEAR),
                    None => self.tex = Some(ui.ctx().load_texture("view3d", img, TextureOptions::LINEAR)),
                }
                self.rendered = Some(key);
                if ss == 2 {
                    self.full_cost = t0.elapsed();
                } else {
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                }
            }
            if let Some(t) = &self.tex {
                painter.image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            self.draw_axes(&painter, rect, dark);
            let size=[rect.width(),rect.height()];
            if picking && resp.clicked() && !resp.double_clicked() && let Some(p)=resp.interact_pointer_pos() {
                let delta=p-rect.min;
                self.before_pick = None;
                if let Some((id,pt))=scene.pick(&self.cam,size,[delta.x,delta.y],pos,&self.inspect,hide_cover_panels) {
                    self.before_pick = Some((self.selected, self.points.clone()));
                    self.selected = Some(id);
                    if self.measuring && self.inspect.explode == 0.0 {
                        if self.points.len() >= 3 { self.points.clear(); }
                        self.points.push(pt);
                    }
                    ui.ctx().request_repaint();
                }
            }
            if let Some(point) = self.marker {
                let [x, y] = scene.screen(&self.cam, size, point);
                let p = rect.min + Vec2::new(x, y);
                for (width, color) in [(4.0, Color32::WHITE), (2.0, Color32::from_rgb(202, 55, 0))] {
                    painter.circle_stroke(p, 7.0, (width, color));
                    for axis in [Vec2::new(11.0, 0.0), Vec2::new(0.0, 11.0)] {
                        painter.line_segment([p - axis, p + axis], (width, color));
                    }
                }
            }
            let mut prev=None;
            for (i,&point) in self.points.iter().enumerate() {
                let [x,y]=scene.screen(&self.cam,size,point);
                let p=rect.min+egui::vec2(x,y);
                let ink=Color32::from_rgb(222,81,12);
                if let Some(a)=prev {painter.line_segment([a,p],(2.,ink));}
                painter.circle_filled(p,4.,ink);
                painter.text(p+egui::vec2(6.,-6.),egui::Align2::LEFT_BOTTOM,["A","B","C"][i],egui::FontId::proportional(15.),ink);
                prev=Some(p);
            }
        } else {
            painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
        }
        resp
    }

    fn draw_axes(&self, painter: &egui::Painter, rect: Rect, dark: bool) {
        let (right, up, _) = self.cam.basis();
        let o = Pos2::new(rect.left() + 46.0, rect.bottom() - 44.0);
        let axes = [
            ([1.0, 0.0, 0.0], "X", Color32::from_rgb(214, 60, 60)),
            ([0.0, 1.0, 0.0], "Y", Color32::from_rgb(60, 160, 70)),
            ([0.0, 0.0, 1.0], "Z", Color32::from_rgb(60, 100, 220)),
        ];
        for (a, name, col) in axes {
            let v = Vec2::new(dot(a, right), -dot(a, up)) * 26.0;
            painter.line_segment([o, o + v], egui::Stroke::new(2.0_f32, col));
            painter.text(
                o + v + v.normalized() * 11.0,
                egui::Align2::CENTER_CENTER,
                name,
                egui::FontId::proportional(11.0),
                if dark { Color32::WHITE } else { col },
            );
        }
    }
}
