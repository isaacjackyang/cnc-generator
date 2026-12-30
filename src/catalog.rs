//! Dimensions of bought parts [mm], from the catalogs named beside the tables.

pub use crate::motors::{MotorSize, motor};
use crate::params::*;

/// Metric screws: socket head cap screws ISO 4762, low heads DIN 7984 and nuts ISO 4032.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metric {
    pub d: f64,
    /// Clearance hole ISO 273, medium.
    pub clear: f64,
    /// Drill for the thread.
    pub tap: f64,
    /// Head: diameter, height, and socket.
    pub head: [f64; 3],
    /// The same for the low head.
    pub low: [f64; 3],
    /// Nut: across flats and height.
    pub nut: [f64; 2],
}

const fn metric(d: f64, clear: f64, tap: f64, head: [f64; 3], low: [f64; 3], nut: [f64; 2]) -> Metric {
    Metric { d, clear, tap, head, low, nut }
}

pub const M2: Metric = metric(2.0, 2.4, 1.6, [3.8, 2.0, 1.5], [3.8, 1.3, 1.3], [4.0, 1.6]);
pub const M3: Metric = metric(3.0, 3.4, 2.5, [5.5, 3.0, 2.5], [5.5, 2.0, 2.0], [5.5, 2.4]);
pub const M4: Metric = metric(4.0, 4.5, 3.3, [7.0, 4.0, 3.0], [7.0, 2.8, 2.5], [7.0, 3.2]);
pub const M5: Metric = metric(5.0, 5.5, 4.2, [8.5, 5.0, 4.0], [8.5, 3.5, 3.0], [8.0, 4.7]);
pub const M6: Metric = metric(6.0, 6.6, 5.0, [10.0, 6.0, 5.0], [10.0, 4.0, 4.0], [10.0, 5.2]);
pub const M8: Metric = metric(8.0, 9.0, 6.8, [13.0, 8.0, 6.0], [13.0, 5.0, 5.0], [13.0, 6.8]);
pub const M10: Metric = metric(10.0, 11.0, 8.5, [16.0, 10.0, 8.0], [16.0, 6.0, 7.0], [16.0, 8.4]);
pub const M12: Metric = metric(12.0, 13.5, 10.2, [18.0, 12.0, 10.0], [18.0, 7.0, 8.0], [18.0, 10.8]);

/// Usual lengths of screws.
pub const LENGTHS: [f64; 26] = [
    4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 90.0, 100.0, 110.0, 120.0,
    130.0,
];

/// Profile rail with its carriage. HIWIN catalogs of the MG and HG series.
pub struct Rail {
    pub name: &'static str,
    pub rail_name: &'static str,
    /// Assembly height, and from the lower side of the rail to the carriage.
    pub h: f64,
    pub h1: f64,
    /// Carriage: width, length, and the holes across and along.
    pub w: f64,
    pub l: f64,
    pub b: f64,
    pub c: f64,
    pub screw: Metric,
    /// Depth of these threads.
    pub depth: f64,
    /// Rail: width, height, counterbore diameter and depth, hole, pitch.
    pub wr: f64,
    pub hr: f64,
    pub bore: [f64; 3],
    pub pitch: f64,
    pub rail_screw: Metric,
    /// Dynamic load rating of one carriage [kN].
    pub rating: f64,
}

pub fn rail(m: RailModel) -> Rail {
    let r = |name, rail_name, [h, h1, w, l, b, c]: [f64; 6], screw, depth, [wr, hr, bd, bh, d, pitch]: [f64; 6], rail_screw, rating| Rail {
        name, rail_name, h, h1, w, l, b, c, screw, depth, wr, hr, bore: [bd, bh, d], pitch, rail_screw, rating,
    };
    match m {
        RailModel::Mgn9h => r("MGN9H", "MGN9R", [10.0, 2.0, 20.0, 39.9, 15.0, 16.0], M3, 3.0, [9.0, 6.5, 6.0, 3.5, 3.5, 20.0], M3, 2.55),
        RailModel::Mgn12h => r("MGN12H", "MGN12R", [13.0, 3.0, 27.0, 45.4, 20.0, 20.0], M3, 3.5, [12.0, 8.0, 6.0, 4.5, 3.5, 25.0], M3, 3.72),
        RailModel::Mgn15h => r("MGN15H", "MGN15R", [16.0, 4.0, 32.0, 58.8, 25.0, 25.0], M3, 4.0, [15.0, 10.0, 6.0, 4.5, 3.5, 40.0], M3, 6.37),
        RailModel::Hgh15ca => r("HGH15CA", "HGR15R", [28.0, 4.3, 34.0, 61.4, 26.0, 26.0], M4, 5.0, [15.0, 15.0, 7.5, 5.3, 4.5, 60.0], M4, 11.38),
        RailModel::Hgh20ca => r("HGH20CA", "HGR20R", [30.0, 4.6, 44.0, 77.5, 32.0, 36.0], M5, 6.0, [20.0, 17.5, 9.5, 8.5, 6.0, 60.0], M5, 17.75),
        RailModel::Hgh25ca => r("HGH25CA", "HGR25R", [40.0, 5.5, 48.0, 84.0, 35.0, 35.0], M6, 8.0, [23.0, 22.0, 11.0, 9.0, 7.0, 60.0], M6, 26.48),
    }
}

/// Load ratings of one block: dynamic and static [N], and static moments about the travel, across it, and upright [N·mm]. HIWIN MG and HG
/// series; static ratings of LM..UU from CWL, that of 8 mm is estimated. For a bearing on a shaft the moments are those of a load at a tenth
/// of its length, and nothing holds it about the shaft but its neighbours.
pub fn block_static(s: &AxisSpec) -> (f64, f64, [f64; 3]) {
    if s.guide.kind == GuideKind::Rail {
        let (c0, m) = match s.guide.rail {
            RailModel::Mgn9h => (4020.0, [19.6, 18.6, 18.6]),
            RailModel::Mgn12h => (5880.0, [38.2, 36.3, 36.3]),
            RailModel::Mgn15h => (9110.0, [73.5, 57.8, 57.8]),
            RailModel::Hgh15ca => (16970.0, [120.0, 100.0, 100.0]),
            RailModel::Hgh20ca => (27760.0, [270.0, 200.0, 200.0]),
            RailModel::Hgh25ca => (36490.0, [420.0, 330.0, 330.0]),
        };
        return (1e3 * rail(s.guide.rail).rating, c0, m.map(|v| 1e3 * v));
    }
    let d = s.guide.shaft_diameter;
    let c0 = match d as u32 { 0..=6 => 265.0, 7..=8 => 380.0, 9..=10 => 549.0, 11..=12 => 598.0, 13 => 774.0, 14..=16 => 1176.0, 17..=20 => 1372.0, 21..=25 => 1568.0, _ => 2744.0 };
    let (c, long) = shaft_block(d, s.guide.shaft_mount).map_or((c0, 3.0 * d), |b| (1e3 * b.rating, b.l));
    (c, c0, [0.1 * long * c0; 3])
}

/// Bearing block on a round shaft: SCS..UU, or SBR..UU for supported shafts. Wangong catalog pages 8 (SC S-UU) and 16 (SBR S-UU);
/// the ball bearings inside are those of the series LM..UU, THK catalog page A4-44.
pub struct ShaftBlock {
    pub name: String,
    /// From the middle of the shaft to the top, width, length, height.
    pub up: f64,
    pub w: f64,
    pub l: f64,
    pub height: f64,
    /// Holes across and along.
    pub b: f64,
    pub c: f64,
    pub screw: Metric,
    pub depth: f64,
    /// Outer diameter and length of the linear ball bearing.
    pub bearing: f64,
    pub inside: f64,
    /// Dynamic load rating of one block [kN].
    pub rating: f64,
}

/// Diameters of the shafts for both ways to hold them.
pub fn shaft_sizes(mount: ShaftMount) -> &'static [f64] {
    if mount == ShaftMount::Ends { &[6.0, 8.0, 10.0, 12.0, 13.0, 16.0, 20.0, 25.0, 30.0] } else { &[16.0, 20.0, 25.0, 30.0] }
}

pub fn shaft_block(d: f64, mount: ShaftMount) -> Result<ShaftBlock, String> {
    let ends = mount == ShaftMount::Ends;
    let k = |[up, w, l, height, b, c]: [f64; 6], screw, depth, bearing, rating| ShaftBlock {
        name: format!("{}{d}UU", if ends { "SCS" } else { "SBR" }),
        up, w, l, height, b, c, screw, depth, bearing, rating,
        inside: match d as u32 { 6 => 19.0, 8 => 24.0, 10 => 29.0, 12 => 30.0, 13 => 32.0, 16 => 37.0, 20 => 42.0, 25 => 59.0, _ => 64.0 },
    };
    Ok(match (ends, d as u32) {
        (true, 6) if d == 6.0 => k([9.0, 30.0, 25.0, 18.0, 20.0, 15.0], M4, 8.0, 12.0, 0.206),
        (true, 8) if d == 8.0 => k([11.0, 34.0, 30.0, 22.0, 24.0, 18.0], M4, 8.0, 15.0, 0.274),
        (true, 10) if d == 10.0 => k([13.0, 40.0, 35.0, 26.0, 28.0, 21.0], M5, 12.0, 19.0, 0.372),
        (true, 12) if d == 12.0 => k([15.0, 42.0, 36.0, 28.0, 30.5, 26.0], M5, 12.0, 21.0, 0.510),
        (true, 13) if d == 13.0 => k([15.0, 44.0, 39.0, 30.0, 33.0, 26.0], M5, 12.0, 23.0, 0.510),
        (true, 16) if d == 16.0 => k([19.0, 50.0, 44.0, 38.5, 36.0, 34.0], M5, 12.0, 28.0, 0.774),
        (true, 20) if d == 20.0 => k([21.0, 54.0, 50.0, 41.0, 40.0, 40.0], M6, 12.0, 32.0, 0.882),
        (true, 25) if d == 25.0 => k([26.0, 76.0, 67.0, 51.5, 54.0, 50.0], M8, 18.0, 40.0, 0.980),
        (true, 30) if d == 30.0 => k([30.0, 78.0, 72.0, 59.5, 58.0, 58.0], M8, 18.0, 45.0, 1.574),
        (false, 16) if d == 16.0 => k([20.0, 45.0, 45.0, 33.0, 32.0, 30.0], M5, 12.0, 28.0, 0.774),
        (false, 20) if d == 20.0 => k([23.0, 48.0, 50.0, 39.0, 35.0, 35.0], M6, 12.0, 32.0, 0.882),
        (false, 25) if d == 25.0 => k([27.0, 60.0, 65.0, 47.0, 40.0, 40.0], M6, 12.0, 40.0, 0.980),
        (false, 30) if d == 30.0 => k([33.0, 70.0, 70.0, 56.0, 50.0, 50.0], M8, 18.0, 45.0, 1.570),
        _ => {
            let all = shaft_sizes(mount).iter().map(|d| d.to_string()).collect::<Vec<_>>().join("、");
            let zh = if ends { "沒有這種直徑的軸承座" } else { "SBR 導軌沒有這種直徑" };
            return Err(format!("{zh}：{d} mm；可以用 {all} (guide.shaft_diameter must be one of {all})"));
        }
    })
}

/// Aluminium support below a shaft, SBR.. The makers SAIVS, LTC Bearing and Vallder give the same sizes.
pub struct Support {
    /// From the base to the middle of the shaft, width and thickness of the foot, distance of the holes across and along, hole.
    pub h: f64,
    pub b: f64,
    pub t: f64,
    pub c: f64,
    pub pitch: f64,
    pub hole: f64,
    pub screw: Metric,
    /// Neck: its width where it meets the foot and at the shaft, and the height where it has become that narrow.
    pub neck: [f64; 3],
}

pub fn support(d: f64) -> Support {
    if d > 28.0 {
        Support { h: 37.0, b: 60.0, t: 7.0, c: 40.0, pitch: 200.0, hole: 6.6, screw: M6, neck: [26.5, 10.3, 13.0] }
    } else if d > 22.0 {
        Support { h: 33.0, b: 55.0, t: 6.0, c: 35.0, pitch: 200.0, hole: 6.6, screw: M6, neck: [21.5, 8.0, 12.0] }
    } else if d < 18.0 {
        Support { h: 25.0, b: 40.0, t: 5.0, c: 30.0, pitch: 150.0, hole: 5.5, screw: M5, neck: [18.5, 8.0, 11.7] }
    } else {
        Support { h: 27.0, b: 45.0, t: 5.0, c: 30.0, pitch: 150.0, hole: 5.5, screw: M5, neck: [19.0, 8.0, 10.0] }
    }
}

/// Screw, nut and the bearings at both ends. Ball screws: TBI Motion, rolled series SFU and SFB (nuts after DIN 69051), catalog
/// chapter 2-4 and the sheet L010974 of Anaheim Automation. T8 nut: Handson Technology MCH1178.
/// Tr nuts: flanged bronze nuts L1331 of Automotion Components, the same sizes as FFR of TransDev; threads: DIN 103.
pub struct Screw {
    pub name: &'static str,
    /// Name in the catalog of the maker.
    pub code: &'static str,
    pub d: f64,
    pub lead: f64,
    /// Diameter at the bottom of the thread, for the critical speed. Ball screws: circle of the balls, about d + 0.4, less one ball.
    pub root: f64,
    /// Ball screws: dynamic load rating Ca. Trapezoidal screws: pull at 5 N/mm² between the threads [N].
    pub rating: f64,
    /// Holds a load without a motor: the lead angle is below the friction angle even if the thread is well greased.
    pub holds: bool,
    pub ball: bool,
    pub kind: ThreadKind,
    /// Bronze nut, otherwise brass or steel.
    pub bronze: bool,
    /// Flange: diameter, height between its flats, thickness.
    pub flange: [f64; 3],
    /// Diameter of the nut and its length from the front of the flange; `boss`: what stands out in front of the flange.
    pub body: f64,
    pub length: f64,
    pub boss: f64,
    /// Bolt circle, holes, screw and the angles of the holes [deg].
    pub circle: f64,
    pub hole: f64,
    pub screw: Metric,
    pub angles: &'static [f64],
    /// Journal in the bearing, end on the side of the motor.
    pub journal: f64,
    pub stub: f64,
    pub bearing: Bearing,
    /// What clamps the bearing: name, diameter and width.
    pub lock: (&'static str, f64, f64),
    /// Share of the work that arrives at the carriage.
    pub efficiency: f64,
}

impl Screw {
    pub fn nut_zh(&self) -> &'static str {
        match self.kind {
            ThreadKind::Ball => "滾珠螺帽",
            ThreadKind::Trapezoidal => "梯形螺帽",
            ThreadKind::Square => "方形螺帽",
        }
    }

    /// The ends are turned down for the bearings; otherwise the thread itself runs through them.
    pub fn turned(&self) -> bool {
        self.journal < self.d
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bearing {
    pub name: &'static str,
    pub d: f64,
    pub outer: f64,
    pub width: f64,
}

pub const B608: Bearing = Bearing { name: "608ZZ", d: 8.0, outer: 22.0, width: 7.0 };
pub const B6000: Bearing = Bearing { name: "6000ZZ", d: 10.0, outer: 26.0, width: 8.0 };
/// Between the threads of a trapezoidal screw [N/mm²].
pub const THREAD_PRESSURE: f64 = 5.0;

pub const B6001: Bearing = Bearing { name: "6001ZZ", d: 12.0, outer: 28.0, width: 8.0 };

pub fn screw(m: ScrewModel) -> Screw {
    use std::f64::consts::PI;
    // lead angle, holding without a motor and efficiency; dry friction 0.2, greased 0.1. `flank`: 15° for Tr, 0° for a square thread
    let thread = |middle: f64, lead: f64, flank: f64| {
        let (angle, side) = ((lead / (PI * middle)).atan(), flank.to_radians().cos());
        (angle < (0.1 / side).atan(), angle.tan() / (angle + (0.2 / side).atan()).tan())
    };
    let t8 = |name, lead: f64| {
        // Tr8 with a pitch of 2: middle diameter 7, threads 1 high, bottom 5.5
        let (holds, efficiency) = thread(7.0, lead, 15.0);
        Screw {
            name, code: "Tr8 黃銅法蘭螺帽", d: 8.0, lead, root: 5.5, rating: THREAD_PRESSURE * PI * 7.0 * 15.0 / 2.0, holds,
            ball: false, kind: ThreadKind::Trapezoidal, bronze: false, flange: [22.0, 22.0, 3.5], body: 10.2, length: 13.5, boss: 1.5, circle: 16.0, hole: M3.clear, screw: M3,
            angles: &[45.0, 135.0, 225.0, 315.0], journal: 8.0, stub: 8.0, bearing: B608, lock: ("軸固定環 8×16×8", 16.0, 8.0), efficiency,
        }
    };
    // diameter, pitch, starts; the maker gives the contact surface of the threads [mm²]
    let tr = |name, code, [d, pitch, starts]: [f64; 3], surface: f64| {
        let (holds, efficiency) = thread(d - 0.5 * pitch, pitch * starts, 15.0);
        // bottom of the thread after DIN 103: pitch and twice the play at the crest below d
        let root = d - pitch - 0.5;
        let (flange, body, length, circle, hole, screw) = match d {
            d if d < 11.0 => (42.0, 25.0, 25.0, 34.0, 5.0, M4),
            d if d < 19.0 => (48.0, 28.0, 35.0, 38.0, 6.0, M5),
            _ => (55.0, 32.0, 44.0, 45.0, 7.0, M6),
        };
        let thick = if d < 11.0 { 10.0 } else { 12.0 };
        // journals below the bottom of the thread; 10 mm is too thin for that and runs through its bearings like T8
        let (bearing, stub, lock) = match d {
            d if d < 11.0 => (B6000, 10.0, ("軸固定環 10×20×10", 20.0, 10.0)),
            d if d < 13.0 => (B608, 6.0, ("鎖緊螺帽 M8×1", 16.0, 4.0)),
            d if d < 19.0 => (Bearing { name: "7000 角接觸", ..B6000 }, 8.0, ("鎖緊螺帽 M10×1", 18.0, 4.0)),
            d if d < 22.0 => (Bearing { name: "7002 角接觸", d: 15.0, outer: 32.0, width: 9.0 }, 12.0, ("鎖緊螺帽 M15×1", 25.0, 5.0)),
            _ => (Bearing { name: "7003 角接觸", d: 17.0, outer: 35.0, width: 10.0 }, 15.0, ("鎖緊螺帽 M17×1", 28.0, 5.0)),
        };
        Screw {
            name, code, d, lead: pitch * starts, root, rating: THREAD_PRESSURE * surface, holds, ball: false, kind: ThreadKind::Trapezoidal, bronze: true, flange: [flange, flange, thick], body,
            length, boss: 0.0, circle, hole, screw, angles: &[30.0, 90.0, 150.0, 210.0, 270.0, 330.0], journal: bearing.d, stub, bearing, lock, efficiency,
        }
    };
    // Square threads, IS 4694: diameter, pitch and core diameter. Nobody lists flanged nuts for them, so they are made to order with the
    // outside of the nut for the trapezoidal screw of that size.
    let square = |name, [d, pitch, core]: [f64; 3], like: Screw| {
        let (holds, efficiency) = thread(d - 0.5 * pitch, pitch, 0.0);
        // the threads touch over their height without the play of 0.25 mm
        let surface = PI * (d - 0.5 * pitch) * (0.5 * (d - core) - 0.25) * like.length / pitch;
        // journals below the bottom of the thread
        let (bearing, stub, lock) = match core {
            c if c < 9.0 => (like.bearing, like.stub, like.lock),
            c if c < 11.0 => (B608, 6.0, ("鎖緊螺帽 M8×1", 16.0, 4.0)),
            c if c < 15.5 => (Bearing { name: "7000 角接觸", ..B6000 }, 8.0, ("鎖緊螺帽 M10×1", 18.0, 4.0)),
            c if c < 18.5 => (Bearing { name: "7002 角接觸", d: 15.0, outer: 32.0, width: 9.0 }, 12.0, ("鎖緊螺帽 M15×1", 25.0, 5.0)),
            _ => (Bearing { name: "7003 角接觸", d: 17.0, outer: 35.0, width: 10.0 }, 15.0, ("鎖緊螺帽 M17×1", 28.0, 5.0)),
        };
        Screw {
            name, code: "IS 4694 方牙，青銅法蘭螺帽訂製", d, lead: pitch, root: core, rating: THREAD_PRESSURE * surface, holds, kind: ThreadKind::Square, journal: bearing.d, stub, bearing, lock, efficiency,
            ..like
        }
    };
    // with its flats above and below the nut needs the least height
    const SIX: &[f64] = &[0.0, 45.0, 135.0, 180.0, 225.0, 315.0];
    let angular = |name, d, outer, width| Bearing { name, d, outer, width };
    // diameter, lead, ball and Ca [kgf]; flange, body, length, circle of the holes
    let ball = |name, code, [d, lead, ball, ca]: [f64; 4], flange, body, length, circle, screw: Metric| {
        let (bearing, stub, lock) = match d {
            d if d < 14.0 => (angular("7000 角接觸", 10.0, 26.0, 8.0), 8.0, ("鎖緊螺帽 M10×1", 18.0, 4.0)),
            d if d < 18.0 => (angular("7001 角接觸", 12.0, 28.0, 8.0), 10.0, ("鎖緊螺帽 M12×1", 22.0, 4.0)),
            d if d < 22.0 => (angular("7002 角接觸", 15.0, 32.0, 9.0), 12.0, ("鎖緊螺帽 M15×1", 25.0, 5.0)),
            _ => (angular("7003 角接觸", 17.0, 35.0, 10.0), 15.0, ("鎖緊螺帽 M17×1", 28.0, 5.0)),
        };
        Screw {
            name, code, d, lead, root: d + 0.4 - ball, rating: 9.80665 * ca, holds: false, ball: true, kind: ThreadKind::Ball, bronze: false, flange, body, length, boss: 0.0, circle, hole: screw.clear, screw, angles: SIX,
            journal: bearing.d, stub, bearing, lock, efficiency: 0.9,
        }
    };
    let (f12, f16, f20, f25) = ([40.0, 30.0, 10.0], [48.0, 40.0, 10.0], [58.0, 44.0, 10.0], [62.0, 48.0, 10.0]);
    match m {
        ScrewModel::T8x2 => t8("T8×2", 2.0),
        ScrewModel::T8x4 => t8("T8×4", 4.0),
        ScrewModel::T8x8 => t8("T8×8", 8.0),
        ScrewModel::Tr10x2 => tr("Tr10×2", "L1331.R10-02", [10.0, 2.0, 1.0], 250.0),
        ScrewModel::Tr10x4 => tr("Tr10×4", "L1331.R10-04", [10.0, 2.0, 2.0], 250.0),
        ScrewModel::Tr12x3 => tr("Tr12×3", "L1331.R12-03", [12.0, 3.0, 1.0], 400.0),
        ScrewModel::Tr12x6 => tr("Tr12×6", "L1331.R12-06", [12.0, 3.0, 2.0], 400.0),
        ScrewModel::Tr14x3 => tr("Tr14×3", "L1331.R14-03", [14.0, 3.0, 1.0], 460.0),
        ScrewModel::Tr14x6 => tr("Tr14×6", "L1331.R14-06", [14.0, 3.0, 2.0], 460.0),
        ScrewModel::Tr16x4 => tr("Tr16×4", "L1331.R16-04", [16.0, 4.0, 1.0], 530.0),
        ScrewModel::Tr16x8 => tr("Tr16×8", "L1331.R16-08", [16.0, 4.0, 2.0], 530.0),
        ScrewModel::Tr20x4 => tr("Tr20×4", "L1331.R20-04", [20.0, 4.0, 1.0], 870.0),
        ScrewModel::Tr20x8 => tr("Tr20×8", "L1331.R20-08", [20.0, 4.0, 2.0], 870.0),
        ScrewModel::Tr24x5 => tr("Tr24×5", "L1331.R24-05", [24.0, 5.0, 1.0], 1040.0),
        ScrewModel::Tr24x10 => tr("Tr24×10", "L1331.R24-10", [24.0, 5.0, 2.0], 1040.0),
        ScrewModel::Sq10x2 => square("Sq10×2", [10.0, 2.0, 8.0], screw(ScrewModel::Tr10x2)),
        ScrewModel::Sq12x2 => square("Sq12×2", [12.0, 2.0, 10.0], screw(ScrewModel::Tr12x3)),
        ScrewModel::Sq14x2 => square("Sq14×2", [14.0, 2.0, 12.0], screw(ScrewModel::Tr14x3)),
        ScrewModel::Sq16x2 => square("Sq16×2", [16.0, 2.0, 14.0], screw(ScrewModel::Tr16x4)),
        ScrewModel::Sq20x2 => square("Sq20×2", [20.0, 2.0, 18.0], screw(ScrewModel::Tr20x4)),
        ScrewModel::Sq22x5 => square("Sq22×5", [22.0, 5.0, 17.0], screw(ScrewModel::Tr24x5)),
        ScrewModel::Sq24x5 => square("Sq24×5", [24.0, 5.0, 19.0], screw(ScrewModel::Tr24x5)),
        ScrewModel::Sq24x8 => square("Sq24×8", [24.0, 8.0, 16.0], screw(ScrewModel::Tr24x5)),
        ScrewModel::Sfu1204 => ball("SFU1204", "SFU01204-4", [12.0, 4.0, 2.5, 902.0], f12, 24.0, 40.0, 32.0, M4),
        ScrewModel::Sfu1605 => ball("SFU1605", "SFU01605-4", [16.0, 5.0, 3.175, 1380.0], f16, 28.0, 50.0, 38.0, M5),
        ScrewModel::Sfu1610 => ball("SFU1610", "SFU01610-3", [16.0, 10.0, 3.175, 1103.0], f16, 28.0, 57.0, 38.0, M5),
        // the shafts of this series are 15 mm thick
        ScrewModel::Sfb1620 => ball("SFB1620", "SFB01620-1.8", [15.0, 20.0, 2.778, 554.0], f16, 28.0, 50.0, 38.0, M5),
        ScrewModel::Sfu2005 => ball("SFU2005", "SFU02005-4", [20.0, 5.0, 3.175, 1551.0], f20, 36.0, 51.0, 47.0, M6),
        ScrewModel::Sfb2010 => ball("SFB2010", "SFB02010-3.8", [20.0, 10.0, 3.175, 1516.0], f20, 36.0, 52.0, 47.0, M6),
        ScrewModel::Sfb2020 => ball("SFB2020", "SFB02020-1.8", [20.0, 20.0, 3.175, 764.0], f20, 36.0, 52.0, 47.0, M6),
        ScrewModel::Sfu2505 => ball("SFU2505", "SFU02505-4", [25.0, 5.0, 3.175, 1724.0], f25, 40.0, 51.0, 51.0, M6),
        ScrewModel::Sfu2510 => ball("SFU2510", "SFU02510-4", [25.0, 10.0, 4.762, 2954.0], [62.0, 48.0, 12.0], 40.0, 85.0, 51.0, M6),
    }
}

/// Square flange with a round pilot behind it, and four screws in the corners.
#[derive(Clone, Copy, Debug)]
pub struct Flange {
    /// Side of the square and the circle that rounds its corners.
    pub square: f64,
    pub corners: f64,
    pub thick: f64,
    /// Diameter and length of the pilot.
    pub pilot: [f64; 2],
    pub circle: f64,
    pub hole: f64,
    /// Diameter and depth of the recess for the heads.
    pub head: [f64; 2],
    pub screw: Metric,
}

impl Flange {
    pub fn length(&self) -> f64 {
        self.thick + self.pilot[1]
    }
}

/// Unit that holds a screw along its axis. The shoulder of the screw is level with the end of the pilot, the nut lies on the flange.
#[derive(Clone, Copy, Debug)]
pub struct FixedUnit {
    pub name: &'static str,
    pub flange: Flange,
    /// Journal with its thread: diameter and length; end of the shaft behind it: diameter and usual length.
    pub journal: [f64; 2],
    pub stub: [f64; 2],
    /// Thread at the end of the journal and its length.
    pub thread: (&'static str, f64),
    /// Nut: diameter and how far it stands out of the flange.
    pub nut: [f64; 2],
    /// Diameters of the screws that the catalog recommends.
    pub usual: &'static [u32],
    /// Static load along the axis [N], and speed [rpm].
    pub load: f64,
    pub rpm: f64,
}

/// Unit that lets the other end slide. Its ball bearing is level with the front of the flange.
#[derive(Clone, Copy, Debug)]
pub struct FreeUnit {
    pub name: &'static str,
    pub flange: Flange,
    /// Journal: diameter and length.
    pub journal: [f64; 2],
    /// Ball bearing: outer diameter and width, which is also the distance from the shoulder to the groove.
    pub bearing: [f64; 2],
    /// Groove for the ring: diameter and width; the ring: thickness and height.
    pub groove: [f64; 2],
    pub ring: [f64; 2],
}

/// Support units for the ends of a screw, TBI Motion FK (sheet L011176 of Anaheim Automation) and FF (their product page), with the ends
/// of the shaft that go with them. The trapezoidal screws have a deeper thread and take the size that is still below its bottom.
/// Not in the catalog: the diameters of the nuts; the bearings of FF follow from their bore and width (608, 6000, 6002, 6204); rings DIN 471.
pub fn units(m: ScrewModel) -> Option<(FixedUnit, FreeUnit)> {
    let s = screw(m);
    let flange = |[square, corners, thick, d, l, circle, hole, head, deep]: [f64; 9], screw| Flange { square, corners, thick, pilot: [d, l], circle, hole, head: [head, deep], screw };
    let kgf = 9.80665;
    let fk8 = FixedUnit {
        name: "FK8", flange: flange([35.0, 43.0, 9.0, 28.0, 14.0, 35.0, 3.4, 6.5, 4.0], M3), journal: [8.0, 32.0], stub: [6.0, 9.0], thread: ("M8×1", 10.0),
        nut: [16.0, 7.0], usual: &[10, 12], load: 450.0 * kgf, rpm: 28000.0,
    };
    let fk10 = FixedUnit {
        name: "FK10", flange: flange([42.0, 52.0, 10.0, 34.0, 17.0, 42.0, 4.5, 8.0, 4.0], M4), journal: [10.0, 36.0], stub: [8.0, 15.0], thread: ("M10×1", 11.0),
        nut: [18.0, 7.5], usual: &[12, 14, 15], load: 620.0 * kgf, rpm: 16800.0,
    };
    let fk12 = FixedUnit {
        name: "FK12", flange: flange([44.0, 54.0, 10.0, 36.0, 17.0, 44.0, 4.5, 8.0, 4.0], M4), journal: [12.0, 36.0], stub: [10.0, 15.0], thread: ("M12×1", 11.0),
        nut: [22.0, 7.5], usual: &[14, 15, 16], load: 679.0 * kgf, rpm: 15400.0,
    };
    let fk15 = FixedUnit {
        name: "FK15", flange: flange([52.0, 63.0, 15.0, 40.0, 17.0, 50.0, 5.5, 9.5, 6.0], M5), journal: [15.0, 47.0], stub: [12.0, 20.0], thread: ("M15×1", 13.0),
        nut: [25.0, 10.0], usual: &[18, 20], load: 775.0 * kgf, rpm: 13300.0,
    };
    let fk20 = FixedUnit {
        name: "FK20", flange: flange([68.0, 85.0, 22.0, 57.0, 30.0, 70.0, 6.6, 11.0, 10.0], M6), journal: [20.0, 62.0], stub: [17.0, 25.0], thread: ("M20×1", 17.0),
        nut: [32.0, 8.0], usual: &[25, 28, 30], load: 1820.0 * kgf, rpm: 9100.0,
    };
    let ff10 = FreeUnit {
        name: "FF10", flange: flange([35.0, 43.0, 7.0, 28.0, 5.0, 35.0, 3.4, 6.5, 4.0], M3), journal: [8.0, 10.0], bearing: [22.0, 7.0], groove: [7.6, 0.9], ring: [0.8, 1.5],
    };
    let ff12 = FreeUnit {
        name: "FF12", flange: flange([42.0, 52.0, 7.0, 34.0, 8.0, 42.0, 4.5, 8.0, 4.0], M4), journal: [10.0, 11.0], bearing: [26.0, 8.0], groove: [9.6, 1.15], ring: [1.0, 1.8],
    };
    let ff15 = FreeUnit {
        name: "FF15", flange: flange([52.0, 63.0, 9.0, 40.0, 8.0, 50.0, 5.5, 9.5, 5.5], M5), journal: [15.0, 13.0], bearing: [32.0, 9.0], groove: [14.3, 1.15], ring: [1.0, 2.2],
    };
    let ff20 = FreeUnit {
        name: "FF20", flange: flange([68.0, 85.0, 11.0, 57.0, 9.0, 70.0, 6.6, 11.0, 6.5], M6), journal: [20.0, 19.0], bearing: [47.0, 14.0], groove: [19.0, 1.35], ring: [1.2, 2.6],
    };
    Some(match s.d {
        d if d < 11.0 => return None,
        d if d < 13.0 && !s.ball => (fk8, ff10),
        d if d < 13.0 => (fk10, ff10),
        // a shallow thread leaves enough for the usual size
        d if d < 17.0 && !s.ball && s.root < 13.0 => (fk10, ff10),
        d if d < 17.0 => (fk12, ff12),
        d if d < 24.5 => (fk15, ff15),
        _ => (fk20, ff20),
    })
}

/// Toothed belts for the carriage, open ended. Sources:
/// GT2 2M: Handson Technology HT-GT2-06 (thickness 1.38, teeth 0.75, pitch line 0.254), SDP/SI handbook table 3 (111 N per inch of width).
/// GT3 (3MR, 5MR) and HTD: Gates catalog E2/20065 p. 45, 49, 59 for the sections, Gates PowerGrip GT2 design manual p. 90, 91 for the
/// working tension of long belts with glass cords at each width; pitch line: SDP/SI table 4; teeth: SDP/SI table 8.
/// S3M, S5M (STD): sections and least teeth from ZZR (polyurethane, steel cords), pitch line and tension from MISUMI, whose tension is
/// reduced to 1/2 (S3M) and 2/3 (S5M) for drives as it asks for.
#[derive(Clone, Copy, Debug)]
pub struct Belt {
    pub name: &'static str,
    pub pitch: f64,
    pub width: f64,
    /// From the pitch line to the tip of the pulley and to the back of the belt.
    pub inside: f64,
    pub back: f64,
    /// Groove of the pulley: half of its width and its depth.
    pub groove: [f64; 2],
    /// What a pulley needs beyond the teeth: flange above the pitch circle, length and least teeth.
    pub flange: f64,
    pub hub: f64,
    pub least: u32,
    /// Least teeth for a normal life at up to about 1000 rpm.
    pub advised: u32,
    /// Teeth that are used if nothing else is given.
    pub usual: u32,
    /// Allowed pull [N].
    pub pull: f64,
    /// Shaft and bearing of a pulley that does not sit on the motor.
    pub shaft: Bearing,
    pub idler_screw: Metric,
}

pub fn belt(m: BeltModel) -> Belt {
    let make = |name, pitch: f64, [width, pull]: [f64; 2]| Belt {
        name, pitch, width, pull, inside: 0.0, back: 0.0, groove: [0.0; 2], flange: 1.9, hub: 8.0, least: 16, advised: 16, usual: 24, shaft: B6000, idler_screw: M6,
    };
    // larger pulleys, shafts and screws for a pitch of 5
    let five = |b: Belt| Belt { flange: 2.4, hub: 9.0, least: 14, usual: 22, shaft: B6001, idler_screw: M8, ..b };
    let gt2 = |name, size| Belt { inside: 0.254, back: 0.376, groove: [0.6, 0.8], flange: 1.6, hub: 7.0, usual: 20, shaft: B608, idler_screw: M5, ..make(name, 2.0, size) };
    let gt3 = |name, size| Belt { inside: 0.381, back: 0.909, groove: [0.95, 1.2], ..make(name, 3.0, size) };
    let gt5 = |name, size| Belt { inside: 0.5715, back: 1.3185, groove: [1.55, 2.0], advised: 18, ..five(make(name, 5.0, size)) };
    let h3 = |name, size| Belt { inside: 0.381, back: 0.819, groove: [0.95, 1.25], advised: 17, ..make(name, 3.0, size) };
    let h5 = |name, size| Belt { inside: 0.5715, back: 1.1285, groove: [1.55, 2.15], advised: 22, ..five(make(name, 5.0, size)) };
    let s3 = |name, size| Belt { inside: 0.381, back: 0.379, groove: [1.0, 1.2], least: 14, advised: 14, ..make(name, 3.0, size) };
    let s5 = |name, size| Belt { inside: 0.48, back: 1.01, groove: [1.65, 2.0], advised: 14, ..five(make(name, 5.0, size)) };
    match m {
        BeltModel::Gt2x6 => gt2("GT2 2M 6mm", [6.0, 26.0]),
        BeltModel::Gt2x9 => gt2("GT2 2M 9mm", [9.0, 39.0]),
        BeltModel::Gt3x9 => gt3("GT3 3M 9mm", [9.0, 242.0]),
        BeltModel::Gt3x15 => gt3("GT3 3M 15mm", [15.0, 433.0]),
        BeltModel::Gt5x15 => gt5("GT3 5M 15mm", [15.0, 608.0]),
        BeltModel::Gt5x25 => gt5("GT3 5M 25mm", [25.0, 1128.0]),
        BeltModel::S3x10 => s3("S3M 10mm", [10.0, 106.0]),
        BeltModel::S3x15 => s3("S3M 15mm", [15.0, 159.0]),
        BeltModel::S5x10 => s5("S5M 10mm", [10.0, 143.0]),
        BeltModel::S5x15 => s5("S5M 15mm", [15.0, 215.0]),
        BeltModel::S5x25 => s5("S5M 25mm", [25.0, 359.0]),
        BeltModel::Htd3x9 => h3("HTD 3M 9mm", [9.0, 153.0]),
        BeltModel::Htd3x15 => h3("HTD 3M 15mm", [15.0, 273.0]),
        BeltModel::Htd5x15 => h5("HTD 5M 15mm", [15.0, 434.0]),
        BeltModel::Htd5x25 => h5("HTD 5M 25mm", [25.0, 805.0]),
    }
}

/// Lengths of closed belts as numbers of teeth: Gates PowerGrip GT3 2MGT, HTD 3M and HTD 5M, catalog p. 46 and 50.
pub fn closed_belts(pitch: f64) -> &'static [u32] {
    if pitch == 2.0 {
        &[37, 38, 40, 45, 50, 56, 62, 65, 66, 67, 70, 71, 76, 79, 82, 84, 86, 89, 90, 92, 93, 97, 101, 104, 105, 106, 108, 110, 112, 116, 120, 121, 125, 126, 132, 137, 140, 142, 143, 144, 152, 155, 159, 160, 161, 165, 166, 168, 171, 178, 182, 185, 190, 193, 196, 200, 203, 206, 210, 214, 215, 218, 233, 237, 240, 244, 251, 258, 267, 272, 288, 300, 330, 345, 408, 465, 516, 582, 693, 850, 915]
    } else if pitch == 3.0 {
        &[35, 37, 40, 41, 42, 43, 47, 48, 50, 52, 53, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 67, 68, 70, 71, 72, 73, 74, 75, 78, 79, 81, 82, 83, 84, 85, 89, 92, 94, 95, 96, 97, 98, 99, 100, 102, 104, 105, 106, 110, 111, 112, 113, 114, 115, 119, 121, 124, 127, 128, 140, 145, 149, 154, 158, 159, 160, 162, 163, 167, 171, 174, 175, 177, 179, 184, 186, 188, 190, 191, 194, 197, 198, 200, 204, 209, 211, 215, 216, 223, 224, 227, 237, 240, 245, 246, 251, 268, 274, 294, 315, 327, 334, 357, 360, 392, 415, 421, 500, 510, 621, 642]
    } else {
        &[24, 36, 45, 51, 53, 54, 55, 56, 59, 60, 61, 65, 66, 67, 68, 69, 70, 72, 73, 74, 75, 77, 80, 81, 84, 85, 90, 92, 95, 100, 102, 104, 105, 107, 110, 112, 113, 115, 116, 120, 122, 123, 127, 128, 129, 133, 134, 139, 140, 142, 144, 148, 150, 151, 154, 155, 160, 165, 167, 172, 174, 178, 180, 185, 187, 188, 190, 193, 196, 200, 205, 207, 210, 220, 225, 227, 235, 240, 245, 254, 270, 276, 284, 319, 338, 358, 374, 420, 470]
    }
}

/// Shaft coupling: outer diameter, length, free space between the hubs, largest bore and rated torque [N·m].
#[derive(Clone, Copy, Debug)]
pub struct CouplerSize {
    pub d: f64,
    pub l: f64,
    pub gap: f64,
    pub bore: f64,
    pub torque: f64,
    /// Space between the spider and a hub.
    pub s: f64,
    /// Torque that the clamp holds on a shaft: `grip[0] + grip[1] · diameter` [N·m]; 0 if it is not known.
    pub grip: [f64; 2],
}

impl CouplerSize {
    /// Torque for a shaft that is at least this thick.
    pub fn rated(&self, bore: f64) -> f64 {
        if self.grip[0] > 0.0 { self.torque.min(self.grip[0] + self.grip[1] * bore) } else { self.torque }
    }
}

/// Usual sizes, the smallest first. The jaw couplings are KTR ROTEX GS 9 to 24 with clamping hubs and a spider of 92 Sh-A
/// (KTR-N 45510, tables 1 to 3); the other ones are typical sizes of the market.
pub fn couplers(kind: CouplerKind) -> &'static [CouplerSize] {
    const fn c(d: f64, l: f64, gap: f64, bore: f64, torque: f64) -> CouplerSize {
        CouplerSize { d, l, gap, bore, torque, s: 0.0, grip: [0.0; 2] }
    }
    const RIGID: &[CouplerSize] = &[c(20.0, 30.0, 1.0, 10.0, 3.0), c(25.0, 36.0, 1.0, 12.0, 6.0), c(32.0, 41.0, 1.0, 16.0, 12.0), c(40.0, 50.0, 1.0, 20.0, 25.0)];
    const BEAM: &[CouplerSize] = &[c(19.0, 25.0, 1.0, 8.0, 1.0), c(25.0, 30.0, 1.0, 12.0, 2.0), c(32.0, 41.0, 1.0, 16.0, 4.5), c(40.0, 55.0, 1.0, 20.0, 9.0)];
    const fn jaw(d: f64, l: f64, gap: f64, bore: f64, torque: f64, s: f64, grip: [f64; 2]) -> CouplerSize {
        CouplerSize { d, l, gap, bore, torque, s, grip }
    }
    const JAW: &[CouplerSize] = &[
        jaw(20.0, 30.0, 10.0, 11.0, 3.0, 1.0, [1.63, 0.11]),
        jaw(25.0, 34.0, 12.0, 12.0, 5.0, 1.0, [2.98, 0.166]),
        jaw(30.0, 35.0, 13.0, 16.0, 7.5, 1.5, [3.82, 0.165]),
        jaw(40.0, 66.0, 16.0, 24.0, 12.0, 2.0, [19.55, 0.675]),
        jaw(55.0, 78.0, 18.0, 28.0, 35.0, 2.0, [27.0, 0.675]),
    ];
    const DISC: &[CouplerSize] = &[c(26.0, 26.0, 3.0, 10.0, 1.5), c(34.0, 32.0, 3.0, 14.0, 3.0), c(39.0, 38.0, 3.0, 16.0, 6.0), c(44.0, 42.0, 3.0, 20.0, 9.0)];
    match kind {
        CouplerKind::Rigid => RIGID,
        CouplerKind::Beam => BEAM,
        CouplerKind::Jaw => JAW,
        CouplerKind::Disc => DISC,
    }
}

/// Cross-section of the profiles: grid, opening of the slot, its lip, half of its inner width and where that begins, half of the core,
/// half of the bottom of the slot, core hole and its screw.
pub struct Slot {
    pub grid: f64,
    pub open: f64,
    pub lip: f64,
    pub half: f64,
    pub bend: f64,
    pub core: f64,
    pub foot: f64,
    pub hole: f64,
    /// Side of the square hollows in the corners; 0: none.
    pub pocket: f64,
    pub screw: Metric,
    /// Slot nut: length along the slot, width, thickness.
    pub nut: [f64; 3],
}

/// The drawn shape: grid, slot and lip follow the catalogs, what is inside is drawn so that its mass is about right.
pub fn profile(s: Series) -> Slot {
    let slot = |grid, [open, lip, half, bend]: [f64; 4], [core, foot, hole, pocket]: [f64; 4], screw, nut| Slot { grid, open, lip, half, bend, core, foot, hole, pocket, screw, nut };
    match s {
        Series::S20 => slot(20.0, [6.2, 1.8, 5.75, 3.3], [3.9, 2.95, 4.2, 0.0], M5, [10.0, 9.6, 2.2]),
        Series::S30 => slot(30.0, [8.2, 2.0, 8.25, 5.55], [5.8, 4.2, 6.8, 4.2], M8, [16.0, 13.0, 4.0]),
        Series::S40 => slot(40.0, [8.2, 4.5, 10.0, 8.4], [7.5, 5.9, 6.8, 7.0], M8, [20.0, 16.0, 4.5]),
        Series::S40B => slot(40.0, [10.2, 4.5, 10.0, 9.0], [8.5, 6.5, 10.2, 7.5], M12, [22.0, 18.0, 5.0]),
        Series::S45 => slot(45.0, [8.4, 4.9, 7.0, 13.2], [7.0, 4.8, 6.8, 12.6], M8, [20.0, 13.0, 6.0]),
        Series::S45B => slot(45.0, [10.2, 4.5, 10.0, 9.8], [9.4, 7.3, 10.2, 10.2], M12, [22.0, 18.0, 5.0]),
        Series::S45H => slot(45.0, [10.2, 6.1, 10.0, 10.3], [9.4, 7.3, 10.2, 9.5], M12, [22.0, 18.0, 5.0]),
        Series::J20 => slot(20.0, [4.5, 1.7, 4.2, 4.8], [3.9, 2.4, 3.3, 3.0], M4, [9.0, 7.6, 2.8]),
        Series::J30 => slot(30.0, [6.4, 2.8, 5.4, 7.0], [5.5, 3.2, 5.0, 5.5], M6, [12.0, 10.0, 4.0]),
        Series::J40 => slot(40.0, [8.2, 4.4, 7.2, 9.6], [7.0, 4.4, 6.8, 8.0], M8, [16.0, 13.4, 5.0]),
        Series::J45 => slot(45.0, [8.2, 4.4, 7.2, 11.0], [7.5, 4.6, 6.8, 11.5], M8, [16.0, 13.4, 5.0]),
        Series::J50 => slot(50.0, [8.2, 4.4, 7.2, 13.0], [8.0, 4.8, 6.8, 12.0], M8, [16.0, 13.4, 5.0]),
    }
}

/// What the catalog says about a profile.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub name: &'static str,
    /// [kg/m]
    pub mass: f64,
    /// Second moment of area [mm⁴] of the profile lying flat, and on its side.
    pub inertia: [f64; 2],
}

/// Catalog data of a profile with this many cells across and in height, if there is one.
/// S20: haluminium; S30, S40B, S45B, S45H: Ganter GN 10b; S40, S45: RS PRO; J…: 楠英 NM.
pub fn catalog_section(s: Series, wide: u32, high: u32) -> Option<Section> {
    use Series::*;
    // cells, name, kg/m, moments in cm⁴ about the long and about the short side
    type Row = (Series, [u32; 2], &'static str, f64, [f64; 2]);
    const ALL: [Row; 37] = [
        (S20, [1, 1], "S6-20×20", 0.50, [0.72, 0.72]),
        (S20, [2, 1], "S6-20×40", 0.90, [1.42, 4.64]),
        (S20, [3, 1], "S6-20×60", 1.29, [1.92, 14.64]),
        (S20, [4, 1], "S6-20×80", 1.85, [2.39, 32.29]),
        (S30, [1, 1], "GN 10b 30×30", 0.85, [2.77, 2.77]),
        (S30, [2, 1], "GN 10b 30×60", 1.49, [5.09, 19.7]),
        (S40, [1, 1], "RS PRO 40×40", 1.75, [9.18, 9.18]),
        (S40, [2, 1], "RS PRO 40×80", 3.05, [16.93, 70.07]),
        (S40B, [1, 1], "GN 10b 40×40 L", 1.51, [9.06, 9.06]),
        (S40B, [2, 1], "GN 10b 40×80 L", 2.67, [17.2, 63.2]),
        (S40B, [2, 2], "GN 10b 80×80 L", 4.98, [132.6, 132.6]),
        (S45, [1, 1], "RS PRO 45×45", 1.65, [10.79, 10.79]),
        (S45, [2, 1], "RS PRO 45×90", 2.46, [17.83, 72.40]),
        (S45B, [1, 1], "GN 10b 45×45 L", 1.55, [11.7, 11.7]),
        (S45B, [2, 1], "GN 10b 45×90 L", 3.05, [23.5, 81.8]),
        (S45B, [2, 2], "GN 10b 90×90 L", 6.34, [210.5, 210.5]),
        (S45H, [1, 1], "GN 10b 45×45 S", 2.03, [13.9, 13.9]),
        (S45H, [2, 1], "GN 10b 45×90 S", 4.12, [32.3, 124.1]),
        (S45H, [2, 2], "GN 10b 90×90 S", 10.5, [302.0, 302.0]),
        (J20, [1, 1], "NM2020", 0.5, [0.65, 0.65]),
        (J20, [2, 1], "NM2040", 0.9, [1.23, 4.8]),
        (J30, [1, 1], "NM3030", 1.1, [3.55, 3.55]),
        (J30, [2, 1], "NM3060", 1.8, [6.66, 24.72]),
        (J30, [3, 1], "NM3090", 2.6, [9.32, 76.54]),
        (J30, [2, 2], "NM6060", 2.9, [44.32, 44.32]),
        (J40, [1, 1], "NM4040", 1.9, [11.3, 11.3]),
        (J40, [2, 1], "NM4080", 3.5, [22.78, 79.27]),
        (J40, [3, 1], "NM40120", 4.9, [32.42, 247.8]),
        (J40, [4, 1], "NM40160", 6.5, [42.99, 561.5]),
        (J40, [2, 2], "NM8080", 5.5, [145.82, 145.82]),
        (J40, [3, 2], "NM80120", 7.7, [210.1, 431.3]),
        (J40, [4, 2], "NM80160", 10.0, [275.72, 932.56]),
        (J45, [1, 1], "NM4545A", 2.0, [14.8, 14.8]),
        (J45, [2, 1], "NM4590", 4.3, [32.9, 131.0]),
        (J50, [1, 1], "NM5050", 2.8, [27.62, 27.62]),
        (J50, [2, 1], "NM50100", 5.5, [52.12, 190.57]),
        (J50, [2, 2], "NM100100", 7.1, [332.28, 332.28]),
    ];
    let (r, [flat, side]) = ALL.iter().filter(|r| r.0 == s).find_map(|r| if r.1 == [wide, high] { Some((r, r.4)) } else if r.1 == [high, wide] { Some((r, [r.4[1], r.4[0]])) } else { None })?;
    Some(Section { name: r.2, mass: r.3, inertia: [1e4 * flat, 1e4 * side] })
}

/// Material of plates.
pub struct StockData {
    pub name: &'static str,
    /// [g/cm³]
    pub density: f64,
    /// Modulus of elasticity [N/mm²].
    pub young: f64,
    /// Yield point or proof stress [N/mm²].
    pub strength: f64,
    pub steel: bool,
}

/// Miki Pulley's table for A2017, A7075, S45C, SUS304 and the strength of SS400; 楠英 for the strength of A6061.
pub fn stock(s: Stock) -> StockData {
    let of = |name, density, young, strength, steel| StockData { name, density, young, strength, steel };
    match s {
        Stock::A5052 => of("A5052-H112", 2.68, 70_000.0, 125.0, false),
        Stock::A6061 => of("A6061-T6", 2.70, 69_000.0, 275.0, false),
        Stock::A2017 => of("A2017-T4", 2.79, 69_000.0, 196.0, false),
        Stock::A7075 => of("A7075-T6", 2.80, 72_000.0, 471.0, false),
        Stock::Ss400 => of("SS400", 7.85, 205_000.0, 216.0, true),
        Stock::S45c => of("S45C", 7.84, 205_000.0, 343.0, true),
        Stock::Sus304 => of("SUS304", 8.03, 197_000.0, 206.0, true),
    }
}

/// Modulus of elasticity of the profiles [N/mm²], EN AW-6063 in the data sheet of Ganter GN 10b.
pub const E_PROFILE: f64 = 70_000.0;

/// Racks with bolt holes of KHK: SRFK1 and SRFD1.5 to 3, S45C, 20°, grade KHK R001-4. "Steel Racks with Bolt Holes", pages 246 and 247 of
/// their catalog.
pub struct Rack {
    pub name: &'static str,
    pub module: f64,
    /// Face width, height, and height from the back to the pitch line.
    pub width: f64,
    pub height: f64,
    pub pitch_line: f64,
    /// Middle of the holes above the back, their screw, the hole itself, and diameter and depth of its counterbore (0 if there is none).
    pub hole: f64,
    pub screw: Metric,
    pub bore: f64,
    pub sunk: [f64; 2],
    /// Allowed tangential force [N] for bending of the teeth, and for their surface with a pinion of 30 teeth: JGMA 401-01 and 402-01,
    /// 100 rpm, more than 10⁷ cycles, load in both directions, safety 1.2 and 1.15, pinion held at one end.
    pub bending: f64,
    pub surface: f64,
    /// With a gear of the same quality [mm].
    pub backlash: [f64; 2],
    pub bars: Vec<RackBar>,
    /// [kg/m]
    pub mass: f64,
    pub teeth: RackTeeth,
    /// Helix angle [°]; 0 for straight teeth.
    pub helix: f64,
    /// Made to order: nobody lists it, and the allowed forces are estimates from straight teeth.
    pub custom: bool,
}

impl Rack {
    fn cos(&self) -> f64 {
        self.helix.to_radians().cos()
    }

    /// Distance of the teeth along the rack. The module is that of the section across the teeth.
    pub fn pitch(&self) -> f64 {
        std::f64::consts::PI * self.module / self.cos()
    }

    /// Radius of the pitch circle of a pinion.
    pub fn radius(&self, teeth: u32) -> f64 {
        0.5 * self.module * teeth as f64 / self.cos()
    }

    /// Pressure angle along the rack [rad].
    pub fn pressure(&self) -> f64 {
        (20f64.to_radians().tan() / self.cos()).atan()
    }

    /// How far the teeth are shifted at this depth behind the front, to the right for someone who looks at the front.
    pub fn lean(&self, depth: f64) -> f64 {
        let way = if self.teeth == RackTeeth::Herringbone { depth.min(self.width - depth) } else { depth };
        way * self.helix.to_radians().tan()
    }

    /// The most of it, by which a rack is longer than its teeth.
    pub fn slant(&self) -> f64 {
        self.lean(if self.teeth == RackTeeth::Herringbone { 0.5 * self.width } else { self.width })
    }

    /// Thickness of a plate that holds the screws of the rack in its side.
    pub fn least_plate(&self) -> f64 {
        (self.hole + 0.5 * self.screw.tap + 3.0).ceil()
    }
}

/// Name behind the module, teeth, and the holes: from the end to the first one, their distance and number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RackBar(pub &'static str, pub u32, pub f64, pub f64, pub u32);

pub fn rack(m: RackModel) -> Rack {
    let of = |name, module, [width, height, pitch_line, hole]: [f64; 4], screw, [bore, dk, deep]: [f64; 3], [bending, surface, mass]: [f64; 3], backlash: [f64; 2], bars: &[RackBar]| Rack {
        name, module, width, height, pitch_line, hole, screw, bore, sunk: [dk, deep], bending, surface, backlash, bars: bars.to_vec(), mass, teeth: RackTeeth::Straight, helix: 0.0, custom: false,
    };
    const K1: &[RackBar] = &[RackBar("300J", 96, 20.80, 130.0, 3), RackBar("500J", 159, 24.76, 150.0, 4)];
    const D15: &[RackBar] = &[
        RackBar("300J", 64, 20.80, 130.0, 3), RackBar("500J", 106, 24.76, 150.0, 4), RackBar("1000", 212, 49.51, 180.0, 6), RackBar("1500", 320, 33.98, 180.0, 9), RackBar("2000", 435, 34.94, 180.0, 12),
    ];
    const D2: &[RackBar] = &[
        RackBar("300J", 48, 20.80, 130.0, 3), RackBar("500J", 80, 26.33, 150.0, 4), RackBar("1000", 160, 52.65, 180.0, 6), RackBar("1500", 240, 33.98, 180.0, 9), RackBar("2000", 326, 34.15, 180.0, 12),
    ];
    const D25: &[RackBar] = &[
        RackBar("300J", 38, 19.23, 130.0, 3), RackBar("500J", 64, 26.33, 150.0, 4), RackBar("1000", 128, 52.65, 180.0, 6), RackBar("1500", 192, 33.98, 180.0, 9), RackBar("2000", 261, 34.94, 180.0, 12),
    ];
    const D3: &[RackBar] = &[
        RackBar("300J", 32, 20.80, 130.0, 3), RackBar("500J", 53, 24.76, 150.0, 4), RackBar("1000", 106, 49.51, 180.0, 6), RackBar("1500", 160, 33.98, 180.0, 9), RackBar("2000", 217, 32.58, 180.0, 12),
    ];
    match m {
        RackModel::Srfk1 => of("SRFK1", 1.0, [10.0, 12.0, 11.0, 5.0], M4, [4.5, 0.0, 0.0], [958.0, 177.0, 0.861], [0.04, 0.21], K1),
        RackModel::Srfd15 => of("SRFD1.5", 1.5, [15.0, 20.0, 18.5, 8.0], M5, [6.0, 10.0, 6.0], [2160.0, 421.0, 2.146], [0.09, 0.25], D15),
        RackModel::Srfd2 => of("SRFD2", 2.0, [20.0, 25.0, 23.0, 10.0], M6, [7.0, 11.0, 7.0], [3830.0, 775.0, 3.559], [0.11, 0.28], D2),
        RackModel::Srfd25 => of("SRFD2.5", 2.5, [25.0, 30.0, 27.5, 12.0], M8, [9.0, 14.0, 8.6], [5990.0, 1240.0, 5.269], [0.13, 0.31], D25),
        RackModel::Srfd3 => of("SRFD3", 3.0, [30.0, 35.0, 32.0, 14.0], M10, [11.0, 17.5, 10.8], [8620.0, 1820.0, 7.334], [0.14, 0.35], D3),
    }
}

/// The rack that a drive has, with its teeth. Helical ones with bolt holes: KHK SRHFD, pages 262 and 263 of the catalog of racks.
pub fn rack_of(d: &Drive) -> Rack {
    let mut r = rack(d.rack);
    if d.rack_teeth == RackTeeth::Straight {
        return r;
    }
    (r.teeth, r.helix) = (d.rack_teeth, if d.helix > 0.0 { d.helix } else { 15.0 });
    if d.rack_teeth == RackTeeth::Helical && r.helix == 15.0 {
        let stock = match d.rack {
            RackModel::Srfd2 => Some(("SRHFD2", 25.0, 153, [4710.0, 1570.0, 4.451], [0.12, 0.31])),
            RackModel::Srfd3 => Some(("SRHFD3", 35.0, 102, [9910.0, 3520.0, 8.561], [0.15, 0.38])),
            _ => None,
        };
        if let Some((name, width, teeth, [bending, surface, mass], backlash)) = stock {
            (r.name, r.width, r.bending, r.surface, r.mass, r.backlash) = (name, width, bending, surface, mass, backlash);
            r.bars = vec![RackBar("1000R", teeth, 47.62, 180.0, 6)];
            return r;
        }
    }
    // from the same bar as the straight ones, with as many teeth as fit
    r.custom = true;
    r.bending *= HELICAL_BENDING;
    let pitch = r.pitch();
    for b in &mut r.bars {
        b.1 = (b.1 as f64 * r.helix.to_radians().cos() + 1e-9).floor() as u32;
        b.2 = 0.5 * (b.1 as f64 * pitch - b.3 * (b.4 - 1) as f64);
    }
    r
}

/// Bending: what helical teeth bear compared with straight ones of the same width. 4710 N / 25 mm (SRHFD2) to 3830 N / 20 mm (SRFD2). Their
/// surface bears more, which is not counted for teeth that are made to order.
const HELICAL_BENDING: f64 = 0.98;

/// Length of the hub and the pinions for a drive. Helical ones in stock: KHK SH, pages 204 and 205 of the catalog of helical gears; the one with 15
/// teeth is left out because of its undercut.
pub fn pinions_of(d: &Drive) -> (f64, Vec<Pinion>) {
    let r = rack_of(d);
    let of = |hub: f64, rows: [(u32, f64, f64, f64, f64, f64); 3]| (hub, rows.map(|(teeth, hub, bending, surface, hard, bore)| Pinion { teeth, hub, bending, surface, hard, bore, mate: teeth }).to_vec());
    match (r.teeth, r.custom, d.rack) {
        (RackTeeth::Straight, ..) => pinions(d.rack),
        (_, false, RackModel::Srfd2) => of(10.0, [(20, 32.0, 67.1, 5.85, 27.2, 12.0), (30, 50.0, 117.0, 15.3, 69.8, 12.0), (40, 60.0, 169.0, 28.9, 130.0, 18.0)]),
        (_, false, _) => of(15.0, [(20, 50.0, 211.0, 19.4, 88.7, 15.0), (30, 70.0, 368.0, 50.2, 225.0, 20.0), (40, 80.0, 531.0, 95.5, 418.0, 20.0)]),
        _ => {
            // the same force as with straight teeth acts on a larger radius
            let (hub, mut all) = pinions(d.rack);
            for p in &mut all {
                (p.bending, p.surface, p.hard) = (p.bending * HELICAL_BENDING / r.cos(), p.surface / r.cos(), p.hard / r.cos());
            }
            (hub, all)
        }
    }
}

/// Spur gears of KHK as pinions for these racks: SS1 to SS3 in S45C, shape S1, pages 110 to 123 of their catalog.
#[derive(Clone, Copy, Debug)]
pub struct Pinion {
    pub teeth: u32,
    pub hub: f64,
    /// Allowed torque [N·m] for bending, for the surface, and for the surface of hardened teeth, with a wheel of 30 teeth and otherwise
    /// under the conditions of the racks.
    pub bending: f64,
    pub surface: f64,
    pub hard: f64,
    /// Bore of the one in stock.
    pub bore: f64,
    /// Teeth of the gear with which the catalog rates the surface: 30 for SS, as many as its own for SH.
    pub mate: u32,
}

impl Pinion {
    /// Largest bore that leaves enough of the hub; the bores that KHK offers (J series) follow this rule.
    pub fn largest_bore(&self) -> f64 {
        self.hub - if self.hub > 22.0 { 12.0 } else { 8.0 }
    }

    /// Allowed tangential force on a rack [N]: bending and surface. The pressure between the teeth grows with (u + 1) / u, which is
    /// (mate + z) / mate in the table and 1 for a rack.
    pub fn force(&self, rack: &Rack, hard: bool) -> [f64; 2] {
        let r = 1e-3 * rack.radius(self.teeth);
        let surface = if hard { self.hard } else { self.surface };
        [self.bending / r, surface * (1.0 + self.teeth as f64 / self.mate as f64) / r]
    }
}

/// Length of the hub, and the pinions with 17 teeth or more, which have no undercut.
pub fn pinions(m: RackModel) -> (f64, Vec<Pinion>) {
    type Row = (u32, f64, f64, f64, f64);
    let of = |hub: f64, bore: [(u32, f64); 2], rows: &[Row]| {
        let one = |&(teeth, d, bending, surface, hard): &Row| Pinion { teeth, hub: d, bending, surface, hard, bore: if teeth < bore[1].0 { bore[0].1 } else { bore[1].1 }, mate: 30 };
        (hub, rows.iter().map(one).collect())
    };
    match m {
        RackModel::Srfk1 => of(10.0, [(20, 8.0), (30, 10.0)], &[
            (20, 16.0, 5.75, 0.33, 1.59), (21, 17.0, 6.17, 0.36, 1.77), (22, 18.0, 6.6, 0.40, 1.95), (23, 18.0, 7.03, 0.45, 2.15), (24, 20.0, 7.47, 0.49, 2.36), (25, 20.0, 7.91, 0.54, 2.57),
            (26, 22.0, 8.35, 0.58, 2.79), (27, 22.0, 8.79, 0.63, 3.01), (28, 22.0, 9.24, 0.68, 3.25), (29, 24.0, 9.69, 0.73, 3.49), (30, 25.0, 10.1, 0.79, 3.74),
        ]),
        RackModel::Srfd15 => of(10.0, [(17, 8.0), (26, 10.0)], &[
            (17, 21.0, 15.2, 0.80, 3.84), (18, 22.0, 16.6, 0.91, 4.35), (19, 23.0, 18.0, 1.03, 4.89), (20, 24.0, 19.4, 1.15, 5.47), (21, 25.0, 20.8, 1.29, 6.08), (22, 26.0, 22.3, 1.43, 6.72),
            (23, 27.0, 23.7, 1.58, 7.40), (24, 28.0, 25.2, 1.73, 8.12), (25, 30.0, 26.7, 1.90, 8.87), (26, 32.0, 28.2, 2.06, 9.62), (27, 34.0, 29.7, 2.23, 10.4), (28, 36.0, 31.2, 2.41, 11.2),
            (29, 37.0, 32.7, 2.60, 12.1), (30, 38.0, 34.2, 2.79, 12.9),
        ]),
        RackModel::Srfd2 => of(10.0, [(17, 12.0), (40, 15.0)], &[
            (17, 28.0, 36.0, 1.96, 9.23), (18, 30.0, 39.3, 2.23, 10.5), (19, 31.0, 42.6, 2.52, 11.8), (20, 32.0, 46.0, 2.83, 13.2), (21, 34.0, 49.4, 3.15, 14.7), (22, 36.0, 52.8, 3.50, 16.2),
            (23, 37.0, 56.3, 3.86, 17.9), (24, 38.0, 59.8, 4.24, 19.6), (25, 40.0, 63.3, 4.64, 21.4), (26, 42.0, 66.8, 5.04, 23.2), (27, 45.0, 70.4, 5.45, 25.1), (28, 45.0, 73.9, 5.89, 27.0),
            (29, 47.0, 77.5, 6.33, 29.1), (30, 50.0, 81.1, 6.80, 31.2),
        ]),
        RackModel::Srfd25 => of(12.0, [(17, 15.0), (38, 20.0)], &[
            (17, 35.0, 70.3, 3.93, 18.3), (18, 38.0, 76.7, 4.47, 20.7), (20, 40.0, 89.8, 5.66, 26.1), (22, 44.0, 103.0, 6.99, 32.1), (23, 46.0, 110.0, 7.71, 35.4), (24, 48.0, 117.0, 8.47, 38.8),
            (25, 50.0, 124.0, 9.26, 42.3), (26, 55.0, 130.0, 10.1, 45.9), (27, 60.0, 137.0, 10.9, 49.6), (28, 60.0, 144.0, 11.7, 53.4), (30, 65.0, 159.0, 13.6, 61.6),
        ]),
        RackModel::Srfd3 => of(15.0, [(17, 15.0), (25, 20.0)], &[
            (17, 39.0, 122.0, 6.93, 31.9), (18, 40.0, 133.0, 7.87, 36.2), (19, 45.0, 144.0, 8.88, 40.8), (20, 50.0, 155.0, 9.95, 45.6), (21, 52.0, 167.0, 11.1, 50.7), (22, 54.0, 178.0, 12.3, 56.1),
            (23, 56.0, 190.0, 13.6, 61.7), (24, 58.0, 202.0, 14.9, 67.7), (25, 60.0, 214.0, 16.3, 73.9), (26, 65.0, 226.0, 17.7, 80.1), (27, 65.0, 237.0, 19.2, 86.5), (28, 70.0, 250.0, 20.7, 93.2),
            (29, 70.0, 262.0, 22.3, 100.0), (30, 75.0, 274.0, 24.0, 107.0),
        ]),
    }
}
