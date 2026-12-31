//! What the motor has to do, and whether screw, shafts and belt can take it. Rough numbers for choosing parts, not a proof of strength.

use crate::asm::{Item, Part};
use crate::catalog::*;
use crate::geom::plain;
use crate::layout::Layout;
use crate::params::*;
use crate::parts;
use std::f64::consts::{PI, TAU};

/// Steps of a stepper per turn, and microsteps of the usual setting.
pub const STEPS: f64 = 200.0;
pub const MICROSTEPS: f64 = 16.0;
pub const G: f64 = 9.81;
/// Rolling friction of the guides, and the seals of one block [N].
pub const FRICTION: f64 = 0.01;
pub const SEAL: f64 = 2.0;
/// Modulus of elasticity of steel [N/mm²].
pub const E_STEEL: f64 = 206_000.0;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Calc {
    /// Movement of the carriage per turn of the motor [mm].
    pub per_turn: f64,
    /// Microsteps per mm at 1/16; 0 for servos.
    pub steps_per_mm: f64,
    /// Turns per minute of the motor and of the screw or pulley at the wanted speed.
    pub motor_rpm: f64,
    pub driven_rpm: f64,
    /// Everything that moves with the carriage, without and with the load [kg].
    pub own_mass: f64,
    pub moving_mass: f64,
    /// Forces on the carriage: acceleration, friction, weight on a vertical axis, and all of them with the force of the load [N].
    pub force_inertia: f64,
    pub force_friction: f64,
    pub force_weight: f64,
    /// Drag from installed covers and longitudinal working force [N].
    pub force_cover: f64,
    pub force_work: f64,
    pub force: f64,
    /// Mass on a second axis that this motor moves as well [kg], and what the motor has to push for both axes: all of it, and its share for
    /// the acceleration [N].
    pub twin_mass: f64,
    pub motor_force: f64,
    pub motor_inertia_force: f64,
    /// Share of the work of the motor that arrives at the carriage.
    pub efficiency: f64,
    /// Inertia at the motor shaft [kg·cm²]: rotor, turning parts, and what moves with the carriage.
    pub inertia_rotor: f64,
    pub inertia_turning: f64,
    pub inertia_moving: f64,
    /// Angular acceleration of the motor [rad/s²].
    pub alpha: f64,
    /// Torque of the motor [N·m]: while it accelerates, at constant speed, while it brakes, and the root mean square of going to and fro.
    pub torque: f64,
    pub torque_steady: f64,
    pub torque_braking: f64,
    pub torque_rms: f64,
    /// What the motor can give at this speed [N·m]: for a short time, and all the time (servos only).
    pub torque_available: f64,
    pub torque_lasting: f64,
    /// `torque_available` is only a guess, because there is no diagram of this motor.
    pub estimated: bool,
    /// Highest speed of the screw, with a safety factor of 0.8 [rpm]; 0 without a screw.
    pub critical_rpm: f64,
    /// Load under which the screw buckles, with a safety factor of 2 [N]; 0 without a screw.
    pub buckling: f64,
    /// Highest speed of the balls in the nut, as diameter · speed ≤ 50000 [rpm]; 0 without a ball screw.
    pub ball_rpm: f64,
    /// Life of a ball screw with the factor for shocks [km]; 0 without one.
    pub screw_life: f64,
    /// Pressure between the threads of a trapezoidal or square screw [N/mm²]; 0 without one.
    pub thread_pressure: f64,
    /// Teeth of the smallest pulley for its belt, and how many the belt should have for a normal life; 0 without belts.
    pub pulley_teeth: [u32; 2],
    /// Allowed pull of the belt that moves the carriage [N]; 0 without one.
    pub belt_pull: f64,
    /// Rack drive [N]: allowed force between the teeth for the bending and the surface of the rack and of the pinion; what presses on the end
    /// of the motor shaft while it accelerates; and what a guide block bears because the rack pushes beside the middle. 0 without a rack.
    pub rack_limits: [f64; 4],
    pub shaft_load: f64,
    /// Along the motor shaft, from helical teeth [N].
    pub shaft_push: f64,
    pub rack_tilt: f64,
    /// Pull in the belt, or force between the teeth of the gears, of an offset motor, and what the belt allows [N]; 0 without them.
    pub offset_force: f64,
    pub offset_pull: f64,
    /// Load on one block of the guides with the factor for shocks [N], and its life [km]; 0 without a load.
    pub block_load: f64,
    pub block_life: f64,
    /// Bending of the shafts under the load in the middle [mm]; 0 if they are supported.
    pub deflection: f64,
    /// Speeding up, constant speed, and time for the whole travel [s].
    pub ramp_time: f64,
    pub steady_time: f64,
    pub travel_time: f64,
    /// Run into the stops at the working speed: moving mass with everything that turns [kg], stiffness of the stops of one end [N/mm], how
    /// far they are compressed [mm] and what part of their length that is, and the largest force of both together [N]; 0 without stops.
    pub stop_mass: f64,
    pub stop_stiffness: f64,
    pub stop_way: f64,
    pub stop_strain: f64,
    pub stop_force: f64,
    /// Pushing force at the carriage at the working speed [N]: what the motor gives with its safety factor, what the weakest part of the drive
    /// allows and which one that is, and what is left for work after friction and weight.
    pub thrust_motor: f64,
    pub thrust_drive: f64,
    pub thrust_part: &'static str,
    pub thrust_free: f64,
    /// Screw under `force` with the carriage at its far end: how much its length changes, and how far the carriage lags because it is twisted
    /// [mm]; stiffness of both together [N/µm]. 0 without a screw.
    pub screw_stretch: f64,
    pub screw_twist: f64,
    pub screw_stiffness: f64,
    pub engineering: crate::engineering::Results,
    pub warnings: Vec<String>,
}

/// Shear modulus of steel [N/mm²].
pub const G_STEEL: f64 = 79_300.0;
/// Diameter of a rolled ball screw [mm] times its speed [rpm].
pub const BALL_SPEED: f64 = 50_000.0;
/// Least safety factor of the torque.
pub const SAFETY: f64 = 1.5;
/// Largest inertia of the load compared with that of the rotor that is easy to control.
pub const INERTIA_RATIO: f64 = 10.0;
/// Wanted life of the guides [km].
pub const LIFE: f64 = 10_000.0;
/// Factor for shocks on the guides.
pub const SHOCK: f64 = 1.5;
/// Largest bending of the shafts [mm].
pub const BENDING: f64 = 0.1;

impl Calc {
    /// Of the torque: for a short time, and for servos also all the time.
    pub fn safety(&self) -> f64 {
        let short = self.torque_available / self.torque.max(1e-9);
        if self.torque_lasting > 0.0 { short.min(self.torque_lasting / self.torque_rms.max(1e-9)) } else { short }
    }
    pub fn inertia_ratio(&self) -> f64 {
        (self.inertia_turning + self.inertia_moving) / self.inertia_rotor
    }
}

/// Dynamic load rating of one block of the guides [kN].
pub fn rating(s: &AxisSpec) -> f64 {
    match s.guide.kind {
        GuideKind::Rail => rail(s.guide.rail).rating,
        GuideKind::Shaft => shaft_block(s.guide.shaft_diameter, s.guide.shaft_mount).map_or(0.0, |b| b.rating),
    }
}

/// Torque that a coupling has to carry [N·m]. For a short time it takes twice its rated torque, which covers the peaks of a servo.
pub fn coupler_torque(s: &AxisSpec, m: &MotorSize, c: &Calc) -> f64 {
    let share = if s.motor.torque > 0.0 { s.motor.torque / m.torque } else { 1.0 };
    c.torque.max(m.torque * share).max(0.5 * m.peak * share)
}

/// What holds a vertical axis without power, and whether anything does.
pub fn holding(s: &AxisSpec, m: &MotorSize) -> (&'static str, bool) {
    if s.motor.brake && !m.stepper() {
        ("馬達煞車", true)
    } else if s.drive.kind == DriveKind::Screw && screw(s.drive.screw).holds {
        ("螺桿自鎖", true)
    } else {
        ("沒有", false)
    }
}

/// Smallest limit of a rack drive and its name.
pub fn weakest(limits: [f64; 4]) -> (f64, &'static str) {
    limits.into_iter().zip(RACK_LIMITS).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default()
}

/// Names of the limits of a rack drive.
pub const RACK_LIMITS: [&str; 4] = ["齒條齒根彎曲", "齒條齒面", "小齒輪齒根彎曲", "小齒輪齒面"];

/// Allowed force between the teeth of rack and pinion [N], from the tables of KHK (JGMA 401 and 402). The surface of a rack is rated with a
/// pinion of 30 teeth; what it bears grows with the diameter of the pinion.
pub fn rack_limits(s: &AxisSpec, teeth: u32) -> [f64; 4] {
    let r = rack_of(&s.drive);
    let own = pinions_of(&s.drive).1.into_iter().find(|p| p.teeth == teeth).map_or([0.0; 2], |p| p.force(&r, s.drive.pinion_hard));
    [r.bending, r.surface * teeth as f64 / 30.0, own[0], own[1]]
}

/// What a guide block bears besides the load [N], because the rack pushes with `force` beside the middle of the carriage and its teeth
/// press the pinion upwards.
pub fn rack_tilt(s: &AxisSpec, d: &crate::layout::Dims, force: f64) -> f64 {
    let Some(r) = &d.rack else { return 0.0 };
    let up = force * r.pressure.tan();
    let blocks = s.block_count() as f64;
    // helical teeth push sideways as well, at the height of the pitch line
    let aside = r.axial(force);
    let height = (d.drive_z - 0.5 * d.carriage_z).abs();
    aside / blocks + aside * height / (s.guide.blocks as f64 * d.spacing) + force * r.offset / crate::tablecalc::arm(s.guide.blocks, s.guide_count(), d) + up * r.offset / (s.guide.blocks as f64 * d.spacing) + up / blocks
}

/// A second axis that is driven through a link by the motor of the first one.
#[derive(Clone, Debug, Default)]
pub struct Twin {
    /// What moves with the second carriage [kg].
    pub mass: f64,
    /// Inertia of what turns in the second axis and in the link, each times the square of its turn per movement [kg·cm²·(rad/mm)²].
    pub turning: f64,
    /// Share of the work that a link lets through.
    pub efficiency: f64,
}

/// Compressive stress per strain [N/mm²] of a stop whose loaded face is `shape` times as large as its sides.
/// Urethane 90 Shore A: secants at 10 to 20 % read from the curves for the shapes 0.5, 1 and 2 in Boedeker's guide (figure 3), linear below.
/// Nylon: PA6 cast, MC 907, ASTM D695.
pub fn stop_modulus(kind: StopKind, shape: f64) -> f64 {
    match kind {
        StopKind::Nylon => 2760.0,
        _ if shape <= 1.0 => 72.0 * shape,
        _ => 72.0 + 93.0 * (shape.min(2.0) - 1.0),
    }
}

/// Inertia of turning parts, each times the square of its turn per movement of the carriage [kg·cm²·(rad/mm)²].
pub fn turning(parts: &[Part], items: &[Item]) -> f64 {
    let one = |i: &Item| {
        let Some(per_mm) = i.motion.rate() else { return 0.0 };
        let p = &parts[i.part];
        p.mesh.polar() * p.material.density() * 1e-8 * per_mm * per_mm
    };
    items.iter().map(one).sum()
}

pub fn calc(s: &AxisSpec, l: &Layout, twin: Option<&Twin>) -> Calc {
    let (d, m) = (&l.dims, l.motor);
    let screw_model = (s.drive.kind == DriveKind::Screw).then(|| screw(s.drive.screw));
    let b = belt(s.drive.belt);
    let radius = parts::pulley_radii(&b, d.pulley_teeth.max(1))[0];
    let per_driven = match (&screw_model, &d.rack) {
        (Some(k), _) => k.lead,
        (None, Some(r)) => TAU * r.radius,
        _ => TAU * radius,
    };
    let mut c = Calc { per_turn: per_driven / d.ratio, ..Calc::default() };
    if m.stepper() {
        c.steps_per_mm = STEPS * MICROSTEPS / c.per_turn;
    }
    c.motor_rpm = s.load.speed * 60.0 / c.per_turn;
    c.driven_rpm = c.motor_rpm / d.ratio;

    // Intermediate sheets and the two bellows contribute in proportion to their travel.
    c.own_mass = l.items.iter().map(|i| l.parts[i.part].mass() * i.motion.follow()).sum();
    c.moving_mass = c.own_mass + s.load.mass;
    let (mass, a) = (c.moving_mass, 1e-3 * s.load.acceleration);
    let vertical = s.load.mounting == Mounting::Vertical;
    c.force_inertia = mass * a;
    // rolling friction and the seals of the bearing blocks
    let blocks = s.block_count() as f64;
    c.force_friction = if vertical { 0.0 } else { FRICTION * mass * G } + SEAL * blocks;
    c.force_weight = if vertical { mass * G } else { 0.0 };
    c.force_cover = crate::engineering::cover_drag(s).iter().sum();
    // Both fields can describe the same cutting load. Do not count it twice.
    c.force_work = s.load.force.max(s.cutting.x.abs());
    c.force = c.force_inertia + c.force_friction + c.force_weight + c.force_work + c.force_cover;
    (c.motor_force, c.motor_inertia_force) = (c.force, c.force_inertia);
    if let Some(t) = twin {
        c.twin_mass = t.mass;
        c.motor_inertia_force += t.mass * a;
        c.motor_force += t.mass * a + FRICTION * t.mass * G + SEAL * blocks + c.force_cover;
    }
    c.efficiency = twin.map_or(1.0, |t| t.efficiency) * screw_model.as_ref().map_or(0.95, |k| k.efficiency) * if s.motor.coupling == Coupling::Direct { 1.0 } else { 0.95 };
    // way of the carriage per radian of the motor [m]
    let way = 1e-3 * c.per_turn / TAU;
    c.inertia_rotor = m.inertia;
    c.inertia_turning = (turning(&l.parts, &l.items) + twin.map_or(0.0, |t| t.turning)) * (1e3 * way).powi(2);
    c.inertia_moving = (mass + c.twin_mass) * way * way * 1e4;
    c.alpha = a / way;
    let spin_up = (c.inertia_rotor + c.inertia_turning) * 1e-4 * c.alpha;
    c.torque_steady = (c.motor_force - c.motor_inertia_force) * way / c.efficiency;
    let ramp = c.motor_inertia_force * way / c.efficiency + spin_up;
    c.torque = c.torque_steady + ramp;
    c.torque_braking = c.torque_steady - ramp;

    let (v, acc) = (s.load.speed, s.load.acceleration);
    c.ramp_time = (v / acc).min((l.dims.usable_travel / acc).sqrt());
    c.steady_time = (l.dims.usable_travel / v - v / acc).max(0.0);
    c.travel_time = 2.0 * c.ramp_time + c.steady_time;
    let squares = (c.torque.powi(2) + c.torque_braking.powi(2)) * c.ramp_time + c.torque_steady.powi(2) * c.steady_time;
    c.torque_rms = (squares / c.travel_time).sqrt();

    // a torque that was typed in stretches the curves of the catalog
    let share = if s.motor.torque > 0.0 { s.motor.torque / m.torque } else { 1.0 };
    let (short, estimated) = m.short(c.motor_rpm);
    (c.torque_available, c.estimated) = (short * share, estimated);
    if !m.stepper() {
        c.torque_lasting = m.lasting(c.motor_rpm) * share;
    }

    let mut warnings = Vec::new();
    let mut warn = |text: String| warnings.push(text);
    if let Some(k) = &screw_model {
        // one end fixed, the other one supported; the factor contains the safety of 0.8 (TBI Motion 1-4-3)
        c.critical_rpm = 15.1e7 * k.root / (d.free_length * d.free_length);
        c.buckling = 0.5 * 2.0 * PI * PI * E_STEEL * PI / 64.0 * k.root.powi(4) / (d.free_length * d.free_length);
        if c.driven_rpm > c.critical_rpm {
            warn(format!("螺桿轉速 {:.0} rpm 超過臨界轉速 {:.0} rpm，會甩動；請降低速度、加大導程或直徑", c.driven_rpm, c.critical_rpm));
        }
        if c.force > c.buckling {
            warn(format!("螺桿推力 {:.0} N 超過容許的挫曲負載 {:.0} N；請加粗螺桿或縮短行程", c.force, c.buckling));
        }
        if let Some((u, _)) = s.drive.units() {
            if c.force > u.load {
                warn(format!("螺桿推力 {:.0} N 超過支撐座 {} 的靜軸向負荷 {:.0} N；請換大一點的螺桿或降低推力", c.force, u.name, u.load));
            }
            if c.driven_rpm > u.rpm {
                warn(format!("螺桿轉速 {:.0} rpm 超過支撐座 {} 的上限 {:.0} rpm", c.driven_rpm, u.name, u.rpm));
            }
        }
        if k.ball {
            c.ball_rpm = BALL_SPEED / k.d;
            if c.driven_rpm > c.ball_rpm {
                warn(format!("螺桿轉速 {:.0} rpm 超過滾珠迴流的上限 {:.0} rpm（d·n ≤ {BALL_SPEED:.0}）；請換導程大一點的螺桿", c.driven_rpm, c.ball_rpm));
            }
            c.screw_life = k.lead * (k.rating / (SHOCK * c.force)).powi(3);
            if c.screw_life < LIFE {
                warn(format!("滾珠螺桿壽命只有約 {:.0} km（建議 {LIFE:.0} km 以上）；請換大一點的螺桿或降低推力", c.screw_life));
            }
        } else {
            c.thread_pressure = THREAD_PRESSURE * c.force / k.rating;
            if c.thread_pressure > THREAD_PRESSURE {
                warn(format!("螺帽牙面壓力 {:.1} N/mm² 超過 {THREAD_PRESSURE} N/mm²；請改用滾珠螺桿或降低推力", c.thread_pressure));
            }
        }
    } else if let Some(r) = &d.rack {
        c.rack_limits = rack_limits(s, r.teeth);
        let (most, name) = weakest(c.rack_limits);
        if c.force > most {
            let how = if s.drive.pinion_hard { "請換大一級模數、增加小齒輪齒數或降低推力" } else { "請把小齒輪改成齒面淬硬、換大一級模數或降低推力" };
            warn(format!("齒輪齒條的推力 {:.0} N 超過{name}容許的 {most:.0} N；{how}", c.force));
        }
        if s.load.speed > 1000.0 {
            warn(format!("速度 {} mm/s 超過 1000 mm/s：型錄的齒輪容許力以 100 rpm 計，沒有算高速時的動載荷", plain(s.load.speed, 0)));
        }
        (c.shaft_load, c.shaft_push) = (c.force / r.pressure.cos(), r.axial(c.force));
        c.rack_tilt = rack_tilt(s, d, c.force);
    } else {
        c.belt_pull = b.pull;
        if c.force > b.pull {
            warn(format!("皮帶拉力 {:.0} N 超過容許的 {:.0} N；請換寬一點的皮帶或降低加速度", c.force, b.pull));
        }
    }
    if s.motor.coupling != Coupling::Direct {
        let k = belt(m.belt);
        let z = d.offset_teeth[0].max(1);
        let gears = s.motor.coupling == Coupling::Gear;
        let r = if gears { 0.5 * d.module * z as f64 } else { parts::pulley_radii(&k, z)[0] };
        c.offset_force = 1e3 * c.torque / r;
        if !gears {
            c.offset_pull = k.pull;
            if c.offset_force > k.pull {
                warn(format!("偏置皮帶拉力 {:.0} N 超過容許的 {:.0} N；請增加馬達端齒數或降低加速度", c.offset_force, k.pull));
            }
        }
    }
    let mut pulleys = Vec::new();
    if s.drive.kind == DriveKind::Belt {
        pulleys.push([d.pulley_teeth, b.advised]);
    }
    if s.motor.coupling == Coupling::Belt {
        pulleys.push([d.offset_teeth[0].min(d.offset_teeth[1]), belt(m.belt).advised]);
    }
    c.pulley_teeth = pulleys.into_iter().min_by_key(|[z, least]| 1000 * z / least).unwrap_or_default();
    if c.pulley_teeth[0] < c.pulley_teeth[1] {
        warn(format!("帶輪只有 {} 齒，這種皮帶建議至少 {} 齒，否則皮帶壽命會縮短", c.pulley_teeth[0], c.pulley_teeth[1]));
    }
    if c.motor_rpm > m.max_rpm {
        warn(format!("馬達轉速 {:.0} rpm 超過 {} 的 {:.0} rpm；請降低速度、減速比或加大導程", c.motor_rpm, m.name, m.max_rpm));
    }
    if c.safety() < SAFETY {
        warn(format!("馬達扭矩餘裕只有 {} 倍（建議 {SAFETY} 倍以上）；請換大一點的馬達、加大減速比或降低加速度", plain(c.safety(), 2)));
    }
    if !m.stepper() && c.inertia_ratio() > INERTIA_RATIO {
        warn(format!("負載慣量是馬達轉子的 {} 倍（建議 {INERTIA_RATIO} 倍以內），伺服不好調；請換大一點的馬達或加大減速比", plain(c.inertia_ratio(), 1)));
    }
    let most = coupler_torque(s, &m, &c);
    if d.coupler[2] > 0.0 && most > d.coupler[2] {
        warn(format!("馬達最大可輸出 {} N·m，超過聯軸器額定的 {} N·m；請換大一號或換型式", plain(most, 2), plain(d.coupler[2], 2)));
    }
    if s.stops.kind != StopKind::None {
        let [size, long, area] = d.stop;
        let count = if twin.is_some() { 4.0 } else { 2.0 };
        c.stop_mass = (c.inertia_rotor + c.inertia_turning + c.inertia_moving) * 1e-4 / (way * way);
        c.stop_stiffness = stop_modulus(s.stops.kind, size / (4.0 * long)) * count * area / long;
        // energy ½·m·v² in a spring; mm, N, kg
        c.stop_way = s.load.speed * 1e-3 * (c.stop_mass * 1e3 / c.stop_stiffness).sqrt();
        c.stop_strain = c.stop_way / long;
        c.stop_force = c.stop_stiffness * c.stop_way;
        if c.stop_strain > s.stops.most() {
            warn(format!(
                "以 {} mm/s 撞上擋塊時會壓縮 {} %，超過 {} 建議的 {} %；請加大或加長擋塊{}、降低速度",
                plain(s.load.speed, 1),
                plain(100.0 * c.stop_strain, 1),
                s.stops.kind.label_zh(),
                plain(100.0 * s.stops.most(), 0),
                if s.stops.kind == StopKind::Nylon { "、改用優力膠" } else { "" }
            ));
        }
    }
    // Screw compliance is needed for the positioning budget in evaluate().
    if let Some(k) = &screw_model {
        let per_newton = d.free_length / (E_STEEL * PI / 4.0 * k.root.powi(2));
        let twist = k.lead * k.lead / (TAU * TAU * k.efficiency) * d.free_length / (G_STEEL * PI / 32.0 * k.root.powi(4));
        (c.screw_stretch, c.screw_twist) = (c.force * per_newton, c.force * twist);
        c.screw_stiffness = 1e-3 / (per_newton + twist);
    }
    c.engineering = crate::engineering::evaluate(s, d, &c);
    for check in c.engineering.checks().into_iter().filter(|k| !k.ok) {
        warn(format!("{} {}，容許 {}", check.name, check.value, check.limit));
    }
    c.block_load = c.engineering.blocks.iter().map(|b| b.equivalent_n).fold(0.0, f64::max);
    if c.block_load > 0.0 {
        c.block_life = 50.0 * (1e3 * rating(s) / c.block_load).powi(3);
        if c.block_life < LIFE {
            warn(format!("滑塊壽命只有約 {:.0} km；請換大一號的導軌或增加滑塊", c.block_life));
        }
    }
    if s.guide.active_mount() == Some(ShaftMount::Ends) {
        let i = PI / 64.0 * s.guide.shaft_diameter.powi(4);
        let worst_rail = c.engineering.worst_rail(s);
        c.deflection = worst_rail * d.free_length.powi(3) / (48.0 * E_STEEL * i);
        if c.deflection > BENDING {
            warn(format!("光軸在行程中央下垂約 {} mm，請加粗光軸、縮短行程，或改用 SBR 導軌或線性滑軌", plain(c.deflection, 2)));
        }
    }
    // pushing force that the motor and every part of the drive allow
    let per_torque = c.efficiency / way;
    let torque = if m.stepper() { c.torque_available } else { c.torque_available.min(c.torque_lasting) };
    c.thrust_motor = (torque / SAFETY * per_torque - (c.motor_force - c.motor_inertia_force - (c.force - c.force_inertia))).max(0.0);
    let mut parts = Vec::new();
    if let Some(k) = &screw_model {
        parts.push((c.buckling, "螺桿挫曲"));
        parts.extend(s.drive.units().map(|(u, _)| (u.load, "支撐座軸向負荷")));
        parts.push(if k.ball { (k.rating / SHOCK * (k.lead / LIFE).cbrt(), "滾珠螺桿壽命") } else { (k.rating, "螺帽牙面壓力") });
    } else if d.rack.is_some() {
        parts.push(weakest(c.rack_limits));
    } else {
        parts.push((b.pull, "主皮帶拉力"));
    }
    if c.offset_pull > 0.0 {
        parts.push((c.offset_pull * 1e-3 * parts::pulley_radii(&belt(m.belt), d.offset_teeth[0].max(1))[0] * per_torque, "偏置皮帶拉力"));
    }
    (c.thrust_drive, c.thrust_part) = parts.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    c.thrust_free = (c.thrust_motor.min(c.thrust_drive) - c.force_friction - c.force_weight - c.force_cover).max(0.0);
    if vertical && !holding(s, &m).1 {
        warn("垂直安裝而且傳動不會自鎖：斷電時滑台會掉下來，馬達要有煞車".into());
    }
    c.warnings = warnings;
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The torques of KHK, turned into forces on a rack: SS is rated with 30 teeth, SH with a gear like itself.
    #[test]
    fn allowed_forces_of_racks() {
        let near = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).for_each(|(a, b)| assert!((a / b - 1.0).abs() < 1e-3, "{a} {b}"));
        let mut s = AxisSpec::default();
        (s.drive.kind, s.drive.rack) = (DriveKind::Rack, RackModel::Srfd2);
        near(rack_limits(&s, 20), [3830.0, 775.0 * 20.0 / 30.0, 46.0 / 0.02, 2.83 * 5.0 / 3.0 / 0.02]);
        (s.drive.rack_teeth, s.drive.pinion_hard) = (RackTeeth::Helical, true);
        let r = 0.02 / 15f64.to_radians().cos();
        near(rack_limits(&s, 20), [4710.0, 1570.0 * 20.0 / 30.0, 67.1 / r, 27.2 * 2.0 / r]);
        // made to order: the same bending strength per width, and the surface of straight teeth
        s.drive.rack_teeth = RackTeeth::Herringbone;
        near(rack_limits(&s, 20), [3830.0 * 0.98, 775.0 * 20.0 / 30.0, 46.0 * 0.98 / 0.02, 13.2 * 5.0 / 3.0 / 0.02]);
    }

    use crate::layout::layout;

    fn of(s: &AxisSpec) -> Calc {
        calc(s, &layout(s, 0.1).unwrap(), None)
    }

    #[test]
    fn single_guide_load_and_seals() {
        let mut s = AxisSpec::default();
        s.guide.low_load = true;
        let twin = Twin { mass: 2.0, efficiency: 1.0, ..Twin::default() };
        for drive in [DriveKind::Screw, DriveKind::Belt] {
            s.drive.kind = drive;
            let c = calc(&s, &layout(&s, 0.1).unwrap(), Some(&twin));
            let blocks = if drive == DriveKind::Screw { 2.0 } else { 4.0 };
            assert!((c.block_load * blocks - SHOCK * c.moving_mass * G).abs() < 1e-9);
            assert!((c.force_friction - FRICTION * c.moving_mass * G - SEAL * blocks).abs() < 1e-9);
            let both = (c.moving_mass + twin.mass) * (FRICTION * G + 1e-3 * s.load.acceleration) + 2.0 * SEAL * blocks;
            assert!((c.motor_force - both).abs() < 1e-9);
        }
    }

    /// The energy of the moving axis is what the stops take up.
    #[test]
    fn stops_take_up_the_energy() {
        // curves of 90 Shore A at 20 %: 1050 psi for a shape of 0.5 and 2030 psi for 1.0
        for (shape, psi) in [(0.5, 1050.0), (1.0, 2030.0)] {
            let stress = psi * 0.00689476;
            assert!((stop_modulus(StopKind::Urethane, shape) * 0.2 / stress - 1.0).abs() < 0.05);
        }
        let mut s = AxisSpec::default();
        (s.stops.kind, s.load.speed) = (StopKind::Urethane, 200.0);
        let of = |s: &AxisSpec| { let l = layout(s, 0.1).unwrap(); calc(s, &l, None) };
        let c = of(&s);
        assert!(c.stop_mass > c.moving_mass);
        let energy = 0.5 * c.stop_mass * 0.2 * 0.2;
        assert!((0.5 * c.stop_force * c.stop_way * 1e-3 / energy - 1.0).abs() < 1e-9);
        // twice as fast, twice as far
        s.load.speed = 400.0;
        assert!((of(&s).stop_way / c.stop_way - 2.0).abs() < 1e-9);
        // nylon is harder
        s.stops.kind = StopKind::Nylon;
        assert!(of(&s).stop_force > 2.0 * c.stop_force);
    }

    #[test]
    fn numbers_from_textbooks() {
        let mut s = AxisSpec::default();
        let c = of(&s);
        // T8x8, 1/16 steps
        assert_eq!((c.per_turn, c.steps_per_mm), (8.0, 400.0));
        assert!((c.motor_rpm - 375.0).abs() < 1e-9);
        // way of 300 mm at 50 mm/s with ramps of 0.1 s
        assert!((c.travel_time - 6.1).abs() < 1e-9);
        // GT2 with 20 teeth moves 40 mm per turn
        s.drive.kind = DriveKind::Belt;
        let c = of(&s);
        assert!((c.per_turn - 40.0).abs() < 1e-9 && (c.steps_per_mm - 80.0).abs() < 1e-9);
    }

    #[test]
    fn a_ratio_changes_speed_and_torque() {
        let mut s = Example::HeavyBallScrew.spec();
        let two = of(&s);
        s.motor.ratio = 1.0;
        let one = of(&s);
        assert!((two.per_turn - 2.5).abs() < 1e-9 && (one.per_turn - 5.0).abs() < 1e-9);
        assert!((two.motor_rpm / one.motor_rpm - 2.0).abs() < 1e-9 && (two.driven_rpm - one.driven_rpm).abs() < 1e-9);
        // with a light load, most of the torque goes into the rotor (0.44 kg·cm² at 500·2π/2.5 rad/s²: 0.0553 N·m)
        assert_eq!(s.load.acceleration, 500.0);
        assert!(two.torque > one.torque && two.torque > 0.0553 && two.torque < 0.085, "{} {}", two.torque, one.torque);
        // 1000 N on a lead of 5 mm need 0.7958 N·m without losses
        s.load.force = 1000.0;
        let one = of(&s);
        s.motor.ratio = 2.0;
        let two = of(&s);
        assert!(two.torque < 0.6 * one.torque, "{} {}", two.torque, one.torque);
        assert!(one.torque > 0.7958 && one.torque < 0.7958 / (0.8 * 0.95) + 0.06, "{}", one.torque);
    }

    #[test]
    fn servos_have_a_peak_and_a_lasting_torque() {
        let mut s = Example::HeavyBallScrew.spec();
        (s.motor.model, s.motor.coupling, s.load.speed, s.load.acceleration) = (MotorModel::Ecma0604, Coupling::Direct, 200.0, 2000.0);
        let c = of(&s);
        assert_eq!((c.torque_available, c.torque_lasting, c.estimated, c.steps_per_mm), (3.82, 1.27, false, 0.0));
        // ramps of 0.1 s and 1.9 s in between, for 400 mm at 200 mm/s
        assert!((c.ramp_time - 0.1).abs() < 1e-9 && (c.steady_time - 1.9).abs() < 1e-9 && (c.travel_time - 2.1).abs() < 1e-9);
        let rms = ((c.torque.powi(2) + c.torque_braking.powi(2)) * 0.1 + c.torque_steady.powi(2) * 1.9) / 2.1;
        assert!((c.torque_rms - rms.sqrt()).abs() < 1e-9 && c.torque_rms < c.torque);
        // 5 mm per turn: the mass on the carriage counts (5/2π mm)²
        assert!((c.inertia_moving - c.moving_mass * (0.5 / TAU).powi(2)).abs() < 1e-9);
        // a rod of 16 mm (13.2 at its root), as long as the axis: 7850·π/32·d⁴·l
        let rod = |d: f64| 7850.0 * PI / 32.0 * d.powi(4) * 0.55 * 1e4;
        assert!(c.inertia_turning > rod(0.0120) && c.inertia_turning < 1.6 * rod(0.016), "{} {}", c.inertia_turning, rod(0.016));
        s.load.mounting = Mounting::Vertical;
        assert!(of(&s).warnings.iter().any(|w| w.contains("煞車")));
        s.motor.brake = true;
        let braked = of(&s);
        assert!(!braked.warnings.iter().any(|w| w.contains("煞車")) && braked.inertia_rotor == 0.30);
        // no such version
        s.motor.model = MotorModel::Ecma1040f;
        assert!(layout(&s, 0.1).is_err_and(|e| e.contains("煞車")));
    }

    #[test]
    fn rails_and_screws_are_checked() {
        let mut s = Example::HeavyBallScrew.spec();
        s.load.mass = 100.0;
        let c = of(&s);
        // HGH20CA with 17.75 kN on four blocks
        let load = 1.5 * c.moving_mass * 9.81 / (2.0 * s.guide.blocks as f64);
        assert!((c.block_load - load).abs() < 1e-9 && (c.block_life / (50.0 * (17750.0 / load).powi(3)) - 1.0).abs() < 1e-9);
        // Euler: 2·π²·E·I/L² for one fixed end, and half of it is allowed
        let free = layout(&s, 0.1).unwrap().dims.free_length;
        assert!((c.buckling / (PI.powi(3) * 206_000.0 * 13.225_f64.powi(4) / 64.0 / free.powi(2)) - 1.0).abs() < 1e-9);
        // SFU1605 with 1380 kgf and 5 mm per turn
        assert!((c.screw_life / (5.0 * (1380.0 * 9.80665 / (1.5 * c.force)).powi(3)) - 1.0).abs() < 1e-9 && c.ball_rpm == 3125.0);
        assert!((c.critical_rpm / (15.1e7 * 13.225 / free.powi(2)) - 1.0).abs() < 1e-9);
        s.load.force = 1.1 * c.buckling;
        assert!(of(&s).warnings.iter().any(|w| w.contains("挫曲")));
    }

    #[test]
    fn only_a_small_lead_holds_a_load() {
        let mut s = AxisSpec::default();
        s.load.mounting = Mounting::Vertical;
        for (screw, holds) in [
            (ScrewModel::T8x2, true),
            (ScrewModel::T8x4, false),
            (ScrewModel::T8x8, false),
            (ScrewModel::Tr10x2, true),
            (ScrewModel::Tr10x4, false),
            (ScrewModel::Tr12x3, true),
            (ScrewModel::Tr12x6, false),
            (ScrewModel::Tr16x4, true),
            (ScrewModel::Tr16x8, false),
            (ScrewModel::Tr24x5, true),
            (ScrewModel::Sfu1204, false),
        ] {
            s.drive.screw = screw;
            assert_eq!(of(&s).warnings.iter().any(|w| w.contains("煞車")), !holds, "{screw:?}");
        }
        // 5 N/mm² on seven and a half threads
        s.load.force = 900.0;
        (s.drive.screw, s.travel) = (ScrewModel::T8x2, 50.0);
        assert!(of(&s).thread_pressure > 5.0 && of(&s).warnings.iter().any(|w| w.contains("牙面壓力")));
    }

    #[test]
    fn dangers_are_reported() {
        let mut s = AxisSpec::default();
        s.travel = 1500.0;
        s.load.speed = 300.0;
        let c = of(&s);
        assert!(c.warnings.iter().any(|w| w.contains("臨界轉速")) && c.warnings.iter().any(|w| w.contains("馬達轉速")));
        let mut s = Example::PlateShaftScrew.spec();
        (s.travel, s.guide.shaft_diameter, s.load.mass) = (800.0, 8.0, 10.0);
        assert!(of(&s).warnings.iter().any(|w| w.contains("下垂")));
        let mut s = Example::ExtrusionRailBelt.spec();
        s.load.mounting = Mounting::Vertical;
        assert!(of(&s).warnings.iter().any(|w| w.contains("煞車")));
    }
}
