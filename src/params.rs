//! Parameters of an axis: the format of the JSON files, of the command line and of the MCP server. Lengths in mm. A dimension that is 0
//! is chosen automatically.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Declares a list of choices with their Chinese names.
macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $($(#[$d:meta])* $item:ident = $zh:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, clap::ValueEnum)]
        #[serde(rename_all = "snake_case")]
        #[value(rename_all = "snake_case")]
        pub enum $name { $($(#[$d])* $item),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$item),+];
            pub fn label_zh(self) -> &'static str {
                match self { $($name::$item => $zh),+ }
            }
        }
    };
}

choices! {
    /// What the axis is built on.
    BaseKind {
        /// A solid plate.
        Plate = "板材",
        /// Aluminium profiles with T-slots.
        Extrusion = "鋁擠型",
    }
}
choices! {
    /// How the guide or block is located against its mounting plate.
    DatumKind {
        Rib = "凸邊",
        Pin = "PIN",
    }
}
choices! {
    /// Inward is towards the drive even on a split single-guide axis.
    DatumSide {
        Inward = "靠內",
        Outward = "靠外",
    }
}

choices! {
    /// How the length of an integral locating rib is specified.
    RibMode {
        Auto = "自動",
        Length = "指定長度",
        Ends = "兩端退縮",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct RibSpan {
    pub mode: RibMode,
    /// Length along travel in length mode [mm].
    pub length: f64,
    /// Center shift towards the motor in length mode [mm].
    pub offset: f64,
    /// Setback from the tail end of the plate in ends mode [mm].
    pub tail: f64,
    /// Setback from the motor end of the plate in ends mode [mm].
    pub motor: f64,
}

impl Default for RibSpan {
    fn default() -> Self {
        Self { mode: RibMode::Auto, length: 80.0, offset: 0.0, tail: 0.0, motor: 0.0 }
    }
}

impl DatumKind {
    pub(crate) fn width(self, shoulder_width: f64, pin_diameter: f64) -> f64 {
        match self {
            Self::Rib => shoulder_width,
            Self::Pin => pin_diameter,
        }
    }

    fn check_sizes(self, plate: &str, width: f64, span: RibSpan, pin: [f64; 5], thickness: f64) -> Result<(), String> {
        let name = if plate == "base" { "底板" } else { "滑台板" };
        let check = |label: &str, key: &str, v: f64, range: std::ops::RangeInclusive<f64>| {
            within(&format!("{name}{label}"), &format!("{plate}.{key}"), v, &range)
        };
        match self {
            Self::Rib => {
                check("凸邊寬度", "shoulder_width", width, limits::SHOULDER_WIDTH)?;
                match span.mode {
                    RibMode::Auto => Ok(()),
                    RibMode::Length => {
                        check("凸邊長度", "rib.length", span.length, limits::RIB_LENGTH)?;
                        check("凸邊偏移", "rib.offset", span.offset, limits::RIB_OFFSET)
                    }
                    RibMode::Ends => {
                        check("凸邊尾端退縮", "rib.tail", span.tail, limits::RIB_END)?;
                        check("凸邊馬達端退縮", "rib.motor", span.motor, limits::RIB_END)
                    }
                }
            }
            Self::Pin => {
                let [diameter, depth, gap, tail, motor] = pin;
                check(" PIN 直徑", "pin_diameter", diameter, limits::PIN_DIAMETER)?;
                check(" PIN 埋入深度", "pin_depth", depth, limits::PIN_DEPTH)?;
                check(" PIN 孔底間隙", "pin_clearance", gap, limits::PIN_CLEARANCE)?;
                if tail != 0.0 { check("尾端 PIN 位置", "pin_tail", tail, limits::PIN_OFFSET)?; }
                if motor != 0.0 { check("馬達端 PIN 位置", "pin_motor", motor, limits::PIN_OFFSET)?; }
                let wall = crate::solids::WALL;
                let required = depth + gap + wall;
                if required > thickness + 1e-9 {
                    return Err(format!("{name} PIN 埋入 {depth} mm，孔底需留 {gap} mm 間隙及 {wall} mm 肉厚，板厚至少要 {} mm，請縮短埋入深度或增加板厚（{plate}.pin_depth、{plate}.pin_clearance）", crate::geom::plain(required, 4)));
                }
                Ok(())
            }
        }
    }
}
choices! {
    /// Aluminium profiles. `s…` have the slots that are usual in Europe, `j…` those of Japanese frames (NIC and alike); the nuts of both do
    /// not fit each other. The number is the grid in mm.
    Series {
        /// Europe, 20 mm grid, slot 6, core holes for M5.
        #[serde(rename = "s20")]
        S20 = "歐規 20（槽 6）",
        /// Europe, 30 mm grid, slot 8, core holes for M8.
        #[serde(rename = "s30")]
        S30 = "歐規 30（槽 8）",
        /// Europe, 40 mm grid, slot 8, core holes for M8.
        #[serde(rename = "s40")]
        S40 = "歐規 40（槽 8）",
        /// Europe, 40 mm grid, slot 10, light, core holes for M12.
        #[serde(rename = "s40_10")]
        #[value(name = "s40_10")]
        S40B = "歐規 40（槽 10）輕型",
        /// Europe, 45 mm grid, slot 8, core holes for M8.
        #[serde(rename = "s45")]
        S45 = "歐規 45（槽 8）",
        /// Europe, 45 mm grid, slot 10, light, core holes for M12.
        #[serde(rename = "s45_10")]
        #[value(name = "s45_10")]
        S45B = "歐規 45（槽 10）輕型",
        /// Europe, 45 mm grid, slot 10, heavy, core holes for M12.
        #[serde(rename = "s45_10_heavy")]
        #[value(name = "s45_10_heavy")]
        S45H = "歐規 45（槽 10）重型",
        /// Japan, 20 mm grid, series 4 for M4 nuts.
        #[serde(rename = "j20")]
        J20 = "日規 20（4 系列）",
        /// Japan, 30 mm grid, series 6 for M6 nuts.
        #[serde(rename = "j30")]
        J30 = "日規 30（6 系列）",
        /// Japan, 40 mm grid, series 8 for M8 nuts.
        #[serde(rename = "j40")]
        J40 = "日規 40（8 系列）",
        /// Japan, 45 mm grid, series 8 for M8 nuts.
        #[serde(rename = "j45")]
        J45 = "日規 45（8 系列）",
        /// Japan, 50 mm grid, series 8 for M8 nuts.
        #[serde(rename = "j50")]
        J50 = "日規 50（8 系列）",
    }
}
impl Default for Stock {
    fn default() -> Stock {
        Stock::A6061
    }
}
impl Series {
    pub fn japanese(self) -> bool {
        matches!(self, Series::J20 | Series::J30 | Series::J40 | Series::J45 | Series::J50)
    }
}
choices! {
    /// Plates for machined parts.
    Stock {
        #[serde(rename = "a5052")]
        A5052 = "A5052-H112 鋁",
        #[serde(rename = "a6061")]
        A6061 = "A6061-T6 鋁",
        #[serde(rename = "a2017")]
        A2017 = "A2017-T4 鋁",
        #[serde(rename = "a7075")]
        A7075 = "A7075-T6 鋁",
        #[serde(rename = "ss400")]
        Ss400 = "SS400 軟鋼",
        #[serde(rename = "s45c")]
        S45c = "S45C 中碳鋼",
        #[serde(rename = "sus304")]
        Sus304 = "SUS304 不鏽鋼",
    }
}
choices! {
    GuideKind {
        /// Round shafts with linear ball bearings.
        Shaft = "光軸",
        /// Profile rails with recirculating ball carriages.
        Rail = "線性滑軌",
    }
}
choices! {
    ShaftMount {
        /// Both ends of the shafts are held in the end plates.
        Ends = "兩端固定",
        /// The shafts lie on an aluminium support over their whole length (SBR); only on a plate.
        Supported = "全長支撐 (SBR)",
    }
}
choices! {
    /// Rail and carriage.
    RailModel {
        Mgn9h = "MGN9H",
        Mgn12h = "MGN12H",
        Mgn15h = "MGN15H",
        Hgh15ca = "HGH15CA",
        Hgh20ca = "HGH20CA",
        Hgh25ca = "HGH25CA",
    }
}
choices! {
    /// `screw`: ball, trapezoidal or square, which follows from `drive.screw`. `rack`: a rack on the side of the base; motor and pinion travel with the carriage.
    DriveKind {
        Screw = "螺桿",
        Belt = "皮帶",
        Rack = "齒輪齒條",
    }
}
choices! {
    /// Kind of a screw. It follows from its model.
    ThreadKind {
        Ball = "滾珠螺桿",
        Trapezoidal = "梯形螺桿",
        Square = "方形螺桿",
    }
}
choices! {
    /// Teeth of a rack and its pinion. Helical: right hand rack and left hand pinion.
    RackTeeth {
        Straight = "直齒",
        Helical = "斜齒",
        Herringbone = "人字齒",
    }
}
choices! {
    /// Rack with bolt holes of KHK, S45C, 20°: SRFK (module 1) and SRFD. The number is the module in mm.
    RackModel {
        #[serde(rename = "srfk1")]
        #[value(name = "srfk1")]
        Srfk1 = "KHK SRFK1（模數 1）",
        #[serde(rename = "srfd1_5")]
        #[value(name = "srfd1_5")]
        Srfd15 = "KHK SRFD1.5（模數 1.5）",
        #[serde(rename = "srfd2")]
        #[value(name = "srfd2")]
        Srfd2 = "KHK SRFD2（模數 2）",
        #[serde(rename = "srfd2_5")]
        #[value(name = "srfd2_5")]
        Srfd25 = "KHK SRFD2.5（模數 2.5）",
        #[serde(rename = "srfd3")]
        #[value(name = "srfd3")]
        Srfd3 = "KHK SRFD3（模數 3）",
    }
}
choices! {
    /// Screw and nut. T8 and Tr (DIN 103) are trapezoidal screws with a flanged brass or bronze nut, Sq (IS 4694) square ones whose bronze nut is made to order, SFU and SFB rolled ball screws of TBI Motion; the last digits are the lead in mm.
    ScrewModel {
        T8x2 = "T8 導程 2",
        T8x4 = "T8 導程 4",
        T8x8 = "T8 導程 8",
        Tr10x2 = "Tr10 導程 2",
        Tr10x4 = "Tr10 導程 4",
        Tr12x3 = "Tr12 導程 3",
        Tr12x6 = "Tr12 導程 6",
        Tr14x3 = "Tr14 導程 3",
        Tr14x6 = "Tr14 導程 6",
        Tr16x4 = "Tr16 導程 4",
        Tr16x8 = "Tr16 導程 8",
        Tr20x4 = "Tr20 導程 4",
        Tr20x8 = "Tr20 導程 8",
        Tr24x5 = "Tr24 導程 5",
        Tr24x10 = "Tr24 導程 10",
        Sq10x2 = "Sq10 導程 2",
        Sq12x2 = "Sq12 導程 2",
        Sq14x2 = "Sq14 導程 2",
        Sq16x2 = "Sq16 導程 2",
        Sq20x2 = "Sq20 導程 2",
        Sq22x5 = "Sq22 導程 5",
        Sq24x5 = "Sq24 導程 5",
        Sq24x8 = "Sq24 導程 8",
        Sfu1204 = "SFU1204",
        Sfu1605 = "SFU1605",
        Sfu1610 = "SFU1610",
        Sfb1620 = "SFB1620",
        Sfu2005 = "SFU2005",
        #[serde(alias = "sfu2010")]
        Sfb2010 = "SFB2010",
        Sfb2020 = "SFB2020",
        Sfu2505 = "SFU2505",
        Sfu2510 = "SFU2510",
    }
}
choices! {
    /// Toothed belts: profile, pitch and width in mm.
    BeltModel {
        #[serde(rename = "gt2_6")]
        #[value(name = "gt2_6")]
        Gt2x6 = "GT2 2M 寬 6",
        #[serde(rename = "gt2_9")]
        #[value(name = "gt2_9")]
        Gt2x9 = "GT2 2M 寬 9",
        #[serde(rename = "gt3_3m_9")]
        #[value(name = "gt3_3m_9")]
        Gt3x9 = "GT3 3M 寬 9",
        #[serde(rename = "gt3_3m_15")]
        #[value(name = "gt3_3m_15")]
        Gt3x15 = "GT3 3M 寬 15",
        #[serde(rename = "gt3_5m_15")]
        #[value(name = "gt3_5m_15")]
        Gt5x15 = "GT3 5M 寬 15",
        #[serde(rename = "gt3_5m_25")]
        #[value(name = "gt3_5m_25")]
        Gt5x25 = "GT3 5M 寬 25",
        #[serde(rename = "s3m_10")]
        #[value(name = "s3m_10")]
        S3x10 = "S3M 寬 10",
        #[serde(rename = "s3m_15")]
        #[value(name = "s3m_15")]
        S3x15 = "S3M 寬 15",
        #[serde(rename = "s5m_10")]
        #[value(name = "s5m_10")]
        S5x10 = "S5M 寬 10",
        #[serde(rename = "s5m_15")]
        #[value(name = "s5m_15")]
        S5x15 = "S5M 寬 15",
        #[serde(rename = "s5m_25")]
        #[value(name = "s5m_25")]
        S5x25 = "S5M 寬 25",
        #[serde(rename = "htd3m_9")]
        #[value(name = "htd3m_9")]
        Htd3x9 = "HTD 3M 寬 9",
        #[serde(rename = "htd3m_15")]
        #[value(name = "htd3m_15")]
        Htd3x15 = "HTD 3M 寬 15",
        #[serde(rename = "htd5m_15")]
        #[value(name = "htd5m_15")]
        Htd5x15 = "HTD 5M 寬 15",
        #[serde(rename = "htd5m_25")]
        #[value(name = "htd5m_25")]
        Htd5x25 = "HTD 5M 寬 25",
    }
}
choices! {
    /// Maker and kind of a motor.
    MotorSeries {
        MotionKing = "MotionKing（開迴路）",
        #[serde(rename = "stepperonline")]
        #[value(name = "stepperonline")]
        StepperOnline = "StepperOnline（開迴路）",
        Leadshine = "Leadshine CS-M（閉迴路）",
        Delta = "台達 ECMA-C",
        Yaskawa = "安川 SGM7J",
    }
}
choices! {
    /// Motors of the catalogs: `mk…` steppers of MotionKing, `so…` of StepperOnline, `cs…` steppers with an encoder of Leadshine (the digits
    /// after `m2` are the NEMA size, then the holding torque in 0.1 N·m), `ecma…` servos of Delta and `sgm7j…` of Yaskawa.
    MotorModel {
        /// NEMA 17, 0.12 N·m, 28 mm long
        #[serde(rename = "mk17h2a2406")]
        #[value(name = "mk17h2a2406")]
        Mk17h2a2406 = "17H2A2406",
        /// NEMA 17, 0.28 N·m, 34 mm long
        #[serde(rename = "mk17h2a3417")]
        #[value(name = "mk17h2a3417")]
        Mk17h2a3417 = "17H2A3417",
        /// NEMA 17, 0.4 N·m, 40 mm long
        #[serde(rename = "mk17h2a4417")]
        #[value(name = "mk17h2a4417")]
        Mk17h2a4417 = "17H2A4417",
        /// NEMA 17, 0.52 N·m, 48 mm long
        #[serde(rename = "mk17h2a8417", alias = "nema17")]
        #[value(name = "mk17h2a8417")]
        Mk17h2a8417 = "17H2A8417",
        /// NEMA 17, 0.76 N·m, 58 mm long
        #[serde(rename = "mk17h2a9425")]
        #[value(name = "mk17h2a9425")]
        Mk17h2a9425 = "17H2A9425",
        /// NEMA 17, 0.59 N·m, 48 mm long
        #[serde(rename = "so17hs19_2004s1")]
        #[value(name = "so17hs19_2004s1")]
        So17hs192004s1 = "17HS19-2004S1",
        /// NEMA 23, 0.55 N·m, 41 mm long
        #[serde(rename = "mk23h2a3420")]
        #[value(name = "mk23h2a3420")]
        Mk23h2a3420 = "23H2A3420",
        /// NEMA 23, 0.8 N·m, 45 mm long
        #[serde(rename = "mk23h2a4425")]
        #[value(name = "mk23h2a4425")]
        Mk23h2a4425 = "23H2A4425",
        /// NEMA 23, 0.9 N·m, 51 mm long
        #[serde(rename = "mk23h2a5425")]
        #[value(name = "mk23h2a5425")]
        Mk23h2a5425 = "23H2A5425",
        /// NEMA 23, 1.1 N·m, 56 mm long
        #[serde(rename = "mk23h2a6430")]
        #[value(name = "mk23h2a6430")]
        Mk23h2a6430 = "23H2A6430",
        /// NEMA 23, 1.5 N·m, 64 mm long
        #[serde(rename = "mk23h2a7430")]
        #[value(name = "mk23h2a7430")]
        Mk23h2a7430 = "23H2A7430",
        /// NEMA 23, 1.8 N·m, 76 mm long
        #[serde(rename = "mk23h2a8430", alias = "nema23")]
        #[value(name = "mk23h2a8430")]
        Mk23h2a8430 = "23H2A8430",
        /// NEMA 23, 2.5 N·m, 100 mm long
        #[serde(rename = "mk23h2a1430")]
        #[value(name = "mk23h2a1430")]
        Mk23h2a1430 = "23H2A1430",
        /// NEMA 23, 2.8 N·m, 112 mm long
        #[serde(rename = "mk23h2a2430")]
        #[value(name = "mk23h2a2430")]
        Mk23h2a2430 = "23H2A2430",
        /// NEMA 34, 3.1 N·m, 66 mm long
        #[serde(rename = "mk34h2a6840")]
        #[value(name = "mk34h2a6840")]
        Mk34h2a6840 = "34H2A6840",
        /// NEMA 34, 4.2 N·m, 78 mm long
        #[serde(rename = "mk34h2a8850", alias = "nema34")]
        #[value(name = "mk34h2a8850")]
        Mk34h2a8850 = "34H2A8850",
        /// NEMA 34, 6.9 N·m, 98 mm long
        #[serde(rename = "mk34h2a9850")]
        #[value(name = "mk34h2a9850")]
        Mk34h2a9850 = "34H2A9850",
        /// NEMA 34, 8.1 N·m, 114 mm long
        #[serde(rename = "mk34h2a4850")]
        #[value(name = "mk34h2a4850")]
        Mk34h2a4850 = "34H2A4850",
        /// NEMA 34, 9 N·m, 126 mm long
        #[serde(rename = "mk34h2a2850")]
        #[value(name = "mk34h2a2850")]
        Mk34h2a2850 = "34H2A2850",
        /// NEMA 17, 0.2 N·m, 56 mm long
        #[serde(rename = "csm21702")]
        #[value(name = "csm21702")]
        Csm21702 = "CS-M21702",
        /// NEMA 17, 0.4 N·m, 63 mm long
        #[serde(rename = "csm21704")]
        #[value(name = "csm21704")]
        Csm21704 = "CS-M21704",
        /// NEMA 17, 0.6 N·m, 70 mm long
        #[serde(rename = "csm21706")]
        #[value(name = "csm21706")]
        Csm21706 = "CS-M21706",
        /// NEMA 17, 0.8 N·m, 83 mm long
        #[serde(rename = "csm21708")]
        #[value(name = "csm21708")]
        Csm21708 = "CS-M21708",
        /// NEMA 23, 0.6 N·m, 62 mm long
        #[serde(rename = "csm22306")]
        #[value(name = "csm22306")]
        Csm22306 = "CS-M22306",
        /// NEMA 23, 1.3 N·m, 77 mm long
        #[serde(rename = "csm22313")]
        #[value(name = "csm22313")]
        Csm22313 = "CS-M22313",
        /// NEMA 23, 2.3 N·m, 97 mm long
        #[serde(rename = "csm22323")]
        #[value(name = "csm22323")]
        Csm22323 = "CS-M22323",
        /// NEMA 23, 2.6 N·m, 105 mm long
        #[serde(rename = "csm22326")]
        #[value(name = "csm22326")]
        Csm22326 = "CS-M22326",
        /// NEMA 24, 2.2 N·m, 88 mm long
        #[serde(rename = "csm22422")]
        #[value(name = "csm22422")]
        Csm22422 = "CS-M22422",
        /// NEMA 24, 3 N·m, 109 mm long
        #[serde(rename = "csm22430")]
        #[value(name = "csm22430")]
        Csm22430 = "CS-M22430",
        /// NEMA 34, 3.5 N·m, 95 mm long
        #[serde(rename = "csm23435")]
        #[value(name = "csm23435")]
        Csm23435 = "CS-M23435",
        /// NEMA 34, 4.5 N·m, 109 mm long
        #[serde(rename = "csm23445")]
        #[value(name = "csm23445")]
        Csm23445 = "CS-M23445",
        /// NEMA 34, 8 N·m, 127 mm long
        #[serde(rename = "csm23480")]
        #[value(name = "csm23480")]
        Csm23480 = "CS-M23480",
        /// NEMA 34, 8.5 N·m, 147 mm long
        #[serde(rename = "csm23485")]
        #[value(name = "csm23485")]
        Csm23485 = "CS-M23485",
        /// NEMA 34, 12 N·m, 158 mm long
        #[serde(rename = "csm234120")]
        #[value(name = "csm234120")]
        Csm234120 = "CS-M234120",
        /// 40 mm, 50 W, 0.159 N·m
        #[serde(rename = "ecma1040f")]
        #[value(name = "ecma1040f")]
        Ecma1040f = "ECMA-C1040F□S",
        /// 40 mm, 100 W, 0.32 N·m
        #[serde(rename = "ecma0401")]
        #[value(name = "ecma0401")]
        Ecma0401 = "ECMA-C△0401□S",
        /// 60 mm, 200 W, 0.64 N·m
        #[serde(rename = "ecma0602")]
        #[value(name = "ecma0602")]
        Ecma0602 = "ECMA-C△0602□S",
        /// 60 mm, 400 W, 1.27 N·m
        #[serde(rename = "ecma0604", alias = "servo60")]
        #[value(name = "ecma0604")]
        Ecma0604 = "ECMA-C△0604□S",
        /// 80 mm, 400 W, 1.27 N·m
        #[serde(rename = "ecma0804")]
        #[value(name = "ecma0804")]
        Ecma0804 = "ECMA-C△0804□7",
        /// 80 mm, 750 W, 2.39 N·m
        #[serde(rename = "ecma0807", alias = "servo80")]
        #[value(name = "ecma0807")]
        Ecma0807 = "ECMA-C△0807□S",
        /// 86 mm, 750 W, 2.39 N·m
        #[serde(rename = "ecma0907")]
        #[value(name = "ecma0907")]
        Ecma0907 = "ECMA-C△0907□S",
        /// 86 mm, 1000 W, 3.18 N·m
        #[serde(rename = "ecma0910")]
        #[value(name = "ecma0910")]
        Ecma0910 = "ECMA-C△0910□S",
        /// 40 mm, 50 W, 0.159 N·m
        #[serde(rename = "sgm7ja5a")]
        #[value(name = "sgm7ja5a")]
        Sgm7ja5a = "SGM7J-A5A",
        /// 40 mm, 100 W, 0.318 N·m
        #[serde(rename = "sgm7j01a")]
        #[value(name = "sgm7j01a")]
        Sgm7j01a = "SGM7J-01A",
        /// 40 mm, 150 W, 0.477 N·m
        #[serde(rename = "sgm7jc2a")]
        #[value(name = "sgm7jc2a")]
        Sgm7jc2a = "SGM7J-C2A",
        /// 60 mm, 200 W, 0.637 N·m
        #[serde(rename = "sgm7j02a")]
        #[value(name = "sgm7j02a")]
        Sgm7j02a = "SGM7J-02A",
        /// 60 mm, 400 W, 1.27 N·m
        #[serde(rename = "sgm7j04a")]
        #[value(name = "sgm7j04a")]
        Sgm7j04a = "SGM7J-04A",
        /// 60 mm, 600 W, 1.91 N·m
        #[serde(rename = "sgm7j06a")]
        #[value(name = "sgm7j06a")]
        Sgm7j06a = "SGM7J-06A",
        /// 80 mm, 750 W, 2.39 N·m
        #[serde(rename = "sgm7j08a")]
        #[value(name = "sgm7j08a")]
        Sgm7j08a = "SGM7J-08A",
    }
}
choices! {
    /// End of the axis, as seen from the front: left is -X, right is +X.
    Side {
        Left = "左側",
        Right = "右側",
    }
}
choices! {
    /// Front is -Y, back is +Y.
    Face {
        Front = "前面",
        Back = "後面",
    }
}
choices! {
    /// Reference row seen from the +X end towards -X, independent of the motor end.
    DatumRail {
        /// Left row (-Y), formerly front.
        #[serde(alias = "front")]
        Left = "左側",
        /// Right row (+Y), formerly back.
        #[serde(alias = "back")]
        Right = "右側",
    }
}

impl DatumRail {
    /// The same physical row expressed in the axis frame used by the rack and switches.
    pub fn face(self) -> Face {
        match self {
            Self::Left => Face::Front,
            Self::Right => Face::Back,
        }
    }

    /// Side of the selected block touched by the rib or pins in the same end view.
    pub fn contact_side(self, direction: DatumSide) -> Self {
        match (self, direction) {
            (Self::Left, DatumSide::Inward) | (Self::Right, DatumSide::Outward) => Self::Right,
            _ => Self::Left,
        }
    }
}
choices! {
    /// How the motor drives the screw or the belt pulley.
    Coupling {
        /// In line, with a coupling (screw), or with the pulley on the motor shaft (belt).
        Direct = "直結",
        /// Beside it with a toothed belt; allows another ratio.
        Belt = "皮帶偏置",
        /// Beside it with a pair of spur gears; allows another ratio.
        Gear = "齒輪偏置",
    }
}
choices! {
    /// Motor support for an inline shaft coupling.
    MotorMount {
        /// Separate motor plate and four spacers.
        Spacers = "支柱＋馬達板",
        /// A U-shaped bracket machined from one block with side access to the coupling.
        OnePiece = "一體式馬達座",
    }
}
choices! {
    /// Shaft coupling between the motor and the screw or the pulley shaft.
    CouplerKind {
        /// One piece without any give; the shafts have to be aligned precisely.
        Rigid = "剛性夾持",
        /// One piece with slits (beam coupling); free of backlash, for small torques.
        Beam = "切槽撓性",
        /// Two hubs with jaws and an elastic spider; damps shocks.
        Jaw = "梅花",
        /// Two hubs with a thin steel disc; stiff and free of backlash, for servos.
        Disc = "膜片",
    }
}
choices! {
    /// What the ends of a screw run in.
    ScrewEnds {
        /// Ball bearings directly in the end plates.
        Plates = "端板內裝軸承",
        /// Bought support units with a flange on the outside of the end plates: FK at the motor, FF at the other end. Not for T8 and Tr10,
        /// which are too thin for them.
        Units = "FK／FF 支撐座",
    }
}
choices! {
    /// How the belt that moves the carriage lies.
    BeltPlane {
        /// One strand above the other; the shafts of the pulleys and of the motor are horizontal.
        Vertical = "垂直",
        /// Both strands side by side at the same height; the shafts of the pulleys and of the motor stand upright.
        Horizontal = "水平",
    }
}
choices! {
    /// Where the motor stands if the belt lies horizontally.
    Level {
        Above = "上方",
        Below = "下方",
    }
}
choices! {
    /// Belt drive without an offset: how the motor drives the pulley.
    PulleyDrive {
        /// The pulley sits on the motor shaft.
        MotorShaft = "裝在馬達軸上",
        /// The pulley has a shaft with bearings of its own, and a coupling connects it to the motor.
        Coupler = "經聯軸器",
    }
}
choices! {
    /// Where the motor goes with an offset.
    Offset {
        /// Screw: beside the base, on the side given by `face`. Belt: beyond the end of the axis.
        Beside = "旁邊",
        /// Below the base, which then has to stand on something.
        Below = "下方",
    }
}
choices! {
    SwitchKind {
        /// Small switch with a roller lever (SS-5GL2).
        Microswitch = "滾輪微動開關",
        /// Inductive proximity sensor M8.
        Inductive = "M8 近接開關",
    }
}
choices! {
    /// Blocks at both ends of the travel, which the carriage hits when a limit switch has failed.
    StopKind {
        None = "不裝",
        /// Polyurethane, hardness 90 Shore A.
        Urethane = "優力膠",
        /// Polyamide 6: hard, for a defined end, takes up hardly any energy.
        Nylon = "尼龍",
    }
}
choices! {
    StopShape {
        /// Cylinder along the axis.
        Round = "圓形",
        Square = "方形",
    }
}
choices! {
    Mounting {
        Horizontal = "水平",
        Vertical = "垂直",
    }
}
choices! {
    /// Complete specs to start from.
    Example {
        /// Plate, MGN12 rails, T8 screw, NEMA 17 in line.
        PlateRailScrew = "板材＋滑軌＋螺桿",
        /// One MGN12 guide beside a T8 screw on a plate.
        PlateSingleScrew = "低負載｜單滑軌＋單螺桿",
        /// Single guide and screw on opposite sides of a narrow plate.
        PlateSplitScrew = "低負載｜滑軌與螺桿分置兩側",
        /// 2080 profile, MGN12 rails, belt, NEMA 17.
        ExtrusionRailBelt = "鋁擠型＋滑軌＋皮帶",
        /// Plate, round shafts held at their ends, T8 screw.
        PlateShaftScrew = "板材＋光軸＋螺桿",
        /// Plate, fully supported SBR16 guides and SBR16UU blocks, T8 screw.
        PlateSbrScrew = "板材＋SBR16 導軌＋螺桿",
        /// Two profiles, HGH20 rails, SFU1605, NEMA 23 folded back with a belt 2:1.
        HeavyBallScrew = "雙鋁擠型＋HG 滑軌＋滾珠螺桿",
        /// Round shafts, belt, motor with gears 3:1.
        ShaftBeltGear = "鋁擠型＋光軸＋皮帶＋齒輪減速",
    }
}

choices! {
    /// Whether travel specifies usable movement or the full gap available to the carriage.
    TravelMode {
        Usable = "可用行程",
        Mechanical = "機械行程（絕對）",
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AxisSpec {
    /// Usable travel by default. Mechanical travel fixes end plate spacing minus carriage length.
    pub travel_mode: TravelMode,
    /// Input in the selected travel mode [mm].
    pub travel: f64,
    /// From the end of the travel to the mechanical stop, on both sides [mm]. The limit switches lie in between.
    pub margin: f64,
    pub base: Base,
    pub guide: Guide,
    pub drive: Drive,
    pub motor: Motor,
    pub limits: Limits,
    pub stops: Stops,
    /// A pair of way covers between the carriage and the end plates.
    pub cover: Cover,
    pub carriage: Carriage,
    #[serde(skip_serializing_if = "crate::machining::Machining::is_default")]
    pub machining: crate::machining::Machining,
    pub load: Load,
    /// Material of the end plates, motor plate, brackets and other small plates.
    pub plates: Stock,
    /// Only for an axis on its own: X along the travel, Y across it, Z away from the base.
    #[serde(skip_serializing_if = "Cutting::is_default")]
    pub cutting: Cutting,
}

/// Cutting force for the ranking of what fails first. It may point either way in every direction.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Cutting {
    /// [N]
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Where the tool cuts: above the face of the carriage with the workpiece [mm].
    pub height: f64,
    /// Three axes: tip of the tool below the lower edge of the Z carriage [mm].
    pub tool: f64,
}

impl Default for Cutting {
    fn default() -> Self {
        Cutting { x: 0.0, y: 0.0, z: 0.0, height: 30.0, tool: 40.0 }
    }
}

impl Cutting {
    pub fn any(&self) -> bool {
        self.x != 0.0 || self.y != 0.0 || self.z != 0.0
    }
    fn is_default(&self) -> bool {
        *self == Cutting::default()
    }
    fn check(&self) -> Result<(), String> {
        for (name, v) in [("cutting.x", self.x), ("cutting.y", self.y), ("cutting.z", self.z)] {
            within("切削力", name, v, &limits::CUTTING)?;
        }
        within("切削點高度", "cutting.height", self.height, &limits::CUT_AT)?;
        within("刀尖伸出", "cutting.tool", self.tool, &limits::CUT_AT)
    }
}

choices! {
    /// How the two axes of a table are put together.
    TableKind {
        /// The upper axis lies across the lower one and is fixed to its carriage.
        Cross = "十字型",
        /// Two lower axes side by side carry the upper one at both of its ends.
        H = "H 型",
    }
}
choices! {
    /// How an axis of a table lies.
    Pose {
        /// Flat: the carriage looks up.
        Flat = "橫著",
        /// On its side, turned by 90° about its direction of travel: the carriage looks sideways.
        OnSide = "立著",
    }
}
choices! {
    /// H type with one lower axis flat and the other on its side: what makes both connections equally high.
    Raise {
        /// Blocks below the base of the flat axis.
        Base = "底板墊高",
        /// The flat axis stands on the machine, and its carriage gets a riser.
        Carriage = "滑座墊高",
    }
}
choices! {
    /// H type: how the two lower axes run together.
    Link {
        /// One motor on each of them; the control keeps them together.
        Motors = "兩顆馬達",
        /// One motor, and a long closed belt from one axis to the other.
        Belt = "長皮帶連動",
        /// One motor, and a long shaft that connects the drive pulleys of both axes. Only for belt axes.
        Shaft = "長軸連動",
    }
}
choices! {
    /// Complete tables to start from.
    TableExample {
        /// XY table of two flat plate axes.
        CrossFlat = "十字型：兩軸橫著",
        /// The upper axis stands on its side.
        CrossOnSide = "十字型：下軸橫著、上軸立著",
        /// Two flat belt axes with a flat cross beam.
        HFlat = "H 型：皮帶、全部橫著",
        /// Ball screws; the two lower axes stand on their sides and the cross beam lies flat.
        HLegsOnSide = "H 型：滾珠螺桿、下面兩軸立著、上軸橫著",
        /// Ball screws; all axes stand on their sides.
        HOnSide = "H 型：滾珠螺桿、全部立著",
        /// H, lying flat, with belts: one motor, and a long shaft between the pulleys of both lower axes.
        HLongShaft = "H 型：皮帶、全部橫著、長軸連動",
        /// H, the lower axes on their side with screws: one motor, and a long belt between both screws.
        HLongBelt = "H 型：滾珠螺桿、下面兩軸立著、長皮帶連動",
        /// H with belts whose lower axes differ: the front one lies flat with a riser on its carriage, the back one is on its side, and
        /// their motors are at opposite ends.
        HMixed = "H 型：皮帶、前軸橫著、後軸立著、滑座墊高",
    }
}

/// Where the second lower axis of the H type differs from the first one: how it lies and where its motor is. The rest is the same.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Second {
    pub pose: Pose,
    /// These have the same meaning as in the spec of an axis: `motor.side`, `motor.face`, `motor.offset`, `motor.level`, `drive.belt_plane`.
    pub side: Side,
    pub face: Face,
    pub offset: Offset,
    pub level: Level,
    pub belt_plane: BeltPlane,
}

impl Default for Second {
    fn default() -> Second {
        Second::of(&TableSpec::default().x, Pose::Flat)
    }
}

impl Second {
    pub fn of(x: &AxisSpec, pose: Pose) -> Second {
        let m = &x.motor;
        Second { pose, side: m.side, face: m.face, offset: m.offset, level: m.level, belt_plane: x.drive.belt_plane }
    }
}

/// Whether the shaft of the motor stands upright. A motor on a screw always lies along it.
pub fn upright(s: &AxisSpec, pose: Pose) -> bool {
    s.drive.kind == DriveKind::Belt && (s.drive.belt_plane == BeltPlane::Horizontal) == (pose == Pose::Flat)
}

/// Turns the belt so that the motor stands upright or lies.
pub fn set_upright(plane: &mut BeltPlane, pose: Pose, up: bool) {
    *plane = if up == (pose == Pose::Flat) { BeltPlane::Horizontal } else { BeltPlane::Vertical };
}

/// A table with two axes. X is below and travels to the right (+X); it carries Y, which travels to the back (+Y).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct TableSpec {
    pub kind: TableKind,
    pub x_pose: Pose,
    pub y_pose: Pose,
    /// H: distance between the middles of the two connections, where the Y axis rests [mm]; 0 = as far apart as the Y axis allows.
    pub leg_distance: f64,
    /// Thickness of the connecting plates [mm]; 0 = automatic.
    pub plate: f64,
    /// Material of everything that connects the axes: plates, uprights, ribs, feet and risers.
    pub material: Stock,
    /// From the face of the upper carriage to the center of gravity of the load [mm].
    pub load_height: f64,
    /// H type: how the two lower axes run together.
    pub link: Link,
    /// Long belt: its model, and the teeth of its pulleys (0 = automatic).
    pub link_belt: BeltModel,
    pub link_teeth: u32,
    /// Long shaft: its diameter [mm]; 0 = automatic.
    pub link_shaft: f64,
    /// H type with two motors: how the second lower axis (at the back, +Y) lies and where its motor is; null = as the first one. A link
    /// needs both axes to be alike, it has no effect then.
    pub x2: Option<Second>,
    /// H type with one lower axis flat and the other on its side: how the flat one is raised.
    pub raise: Raise,
    /// Lower axis; for the H type both of them have these parts. `x.load.mass` is only what its carriage carries besides the Y axis.
    pub x: AxisSpec,
    /// Upper axis with the load.
    pub y: AxisSpec,
    /// On the workpiece of a table without a Z axis.
    #[serde(skip_serializing_if = "Cutting::is_default")]
    pub cutting: Cutting,
}

impl Default for TableSpec {
    fn default() -> Self {
        let mut x = AxisSpec::default();
        x.load.mass = 0.0;
        let mut y = AxisSpec { travel: 200.0, ..AxisSpec::default() };
        y.load.mass = 2.0;
        TableSpec { kind: TableKind::Cross, x_pose: Pose::Flat, y_pose: Pose::Flat, leg_distance: 0.0, plate: 0.0, material: Stock::A6061, load_height: 30.0, link: Link::Motors, link_belt: BeltModel::Gt3x15, link_teeth: 0, link_shaft: 0.0, x2: None, raise: Raise::Base, x, y, cutting: Cutting::default() }
    }
}

impl TableSpec {
    /// The two lower axes share one motor.
    pub fn linked(&self) -> bool {
        self.kind == TableKind::H && self.link != Link::Motors
    }

    /// The lower axis as it is built: a link decides where the pulleys of a belt axis are.
    pub fn lower(&self) -> AxisSpec {
        let mut x = self.x.clone();
        if !self.linked() || x.drive.kind != DriveKind::Belt {
            return x;
        }
        // a long shaft lies along Y, the pulleys of a long belt stand upright
        let along = (self.link == Link::Shaft) == (self.x_pose == Pose::Flat);
        x.drive.belt_plane = if along { BeltPlane::Vertical } else { BeltPlane::Horizontal };
        x.motor.pulley = PulleyDrive::Coupler;
        if self.link == Link::Shaft {
            // the motor stays on the outside
            (x.motor.face, x.motor.level) = (Face::Front, Level::Above);
        }
        x
    }

    /// One lower axis of the H type lies flat and the other is on its side.
    pub fn mixed(&self) -> bool {
        self.kind == TableKind::H && self.second().1 != self.x_pose
    }

    /// The second lower axis of the H type with two motors, and how it lies.
    pub fn second(&self) -> (AxisSpec, Pose) {
        let mut x = self.x.clone();
        let Some(q) = self.x2.filter(|_| !self.linked()) else { return (x, self.x_pose) };
        (x.motor.side, x.motor.face, x.motor.offset, x.motor.level, x.drive.belt_plane) = (q.side, q.face, q.offset, q.level, q.belt_plane);
        // the switches stay away from the motor of the rack
        x.suit_rack();
        (x, q.pose)
    }

    /// The other lower axis of a link with a long shaft: its shaft comes out on the other side.
    pub fn lower_second(&self) -> AxisSpec {
        let mut x = self.lower();
        if self.link == Link::Shaft {
            (x.motor.face, x.motor.level) = (Face::Back, Level::Below);
        }
        x
    }

    pub fn check(&self) -> Result<(), String> {
        let one = |name: &str, s: &AxisSpec| {
            s.check().map_err(|e| format!("{name} 軸：{e}"))?;
            if s.load.mounting == Mounting::Vertical {
                return Err(format!("{name} 軸：平台的兩個方向都是水平移動 (load.mounting must be horizontal)"));
            }
            Ok(())
        };
        one("X", &self.x)?;
        one("Y", &self.y)?;
        self.cutting.check()?;
        within("負載重心高度", "load_height", self.load_height, &limits::LOAD_HEIGHT)?;
        if self.plate != 0.0 {
            within("連接板厚度", "plate", self.plate, &limits::PLATE)?;
        }
        if self.leg_distance != 0.0 {
            within("兩腳間距", "leg_distance", self.leg_distance, &limits::LEGS)?;
        }
        if self.link_teeth != 0 {
            within("連動帶輪齒數", "link_teeth", self.link_teeth, &limits::TEETH)?;
        }
        if self.link_shaft != 0.0 {
            within("長軸直徑", "link_shaft", self.link_shaft, &limits::LINK_SHAFT)?;
        }
        if self.linked() {
            if self.x.drive.kind == DriveKind::Rack {
                return Err("齒輪齒條的馬達跟著滑台走，長皮帶和長軸接不上；請把 X 軸連動改成兩顆馬達，或把 X 軸改成螺桿或皮帶 (link = belt or shaft does not work with x.drive.kind = rack)".into());
            }
            if self.link == Link::Shaft && self.x.drive.kind == DriveKind::Screw {
                return Err("長軸連動只能用在皮帶傳動的 X 軸：螺桿和長軸互相垂直，要加傘齒輪才接得起來。請把 X 軸改成皮帶，或改用長皮帶連動 (link = shaft needs x.drive.kind = belt)".into());
            }
            if self.link == Link::Belt && self.x.drive.kind == DriveKind::Belt && self.x.motor.coupling != Coupling::Direct {
                return Err("X 軸是皮帶傳動時，長皮帶的帶輪和偏置馬達的帶輪或齒輪會搶同一個位置。請把 X 馬達改成直結，或改用長軸連動 (link = belt with a belt axis needs x.motor.coupling = direct)".into());
            }
        }
        Ok(())
    }
}

impl TableExample {
    pub fn spec(self) -> TableSpec {
        let mut s = TableSpec::default();
        match self {
            TableExample::CrossFlat => {}
            TableExample::CrossOnSide => s.y_pose = Pose::OnSide,
            TableExample::HFlat => {
                s.kind = TableKind::H;
                for a in [&mut s.x, &mut s.y] {
                    a.base.kind = BaseKind::Extrusion;
                    a.drive.kind = DriveKind::Belt;
                    (a.load.speed, a.load.acceleration) = (100.0, 500.0);
                }
                (s.x.travel, s.y.travel, s.y.base.high) = (400.0, 400.0, 2);
                s.y.load.mass = 1.0;
            }
            TableExample::HLongShaft => {
                s = TableExample::HFlat.spec();
                s.link = Link::Shaft;
                s.x.motor.model = MotorModel::Mk23h2a8430;
            }
            TableExample::HMixed => {
                s = TableExample::HFlat.spec();
                s.raise = Raise::Carriage;
                let mut q = Second { side: Side::Right, ..Second::of(&s.x, Pose::OnSide) };
                set_upright(&mut q.belt_plane, q.pose, false);
                s.x2 = Some(q);
            }
            TableExample::HLongBelt => {
                s = TableExample::HLegsOnSide.spec();
                s.link = Link::Belt;
            }
            TableExample::HLegsOnSide | TableExample::HOnSide => {
                s.kind = TableKind::H;
                s.x_pose = Pose::OnSide;
                s.y_pose = if self == TableExample::HOnSide { Pose::OnSide } else { Pose::Flat };
                for a in [&mut s.x, &mut s.y] {
                    a.base.kind = BaseKind::Extrusion;
                    (a.base.series, a.guide.rail, a.drive.screw) = (Series::S40, RailModel::Hgh15ca, ScrewModel::Sfu1605);
                    (a.motor.model, a.load.speed) = (MotorModel::Mk23h2a8430, 50.0);
                }
                (s.x.travel, s.y.travel, s.y.load.mass) = (400.0, 500.0, 5.0);
            }
        }
        s
    }
}

choices! {
    /// How the axes of a machine with three of them carry each other.
    ZMount {
        /// On the carriage of the Y axis: X carries Y, and Y carries Z.
        OnY = "Z 搭在 Y 上",
        /// On a stand of its own above the table, which moves the workpiece in X and Y.
        Apart = "Z 獨立於 XY",
        /// X moves the workpiece on the ground. Y stands behind it on columns and carries Z on a triangular frame; nothing fixed is above X.
        YzApart = "X 獨立、YZ 一起",
        /// Y moves the workpiece on the ground. X is fixed on raised columns above it and carries Z.
        XzApart = "Y 獨立、XZ 一起",
    }
}
choices! {
    /// What carries the axes that do not stand on the ground: Z alone, or Y or X with Z.
    StandKind {
        /// One column beside the table, with an arm over its middle.
        Column = "單柱懸臂",
        /// Two columns, on both sides. A beam lies on them, or the base of the axis that carries Z itself. With an independent X both are
        /// behind it, one behind the other below the Y axis.
        Portal = "龍門",
    }
}
choices! {
    /// Complete machines with three axes to start from.
    XyzExample {
        /// Gantry: two lower axes, the cross beam on its side, and Z on its carriage. Belts, and a screw for Z.
        GantryBelt = "Z 在 Y 上：H 型、Y 立著、皮帶",
        /// The same with ball screws and Y lying flat; Z hangs beside it.
        GantryScrew = "Z 在 Y 上：H 型、Y 橫著、滾珠螺桿",
        /// XY cross, and Z on Y.
        CrossOnY = "Z 在 Y 上：十字型、Y 立著",
        /// XY table with an independent Z on one column.
        TableColumn = "獨立 Z：十字平台＋單柱懸臂",
        /// XY table with an independent Z on a portal. Ball screws.
        TablePortal = "獨立 Z：十字平台＋龍門、滾珠螺桿",
        /// X moves the workpiece in front of Y and Z, which stand behind it on two columns.
        BedPortal = "獨立 X：YZ 在後方、前後兩柱、滾珠螺桿",
        /// The same with Y on one column.
        BedColumn = "獨立 X：YZ 在後方、單柱",
        /// The same with the base of Y directly on the machine.
        BedFloor = "獨立 X：YZ 在後方、Y 不墊高",
        /// Y moves the workpiece below a raised portal with X and Z.
        XzPortal = "獨立 Y：XZ 在加高龍門上、滾珠螺桿",
        /// The same with belts and X lying flat.
        XzPortalFlat = "獨立 Y：XZ 在加高龍門上、皮帶、X 橫著",
    }
}

/// Stand of aluminium profiles for an independent Z axis, or for Y or X with Z.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Stand {
    pub kind: StandKind,
    /// Column: whether it stands behind (+Y) or in front of (-Y) the table. If it carries X: back is right (+X), front is left.
    /// Without effect with an independent X, whose column is always behind it.
    pub place: Face,
    pub series: Series,
    /// Grid cells of the profiles along X.
    pub wide: u32,
    /// Grid cells of the columns along Y; a beam has as many in height.
    pub high: u32,
    /// How much higher the columns are than they have to be [mm]. Without effect if `room` is given, which decides the height.
    pub raise: f64,
    /// Only with an independent X: the base of Y lies directly on the machine, without columns. `raise` then only
    /// makes the upright behind Z longer. `kind` is without effect.
    pub on_floor: bool,
    /// Only with an independent X: diagonal braces from the top of the upright behind Z to the rear end of the beam on the Y carriage.
    pub brace: bool,
}

impl Default for Stand {
    fn default() -> Stand {
        Stand { kind: StandKind::Column, place: Face::Back, series: Series::S40B, wide: 2, high: 2, raise: 0.0, on_floor: false, brace: true }
    }
}

/// A machine with three axes: a table for X and Y, and a Z axis that stands upright.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct XyzSpec {
    pub mount: ZMount,
    /// Whether the carriage of Z looks to the right (+X) or to the left. If X carries it: right is the front (-Y), left the back. On an axis
    /// that is on its side it looks where the carriage of that axis does, which is always `right`. With an independent X it looks to the front.
    pub look: Side,
    /// Free height below the lower edge of the Z carriage in its lowest place [mm]; 0 = automatic. Z on Y: above the ground on which the
    /// machine stands. Independent Z: above the face of the Y carriage. Independent X or Y: above the
    /// face of its carriage.
    pub room: f64,
    /// From the face of the Z carriage to the center of gravity of its load [mm]. Unless X carries Y and Z, this
    /// point is above the middle of the workpiece.
    pub load_height: f64,
    /// Thickness of the plates that connect Z [mm]; 0 = automatic.
    pub plate: f64,
    /// Their material.
    pub material: Stock,
    /// Not used if Z is on Y and Y is on X.
    pub stand: Stand,
    /// X and Y. `table.y.load.mass` is what the Y carriage carries besides Z. With an independent X there is one flat X axis (kind = cross,
    /// x_pose = flat) and a flat Y axis behind it (y_pose = flat), `table.x.load.mass` is the workpiece and `table.load_height` belongs to it. With an independent Y it is the other way
    /// round: y_pose = flat, and `table.y.load.mass` is the workpiece.
    pub table: TableSpec,
    /// Its left end is the lower one, so `motor.side` right puts the motor on top. `load.mounting` has to be vertical.
    pub z: AxisSpec,
    /// On the tool, and the other way on the workpiece if the machine carries it.
    #[serde(skip_serializing_if = "Cutting::is_default")]
    pub cutting: Cutting,
}

impl Default for XyzSpec {
    fn default() -> Self {
        let mut table = TableSpec::default();
        table.y_pose = Pose::OnSide;
        table.y.load.mass = 0.0;
        XyzSpec { mount: ZMount::OnY, look: Side::Right, room: 0.0, load_height: 30.0, plate: 0.0, material: Stock::A6061, stand: Stand::default(), table, z: XyzSpec::upright_axis(100.0, 1.0), cutting: Cutting::default() }
    }
}

impl XyzSpec {
    /// A Z axis with a screw that holds the load when the power is off.
    fn upright_axis(travel: f64, mass: f64) -> AxisSpec {
        let mut z = AxisSpec { travel, ..AxisSpec::default() };
        (z.drive.screw, z.load.mass, z.load.speed, z.load.mounting) = (ScrewModel::T8x2, mass, 10.0, Mounting::Vertical);
        z.base.mounting_holes = false;
        z
    }

    /// The axis that carries Z, and how it lies. Without one it is Y.
    pub fn beam(&self) -> (&AxisSpec, Pose) {
        if self.mount == ZMount::XzApart { (&self.table.x, self.table.x_pose) } else { (&self.table.y, self.table.y_pose) }
    }
    /// The axis that carries no other one if one of X and Y is independent.
    pub fn bed(&self) -> &AxisSpec {
        if self.mount == ZMount::XzApart { &self.table.y } else { &self.table.x }
    }
    /// One of X and Y moves the workpiece alone.
    pub fn split(&self) -> bool {
        matches!(self.mount, ZMount::YzApart | ZMount::XzApart)
    }

    /// Changes how the axes carry each other. An independent X or Y lies flat. X then stands on its side to carry Z; Y lies flat behind X.
    pub fn arrange(&mut self, mount: ZMount) {
        self.mount = mount;
        let t = &mut self.table;
        let (low, high) = if mount == ZMount::XzApart { ((&mut t.y, &mut t.y_pose), (&mut t.x, &mut t.x_pose)) } else { ((&mut t.x, &mut t.x_pose), (&mut t.y, &mut t.y_pose)) };
        if matches!(mount, ZMount::YzApart | ZMount::XzApart) {
            t.kind = TableKind::Cross;
            for ((s, pose), to) in [(low, Pose::Flat), (high, if mount == ZMount::XzApart { Pose::OnSide } else { Pose::Flat })] {
                // the motor stays as it was seen
                let up = upright(s, *pose);
                *pose = to;
                set_upright(&mut s.drive.belt_plane, to, up);
            }
        }
    }

    /// Y behind X without columns.
    pub fn on_floor(&self) -> bool {
        self.mount == ZMount::YzApart && self.stand.on_floor
    }

    /// A plate below Y would give way under the frame of a Z axis in front of it; a profile is much stiffer.
    pub fn stiffen(&mut self) {
        let base = &mut self.table.y.base;
        if self.mount == ZMount::YzApart && !self.stand.on_floor && base.kind == BaseKind::Plate {
            (base.kind, base.series, base.wide, base.high, base.count) = (BaseKind::Extrusion, Series::S40B, 0, 1, 0);
        }
    }

    /// What the stand is called.
    pub fn stand_zh(&self) -> &'static str {
        if self.on_floor() {
            return "Y 不墊高，直接鎖在機台面";
        }
        match (self.mount, self.stand.kind) {
            (ZMount::YzApart, StandKind::Portal) => "前後兩柱",
            (ZMount::YzApart, StandKind::Column) => "單柱",
            (_, kind) => kind.label_zh(),
        }
    }

    /// 1 if the carriage of Z looks to the right, -1 if it looks to the left.
    pub fn way(&self) -> f64 {
        let fixed = self.mount == ZMount::YzApart || self.mount != ZMount::Apart && self.beam().1 == Pose::OnSide;
        if fixed || self.look == Side::Right { 1.0 } else { -1.0 }
    }

    pub fn check(&self) -> Result<(), String> {
        self.table.check()?;
        self.cutting.check()?;
        self.z.check().map_err(|e| format!("Z 軸：{e}"))?;
        if self.z.load.mounting != Mounting::Vertical {
            return Err("Z 軸是上下移動，安裝方向必須是垂直 (z.load.mounting must be vertical)".into());
        }
        if self.split() {
            let (name, field, pose) = if self.mount == ZMount::XzApart { ("Y", "y", self.table.y_pose) } else { ("X", "x", self.table.x_pose) };
            if self.table.kind != TableKind::Cross || pose != Pose::Flat {
                return Err(format!("{name} 軸獨立時，下面只有一支橫著的 {name} 軸 (an independent {name} needs table.kind = cross and table.{field}_pose = flat)"));
            }
            if self.mount == ZMount::YzApart && self.table.y_pose != Pose::Flat {
                return Err("X 軸獨立時，Y 軸在 X 後面，只能橫著 (an independent X needs table.y_pose = flat)".into());
            }
        }
        within("立柱加高", "stand.raise", self.stand.raise, &limits::RAISE)?;
        within("負載重心高度", "load_height", self.load_height, &limits::LOAD_HEIGHT)?;
        if self.plate != 0.0 {
            within("連接板厚度", "plate", self.plate, &limits::PLATE)?;
        }
        if self.room != 0.0 {
            within("Z 滑台下方淨空", "room", self.room, &limits::ROOM)?;
        }
        within("機架寬度格數", "stand.wide", self.stand.wide, &limits::HIGH)?;
        within("機架高度格數", "stand.high", self.stand.high, &limits::STAND)
    }
}

impl XyzExample {
    pub fn spec(self) -> XyzSpec {
        let mut s = XyzSpec::default();
        match self {
            XyzExample::CrossOnY => {}
            XyzExample::GantryBelt => {
                s.table = TableExample::HFlat.spec();
                (s.table.y_pose, s.table.y.load.mass) = (Pose::OnSide, 0.0);
                set_upright(&mut s.table.y.drive.belt_plane, Pose::OnSide, false);
                s.table.x.motor.model = MotorModel::Mk23h2a8430;
                s.table.y.motor.model = MotorModel::Mk23h2a8430;
            }
            XyzExample::GantryScrew => {
                s.table = TableExample::HLegsOnSide.spec();
                s.table.y.load.mass = 0.0;
                s.z = XyzSpec::upright_axis(150.0, 3.0);
            }
            XyzExample::BedPortal | XyzExample::BedColumn | XyzExample::BedFloor => {
                s = XyzExample::TableColumn.spec();
                s.mount = ZMount::YzApart;
                (s.table.x.load.mass, s.table.y.load.mass) = (5.0, 0.0);
                if self == XyzExample::BedPortal {
                    s = XyzSpec { stand: Stand { kind: StandKind::Portal, ..s.stand }, z: XyzSpec::upright_axis(150.0, 3.0), ..s };
                    for a in [&mut s.table.x, &mut s.table.y] {
                        (a.guide.rail, a.drive.screw, a.motor.model) = (RailModel::Hgh15ca, ScrewModel::Sfu1605, MotorModel::Mk23h2a8430);
                    }
                }
                s.stand.on_floor = self == XyzExample::BedFloor;
                s.stiffen();
                if self == XyzExample::BedColumn {
                    // on a single column the base alone holds the frame
                    s.table.y.base.high = 2;
                }
            }
            XyzExample::XzPortal => {
                s = XyzExample::BedPortal.spec();
                s.mount = ZMount::XzApart;
                std::mem::swap(&mut s.table.x, &mut s.table.y);
                (s.table.x.travel, s.table.x.base) = (300.0, Base::default());
                (s.table.x_pose, s.table.y_pose, s.stand.raise) = (Pose::OnSide, Pose::Flat, 60.0);
            }
            XyzExample::XzPortalFlat => {
                s = XyzExample::XzPortal.spec();
                for a in [&mut s.table.x, &mut s.table.y] {
                    let load = Load { speed: 100.0, ..a.load.clone() };
                    *a = AxisSpec { travel: a.travel, load, ..TableExample::HFlat.spec().y };
                    a.motor.model = MotorModel::Mk23h2a8430;
                }
                s.table.x_pose = Pose::Flat;
                s.table.y.load.mass = 2.0;
                s.z = XyzSpec::upright_axis(100.0, 1.0);
            }
            XyzExample::TableColumn | XyzExample::TablePortal => {
                (s.mount, s.room) = (ZMount::Apart, 0.0);
                s.table = TableSpec::default();
                if self == XyzExample::TablePortal {
                    for a in [&mut s.table.x, &mut s.table.y] {
                        (a.guide.rail, a.drive.screw, a.motor.model) = (RailModel::Hgh15ca, ScrewModel::Sfu1605, MotorModel::Mk23h2a8430);
                    }
                    s.table.y.load.mass = 5.0;
                    s.stand.kind = StandKind::Portal;
                    s.z = XyzSpec::upright_axis(150.0, 3.0);
                }
            }
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Base {
    pub kind: BaseKind,
    /// Plate: thickness [mm].
    pub thickness: f64,
    /// Plate: width [mm]; 0 = automatic.
    pub width: f64,
    /// Plate: countersunk holes to bolt the axis onto a machine.
    pub mounting_holes: bool,
    /// Locate every profile rail or SBR foot on the base plate.
    pub rail_shoulder: bool,
    pub shoulder_kind: DatumKind,
    pub shoulder_side: DatumSide,
    /// Projection of the rib or pins above the rail seating plane [mm].
    pub shoulder_height: f64,
    /// Width of each integral rail shoulder across the plate [mm].
    pub shoulder_width: f64,
    pub rib: RibSpan,
    /// Width of the full-height locating land when relieved for a low block [mm].
    pub shoulder_land: f64,
    /// Gap under the sliding block beyond the locating land [mm].
    pub shoulder_clearance: f64,
    /// Diameter of the pins locating the rail feet [mm].
    pub pin_diameter: f64,
    /// Length of each locating pin inside the base, excluding bore clearance [mm].
    pub pin_depth: f64,
    /// Pin center from the tail edge of the base [mm], 0 = automatic.
    pub pin_tail: f64,
    /// Pin center from the motor edge of the base [mm], 0 = automatic.
    pub pin_motor: f64,
    /// Extra blind-hole depth beyond the seated pin [mm].
    pub pin_clearance: f64,
    /// Plate: its material.
    pub material: Stock,
    /// Extrusion: type and grid of the profile.
    pub series: Series,
    /// Extrusion: grid cells across the axis (2080 lying flat: 4); 0 = automatic.
    pub wide: u32,
    /// Extrusion: grid cells in height.
    pub high: u32,
    /// Extrusion: one profile, or two side by side; 0 = automatic.
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Guide {
    /// For screw drives, use one guide beside the screw instead of one on each side.
    pub low_load: bool,
    /// In single-guide mode, place the guide and screw on opposite sides of the base center.
    pub split: bool,
    pub kind: GuideKind,
    pub rail: RailModel,
    /// For kind "shaft": "ends" for SCS blocks, "supported" for SBR guides on a plate.
    pub shaft_mount: ShaftMount,
    /// 6, 8, 10, 12, 13, 16, 20, 25 or 30 mm; supported shafts: 16, 20, 25 or 30 mm.
    pub shaft_diameter: f64,
    /// SBR mounting hole centers across the shaft [mm]. 0 uses the catalog.
    pub sbr_hole_spacing: f64,
    /// SBR mounting hole pitch along travel [mm]. 0 uses the catalog.
    pub sbr_hole_pitch: f64,
    /// Overall width of the SBR mounting foot [mm]. 0 uses the catalog.
    pub sbr_width: f64,
    /// Guide center distance [mm]. With one guide, measured from its center to the screw. 0 = automatic.
    pub spacing: f64,
    /// Bearing blocks on every rail or shaft, 1 to 8, evenly spaced. The carriage and the base become longer with their number.
    pub blocks: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Drive {
    pub kind: DriveKind,
    pub screw: ScrewModel,
    pub ends: ScrewEnds,
    pub belt: BeltModel,
    /// Teeth of the pulleys that move the carriage; 0 = automatic.
    pub pulley_teeth: u32,
    pub belt_plane: BeltPlane,
    pub rack: RackModel,
    /// Helical teeth: KHK has them in stock for srfd2 and srfd3 with 15° (SRHFD2, SRHFD3). All others and herringbone teeth are made to order.
    pub rack_teeth: RackTeeth,
    /// Helix angle of helical and herringbone teeth [°], 8 to 30; 0 = 15.
    pub helix: f64,
    /// Teeth of the pinion on the rack: 17 to 30 as far as KHK has them (SS series), 20, 30 or 40 for helical ones in stock (SH series); 0 = automatic.
    pub pinion_teeth: u32,
    /// Pinion with induction hardened teeth.
    pub pinion_hard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Motor {
    #[serde(alias = "frame")]
    pub model: MotorModel,
    /// Servos: with a holding brake, which makes the motor longer.
    pub brake: bool,
    /// Length of the body [mm]; 0 = as in the catalog.
    pub length: f64,
    /// Holding torque of a stepper or rated torque of a servo [N·m]; 0 = as in the catalog.
    pub torque: f64,
    /// The end of the axis where the motor is.
    pub side: Side,
    /// Front or back. Belt: the side from which the motor drives the pulley. Screw: the side for `offset` = `beside`.
    pub face: Face,
    pub coupling: Coupling,
    /// For direct drives with a coupler (screw or separate pulley shaft).
    pub mount: MotorMount,
    /// Dimensions of the one-piece motor mount. Ignored for the separate plate and spacers.
    pub bracket: MotorBracket,
    pub offset: Offset,
    /// Turns of the motor per turn of the screw or pulley; above 1 it is a reduction. Not for a direct drive.
    pub ratio: f64,
    /// Teeth on the motor shaft; 0 = automatic.
    pub motor_teeth: u32,
    /// Teeth on the screw or the pulley shaft; 0 = from the ratio.
    pub driven_teeth: u32,
    /// Module of the gears [mm]; 0 = automatic.
    pub module: f64,
    /// Belt drive with a direct coupling: the pulley on the motor shaft, or on a shaft of its own behind a coupler.
    pub pulley: PulleyDrive,
    /// Only for a horizontal belt: the motor stands above or hangs below. `face` and `offset` have no effect then; an offset motor goes
    /// outwards along the axis.
    pub level: Level,
    /// Shaft coupling of a direct drive.
    pub coupler: Coupler,
}

/// U-shaped motor mount, dimensions in mm. Zero selects the automatic value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct MotorBracket {
    /// Side wall thickness. At least 10 mm for long through bolts, 4 mm with flanges.
    pub wall: f64,
    /// Thickness of the face carrying the motor.
    pub web: f64,
    /// Width of both access windows along the motor shaft.
    pub window_width: f64,
    /// Height of both access windows across the motor shaft.
    pub window_height: f64,
    /// Integral feet at the driven end for short M5 bolts.
    pub flange: bool,
}

impl MotorBracket {
    /// Axial thickness and lateral projection of each integral flange.
    pub fn foot(self) -> [f64; 2] {
        if self.flange { [8.0, 14.0] } else { [0.0; 2] }
    }

    pub fn description(self) -> String {
        use crate::geom::plain;
        let feet = if self.flange { format!("法蘭厚 {} mm", self.foot()[0]) } else { "無法蘭".into() };
        format!("{feet}，側壁 {} mm，馬達端厚 {} mm，雙側窗 {}×{} mm", plain(self.wall, 2), plain(self.web, 2), plain(self.window_width, 2), plain(self.window_height, 2))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Coupler {
    pub kind: CouplerKind,
    /// Outer diameter and length [mm]; 0 = the smallest size that fits both shafts and the torque of the motor.
    pub diameter: f64,
    pub length: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Switch {
    pub enabled: bool,
    pub face: Face,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    pub kind: SwitchKind,
    pub left: Switch,
    pub right: Switch,
    /// How far beyond the end of the travel the switches react [mm].
    pub overtravel: f64,
}

choices! {
    /// Protection of the guides and drive on one or both sides of the carriage.
    CoverKind {
        None = "無護罩",
        UShape = "ㄇ型",
        Roof = "山形",
        Bellows = "風琴罩",
    }
}

choices! {
    /// Installed ends follow the motor when it moves from right to left.
    CoverSides {
        Both = "兩端",
        Tail = "僅尾端",
        Motor = "僅馬達端",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Cover {
    /// Common style, also used by older files without per-end overrides.
    pub kind: CoverKind,
    /// Style at the tail. Null inherits kind, "none" leaves the end uncovered.
    pub kind_tail: Option<CoverKind>,
    /// Style on the motor side. Follows the drive when the motor changes sides.
    pub kind_motor: Option<CoverKind>,
    pub sides: CoverSides,
    /// Shift the fixed ends out on brackets instead of reserving travel for the stacks.
    pub economy: bool,
    /// Outward offset from the tail plate's inside face [mm]. None = automatic, 0 = no bracket.
    pub extension_tail: Option<f64>,
    /// Outward offset at the drive end [mm], independent of the motor's left/right setting.
    pub extension_motor: Option<f64>,
    /// Default compressed length per cover [mm] for files without per-end overrides. Zero = automatic.
    pub closed: f64,
    /// Compressed length at the tail [mm]. Zero = automatic, null inherits closed.
    pub closed_tail: Option<f64>,
    /// Compressed length at the drive [mm]. Zero = automatic, null inherits closed.
    pub closed_motor: Option<f64>,
    /// Overall width across the outermost sheet or fold [mm]. Zero = automatic.
    pub width: f64,
    /// Per-end outer widths [mm]. Null inherits width, zero forces automatic.
    pub width_tail: Option<f64>,
    pub width_motor: Option<f64>,
    /// Overall height from the skirt bottom to the highest point [mm]. Zero = automatic.
    pub height: f64,
    /// Per-end outer heights including the ridge or fold [mm]. Null inherits height, zero forces automatic.
    pub height_tail: Option<f64>,
    pub height_motor: Option<f64>,
    /// Minimum gap from the protected envelope to each inside skirt [mm].
    pub side_clearance: f64,
    /// Per-end gaps on each side [mm]. Null inherits side_clearance, zero adds no gap.
    pub side_clearance_tail: Option<f64>,
    pub side_clearance_motor: Option<f64>,
    /// Minimum gap above the protected envelope, under the innermost layer [mm].
    pub top_clearance: f64,
    /// Per-end upper gaps [mm]. Null inherits top_clearance, zero adds no gap.
    pub top_clearance_tail: Option<f64>,
    pub top_clearance_motor: Option<f64>,
    /// Vertical distance from the top of the base to the bottom edge of the skirt [mm].
    pub bottom_clearance: f64,
    /// Per-end bottom gaps [mm]. Null inherits bottom_clearance, zero is flush with the base top.
    pub bottom_clearance_tail: Option<f64>,
    pub bottom_clearance_motor: Option<f64>,
    /// Default steel section count, 2–12 or 0 for automatic.
    pub sections: u32,
    /// Per-end steel section counts. Null inherits sections, 0 forces automatic.
    pub sections_tail: Option<u32>,
    pub sections_motor: Option<u32>,
    /// Default steel sheet thickness [mm].
    pub thickness: f64,
    /// Per-end sheet thickness [mm]. Null inherits thickness.
    pub thickness_tail: Option<f64>,
    pub thickness_motor: Option<f64>,
    /// Gap between adjacent steel sheets, measured horizontally at the skirts
    /// and allowed vertically at the roof [mm]. Independent of axial overlap.
    pub section_clearance: f64,
    /// Null inherits section_clearance. Zero gives a nominal sliding contact.
    pub section_clearance_tail: Option<f64>,
    pub section_clearance_motor: Option<f64>,
    /// Internal scissor synchronizer for telescoping steel covers.
    pub scissors: bool,
    /// Null inherits scissors. Retained but inactive on an uncovered end or a bellows.
    pub scissors_tail: Option<bool>,
    pub scissors_motor: Option<bool>,
    /// Default minimum overlap of consecutive steel sections [mm].
    pub overlap: f64,
    /// Per-end minimum overlap [mm]. Null inherits overlap.
    pub overlap_tail: Option<f64>,
    pub overlap_motor: Option<f64>,
    /// Default height of the ridge above the sides of a pitched cover [mm].
    pub rise: f64,
    /// Per-end roof heights [mm]. Null inherits rise.
    pub rise_tail: Option<f64>,
    pub rise_motor: Option<f64>,
    /// Default maximum pitch of a fully extended bellows fold [mm].
    pub pitch: f64,
    /// Per-end maximum fold pitches [mm]. Null inherits pitch.
    pub pitch_tail: Option<f64>,
    pub pitch_motor: Option<f64>,
    /// Bellows membrane thickness in the transverse section [mm].
    pub skin: f64,
    /// Null inherits skin. Independent of the axial thickness per packed fold.
    pub skin_tail: Option<f64>,
    pub skin_motor: Option<f64>,
    /// Bellows fold depth from valley to crest [mm], 0 for automatic.
    pub depth: f64,
    /// Null inherits depth. Zero selects automatic depth for just this end.
    pub depth_tail: Option<f64>,
    pub depth_motor: Option<f64>,
    /// Estimated compressed thickness along the axis per bellows fold [mm].
    /// Applies only when the full closed length is automatic.
    pub packed_pitch: f64,
    /// Null inherits packed_pitch. Each end can use a different material.
    pub packed_pitch_tail: Option<f64>,
    pub packed_pitch_motor: Option<f64>,
    /// Default bellows fold count, 2–1000 or 0 for automatic.
    pub folds: u32,
    /// Per-end fold counts. Null inherits folds, 0 forces automatic.
    pub folds_tail: Option<u32>,
    pub folds_motor: Option<u32>,
}

impl Default for Cover {
    fn default() -> Self {
        Self {
            kind: CoverKind::None, kind_tail: None, kind_motor: None, sides: CoverSides::Both,
            economy: false, extension_tail: None, extension_motor: None,
            closed: 0.0, closed_tail: None, closed_motor: None,
            width: 0.0, width_tail: None, width_motor: None,
            height: 0.0, height_tail: None, height_motor: None,
            side_clearance: 1.5, side_clearance_tail: None, side_clearance_motor: None,
            top_clearance: 1.5, top_clearance_tail: None, top_clearance_motor: None,
            bottom_clearance: 1.0, bottom_clearance_tail: None, bottom_clearance_motor: None,
            sections: 0, sections_tail: None, sections_motor: None,
            thickness: 1.0, thickness_tail: None, thickness_motor: None,
            section_clearance: 0.6, section_clearance_tail: None, section_clearance_motor: None,
            scissors: false, scissors_tail: None, scissors_motor: None,
            overlap: 15.0, overlap_tail: None, overlap_motor: None,
            rise: 8.0, rise_tail: None, rise_motor: None,
            pitch: 20.0, pitch_tail: None, pitch_motor: None,
            skin: 0.6, skin_tail: None, skin_motor: None,
            depth: 0.0, depth_tail: None, depth_motor: None,
            packed_pitch: 2.0, packed_pitch_tail: None, packed_pitch_motor: None,
            folds: 0, folds_tail: None, folds_motor: None,
        }
    }
}

impl Cover {
    /// End pairs are ordered [tail, motor]. Retain the selection at an inactive end.
    pub fn kind_at(self, i: usize) -> CoverKind {
        [self.kind_tail, self.kind_motor][i].unwrap_or(self.kind)
    }

    pub fn installed_kind(self, i: usize) -> CoverKind {
        match (i, self.sides) {
            (0, CoverSides::Both | CoverSides::Tail) | (1, CoverSides::Both | CoverSides::Motor) => self.kind_at(i),
            _ => CoverKind::None,
        }
    }

    pub fn enabled(self, i: usize) -> bool {
        self.installed_kind(i) != CoverKind::None
    }

    pub fn active_sides(self) -> Option<CoverSides> {
        match (self.enabled(0), self.enabled(1)) {
            (true, true) => Some(CoverSides::Both),
            (true, false) => Some(CoverSides::Tail),
            (false, true) => Some(CoverSides::Motor),
            (false, false) => None,
        }
    }

    pub fn mixed(self) -> bool {
        self.active_sides() == Some(CoverSides::Both) && self.kind_at(0) != self.kind_at(1)
    }

    pub fn has(self, kind: CoverKind) -> bool {
        kind != CoverKind::None && (0..2).any(|i| self.installed_kind(i) == kind)
    }

    pub fn closed_at(self, i: usize) -> f64 {
        [self.closed_tail, self.closed_motor][i].unwrap_or(self.closed)
    }

    pub fn width_at(self, i: usize) -> f64 {
        [self.width_tail, self.width_motor][i].unwrap_or(self.width)
    }

    pub fn height_at(self, i: usize) -> f64 {
        [self.height_tail, self.height_motor][i].unwrap_or(self.height)
    }

    pub fn side_clearance_at(self, i: usize) -> f64 {
        [self.side_clearance_tail, self.side_clearance_motor][i].unwrap_or(self.side_clearance)
    }

    pub fn top_clearance_at(self, i: usize) -> f64 {
        [self.top_clearance_tail, self.top_clearance_motor][i].unwrap_or(self.top_clearance)
    }

    pub fn bottom_clearance_at(self, i: usize) -> f64 {
        [self.bottom_clearance_tail, self.bottom_clearance_motor][i].unwrap_or(self.bottom_clearance)
    }

    pub(crate) fn bottom_clearance_key(self, i: usize) -> &'static str {
        if [self.bottom_clearance_tail, self.bottom_clearance_motor][i].is_some() {
            ["cover.bottom_clearance_tail", "cover.bottom_clearance_motor"][i]
        } else { "cover.bottom_clearance" }
    }

    pub(crate) fn width_key(self, i: usize) -> &'static str {
        if [self.width_tail, self.width_motor][i].is_some() {
            ["cover.width_tail", "cover.width_motor"][i]
        } else { "cover.width" }
    }

    pub(crate) fn height_key(self, i: usize) -> &'static str {
        if [self.height_tail, self.height_motor][i].is_some() {
            ["cover.height_tail", "cover.height_motor"][i]
        } else { "cover.height" }
    }

    pub fn steel(self, i: usize) -> bool {
        matches!(self.installed_kind(i), CoverKind::UShape | CoverKind::Roof)
    }

    pub fn sections_at(self, i: usize) -> u32 {
        [self.sections_tail, self.sections_motor][i].unwrap_or(self.sections)
    }

    pub fn thickness_at(self, i: usize) -> f64 {
        [self.thickness_tail, self.thickness_motor][i].unwrap_or(self.thickness)
    }

    pub fn section_clearance_at(self, i: usize) -> f64 {
        [self.section_clearance_tail, self.section_clearance_motor][i].unwrap_or(self.section_clearance)
    }

    pub fn scissors_at(self, i: usize) -> bool {
        [self.scissors_tail, self.scissors_motor][i].unwrap_or(self.scissors)
    }

    pub fn overlap_at(self, i: usize) -> f64 {
        [self.overlap_tail, self.overlap_motor][i].unwrap_or(self.overlap)
    }

    pub fn rise_at(self, i: usize) -> f64 {
        [self.rise_tail, self.rise_motor][i].unwrap_or(self.rise)
    }

    pub fn pitch_at(self, i: usize) -> f64 {
        [self.pitch_tail, self.pitch_motor][i].unwrap_or(self.pitch)
    }

    pub fn skin_at(self, i: usize) -> f64 {
        [self.skin_tail, self.skin_motor][i].unwrap_or(self.skin)
    }

    pub fn depth_at(self, i: usize) -> f64 {
        [self.depth_tail, self.depth_motor][i].unwrap_or(self.depth)
    }

    /// Automatic depth uses the same 40% of the maximum pitch as older models.
    pub fn resolved_depth(self, i: usize) -> f64 {
        let depth = self.depth_at(i);
        if depth == 0.0 { (self.pitch_at(i) * 2.0 / 5.0).clamp(4.0, 12.0) } else { depth }
    }

    pub fn packed_pitch_at(self, i: usize) -> f64 {
        [self.packed_pitch_tail, self.packed_pitch_motor][i].unwrap_or(self.packed_pitch)
    }

    pub fn uses_packed_pitch(self, i: usize) -> bool {
        self.installed_kind(i) == CoverKind::Bellows && self.closed_at(i) == 0.0
    }

    pub(crate) fn packed_pitch_key(self, i: usize) -> &'static str {
        match i {
            0 if self.packed_pitch_tail.is_some() => "cover.packed_pitch_tail",
            1 if self.packed_pitch_motor.is_some() => "cover.packed_pitch_motor",
            _ => "cover.packed_pitch",
        }
    }

    pub fn folds_at(self, i: usize) -> u32 {
        [self.folds_tail, self.folds_motor][i].unwrap_or(self.folds)
    }

    pub(crate) fn folds_key(self, i: usize) -> &'static str {
        match i {
            0 if self.folds_tail.is_some() => "cover.folds_tail",
            1 if self.folds_motor.is_some() => "cover.folds_motor",
            _ => "cover.folds",
        }
    }

    pub(crate) fn closed_key(self, i: usize) -> &'static str {
        match i {
            0 if self.closed_tail.is_some() => "cover.closed_tail",
            1 if self.closed_motor.is_some() => "cover.closed_motor",
            _ => "cover.closed",
        }
    }

    pub(crate) fn extension_at(self, i: usize) -> Option<f64> {
        if self.economy { [self.extension_tail, self.extension_motor][i] } else { Some(0.0) }
    }
}

/// Two stops on the inside of each end plate, right and left of the drive. The base becomes longer if the margin has no room for them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Stops {
    pub kind: StopKind,
    pub shape: StopShape,
    /// Diameter or side [mm]; 0 = automatic.
    pub size: f64,
    /// Length along the axis [mm], at most the size; 0 = automatic.
    pub length: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Carriage {
    /// Along the axis [mm]; 0 = automatic.
    pub length: f64,
    /// Across the axis [mm]; 0 = automatic.
    pub width: f64,
    /// [mm]; 0 = automatic.
    pub thickness: f64,
    pub material: Stock,
    /// Locate only the blocks on one reference guide.
    pub block_shoulder: bool,
    pub shoulder_kind: DatumKind,
    pub shoulder_side: DatumSide,
    /// Effective projection below the top of the block, excluding spacers [mm].
    pub shoulder_height: f64,
    /// Width of the integral shoulder under the carriage [mm].
    pub shoulder_width: f64,
    pub rib: RibSpan,
    /// Diameter of the pins locating the reference row of blocks [mm].
    pub pin_diameter: f64,
    /// Length of each locating pin inside the carriage, excluding bore clearance [mm].
    pub pin_depth: f64,
    /// Pin center from each block's tail edge [mm], 0 = automatic.
    pub pin_tail: f64,
    /// Pin center from each block's motor edge [mm], 0 = automatic.
    pub pin_motor: f64,
    /// Extra blind-hole depth beyond the seated pin [mm].
    pub pin_clearance: f64,
    /// Reference row seen from +X towards -X. A single guide is always the reference.
    pub datum_rail: DatumRail,
}

impl Default for Carriage {
    fn default() -> Self {
        Self {
            length: 0.0, width: 0.0, thickness: 0.0, material: Stock::default(),
            block_shoulder: false, shoulder_kind: DatumKind::Rib, shoulder_side: DatumSide::Inward,
            shoulder_height: 2.0, shoulder_width: 3.0, pin_diameter: 4.0, pin_depth: 6.0, datum_rail: DatumRail::Left,
            rib: RibSpan::default(), pin_tail: 0.0, pin_motor: 0.0, pin_clearance: 0.5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Load {
    /// What the carriage carries [kg].
    pub mass: f64,
    /// [mm/s]
    pub speed: f64,
    /// [mm/s²]
    pub acceleration: f64,
    /// Force against the movement, for example from cutting [N].
    pub force: f64,
    pub mounting: Mounting,
    /// Load application points, guide moment rating, cover resistance and optional accuracy budget.
    #[serde(skip_serializing_if = "crate::engineering::Inputs::is_default")]
    pub engineering: crate::engineering::Inputs,
}

impl Default for AxisSpec {
    fn default() -> Self {
        AxisSpec {
            travel_mode: TravelMode::Usable,
            travel: 300.0,
            margin: 10.0,
            base: Base::default(),
            guide: Guide::default(),
            drive: Drive::default(),
            motor: Motor::default(),
            limits: Limits::default(),
            stops: Stops::default(),
            cover: Cover::default(),
            carriage: Carriage::default(),
            machining: crate::machining::Machining::default(),
            load: Load::default(),
            plates: Stock::A6061,
            cutting: Cutting::default(),
        }
    }
}

impl Default for Base {
    fn default() -> Self {
        Base {
            kind: BaseKind::Plate, thickness: 12.0, width: 0.0, mounting_holes: true, rail_shoulder: false, shoulder_height: 2.0,
            shoulder_kind: DatumKind::Rib, shoulder_side: DatumSide::Inward,
            shoulder_width: 3.0, pin_diameter: 4.0, pin_depth: 6.0,
            rib: RibSpan::default(), shoulder_land: 0.3, shoulder_clearance: 0.2,
            pin_tail: 0.0, pin_motor: 0.0, pin_clearance: 0.5,
            material: Stock::A6061, series: Series::S20, wide: 0, high: 1, count: 0,
        }
    }
}

impl Default for Guide {
    fn default() -> Self {
        Guide { low_load: false, split: false, kind: GuideKind::Rail, rail: RailModel::Mgn12h, shaft_mount: ShaftMount::Ends, shaft_diameter: 12.0,
            sbr_hole_spacing: 0.0, sbr_hole_pitch: 0.0, sbr_width: 0.0, spacing: 0.0, blocks: 2 }
    }
}

impl Guide {
    /// A supplier's supported shaft may have a different mounting pattern.
    pub fn sbr_support(&self) -> crate::catalog::Support {
        let mut p = crate::catalog::support(self.shaft_diameter);
        if self.active_mount() == Some(ShaftMount::Supported) {
            if self.sbr_hole_spacing != 0.0 { p.c = self.sbr_hole_spacing; }
            if self.sbr_hole_pitch != 0.0 { p.pitch = self.sbr_hole_pitch; }
            if self.sbr_width != 0.0 { p.b = self.sbr_width; }
        }
        p
    }

    fn check_sbr(&self) -> Result<(), String> {
        if self.active_mount() != Some(ShaftMount::Supported) { return Ok(()); }
        let p = self.sbr_support();
        let margin = p.screw.head[0] + 2.0 * crate::solids::WALL;
        within("SBR 支撐座寬", "guide.sbr_width", p.b, &limits::SBR_WIDTH)?;
        within("SBR 縱向孔距", "guide.sbr_hole_pitch", p.pitch, &limits::SBR_PITCH)?;
        let (lo, hi) = (p.neck[0] + margin, p.b - margin);
        if !(lo..=hi).contains(&p.c) {
            let needed = crate::geom::plain(p.c.max(lo) + margin, 3);
            return Err(format!("SBR 橫向孔距 {} mm 放不下螺絲頭，孔距至少 {} mm，支撐座寬至少 {needed} mm（guide.sbr_hole_spacing、guide.sbr_width）", p.c, crate::geom::plain(lo, 3)));
        }
        Ok(())
    }

    /// Profile rails ignore the saved shaft settings.
    pub fn active_mount(&self) -> Option<ShaftMount> {
        (self.kind == GuideKind::Shaft).then_some(self.shaft_mount)
    }

    pub fn label_zh(&self) -> String {
        match self.active_mount() {
            None => format!("線性滑軌 {}", self.rail.label_zh()),
            Some(ShaftMount::Ends) => format!("光軸 Ø{}（兩端固定）", self.shaft_diameter),
            Some(ShaftMount::Supported) => format!("SBR{} 導軌（全長支撐）", self.shaft_diameter),
        }
    }
}

impl ScrewModel {
    pub fn kind(self) -> ThreadKind {
        crate::catalog::screw(self).kind
    }

    /// The first model of this kind that is about as thick, for changing the kind.
    pub fn like(self, kind: ThreadKind) -> ScrewModel {
        let d = crate::catalog::screw(self).d;
        let all = ScrewModel::ALL.iter().copied().filter(|m| m.kind() == kind);
        all.min_by(|a, b| (crate::catalog::screw(*a).d - d).abs().total_cmp(&(crate::catalog::screw(*b).d - d).abs())).unwrap_or(self)
    }
}

impl Drive {
    /// What the user chooses: the kind of the screw, belt or rack.
    pub fn label_zh(&self) -> &'static str {
        if self.kind == DriveKind::Screw { self.screw.kind().label_zh() } else { self.kind.label_zh() }
    }

    /// The support units at both ends of the screw, if it has them.
    pub fn units(&self) -> Option<(crate::catalog::FixedUnit, crate::catalog::FreeUnit)> {
        if self.kind == DriveKind::Screw && self.ends == ScrewEnds::Units { crate::catalog::units(self.screw) } else { None }
    }
}

impl Default for Drive {
    fn default() -> Self {
        Drive { kind: DriveKind::Screw, screw: ScrewModel::T8x8, ends: ScrewEnds::Plates, belt: BeltModel::Gt2x9, pulley_teeth: 0, belt_plane: BeltPlane::Vertical, rack: RackModel::Srfk1, rack_teeth: RackTeeth::Straight, helix: 0.0, pinion_teeth: 0, pinion_hard: false }
    }
}

impl Default for Motor {
    fn default() -> Self {
        Motor {
            model: MotorModel::Mk17h2a8417,
            brake: false,
            length: 0.0,
            torque: 0.0,
            side: Side::Right,
            face: Face::Back,
            coupling: Coupling::Direct,
            mount: MotorMount::Spacers,
            bracket: MotorBracket::default(),
            offset: Offset::Beside,
            ratio: 1.0,
            motor_teeth: 0,
            driven_teeth: 0,
            module: 0.0,
            pulley: PulleyDrive::MotorShaft,
            level: Level::Above,
            coupler: Coupler::default(),
        }
    }
}

impl Default for Coupler {
    fn default() -> Self {
        Coupler { kind: CouplerKind::Beam, diameter: 0.0, length: 0.0 }
    }
}

impl Default for Switch {
    fn default() -> Self {
        Switch { enabled: true, face: Face::Front }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits { kind: SwitchKind::Microswitch, left: Switch::default(), right: Switch::default(), overtravel: 2.0 }
    }
}

impl Default for Stops {
    fn default() -> Self {
        Stops { kind: StopKind::None, shape: StopShape::Round, size: 0.0, length: 0.0 }
    }
}

impl Stops {
    /// Length along the axis [mm], 0 without stops.
    pub fn long(&self) -> f64 {
        match self.kind {
            StopKind::None => 0.0,
            _ if self.length > 0.0 => self.length,
            _ if self.size > 0.0 => self.size.min(15.0),
            _ => 15.0,
        }
    }
    /// How much of its length a stop may be compressed.
    pub fn most(&self) -> f64 {
        match self.kind {
            StopKind::None => 0.0,
            StopKind::Urethane => 0.25,
            StopKind::Nylon => 0.01,
        }
    }
}

/// From the place where a limit switch reacts to the stops [mm].
const BEFORE_STOP: f64 = 2.0;

impl AxisSpec {
    /// Per-end allowance [mm] for the margin and stops, before reserving cover space.
    pub fn room(&self) -> f64 {
        let l = self.stops.long();
        if l > 0.0 { self.margin.max(self.limits.overtravel + BEFORE_STOP + l) } else { self.margin }
    }
    /// How far the carriage can go beyond its travel until it touches the stops or the end plate [mm].
    pub fn overrun(&self) -> f64 {
        self.room() - self.stops.long()
    }
    /// The same with the stops compressed as far as they may be [mm].
    pub fn crash(&self) -> f64 {
        self.overrun() + self.stops.most() * self.stops.long()
    }

    /// Total gap left for travel between end plates, including both cover stacks.
    pub fn mechanical_for(&self, usable: f64) -> f64 {
        let extra = crate::cover::CoverDims::plan(self, usable).map_or(0.0, |c| c.extra.iter().sum());
        usable + 2.0 * self.room() + extra
    }

    /// The commanded stroke used for motion, limit positions and calculations.
    /// The cover stack depends on this same stroke. Invert its continuous envelope,
    /// then use the actual integer number of sheets or folds for the geometry.
    pub fn usable_travel(&self) -> f64 {
        if self.travel_mode == TravelMode::Usable {
            return self.travel;
        }
        // A fully automatic bracket keeps its stack outside the stroke. Only
        // an active, estimated stack behind a fixed offset needs inversion.
        let c = self.cover;
        if !(0..2).any(|i| c.enabled(i) && c.closed_at(i) == 0.0 && c.extension_at(i).is_some()) {
            return self.travel - self.mechanical_for(0.0);
        }
        let (mut lo, mut hi) = (*limits::TRAVEL.start(), *limits::TRAVEL.end());
        for _ in 0..56 {
            let x = 0.5 * (lo + hi);
            let needed = self.mechanical_for(x);
            if needed == self.travel {
                return x;
            } else if needed < self.travel {
                lo = x;
            } else {
                hi = x;
            }
        }
        0.5 * (lo + hi)
    }
}

impl Default for Load {
    fn default() -> Self {
        Load { mass: 3.0, speed: 50.0, acceleration: 500.0, force: 0.0, mounting: Mounting::Horizontal, engineering: Default::default() }
    }
}

impl Example {
    pub fn spec(self) -> AxisSpec {
        let mut s = AxisSpec::default();
        match self {
            Example::PlateRailScrew => {}
            Example::PlateSingleScrew | Example::PlateSplitScrew => {
                s.guide.low_load = true;
                s.guide.split = self == Example::PlateSplitScrew;
                s.load.mass = 1.0;
            }
            Example::ExtrusionRailBelt => {
                s.travel = 500.0;
                s.base.kind = BaseKind::Extrusion;
                s.drive.kind = DriveKind::Belt;
                (s.load.speed, s.load.acceleration, s.load.mass) = (200.0, 1000.0, 1.0);
            }
            Example::PlateShaftScrew => {
                s.travel = 200.0;
                s.guide.kind = GuideKind::Shaft;
            }
            Example::PlateSbrScrew => {
                (s.guide.kind, s.guide.shaft_mount, s.guide.shaft_diameter) = (GuideKind::Shaft, ShaftMount::Supported, 16.0);
            }
            Example::HeavyBallScrew => {
                s.travel = 400.0;
                s.base.kind = BaseKind::Extrusion;
                (s.base.series, s.base.count, s.base.wide, s.base.high) = (Series::S40, 2, 1, 1);
                s.guide.rail = RailModel::Hgh20ca;
                s.drive.screw = ScrewModel::Sfu1605;
                (s.motor.model, s.motor.coupling, s.motor.ratio) = (MotorModel::Mk23h2a8430, Coupling::Belt, 2.0);
                (s.load.mass, s.load.speed) = (15.0, 30.0);
            }
            Example::ShaftBeltGear => {
                s.base.kind = BaseKind::Extrusion;
                (s.guide.kind, s.guide.shaft_diameter) = (GuideKind::Shaft, 16.0);
                s.drive.kind = DriveKind::Belt;
                (s.motor.coupling, s.motor.ratio, s.motor.face) = (Coupling::Gear, 3.0, Face::Front);
                s.limits.kind = SwitchKind::Inductive;
                (s.limits.left.face, s.limits.right.face) = (Face::Back, Face::Back);
                s.load.speed = 100.0;
            }
        }
        s
    }
}

/// Largest and smallest values that make sense, for the window and for checks.
pub mod limits {
    use std::ops::RangeInclusive;
    pub const TRAVEL: RangeInclusive<f64> = 20.0..=3000.0;
    pub const CUTTING: RangeInclusive<f64> = 0.0..=20000.0;
    pub const CUT_AT: RangeInclusive<f64> = 0.0..=500.0;
    pub const MECHANICAL_TRAVEL: RangeInclusive<f64> = 20.0..=10000.0;
    pub const MARGIN: RangeInclusive<f64> = 5.0..=100.0;
    pub const THICKNESS: RangeInclusive<f64> = 10.0..=50.0;
    pub const SHOULDER_HEIGHT: RangeInclusive<f64> = 0.1..=7.0;
    pub const SHOULDER_WIDTH: RangeInclusive<f64> = 0.5..=50.0;
    pub const PIN_DIAMETER: RangeInclusive<f64> = 1.0..=25.0;
    pub const PIN_DEPTH: RangeInclusive<f64> = 0.5..=50.0;
    pub const RIB_LENGTH: RangeInclusive<f64> = 1.0..=20000.0;
    pub const RIB_OFFSET: RangeInclusive<f64> = -10000.0..=10000.0;
    pub const RIB_END: RangeInclusive<f64> = 0.0..=20000.0;
    pub const PIN_OFFSET: RangeInclusive<f64> = 0.1..=10000.0;
    pub const PIN_CLEARANCE: RangeInclusive<f64> = 0.0..=20.0;
    pub const SHOULDER_LAND: RangeInclusive<f64> = 0.05..=0.5;
    pub const SHOULDER_CLEARANCE: RangeInclusive<f64> = 0.0..=10.0;
    pub const WIDTH: RangeInclusive<f64> = 40.0..=600.0;
    pub const CELLS: RangeInclusive<u32> = 1..=4;
    pub const HIGH: RangeInclusive<u32> = 1..=2;
    pub const SPACING: RangeInclusive<f64> = 30.0..=500.0;
    pub const SBR_WIDTH: RangeInclusive<f64> = 30.0..=120.0;
    pub const SBR_PITCH: RangeInclusive<f64> = 20.0..=1000.0;
    pub const SINGLE_SPACING: RangeInclusive<f64> = 15.0..=250.0;
    /// Bearing blocks on every rail or shaft.
    pub const BLOCKS: RangeInclusive<u32> = 1..=8;
    pub const CARRIAGE: RangeInclusive<f64> = 40.0..=1000.0;
    pub const CARRIAGE_THICKNESS: RangeInclusive<f64> = 8.0..=40.0;
    pub const HELIX: RangeInclusive<f64> = 8.0..=30.0;
    pub const RATIO: RangeInclusive<f64> = 0.25..=8.0;
    pub const TEETH: RangeInclusive<u32> = 12..=200;
    pub const MODULE: RangeInclusive<f64> = 0.5..=4.0;
    pub const MOTOR_LENGTH: RangeInclusive<f64> = 20.0..=300.0;
    pub const BRACKET_WALL: RangeInclusive<f64> = 4.0..=30.0;
    pub const BRACKET_WEB: RangeInclusive<f64> = 6.0..=20.0;
    pub const BRACKET_WINDOW: RangeInclusive<f64> = 4.0..=200.0;
    pub const TORQUE: RangeInclusive<f64> = 0.01..=50.0;
    pub const COUPLER_DIAMETER: RangeInclusive<f64> = 10.0..=100.0;
    pub const COUPLER_LENGTH: RangeInclusive<f64> = 15.0..=150.0;
    pub const OVERTRAVEL: RangeInclusive<f64> = 0.0..=50.0;
    pub const STOP_SIZE: RangeInclusive<f64> = 12.0..=60.0;
    pub const STOP_LENGTH: RangeInclusive<f64> = 8.0..=50.0;
    // Two stacks, max usable travel and margins must still fit MECHANICAL_TRAVEL.
    pub const COVER_CLOSED: RangeInclusive<f64> = 1.0..=3400.0;
    pub const COVER_WIDTH: RangeInclusive<f64> = 1.0..=5000.0;
    pub const COVER_HEIGHT: RangeInclusive<f64> = 1.0..=5000.0;
    pub const COVER_CLEARANCE: RangeInclusive<f64> = 0.0..=500.0;
    pub const COVER_EXTENSION: RangeInclusive<f64> = 0.0..=3400.0;
    pub const COVER_SECTIONS: RangeInclusive<u32> = 2..=12;
    pub const COVER_SECTION_CLEARANCE: RangeInclusive<f64> = 0.0..=50.0;
    pub const COVER_THICKNESS: RangeInclusive<f64> = 0.5..=2.0;
    pub const COVER_OVERLAP: RangeInclusive<f64> = 3.0..=50.0;
    pub const COVER_RISE: RangeInclusive<f64> = 2.0..=40.0;
    pub const COVER_PITCH: RangeInclusive<f64> = 8.0..=40.0;
    pub const COVER_SKIN: RangeInclusive<f64> = 0.1..=3.0;
    pub const COVER_DEPTH: RangeInclusive<f64> = 1.0..=50.0;
    // At least two folds make up a 1 mm minimum stack. The upper bound is
    // further limited by the selected maximum open pitch on this end.
    pub const COVER_PACKED_PITCH: RangeInclusive<f64> = 0.5..=40.0;
    pub const COVER_FOLDS: RangeInclusive<u32> = 2..=1000;
    pub const PLATE: RangeInclusive<f64> = 10.0..=30.0;
    pub const LEGS: RangeInclusive<f64> = 100.0..=3000.0;
    pub const LINK_SHAFT: RangeInclusive<f64> = 6.0..=50.0;
    pub const LOAD_HEIGHT: RangeInclusive<f64> = 0.0..=500.0;
    pub const ROOM: RangeInclusive<f64> = 1.0..=2000.0;
    pub const RAISE: RangeInclusive<f64> = 0.0..=1000.0;
    pub const STAND: RangeInclusive<u32> = 2..=4;
}

fn within<T: PartialOrd + std::fmt::Display>(zh: &str, field: &str, v: T, range: &std::ops::RangeInclusive<T>) -> Result<(), String> {
    if range.contains(&v) {
        return Ok(());
    }
    let (a, b) = (range.start(), range.end());
    Err(format!("{zh}必須在 {a} ~ {b} 之間，目前是 {v} ({field} must be between {a} and {b})"))
}

impl Motor {
    /// Whether there is a shaft coupling.
    pub fn coupled(&self, drive: DriveKind) -> bool {
        self.coupling == Coupling::Direct && match drive {
            DriveKind::Screw => true,
            DriveKind::Belt => self.pulley == PulleyDrive::Coupler,
            // the pinion sits on the motor
            DriveKind::Rack => false,
        }
    }
}

impl AxisSpec {
    /// Settings that a rack leaves no choice for: the pinion sits on the motor, whose side the limit switches have to leave free.
    pub fn suit_rack(&mut self) {
        if self.drive.kind == DriveKind::Rack {
            self.motor.coupling = Coupling::Direct;
            let other = if self.motor.face == Face::Front { Face::Back } else { Face::Front };
            (self.limits.left.face, self.limits.right.face) = (other, other);
        }
    }

    /// Makes a plate thick enough for the screws of the rack.
    pub fn support_rack(&mut self) {
        if self.drive.kind == DriveKind::Rack && self.base.kind == BaseKind::Plate {
            self.base.thickness = self.base.thickness.max(crate::catalog::rack_of(&self.drive).least_plate());
        }
    }

    /// Belts and racks retain the usual two guides even when the saved screw mode is single.
    pub fn low_load(&self) -> bool {
        self.guide.low_load && self.drive.kind == DriveKind::Screw
    }

    pub fn split_guide(&self) -> bool {
        self.low_load() && self.guide.split
    }

    pub fn supports_rail_shoulder(&self) -> bool {
        self.base.kind == BaseKind::Plate && self.supports_block_shoulder()
    }

    pub fn supports_block_shoulder(&self) -> bool {
        self.guide.active_mount() != Some(ShaftMount::Ends)
    }

    pub fn block_shoulder_height(&self) -> f64 {
        if self.carriage.block_shoulder && self.supports_block_shoulder() { self.carriage.shoulder_height } else { 0.0 }
    }

    pub fn block_datum_rail(&self) -> DatumRail {
        if !self.low_load() { self.carriage.datum_rail }
        else if self.motor.side == Side::Right { DatumRail::Left } else { DatumRail::Right }
    }

    /// Retain both inputs while an extrusion or an end-supported shaft is selected.
    pub fn rail_shoulder_height(&self) -> f64 {
        if self.base.rail_shoulder && self.supports_rail_shoulder() { self.base.shoulder_height } else { 0.0 }
    }

    pub fn guide_count(&self) -> u32 {
        if self.low_load() { 1 } else { 2 }
    }

    pub fn block_count(&self) -> u32 {
        self.guide_count() * self.guide.blocks
    }

    /// Checks single values. Whether everything fits together is found out when the axis is laid out.
    pub fn check(&self) -> Result<(), String> {
        use limits::*;
        match self.travel_mode {
            TravelMode::Usable => within("可用行程", "travel", self.travel, &TRAVEL)?,
            TravelMode::Mechanical => within("機械行程", "travel", self.travel, &MECHANICAL_TRAVEL)?,
        }
        within("行程餘量", "margin", self.margin, &MARGIN)?;
        self.machining.check(self)?;
        self.guide.check_sbr()?;
        self.cutting.check()?;
        let c = self.cover;
        for i in 0..2 {
            if !c.enabled(i) { continue; }
            if c.closed_at(i) != 0.0 {
                within(["尾端收合長度", "馬達端收合長度"][i], c.closed_key(i), c.closed_at(i), &COVER_CLOSED)?;
            }
            if c.width_at(i) != 0.0 {
                within(["尾端外寬", "馬達端外寬"][i], c.width_key(i), c.width_at(i), &COVER_WIDTH)?;
            }
            if c.height_at(i) != 0.0 {
                within(["尾端外高", "馬達端外高"][i], c.height_key(i), c.height_at(i), &COVER_HEIGHT)?;
            }
            if c.economy && let Some(value) = c.extension_at(i) {
                within(["尾端延伸量", "馬達端延伸量"][i], ["cover.extension_tail", "cover.extension_motor"][i], value, &COVER_EXTENSION)?;
            }
            let key = |overridden: bool, common, tail, motor| if overridden { [tail, motor][i] } else { common };
            let side = key([c.side_clearance_tail, c.side_clearance_motor][i].is_some(), "cover.side_clearance", "cover.side_clearance_tail", "cover.side_clearance_motor");
            let top = key([c.top_clearance_tail, c.top_clearance_motor][i].is_some(), "cover.top_clearance", "cover.top_clearance_tail", "cover.top_clearance_motor");
            within(["尾端側邊間隙", "馬達端側邊間隙"][i], side, c.side_clearance_at(i), &COVER_CLEARANCE)?;
            within(["尾端上方間隙", "馬達端上方間隙"][i], top, c.top_clearance_at(i), &COVER_CLEARANCE)?;
            within(["尾端底部間隙", "馬達端底部間隙"][i], c.bottom_clearance_key(i), c.bottom_clearance_at(i), &COVER_CLEARANCE)?;
            if c.steel(i) {
                if c.sections_at(i) != 0 {
                    let field = key([c.sections_tail, c.sections_motor][i].is_some(), "cover.sections", "cover.sections_tail", "cover.sections_motor");
                    within(["尾端節數", "馬達端節數"][i], field, c.sections_at(i), &COVER_SECTIONS)?;
                }
                let thickness = key([c.thickness_tail, c.thickness_motor][i].is_some(), "cover.thickness", "cover.thickness_tail", "cover.thickness_motor");
                let clearance = key([c.section_clearance_tail, c.section_clearance_motor][i].is_some(), "cover.section_clearance", "cover.section_clearance_tail", "cover.section_clearance_motor");
                within(["尾端節間間隙", "馬達端節間間隙"][i], clearance, c.section_clearance_at(i), &COVER_SECTION_CLEARANCE)?;
                let overlap = key([c.overlap_tail, c.overlap_motor][i].is_some(), "cover.overlap", "cover.overlap_tail", "cover.overlap_motor");
                within(["尾端板厚", "馬達端板厚"][i], thickness, c.thickness_at(i), &COVER_THICKNESS)?;
                within(["尾端搭接長度", "馬達端搭接長度"][i], overlap, c.overlap_at(i), &COVER_OVERLAP)?;
            }
            match c.installed_kind(i) {
                CoverKind::Roof => {
                    let field = key([c.rise_tail, c.rise_motor][i].is_some(), "cover.rise", "cover.rise_tail", "cover.rise_motor");
                    within(["尾端屋脊高度", "馬達端屋脊高度"][i], field, c.rise_at(i), &COVER_RISE)?;
                }
                CoverKind::Bellows => {
                    let field = key([c.pitch_tail, c.pitch_motor][i].is_some(), "cover.pitch", "cover.pitch_tail", "cover.pitch_motor");
                    within(["尾端最大褶距", "馬達端最大褶距"][i], field, c.pitch_at(i), &COVER_PITCH)?;
                    let skin = key([c.skin_tail, c.skin_motor][i].is_some(), "cover.skin", "cover.skin_tail", "cover.skin_motor");
                    within(["尾端膜厚", "馬達端膜厚"][i], skin, c.skin_at(i), &COVER_SKIN)?;
                    if c.depth_at(i) != 0.0 {
                        let field = key([c.depth_tail, c.depth_motor][i].is_some(), "cover.depth", "cover.depth_tail", "cover.depth_motor");
                        within(["尾端褶深", "馬達端褶深"][i], field, c.depth_at(i), &COVER_DEPTH)?;
                    }
                    if c.uses_packed_pitch(i) {
                        let packed = c.packed_pitch_at(i);
                        let label = ["尾端每褶收合厚度", "馬達端每褶收合厚度"][i];
                        let field = c.packed_pitch_key(i);
                        within(label, field, packed, &COVER_PACKED_PITCH)?;
                        if packed >= c.pitch_at(i) {
                            return Err(format!("{label} {packed} mm 必須小於該端最大褶距 {} mm ({field})", c.pitch_at(i)));
                        }
                    }
                    if c.folds_at(i) != 0 {
                        within(["尾端褶數", "馬達端褶數"][i], c.folds_key(i), c.folds_at(i), &COVER_FOLDS)?;
                    }
                }
                _ => {}
            }
        }
        within("底板厚度", "base.thickness", self.base.thickness, &THICKNESS)?;
        if self.base.rail_shoulder && self.supports_rail_shoulder() {
            let b = &self.base;
            within("承靠邊凸高", "base.shoulder_height", b.shoulder_height, &SHOULDER_HEIGHT)?;
            b.shoulder_kind.check_sizes("base", b.shoulder_width, b.rib, [b.pin_diameter, b.pin_depth, b.pin_clearance, b.pin_tail, b.pin_motor], b.thickness)?;
            if b.shoulder_kind == DatumKind::Rib && self.guide.kind == GuideKind::Rail {
                within("凸邊定位面寬", "base.shoulder_land", b.shoulder_land, &SHOULDER_LAND)?;
                within("滑塊下方避讓間隙", "base.shoulder_clearance", b.shoulder_clearance, &SHOULDER_CLEARANCE)?;
            }
        }
        if self.carriage.block_shoulder && self.supports_block_shoulder() {
            let c = &self.carriage;
            within("滑塊有效凸高", "carriage.shoulder_height", c.shoulder_height, &SHOULDER_HEIGHT)?;
            let thickness = if c.thickness == 0.0 { *CARRIAGE_THICKNESS.end() } else { c.thickness };
            c.shoulder_kind.check_sizes("carriage", c.shoulder_width, c.rib, [c.pin_diameter, c.pin_depth, c.pin_clearance, c.pin_tail, c.pin_motor], thickness)?;
            if self.guide.kind == GuideKind::Rail {
                let bevel = 0.025 * crate::catalog::rail(self.guide.rail).w;
                if self.carriage.shoulder_height <= bevel {
                    return Err(format!("滑塊承靠需超過頂部倒角 {bevel} mm，請加大滑塊有效凸高（carriage.shoulder_height）"));
                }
            }
        }
        within("鋁擠型高度格數", "base.high", self.base.high, &HIGH)?;
        within("速度", "load.speed", self.load.speed, &(1.0..=5000.0))?;
        within("加速度", "load.acceleration", self.load.acceleration, &(1.0..=50000.0))?;
        within("負載重量", "load.mass", self.load.mass, &(0.0..=1000.0))?;
        within("外力", "load.force", self.load.force, &(0.0..=50000.0))?;
        self.load.engineering.check(self)?;
        within("極限開關的觸發位置", "limits.overtravel", self.limits.overtravel, &OVERTRAVEL)?;
        within("每軌滑塊數", "guide.blocks", self.guide.blocks, &BLOCKS)?;
        within("鋁擠型支數", "base.count", self.base.count, &(0..=2))?;
        within("減速比", "motor.ratio", self.motor.ratio, &RATIO)?;
        if self.motor.mount == MotorMount::OnePiece && self.motor.coupled(self.drive.kind) {
            let b = self.motor.bracket;
            for (label, field, value, range) in [
                ("側壁厚度", "motor.bracket.wall", b.wall, BRACKET_WALL),
                ("馬達端厚度", "motor.bracket.web", b.web, BRACKET_WEB),
                ("開窗寬度", "motor.bracket.window_width", b.window_width, BRACKET_WINDOW),
                ("開窗高度", "motor.bracket.window_height", b.window_height, BRACKET_WINDOW),
            ] {
                if value != 0.0 {
                    within(label, field, value, &range)?;
                }
            }
            if !b.flange && b.wall != 0.0 && b.wall < 10.0 {
                return Err("無法蘭時，側壁厚度至少要 10 mm 才能容納 M5 貫穿孔。可加厚側壁或選「有法蘭」 (motor.bracket.wall must be at least 10 without flanges)".into());
            }
        }
        // 0 stands for automatic
        for (zh, field, v, range) in [
            ("底板寬度", "base.width", self.base.width, WIDTH),
            if self.low_load() {
                ("軌心至螺桿", "guide.spacing", self.guide.spacing, SINGLE_SPACING)
            } else {
                ("導軌間距", "guide.spacing", self.guide.spacing, SPACING)
            },
            ("滑台長度", "carriage.length", self.carriage.length, CARRIAGE),
            ("擋塊尺寸", "stops.size", self.stops.size, STOP_SIZE),
            ("擋塊長度", "stops.length", self.stops.length, STOP_LENGTH),
            ("滑台寬度", "carriage.width", self.carriage.width, CARRIAGE),
            ("滑台厚度", "carriage.thickness", self.carriage.thickness, CARRIAGE_THICKNESS),
            ("螺旋角", "drive.helix", self.drive.helix, HELIX),
            ("馬達長度", "motor.length", self.motor.length, MOTOR_LENGTH),
            ("馬達扭矩", "motor.torque", self.motor.torque, TORQUE),
            ("齒輪模數", "motor.module", self.motor.module, MODULE),
            ("聯軸器外徑", "motor.coupler.diameter", self.motor.coupler.diameter, COUPLER_DIAMETER),
            ("聯軸器長度", "motor.coupler.length", self.motor.coupler.length, COUPLER_LENGTH),
        ] {
            if v != 0.0 {
                within(zh, field, v, &range)?;
            }
        }
        for (zh, field, v, range) in [
            ("鋁擠型寬度格數", "base.wide", self.base.wide, CELLS),
            ("傳動帶輪齒數", "drive.pulley_teeth", self.drive.pulley_teeth, TEETH),
            ("馬達端齒數", "motor.motor_teeth", self.motor.motor_teeth, TEETH),
            ("從動端齒數", "motor.driven_teeth", self.motor.driven_teeth, TEETH),
        ] {
            if v != 0 {
                within(zh, field, v, &range)?;
            }
        }
        if self.drive.kind == DriveKind::Rack {
            if self.motor.coupling != Coupling::Direct {
                return Err("齒輪齒條的小齒輪直接裝在馬達軸上，請把馬達連接改成直結 (a rack drive needs motor.coupling = direct)".into());
            }
            for (name, l) in [("左", self.limits.left), ("右", self.limits.right)] {
                if l.enabled && l.face == self.motor.face {
                    return Err(format!("齒條和跟著滑台走的馬達佔了{}面，{name}極限開關請裝到另一面 (with a rack, the limit switches must not be on the face of the motor)", self.motor.face.label_zh()));
                }
            }
        }
        let thin = if self.stops.size > 0.0 { self.stops.size } else { 20.0 };
        if self.stops.long() > thin {
            return Err(format!("擋塊長度 {} mm 比直徑／邊長 {thin} mm 還長，受壓會挫曲；請縮短或加粗 (stops.length must not be larger than stops.size)", self.stops.long()));
        }
        if self.travel_mode == TravelMode::Mechanical {
            let min = self.mechanical_for(*TRAVEL.start());
            let max = self.mechanical_for(*TRAVEL.end());
            if self.travel < min - 1e-8 || self.travel > max + 1e-8 {
                let limit = if self.travel < min { format!("至少 {} mm", (min * 100.0 - 1e-8).ceil() / 100.0) }
                            else { format!("最多 {} mm", (max * 100.0 + 1e-8).floor() / 100.0) };
                return Err(format!("機械行程 {} mm 無法配合目前的兩端餘量與護罩。為保留 {}～{} mm 可用行程，請將機械行程設為{limit} (travel outside mechanical range)", self.travel, TRAVEL.start(), TRAVEL.end()));
            }
        }
        crate::cover::check_fit(self)?;
        if self.stops.kind == StopKind::None && self.limits.overtravel > self.margin - 3.0 {
            return Err(format!(
                "極限開關在行程外 {} mm 才觸發，但滑台在 {} mm 就撞到端板；請把觸發位置減到 {} mm 以下，或加大行程餘量 (limits.overtravel must be at least 3 mm smaller than margin)",
                self.limits.overtravel,
                self.margin,
                self.margin - 3.0
            ));
        }
        Ok(())
    }
}
