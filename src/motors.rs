//! Motors with the dimensions and ratings of their catalogs.
//!
//! * MotionKing: catalog MK1301 Rev. 05 (17H2A, 23H2A) and data sheet 34H2A (bipolar torque).
//! * StepperOnline: drawing A0842 of 17HS19-2004S1.
//! * Leadshine: catalog "CS Closed-loop Stepper System", pages 13 to 15. The thickness of the flange of NEMA 24 is not given there.
//! * Delta: catalog ASDA-A2R (2020-08), pages 15 to 17. The boxes in a name stand for the encoder, and for the shaft end and the brake.
//! * Yaskawa: product manual of the rotary Σ-7 motors, pages 4-3 to 4-13, straight shaft without key.
//!
//! The curves are read from diagrams and are good to about 5 %.

use crate::catalog::{M3, M4, M5, M6, Metric};
use crate::params::{BeltModel, MotorModel, MotorSeries};
use std::f64::consts::FRAC_1_SQRT_2;

#[derive(Clone, Copy, Debug)]
pub struct MotorSize {
    pub name: &'static str,
    pub series: MotorSeries,
    /// Usual name of the size.
    pub frame: &'static str,
    /// Width of the square flange and body.
    pub size: f64,
    /// Diameter and length of the pilot and the shaft; the shaft is measured from the mounting face.
    pub pilot: [f64; 2],
    pub shaft: [f64; 2],
    /// Distance of the holes along both sides of the square, and their diameter.
    pub holes: f64,
    pub hole: f64,
    /// Only two holes, in opposite corners.
    pub two_holes: bool,
    pub screw: Metric,
    /// Depth of the threads in the motor, or 0 if screws go through its flange.
    pub thread: f64,
    pub flange: f64,
    pub length: f64,
    /// Rated power [W]; 0 for steppers.
    pub power: f64,
    /// Holding or rated torque [N·m].
    pub torque: f64,
    /// Highest torque of a servo for a short time [N·m]; 0 for steppers.
    pub peak: f64,
    /// Rated and highest speed of a servo; for a stepper, the speed up to which it is useful [rpm].
    pub rpm: f64,
    pub max_rpm: f64,
    /// Current per phase or rated current [A].
    pub current: f64,
    /// Inertia of the rotor [kg·cm²].
    pub inertia: f64,
    /// [kg]; 0 if it is not known.
    pub mass: f64,
    /// Length, inertia and mass with a holding brake; 0 if there is none.
    pub brake: [f64; 3],
    /// Speed [rpm] and torque [N·m]: pull-out torque of a stepper, or peak torque of a servo. Empty if there is no diagram.
    pub curve: &'static [[f64; 2]],
    /// Toothed belt and module for an offset.
    pub belt: BeltModel,
    pub module: f64,
}

impl MotorSize {
    pub fn stepper(&self) -> bool {
        self.power == 0.0
    }

    /// Torque for a short time at a speed [N·m], and whether it is only an estimate. Steppers: pull-out torque.
    pub fn short(&self, rpm: f64) -> (f64, bool) {
        let c = self.curve;
        if c.is_empty() {
            // steppers lose their torque with the speed
            return (0.7 * self.torque * (1.0 - 0.6 * rpm / self.rpm).max(0.1), true);
        }
        if rpm <= c[0][0] {
            return (c[0][1], false);
        }
        let between = c.windows(2).find(|w| rpm <= w[1][0]);
        (between.map_or(0.0, |w| w[0][1] + (w[1][1] - w[0][1]) * (rpm - w[0][0]) / (w[1][0] - w[0][0])), false)
    }

    /// Torque that a servo can hold all the time [N·m]: above the rated speed its power is constant.
    pub fn lasting(&self, rpm: f64) -> f64 {
        if rpm > self.max_rpm { 0.0 } else { self.torque * (self.rpm / rpm.max(self.rpm)) }
    }
}

const STEPPER: MotorSize = MotorSize {
    name: "", series: MotorSeries::MotionKing, frame: "", size: 0.0, pilot: [0.0; 2], shaft: [0.0; 2], holes: 0.0, hole: 0.0, two_holes: false, screw: M3, thread: 0.0,
    flange: 0.0, length: 0.0, power: 0.0, torque: 0.0, peak: 0.0, rpm: 800.0, max_rpm: 800.0, current: 0.0, inertia: 0.0, mass: 0.0, brake: [0.0; 3], curve: &[],
    belt: BeltModel::Htd3x9, module: 1.0,
};
const N17: MotorSize = MotorSize {
    frame: "NEMA 17", size: 42.3, pilot: [22.0, 2.0], shaft: [5.0, 24.0], holes: 31.0, hole: 0.0, two_holes: false, screw: M3,
    thread: 4.5, flange: 0.0, belt: BeltModel::Htd3x9, module: 1.0, ..STEPPER
};
const N23M: MotorSize = MotorSize {
    frame: "NEMA 23", size: 56.4, pilot: [38.1, 1.6], shaft: [6.35, 21.0], holes: 47.14, hole: 5.0, two_holes: false, screw: M4,
    thread: 0.0, flange: 5.0, belt: BeltModel::Htd3x15, module: 1.5, ..STEPPER
};
const N23L: MotorSize = MotorSize {
    frame: "NEMA 23", size: 56.4, pilot: [38.1, 1.6], shaft: [8.0, 21.0], holes: 47.14, hole: 5.0, two_holes: false, screw: M4,
    thread: 0.0, flange: 5.0, belt: BeltModel::Htd3x15, module: 1.5, ..STEPPER
};
const N24: MotorSize = MotorSize {
    frame: "NEMA 24", size: 60.0, pilot: [36.0, 1.6], shaft: [8.0, 21.0], holes: 50.0, hole: 5.0, two_holes: false, screw: M4,
    thread: 0.0, flange: 5.0, belt: BeltModel::Htd3x15, module: 1.5, ..STEPPER
};
const N34M: MotorSize = MotorSize {
    frame: "NEMA 34", size: 86.0, pilot: [73.0, 1.6], shaft: [14.0, 37.0], holes: 69.6, hole: 6.5, two_holes: false, screw: M6,
    thread: 0.0, flange: 10.0, belt: BeltModel::Htd5x15, module: 2.0, rpm: 600.0, max_rpm: 600.0, ..STEPPER
};
const N34L: MotorSize = MotorSize {
    frame: "NEMA 34", size: 86.0, pilot: [60.0, 1.6], shaft: [14.0, 40.0], holes: 69.6, hole: 6.5, two_holes: false, screw: M6,
    thread: 0.0, flange: 10.0, belt: BeltModel::Htd5x15, module: 2.0, ..STEPPER
};
const D40: MotorSize = MotorSize {
    frame: "40 mm", size: 40.0, pilot: [30.0, 2.5], shaft: [8.0, 25.0], holes: 46.0 * FRAC_1_SQRT_2, hole: 4.5, two_holes: false, screw: M4,
    thread: 0.0, flange: 5.0, belt: BeltModel::Htd3x15, module: 1.0, ..STEPPER
};
const D60: MotorSize = MotorSize {
    frame: "60 mm", size: 60.0, pilot: [50.0, 3.0], shaft: [14.0, 30.0], holes: 70.0 * FRAC_1_SQRT_2, hole: 5.5, two_holes: false, screw: M5,
    thread: 0.0, flange: 7.5, belt: BeltModel::Htd5x15, module: 1.5, ..STEPPER
};
const D80A: MotorSize = MotorSize {
    frame: "80 mm", size: 80.0, pilot: [70.0, 3.0], shaft: [14.0, 30.0], holes: 90.0 * FRAC_1_SQRT_2, hole: 6.6, two_holes: false, screw: M6,
    thread: 0.0, flange: 8.0, belt: BeltModel::Htd5x15, module: 2.0, ..STEPPER
};
const D80B: MotorSize = MotorSize {
    frame: "80 mm", size: 80.0, pilot: [70.0, 3.0], shaft: [19.0, 35.0], holes: 90.0 * FRAC_1_SQRT_2, hole: 6.6, two_holes: false, screw: M6,
    thread: 0.0, flange: 8.0, belt: BeltModel::Htd5x15, module: 2.0, ..STEPPER
};
const D86: MotorSize = MotorSize {
    frame: "86 mm", size: 86.0, pilot: [80.0, 3.0], shaft: [16.0, 35.0], holes: 100.0 * FRAC_1_SQRT_2, hole: 6.6, two_holes: false, screw: M6,
    thread: 0.0, flange: 8.0, belt: BeltModel::Htd5x15, module: 2.0, ..STEPPER
};
const Y40: MotorSize = MotorSize {
    frame: "40 mm", size: 40.0, pilot: [30.0, 2.5], shaft: [8.0, 25.0], holes: 46.0 * FRAC_1_SQRT_2, hole: 4.3, two_holes: true, screw: M4,
    thread: 0.0, flange: 5.0, belt: BeltModel::Htd3x15, module: 1.0, ..STEPPER
};
const Y60: MotorSize = MotorSize {
    frame: "60 mm", size: 60.0, pilot: [50.0, 3.0], shaft: [14.0, 30.0], holes: 70.0 * FRAC_1_SQRT_2, hole: 5.5, two_holes: false, screw: M5,
    thread: 0.0, flange: 6.0, belt: BeltModel::Htd5x15, module: 1.5, ..STEPPER
};
const Y80: MotorSize = MotorSize {
    frame: "80 mm", size: 80.0, pilot: [70.0, 3.0], shaft: [19.0, 40.0], holes: 90.0 * FRAC_1_SQRT_2, hole: 7.0, two_holes: false, screw: M6,
    thread: 0.0, flange: 8.0, belt: BeltModel::Htd5x15, module: 2.0, ..STEPPER
};

pub fn motor(m: MotorModel) -> MotorSize {
    use MotorSeries::*;
    match m {
        MotorModel::Mk17h2a2406 => MotorSize {
            name: "17H2A2406", series: MotionKing, length: 28.0, torque: 0.12, current: 0.6, inertia: 0.034, mass: 0.15,
            ..N17
        },
        MotorModel::Mk17h2a3417 => MotorSize {
            name: "17H2A3417", series: MotionKing, length: 34.0, torque: 0.28, current: 1.7, inertia: 0.034, mass: 0.22,
            ..N17
        },
        MotorModel::Mk17h2a4417 => MotorSize {
            name: "17H2A4417", series: MotionKing, length: 40.0, torque: 0.4, current: 1.7, inertia: 0.054, mass: 0.28,
            ..N17
        },
        MotorModel::Mk17h2a8417 => MotorSize {
            name: "17H2A8417", series: MotionKing, length: 48.0, torque: 0.52, current: 1.7, inertia: 0.068, mass: 0.35,
            ..N17
        },
        MotorModel::Mk17h2a9425 => MotorSize {
            name: "17H2A9425", series: MotionKing, length: 58.0, torque: 0.76, current: 2.5, inertia: 0.075, mass: 0.45,
            ..N17
        },
        MotorModel::So17hs192004s1 => MotorSize {
            name: "17HS19-2004S1", series: StepperOnline, length: 48.0, torque: 0.59, current: 2.0, inertia: 0.082, mass: 0.0,
            ..N17
        },
        MotorModel::Mk23h2a3420 => MotorSize {
            name: "23H2A3420", series: MotionKing, length: 41.0, torque: 0.55, current: 2.0, inertia: 0.15, mass: 0.47,
            ..N23M
        },
        MotorModel::Mk23h2a4425 => MotorSize {
            name: "23H2A4425", series: MotionKing, length: 45.0, torque: 0.8, current: 2.5, inertia: 0.19, mass: 0.52,
            ..N23M
        },
        MotorModel::Mk23h2a5425 => MotorSize {
            name: "23H2A5425", series: MotionKing, length: 51.0, torque: 0.9, current: 2.5, inertia: 0.19, mass: 0.56,
            ..N23M
        },
        MotorModel::Mk23h2a6430 => MotorSize {
            name: "23H2A6430", series: MotionKing, length: 56.0, torque: 1.1, current: 3.0, inertia: 0.28, mass: 0.68,
            ..N23M
        },
        MotorModel::Mk23h2a7430 => MotorSize {
            name: "23H2A7430", series: MotionKing, length: 64.0, torque: 1.5, current: 3.0, inertia: 0.38, mass: 0.85,
            ..N23M
        },
        MotorModel::Mk23h2a8430 => MotorSize {
            name: "23H2A8430", series: MotionKing, length: 76.0, torque: 1.8, current: 3.0, inertia: 0.44, mass: 1.05,
            ..N23M
        },
        MotorModel::Mk23h2a1430 => MotorSize {
            name: "23H2A1430", series: MotionKing, length: 100.0, torque: 2.5, current: 3.0, inertia: 0.68, mass: 1.25,
            ..N23M
        },
        MotorModel::Mk23h2a2430 => MotorSize {
            name: "23H2A2430", series: MotionKing, length: 112.0, torque: 2.8, current: 3.0, inertia: 0.8, mass: 1.4,
            ..N23M
        },
        MotorModel::Mk34h2a6840 => MotorSize {
            name: "34H2A6840", series: MotionKing, length: 66.0, torque: 3.1, current: 4.0, inertia: 0.85, mass: 2.0,
            ..N34M
        },
        MotorModel::Mk34h2a8850 => MotorSize {
            name: "34H2A8850", series: MotionKing, length: 78.0, torque: 4.2, current: 5.0, inertia: 1.05, mass: 2.0,
            ..N34M
        },
        MotorModel::Mk34h2a9850 => MotorSize {
            name: "34H2A9850", series: MotionKing, length: 98.0, torque: 6.9, current: 5.0, inertia: 1.55, mass: 3.0,
            ..N34M
        },
        MotorModel::Mk34h2a4850 => MotorSize {
            name: "34H2A4850", series: MotionKing, length: 114.0, torque: 8.1, current: 5.0, inertia: 1.8, mass: 4.0,
            ..N34M
        },
        MotorModel::Mk34h2a2850 => MotorSize {
            name: "34H2A2850", series: MotionKing, length: 126.0, torque: 9.0, current: 5.0, inertia: 2.2, mass: 4.5,
            ..N34M
        },
        MotorModel::Csm21702 => MotorSize {
            name: "CS-M21702", series: Leadshine, length: 56.0, torque: 0.2, current: 1.5, inertia: 0.023, mass: 0.25, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 0.155], [300.0, 0.145], [500.0, 0.135], [750.0, 0.125], [1000.0, 0.11], [1500.0, 0.085], [2000.0, 0.072], [2400.0, 0.058]],
            ..N17
        },
        MotorModel::Csm21704 => MotorSize {
            name: "CS-M21704", series: Leadshine, length: 63.0, torque: 0.4, current: 1.5, inertia: 0.045, mass: 0.35, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 0.42], [300.0, 0.355], [500.0, 0.255], [750.0, 0.21], [1000.0, 0.17], [1500.0, 0.12], [2000.0, 0.105], [2400.0, 0.1]],
            ..N17
        },
        MotorModel::Csm21706 => MotorSize {
            name: "CS-M21706", series: Leadshine, length: 70.0, torque: 0.6, current: 2.5, inertia: 0.077, mass: 0.4, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 0.56], [300.0, 0.51], [500.0, 0.45], [750.0, 0.385], [1000.0, 0.3], [1500.0, 0.21], [2000.0, 0.183], [2400.0, 0.18]],
            ..N17
        },
        MotorModel::Csm21708 => MotorSize {
            name: "CS-M21708", series: Leadshine, length: 83.0, torque: 0.8, current: 2.5, inertia: 0.11, mass: 0.55, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 0.775], [300.0, 0.69], [500.0, 0.6], [750.0, 0.5], [1000.0, 0.415], [1500.0, 0.31], [2000.0, 0.243], [2400.0, 0.21]],
            ..N17
        },
        MotorModel::Csm22306 => MotorSize {
            name: "CS-M22306", series: Leadshine, length: 62.0, torque: 0.6, current: 3.0, inertia: 0.131, mass: 0.55, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 0.6], [300.0, 0.57], [500.0, 0.545], [750.0, 0.52], [1000.0, 0.485], [1500.0, 0.385], [2000.0, 0.295], [2400.0, 0.235]],
            ..N23L
        },
        MotorModel::Csm22313 => MotorSize {
            name: "CS-M22313", series: Leadshine, length: 77.0, torque: 1.3, current: 4.0, inertia: 0.3, mass: 0.8, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 1.14], [300.0, 1.05], [500.0, 0.9], [750.0, 0.7], [1000.0, 0.56], [1500.0, 0.32], [2000.0, 0.215], [2400.0, 0.15]],
            ..N23L
        },
        MotorModel::Csm22323 => MotorSize {
            name: "CS-M22323", series: Leadshine, length: 97.0, torque: 2.3, current: 5.0, inertia: 0.48, mass: 1.2, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 1.85], [300.0, 1.73], [500.0, 1.22], [750.0, 0.88], [1000.0, 0.61], [1500.0, 0.385], [2000.0, 0.255], [2400.0, 0.23]],
            ..N23L
        },
        MotorModel::Csm22326 => MotorSize {
            name: "CS-M22326", series: Leadshine, length: 105.0, torque: 2.6, current: 5.0, inertia: 0.7, mass: 1.4, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 2.35], [300.0, 1.95], [500.0, 1.55], [750.0, 1.15], [1000.0, 0.87], [1500.0, 0.56], [2000.0, 0.4], [2400.0, 0.32]],
            ..N23L
        },
        MotorModel::Csm22422 => MotorSize {
            name: "CS-M22422", series: Leadshine, length: 88.0, torque: 2.2, current: 5.0, inertia: 0.49, mass: 1.2, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 1.93], [300.0, 1.73], [500.0, 1.55], [750.0, 1.22], [1000.0, 0.97], [1500.0, 0.68], [2000.0, 0.5], [2400.0, 0.4]],
            ..N24
        },
        MotorModel::Csm22430 => MotorSize {
            name: "CS-M22430", series: Leadshine, length: 109.0, torque: 3.0, current: 5.0, inertia: 0.69, mass: 1.5, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 2.83], [300.0, 2.54], [500.0, 2.15], [750.0, 1.58], [1000.0, 1.13], [1500.0, 0.72], [2000.0, 0.49], [2400.0, 0.37]],
            ..N24
        },
        MotorModel::Csm23435 => MotorSize {
            name: "CS-M23435", series: Leadshine, length: 95.0, torque: 3.5, current: 4.0, inertia: 1.75, mass: 2.1,
            ..N34L
        },
        MotorModel::Csm23445 => MotorSize {
            name: "CS-M23445", series: Leadshine, length: 109.0, torque: 4.5, current: 6.0, inertia: 1.95, mass: 2.7, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 4.6], [300.0, 3.9], [500.0, 3.0], [750.0, 2.2], [1000.0, 1.65], [1500.0, 1.02], [2000.0, 0.65], [2400.0, 0.45]],
            ..N34L
        },
        MotorModel::Csm23480 => MotorSize {
            name: "CS-M23480", series: Leadshine, length: 127.0, torque: 8.0, current: 6.0, inertia: 2.5, mass: 3.7, rpm: 2130.0, max_rpm: 2130.0,
            curve: &[[70.0, 7.1], [300.0, 5.9], [500.0, 4.1], [750.0, 2.9], [1000.0, 2.0], [1500.0, 1.25], [2000.0, 0.9], [2130.0, 0.8]],
            ..N34L
        },
        MotorModel::Csm23485 => MotorSize {
            name: "CS-M23485", series: Leadshine, length: 147.0, torque: 8.5, current: 6.0, inertia: 2.8, mass: 4.0, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 8.1], [300.0, 6.6], [500.0, 4.3], [750.0, 3.3], [1000.0, 2.4], [1500.0, 1.55], [2000.0, 1.1], [2400.0, 0.75]],
            ..N34L
        },
        MotorModel::Csm234120 => MotorSize {
            name: "CS-M234120", series: Leadshine, length: 158.0, torque: 12.0, current: 7.0, inertia: 3.0, mass: 4.9, rpm: 2400.0, max_rpm: 2400.0,
            curve: &[[50.0, 11.5], [300.0, 10.0], [500.0, 7.1], [750.0, 5.3], [1000.0, 4.0], [1500.0, 2.4], [2000.0, 1.45], [2400.0, 1.1]],
            ..N34L
        },
        MotorModel::Ecma1040f => MotorSize {
            name: "ECMA-C1040F□S", series: Delta, length: 79.1, torque: 0.159, current: 0.69, inertia: 0.0206, mass: 0.42, power: 50.0, peak: 0.477, rpm: 3000.0, max_rpm: 5000.0,
            curve: &[[5000.0, 0.477]],
            ..D40
        },
        MotorModel::Ecma0401 => MotorSize {
            name: "ECMA-C△0401□S", series: Delta, length: 100.6, torque: 0.32, current: 0.9, inertia: 0.037, mass: 0.5, power: 100.0, peak: 0.96, rpm: 3000.0, max_rpm: 5000.0, brake: [136.8, 0.04, 0.8],
            curve: &[[3000.0, 0.96], [5000.0, 0.32]],
            ..D40
        },
        MotorModel::Ecma0602 => MotorSize {
            name: "ECMA-C△0602□S", series: Delta, length: 105.5, torque: 0.64, current: 1.55, inertia: 0.177, mass: 1.2, power: 200.0, peak: 1.92, rpm: 3000.0, max_rpm: 5000.0, brake: [141.6, 0.19, 1.5],
            curve: &[[3000.0, 1.92], [5000.0, 0.64]],
            ..D60
        },
        MotorModel::Ecma0604 => MotorSize {
            name: "ECMA-C△0604□S", series: Delta, length: 130.7, torque: 1.27, current: 2.6, inertia: 0.277, mass: 1.6, power: 400.0, peak: 3.82, rpm: 3000.0, max_rpm: 5000.0, brake: [166.8, 0.3, 2.0],
            curve: &[[3000.0, 3.82], [5000.0, 1.27]],
            ..D60
        },
        MotorModel::Ecma0804 => MotorSize {
            name: "ECMA-C△0804□7", series: Delta, length: 112.3, torque: 1.27, current: 2.6, inertia: 0.68, mass: 2.1, power: 400.0, peak: 3.82, rpm: 3000.0, max_rpm: 5000.0, brake: [152.8, 0.73, 2.9],
            curve: &[[3000.0, 3.82], [5000.0, 1.27]],
            ..D80A
        },
        MotorModel::Ecma0807 => MotorSize {
            name: "ECMA-C△0807□S", series: Delta, length: 138.3, torque: 2.39, current: 5.1, inertia: 1.13, mass: 3.0, power: 750.0, peak: 7.16, rpm: 3000.0, max_rpm: 5000.0, brake: [178.0, 1.18, 3.8],
            curve: &[[3000.0, 7.16], [5000.0, 2.39]],
            ..D80B
        },
        MotorModel::Ecma0907 => MotorSize {
            name: "ECMA-C△0907□S", series: Delta, length: 130.2, torque: 2.39, current: 3.66, inertia: 1.93, mass: 2.9, power: 750.0, peak: 7.14, rpm: 3000.0, max_rpm: 3000.0, brake: [161.3, 1.95, 3.69],
            curve: &[[2000.0, 7.14], [3000.0, 6.0]],
            ..D86
        },
        MotorModel::Ecma0910 => MotorSize {
            name: "ECMA-C△0910□S", series: Delta, length: 153.2, torque: 3.18, current: 4.25, inertia: 2.62, mass: 3.8, power: 1000.0, peak: 8.78, rpm: 3000.0, max_rpm: 3000.0, brake: [184.3, 2.67, 5.5],
            curve: &[[2000.0, 8.78], [3000.0, 5.85]],
            ..D86
        },
        MotorModel::Sgm7ja5a => MotorSize {
            name: "SGM7J-A5A", series: Yaskawa, length: 56.5, torque: 0.159, current: 0.55, inertia: 0.0395, mass: 0.3, power: 50.0, peak: 0.557, rpm: 3000.0, max_rpm: 6000.0, brake: [97.0, 0.0475, 0.6],
            curve: &[[5800.0, 0.557], [6000.0, 0.53]],
            ..Y40
        },
        MotorModel::Sgm7j01a => MotorSize {
            name: "SGM7J-01A", series: Yaskawa, length: 68.5, torque: 0.318, current: 0.85, inertia: 0.0659, mass: 0.4, power: 100.0, peak: 1.11, rpm: 3000.0, max_rpm: 6000.0, brake: [109.0, 0.0739, 0.7],
            curve: &[[3400.0, 1.11], [6000.0, 0.75]],
            ..Y40
        },
        MotorModel::Sgm7jc2a => MotorSize {
            name: "SGM7J-C2A", series: Yaskawa, length: 80.5, torque: 0.477, current: 1.6, inertia: 0.0915, mass: 0.5, power: 150.0, peak: 1.67, rpm: 3000.0, max_rpm: 6000.0, brake: [128.5, 0.0995, 0.8],
            curve: &[[4800.0, 1.67], [6000.0, 1.4]],
            ..Y40
        },
        MotorModel::Sgm7j02a => MotorSize {
            name: "SGM7J-02A", series: Yaskawa, length: 69.5, torque: 0.637, current: 1.6, inertia: 0.263, mass: 0.8, power: 200.0, peak: 2.23, rpm: 3000.0, max_rpm: 6000.0, brake: [110.0, 0.333, 1.4],
            curve: &[[3400.0, 2.23], [6000.0, 1.3]],
            ..Y60
        },
        MotorModel::Sgm7j04a => MotorSize {
            name: "SGM7J-04A", series: Yaskawa, length: 85.5, torque: 1.27, current: 2.5, inertia: 0.486, mass: 1.1, power: 400.0, peak: 4.46, rpm: 3000.0, max_rpm: 6000.0, brake: [126.0, 0.556, 1.7],
            curve: &[[3600.0, 4.46], [6000.0, 2.8]],
            ..Y60
        },
        MotorModel::Sgm7j06a => MotorSize {
            name: "SGM7J-06A", series: Yaskawa, length: 107.5, torque: 1.91, current: 4.2, inertia: 0.8, mass: 1.6, power: 600.0, peak: 6.69, rpm: 3000.0, max_rpm: 6000.0, brake: [161.5, 0.87, 2.2],
            curve: &[[5000.0, 6.69], [6000.0, 5.9]],
            ..Y60
        },
        MotorModel::Sgm7j08a => MotorSize {
            name: "SGM7J-08A", series: Yaskawa, length: 97.0, torque: 2.39, current: 4.4, inertia: 1.59, mass: 2.2, power: 750.0, peak: 8.36, rpm: 3000.0, max_rpm: 6000.0, brake: [144.0, 1.77, 2.8],
            curve: &[[4300.0, 8.36], [6000.0, 6.2]],
            ..Y80
        },
    }
}

/// One motor of every shape, for tests that do not depend on the length.
#[cfg(test)]
pub fn shapes() -> Vec<MotorModel> {
    let mut known: Vec<([f64; 7], MotorModel)> = Vec::new();
    for m in MotorModel::ALL {
        let k = motor(*m);
        let shape = [k.size, k.pilot[0], k.shaft[0], k.shaft[1], k.flange, k.hole, k.two_holes as u8 as f64];
        if !known.iter().any(|(s, _)| *s == shape) {
            known.push((shape, *m));
        }
    }
    known.into_iter().map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn the_table_makes_sense() {
        for m in MotorModel::ALL {
            let k = motor(*m);
            assert_eq!(k.name, m.label_zh());
            assert!(k.pilot[0] < k.size && k.holes + k.hole < k.size && k.shaft[1] > k.pilot[1], "{}", k.name);
            // the pilot does not reach into the holes
            assert!(k.holes / FRAC_1_SQRT_2 - k.hole > k.pilot[0], "{}", k.name);
            assert!(k.thread > 0.0 || k.hole >= k.screw.d && k.hole < k.screw.d + 1.5, "{}", k.name);
            assert!(k.curve.windows(2).all(|w| w[0][0] < w[1][0] && w[0][1] >= w[1][1]), "{}", k.name);
            if k.stepper() {
                assert!(k.curve.first().is_none_or(|c| c[1] <= 1.06 * k.torque && c[1] > 0.7 * k.torque), "{}", k.name);
            } else {
                // power is torque times speed
                assert!((k.torque * k.rpm * TAU / 60.0 / k.power - 1.0).abs() < 0.02, "{}", k.name);
                assert_eq!((k.curve[0][1], k.curve.last().unwrap()[0]), (k.peak, k.max_rpm), "{}", k.name);
                assert!(k.brake[0] == 0.0 || k.brake[0] > k.length && k.brake[1] > k.inertia && k.brake[2] > k.mass, "{}", k.name);
            }
        }
    }

    #[test]
    fn torque_falls_with_the_speed() {
        let k = motor(MotorModel::Ecma0604);
        // the catalog says 0.76 N·m at 5000 rpm
        assert!((k.lasting(5000.0) - 0.762).abs() < 1e-9 && k.lasting(100.0) == 1.27 && k.lasting(5001.0) == 0.0);
        assert_eq!((k.short(1000.0), k.short(5001.0)), ((3.82, false), (0.0, false)));
        assert!((k.short(4000.0).0 - 2.545).abs() < 1e-9);
        assert!(motor(MotorModel::Mk17h2a8417).short(100.0).1);
        assert!((motor(MotorModel::Csm22323).short(400.0).0 - 1.475).abs() < 1e-9);
    }
}
