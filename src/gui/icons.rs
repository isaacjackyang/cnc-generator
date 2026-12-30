//! Small pictures on the buttons for the choices.

use crate::geom::{V3, v2};
use crate::params::{BeltPlane, CouplerKind, CoverKind, Link, MotorMount, Pose, RackTeeth, ScrewEnds, Series, StandKind, TableKind, ThreadKind, ZMount};
use crate::parts;
use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Plate,
    Extrusion,
    Shaft,
    Sbr,
    Rail,
    Screw(ThreadKind),
    Rack,
    /// Teeth of a rack from above.
    Teeth(RackTeeth),
    Belt,
    Cover(CoverKind),
    Direct,
    BeltOffset,
    GearOffset,
    Coupler(CouplerKind),
    MotorMount(MotorMount),
    /// Stepper or servo.
    Motor(bool),
    /// Direction of the belt, with a motor.
    BeltPlane(BeltPlane),
    /// What an end of the screw runs in.
    Ends(ScrewEnds),
    /// Table, from above.
    Table(TableKind),
    /// An axis, seen along its travel.
    Pose(Pose),
    /// The two lower axes from above, and what makes them run together.
    Link(Link),
    /// Machine with three axes. X goes to the right, Y to the back.
    Mount(ZMount),
    /// Stand, seen along the axis below it.
    Stand(StandKind),
    /// Columns of a Y axis behind X, seen along X.
    Behind(Option<StandKind>),
}

/// Paints in a field of 100 x 56 units with Y up, whose origin is in the middle.
struct Pen<'a> {
    p: &'a Painter,
    c: Pos2,
    s: f32,
    ink: Color32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.c.x + x * self.s, self.c.y - y * self.s)
    }
    fn stroke(&self, w: f32) -> Stroke {
        Stroke::new(w, self.ink)
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), w: f32) {
        self.p.line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], self.stroke(w));
    }
    fn fill(&self) -> Color32 {
        self.ink.gamma_multiply(0.16)
    }
    fn rect(&self, a: (f32, f32), b: (f32, f32), r: u8) {
        let rect = Rect::from_two_pos(self.at(a.0, a.1), self.at(b.0, b.1));
        self.p.rect(rect, CornerRadius::same(r), self.fill(), self.stroke(1.3), StrokeKind::Middle);
    }
    fn solid(&self, a: (f32, f32), b: (f32, f32)) {
        self.p.rect_filled(Rect::from_two_pos(self.at(a.0, a.1), self.at(b.0, b.1)), 1.0, self.ink.gamma_multiply(0.75));
    }
    fn circle(&self, c: (f32, f32), r: f32, filled: bool) {
        let fill = if filled { self.fill() } else { Color32::TRANSPARENT };
        self.p.circle(self.at(c.0, c.1), r * self.s, fill, self.stroke(1.3));
    }
    fn path(&self, points: &[V3], scale: f32, up: f32) {
        let all: Vec<Pos2> = points.iter().map(|p| self.at(p.x as f32 * scale, p.y as f32 * scale + up)).collect();
        self.p.add(eframe::egui::Shape::closed_line(all, self.stroke(1.2)));
    }
    /// Rod with a thread.
    fn thread(&self, from: f32, to: f32, y: f32, r: f32) {
        self.rect((from, y - r), (to, y + r), 0);
        let mut x = from + 3.0;
        while x < to - 2.0 {
            self.line((x - 1.5, y - r), (x + 1.5, y + r), 1.0);
            x += 4.0;
        }
    }
}

/// Bellows from the side, or a view along the guides with the nested covers above them.
fn cover(q: &Pen, kind: CoverKind) {
    if kind == CoverKind::Bellows {
        for i in 0..10 {
            let x = -40.0 + i as f32 * 8.0;
            let (a, b, fill) = if i % 2 == 0 { (12.0, 22.0, q.fill()) } else { (22.0, 12.0, Color32::TRANSPARENT) };
            let face = vec![q.at(x, a), q.at(x + 8.0, b), q.at(x + 8.0, -b), q.at(x, -a)];
            q.p.add(eframe::egui::Shape::convex_polygon(face, fill, q.stroke(1.2)));
        }
        return;
    }
    q.rect((-40.0, -23.0), (40.0, -16.0), 0);
    q.circle((0.0, -5.0), 7.0, true);
    for x in [-19.0, 19.0] {
        q.solid((x - 4.0, -16.0), (x + 4.0, -6.0));
    }
    if kind != CoverKind::None {
        let rise = if kind == CoverKind::Roof { 12.0 } else { 0.0 };
        for offset in [0.0, 6.0, 12.0] {
            let (x, top) = (29.0 + offset, 9.0 + offset - rise * 0.5);
            let layer = vec![q.at(-x, -12.0), q.at(-x, top), q.at(0.0, top + rise), q.at(x, top), q.at(x, -12.0)];
            q.p.add(eframe::egui::Shape::line(layer, q.stroke(1.6)));
        }
    }
}

/// X from its end, with Y behind it on columns or on the ground, and Z on a triangular frame.
fn rear(q: &Pen, kind: Option<StandKind>) {
    q.rect((14.0, -25.0), (34.0, -19.0), 0);
    q.solid((11.0, -19.0), (37.0, -15.0));
    for x in match kind {
        Some(StandKind::Portal) => vec![-40.0, -6.0],
        Some(StandKind::Column) => vec![-23.0],
        None => vec![],
    } {
        q.solid((x, -25.0), (x + 7.0, -7.0));
    }
    let low = if kind.is_some() { 0.0 } else { -18.0 };
    q.rect((-43.0, low - 7.0), (4.0, low - 1.0), 0);
    q.solid((-32.0, low - 1.0), (-12.0, 4.0));
    let beam = low + 4.0;
    q.rect((-34.0, beam), (9.0, beam + 6.0), 0);
    q.rect((9.0, beam), (15.0, 25.0), 0);
    q.line((9.0, 23.0), (-32.0, beam + 6.0), 2.5);
    q.rect((15.0, (beam - 4.0).max(-12.0)), (21.0, 26.0), 0);
    q.solid((21.0, 0.0), (25.0, 12.0));
}

pub fn paint(p: &Painter, rect: Rect, icon: Icon, ink: Color32) {
    let s = (rect.width() / 100.0).min(rect.height() / 56.0);
    let q = Pen { p, c: rect.center(), s, ink };
    match icon {
        Icon::Cover(kind) => cover(&q, kind),
        Icon::Plate => {
            q.rect((-44.0, -8.0), (44.0, 8.0), 0);
            for x in [-30.0, 30.0] {
                q.line((x - 3.0, -8.0), (x - 3.0, 8.0), 1.0);
                q.line((x + 3.0, -8.0), (x + 3.0, 8.0), 1.0);
            }
        }
        Icon::Extrusion => {
            let (path, inner) = parts::profile_path(Series::S20, 2, 1);
            for one in std::iter::once(&path).chain(&inner) {
                let points: Vec<V3> = one.polyline(0.1).iter().map(|p| v2(p.x, p.y + 10.0)).collect();
                q.path(&points, 2.2, 0.0);
            }
        }
        Icon::Shaft => {
            q.rect((-24.0, -18.0), (24.0, 18.0), 2);
            q.circle((0.0, -1.0), 13.0, false);
            p.circle_filled(q.at(0.0, -1.0), 8.0 * s, ink.gamma_multiply(0.75));
            for x in [-17.0, 17.0] {
                q.line((x, 18.0), (x, 8.0), 1.2);
            }
        }
        Icon::Sbr => {
            // Open bearing block around the shaft, with room for the support below.
            let shell = [(-8.0, -9.0), (-23.0, -9.0), (-23.0, 24.0), (23.0, 24.0), (23.0, -9.0), (8.0, -9.0)];
            let bore = (-50..=230).step_by(10).map(|deg| {
                let a = (deg as f64).to_radians();
                v2(12.5 * a.cos(), 6.0 + 12.5 * a.sin())
            });
            let block: Vec<V3> = shell.into_iter().map(|(x, y)| v2(x, y)).chain(bore).collect();
            q.path(&block, 1.0, 0.0);
            p.circle_filled(q.at(0.0, 6.0), 8.5 * s, ink.gamma_multiply(0.75));
            q.rect((-28.0, -24.0), (28.0, -18.0), 0);
            for side in [-1.0, 1.0] {
                q.line((17.0 * side, 24.0), (17.0 * side, 15.0), 1.2);
                q.line((4.0 * side, -1.5), (4.0 * side, -10.0), 1.3);
                q.line((4.0 * side, -10.0), (11.0 * side, -18.0), 1.3);
            }
        }
        Icon::Rail => {
            let right = [(13.0, -24.0), (13.0, -14.0), (10.0, -11.0), (10.0, -8.0), (13.0, -5.0), (13.0, 2.0)];
            let left = right.iter().rev().map(|(x, y)| (-x, *y));
            let rail: Vec<V3> = right.iter().copied().chain(left).map(|(x, y)| v2(x as f64, y as f64)).collect();
            q.path(&rail, 1.0, 0.0);
            let shell = [(16.0, -17.0), (30.0, -17.0), (30.0, 20.0), (-30.0, 20.0), (-30.0, -17.0), (-16.0, -17.0), (-16.0, 5.0), (16.0, 5.0)];
            q.path(&shell.map(|(x, y)| v2(x, y)), 1.0, 0.0);
            q.solid((-30.0, 6.0), (30.0, 19.0));
        }
        Icon::Screw(ThreadKind::Trapezoidal) => {
            q.thread(-46.0, 46.0, 0.0, 5.0);
            q.solid((-13.0, -9.0), (9.0, 9.0));
            q.solid((9.0, -15.0), (14.0, 15.0));
        }
        Icon::Screw(ThreadKind::Ball) => {
            // the balls between nut and screw are visible
            q.thread(-46.0, 46.0, 0.0, 4.0);
            q.rect((-15.0, -14.0), (11.0, 14.0), 1);
            q.solid((11.0, -19.0), (16.0, 19.0));
            for x in [-10.0, -2.0, 6.0] {
                for y in [-8.0, 8.0] {
                    p.circle_filled(q.at(x, y), 3.2 * s, ink);
                }
            }
        }
        Icon::Screw(ThreadKind::Square) => {
            // grooves with straight sides
            q.rect((-46.0, -4.0), (46.0, 4.0), 0);
            for i in 0..12 {
                let x = -45.0 + 8.0 * i as f32;
                q.solid((x, -8.5), (x + 4.0, 8.5));
            }
            q.rect((-11.0, -14.0), (9.0, 14.0), 1);
            q.solid((9.0, -19.0), (14.0, 19.0));
        }
        Icon::Rack => {
            q.rect((-46.0, -24.0), (46.0, -15.0), 0);
            for i in 0..9 {
                let x = -46.0 + 10.7 * i as f32;
                q.solid((x, -15.0), (x + 5.3, -10.5));
            }
            let m = 3.4;
            let gear: Vec<V3> = parts::gear_path(m, 10).rotated(0.05 * std::f64::consts::PI).polyline(0.2).iter().map(|p| v2(p.x, p.y + 6.0)).collect();
            q.path(&gear, 1.0, 0.0);
            q.circle((0.0, 6.0), 4.0, true);
        }
        Icon::Teeth(kind) => {
            q.rect((-44.0, -16.0), (44.0, 16.0), 0);
            let lean = if kind == RackTeeth::Straight { 0.0 } else { 9.0 };
            for i in 0..8 {
                let x = -35.0 + 10.0 * i as f32;
                if kind == RackTeeth::Herringbone {
                    q.line((x - 0.5 * lean, -16.0), (x + 0.5 * lean, 0.0), 2.6);
                    q.line((x + 0.5 * lean, 0.0), (x - 0.5 * lean, 16.0), 2.6);
                } else {
                    q.line((x - 0.5 * lean, -16.0), (x + 0.5 * lean, 16.0), 2.6);
                }
            }
        }
        Icon::Belt => {
            for x in [-32.0, 32.0] {
                q.circle((x, 0.0), 10.0, true);
                q.circle((x, 0.0), 2.5, false);
            }
            for y in [-11.5, 11.5] {
                q.line((-32.0, y), (32.0, y), 2.4);
            }
            q.solid((-11.0, 9.0), (11.0, 18.0));
        }
        Icon::Motor(stepper) => {
            // from the side: a short square motor, or a long one with its encoder
            let (a, b) = if stepper { (-16.0, 18.0) } else { (-34.0, 20.0) };
            let h = if stepper { 17.0 } else { 13.0 };
            q.rect((a, -h), (b, h), 2);
            q.solid((b, -0.55 * h), (b + 3.0, 0.55 * h));
            q.line((b + 3.0, 0.0), (b + 19.0, 0.0), 4.0);
            if stepper {
                for x in [a + 8.0, b - 8.0] {
                    q.line((x, -h), (x, h), 1.2);
                }
            } else {
                q.solid((a, -h), (a + 12.0, h));
                q.line((b - 6.0, -h), (b - 6.0, h), 1.2);
                q.rect((a + 16.0, h), (a + 27.0, h + 7.0), 1);
            }
        }
        Icon::Ends(ends) => {
            // cut along the screw: the end plate, and the bearing in it or a unit in front of it
            q.thread(-46.0, -6.0, 0.0, 5.0);
            q.rect((-6.0, -2.5), (40.0, 2.5), 0);
            for s in [-1.0, 1.0] {
                match ends {
                    ScrewEnds::Plates => {
                        q.rect((-6.0, 14.0 * s), (12.0, 25.0 * s), 0);
                        q.solid((-6.0, 4.0 * s), (12.0, 14.0 * s));
                    }
                    ScrewEnds::Units => {
                        q.rect((-6.0, 12.0 * s), (12.0, 25.0 * s), 0);
                        q.solid((-3.0, 4.0 * s), (12.0, 11.0 * s));
                        q.solid((13.0, 4.0 * s), (22.0, 20.0 * s));
                        q.rect((23.0, 3.0 * s), (29.0, 8.0 * s), 0);
                    }
                }
            }
        }
        Icon::BeltPlane(BeltPlane::Vertical) => {
            // seen from the front: the loop stands
            for x in [-30.0, 30.0] {
                q.circle((x, 2.0), 11.0, true);
                q.circle((x, 2.0), 2.5, false);
            }
            for y in [-10.5, 14.5] {
                q.line((-30.0, y), (30.0, y), 2.4);
            }
            q.line((-46.0, -19.0), (46.0, -19.0), 2.0);
        }
        Icon::BeltPlane(BeltPlane::Horizontal) => {
            // seen from the front: only the edge of the belt is visible, the shafts stand upright
            q.solid((-40.0, -5.0), (40.0, 1.0));
            for x in [-30.0, 30.0] {
                q.line((x, -14.0), (x, 10.0), 2.5);
                q.rect((x - 11.0, -8.0), (x + 11.0, 4.0), 1);
            }
            q.rect((20.0, 9.0), (40.0, 24.0), 1);
            q.line((-46.0, -19.0), (46.0, -19.0), 2.0);
        }
        Icon::Table(kind) => {
            let bar = |a: (f32, f32), b: (f32, f32)| q.rect(a, b, 1);
            match kind {
                TableKind::Cross => {
                    bar((-40.0, -6.0), (40.0, 6.0));
                    bar((-7.0, -27.0), (7.0, 27.0));
                    q.solid((-9.0, -8.0), (9.0, 8.0));
                }
                TableKind::H => {
                    for y in [-20.0, 20.0] {
                        bar((-40.0, y - 5.0), (40.0, y + 5.0));
                    }
                    bar((-6.0, -26.0), (6.0, 26.0));
                    q.solid((-9.0, -7.0), (9.0, 7.0));
                }
            }
        }
        Icon::Link(link) => {
            for y in [-18.0, 18.0] {
                q.rect((-38.0, y - 5.0), (20.0, y + 5.0), 1);
            }
            let motor = |y: f32| q.solid((30.0, y - 7.0), (44.0, y + 7.0));
            match link {
                Link::Motors => {
                    for y in [-18.0, 18.0] {
                        q.line((20.0, y), (30.0, y), 2.0);
                        motor(y);
                    }
                }
                Link::Belt => {
                    for x in [21.0, 29.0] {
                        q.line((x, -18.0), (x, 18.0), 2.4);
                    }
                    for y in [-18.0, 18.0] {
                        q.circle((25.0, y), 4.0, true);
                    }
                    q.solid((34.0, -25.0), (46.0, -11.0));
                }
                Link::Shaft => {
                    q.line((25.0, -18.0), (25.0, 18.0), 3.0);
                    for y in [-9.0, 9.0] {
                        q.solid((21.5, y - 3.0), (28.5, y + 3.0));
                    }
                    q.solid((18.0, -27.0), (32.0, -18.0));
                }
            }
        }
        Icon::Mount(mount) => {
            // floor, what is on it, the axis that carries Z, and Z
            q.line((-46.0, -26.0), (46.0, -26.0), 1.5);
            let z = |x: f32, y: f32| {
                q.rect((x, y - 15.0), (x + 6.0, y + 15.0), 0);
                q.solid((x + 6.0, y - 8.0), (x + 10.0, y + 3.0));
            };
            match mount {
                ZMount::OnY => {
                    q.rect((-40.0, -25.0), (40.0, -18.0), 0);
                    q.solid((-12.0, -18.0), (12.0, -13.0));
                    q.rect((-7.0, -13.0), (7.0, 6.0), 0);
                    q.solid((7.0, -9.0), (11.0, 2.0));
                    z(11.0, 8.0);
                }
                ZMount::Apart => {
                    q.rect((-20.0, -25.0), (40.0, -19.0), 0);
                    q.rect((2.0, -18.0), (18.0, -11.0), 0);
                    q.solid((0.0, -11.0), (20.0, -8.0));
                    q.solid((-38.0, -25.0), (-30.0, 24.0));
                    q.solid((-30.0, 8.0), (-2.0, 15.0));
                    z(-2.0, 11.0);
                }
                ZMount::YzApart => {
                    rear(&q, Some(StandKind::Portal));
                }
                ZMount::XzApart => {
                    // from the front, so that the columns are visible
                    for x in [-38.0, 38.0] {
                        q.solid((x - 4.0, -25.0), (x + 4.0, 8.0));
                    }
                    q.rect((-42.0, 8.0), (42.0, 20.0), 0);
                    q.rect((-8.0, -25.0), (8.0, -19.0), 0);
                    q.solid((-14.0, -19.0), (14.0, -15.0));
                    q.rect((-7.0, -8.0), (7.0, 26.0), 0);
                    q.solid((-5.0, -6.0), (5.0, 6.0));
                }
            }
        }
        Icon::Behind(kind) => {
            q.line((-46.0, -26.0), (46.0, -26.0), 1.5);
            rear(&q, kind);
        }
        Icon::Stand(kind) => {
            q.line((-46.0, -26.0), (46.0, -26.0), 1.5);
            q.rect((-10.0, -25.0), (10.0, -17.0), 0);
            q.solid((-14.0, -17.0), (14.0, -13.0));
            q.solid((30.0, -25.0), (38.0, 12.0));
            if kind == StandKind::Portal {
                q.solid((-38.0, -25.0), (-30.0, 12.0));
            }
            q.rect((if kind == StandKind::Portal { -40.0 } else { -14.0 }, 12.0), (40.0, 21.0), 0);
            q.rect((-6.0, -6.0), (6.0, 26.0), 0);
        }
        Icon::Pose(pose) => {
            // base, two rails and the carriage
            let part = |a: (f32, f32), b: (f32, f32), solid: bool| {
                let turn = |(x, y): (f32, f32)| if pose == Pose::Flat { (x, y) } else { (y, -x) };
                let (a, b) = (turn(a), turn(b));
                if solid { q.solid(a, b) } else { q.rect(a, b, 0) }
            };
            part((-24.0, -14.0), (24.0, -5.0), false);
            for x in [-15.0, 15.0] {
                part((x - 4.0, -5.0), (x + 4.0, 5.0), true);
            }
            part((-24.0, 5.0), (24.0, 12.0), false);
            if pose == Pose::OnSide {
                q.line((-34.0, -26.5), (34.0, -26.5), 1.5);
            } else {
                q.line((-40.0, -16.0), (40.0, -16.0), 1.5);
            }
        }
        Icon::Direct => {
            q.rect((8.0, -15.0), (44.0, 15.0), 2);
            q.solid((-12.0, -7.0), (4.0, 7.0));
            q.line((4.0, 0.0), (8.0, 0.0), 2.5);
            q.thread(-46.0, -12.0, 0.0, 3.5);
        }
        Icon::MotorMount(kind) => {
            // Top view, with the coupler between the end plate and the motor.
            q.rect((-43.0, -25.0), (-35.0, 25.0), 0);
            q.rect((21.0, -15.0), (45.0, 15.0), 2);
            q.line((-35.0, 0.0), (-24.0, 0.0), 3.0);
            q.line((2.0, 0.0), (13.0, 0.0), 3.0);
            q.solid((-24.0, -8.0), (-12.0, 8.0));
            q.solid((-10.0, -8.0), (2.0, 8.0));
            match kind {
                MotorMount::Spacers => {
                    q.rect((13.0, -23.0), (21.0, 23.0), 0);
                    for y in [-18.0, 18.0] {
                        q.rect((-35.0, y - 3.0), (13.0, y + 3.0), 2);
                    }
                }
                MotorMount::OnePiece => {
                    q.solid((13.0, -23.0), (21.0, 23.0));
                    q.solid((-35.0, 14.0), (13.0, 23.0));
                    q.solid((-35.0, -23.0), (13.0, -14.0));
                }
            }
        }
        Icon::Coupler(kind) => {
            // both shafts
            q.solid((-46.0, -4.5), (-24.0, 4.5));
            q.solid((24.0, -3.5), (46.0, 3.5));
            match kind {
                CouplerKind::Rigid => {
                    q.rect((-24.0, -16.0), (24.0, 16.0), 2);
                    for x in [-14.0, 14.0] {
                        q.circle((x, 8.0), 4.0, false);
                    }
                }
                CouplerKind::Beam => {
                    q.rect((-24.0, -16.0), (24.0, 16.0), 2);
                    for x in [-9.0, -3.0, 3.0, 9.0] {
                        q.line((x - 3.0, -16.0), (x + 3.0, 16.0), 1.6);
                    }
                }
                CouplerKind::Jaw => {
                    q.rect((-24.0, -17.0), (-7.0, 17.0), 2);
                    q.rect((7.0, -17.0), (24.0, 17.0), 2);
                    let red = Color32::from_rgb(200, 45, 45);
                    q.p.rect_filled(Rect::from_two_pos(q.at(-5.0, -16.0), q.at(5.0, 16.0)), 1.0, red);
                    q.rect((-7.0, 4.0), (5.0, 11.0), 0);
                    q.rect((-5.0, -11.0), (7.0, -4.0), 0);
                }
                CouplerKind::Disc => {
                    q.rect((-24.0, -17.0), (-5.0, 17.0), 2);
                    q.rect((5.0, -17.0), (24.0, 17.0), 2);
                    q.line((-1.5, -17.0), (-1.5, 17.0), 1.4);
                    q.line((1.5, -17.0), (1.5, 17.0), 1.4);
                }
            }
        }
        Icon::BeltOffset | Icon::GearOffset => {
            q.thread(-46.0, 24.0, 13.0, 3.5);
            q.rect((-20.0, -26.0), (18.0, 0.0), 2);
            q.line((18.0, -13.0), (26.0, -13.0), 2.5);
            if icon == Icon::BeltOffset {
                q.solid((26.0, 6.0), (34.0, 20.0));
                q.solid((26.0, -18.0), (34.0, -8.0));
                q.line((30.0, 20.0), (30.0, -18.0), 4.0);
                q.line((24.0, 13.0), (26.0, 13.0), 2.5);
            } else {
                q.rect((25.0, -4.0), (34.0, 27.0), 0);
                q.rect((25.0, -20.0), (34.0, -5.0), 0);
                for i in 0..9 {
                    q.line((25.0, 25.0 - 3.3 * i as f32), (34.0, 25.0 - 3.3 * i as f32), 1.0);
                }
                for i in 0..5 {
                    q.line((25.0, -6.5 - 3.1 * i as f32), (34.0, -6.5 - 3.1 * i as f32), 1.0);
                }
            }
        }
    }
}
