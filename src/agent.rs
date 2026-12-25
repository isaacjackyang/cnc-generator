//! Interfaces for AI agents and scripts: parameter files, a report as JSON, and an MCP server over stdio.

use crate::export::{What, export};
use crate::machine::{Machine, Spec};
use crate::model::{Model, TOLERANCE};
use crate::params::*;
use crate::render::View;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Text of a file or pipe. Windows PowerShell writes redirected output as UTF-16.
fn decode(bytes: &[u8]) -> Result<String, String> {
    let utf16 = |to_u16: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| to_u16([c[0], c[1]])).collect();
        String::from_utf16(&units).map_err(|e| e.to_string())
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|e| e.to_string()),
        _ => String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string()),
    }
}

/// Read a spec from a file path, "-" (stdin) or inline JSON.
pub fn load_spec(arg: &str) -> Result<Spec, String> {
    if arg == "-" {
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut b).map_err(|e| e.to_string())?;
        Spec::parse(&decode(&b)?)
    } else if arg.trim_start().starts_with('{') {
        Spec::parse(arg)
    } else {
        read_spec(Path::new(arg))
    }
}

pub fn read_spec(path: &Path) -> Result<Spec, String> {
    let text = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| decode(&b));
    Spec::parse(&text.map_err(|e| format!("{}: {e}", path.display()))?)
}

pub fn write_spec(s: &Spec, p: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(p, text + "\n").map_err(|e| format!("{}: {e}", p.display()))
}

pub fn schema_of<T: JsonSchema>() -> Value {
    // the defaults of nested objects only repeat what their own definitions say
    let shorten = schemars::transform::RecursiveTransform(|s: &mut schemars::Schema| {
        if s.get("default").is_some_and(|d| d.is_object()) {
            s.remove("default");
        }
    });
    schemars::generate::SchemaSettings::draft2020_12().with_transform(shorten).into_generator().into_root_schema_for::<T>().to_value()
}

fn r(v: f64) -> Value {
    if v.is_finite() { json!((v * 1e4).round() / 1e4 + 0.0) } else { Value::Null }
}

fn list(v: &[f64]) -> Value {
    Value::from(v.iter().map(|x| r(*x)).collect::<Vec<_>>())
}

/// Dimensions, calculation, clashes and parts list.
pub fn report(m: &Machine) -> Value {
    let place = |p: &[f64; 3]| match m {
        Machine::Axis(_) => r(p[0]),
        Machine::Table(_) => list(&p[..2]),
        Machine::Xyz(_) => list(p),
    };
    let clashes: Vec<Value> = m.clashes().iter().map(|c| json!({ "parts": c.parts, "at": list(&[c.at.x, c.at.y, c.at.z]), "carriage_at": place(&c.pos) })).collect();
    let bom: Vec<Value> =
        m.rows().iter().map(|r_| json!({ "kind": r_.source.label_zh(), "name": r_.name, "spec": r_.spec, "material": r_.material.label_zh(), "count": r_.count, "mass_kg": r(r_.mass) })).collect();
    let mut out = match m {
        Machine::Axis(m) => axis_report(m),
        Machine::Table(t) => table_report(t),
        Machine::Xyz(t) => {
            let (d, l) = (&t.dims, &t.loads);
            let mut out = t.table.as_ref().map_or(json!({}), table_report);
            let [x, y, z] = t.bearings();
            out["machine"] = json!({
                "size_mm": list(&d.size),
                "zero_of_room_above_floor_mm": r(d.level),
                "room_below_z_carriage_lowest_and_highest_mm": list(&d.room),
                "lowest_fixed_part_of_z_axis_mm": r(d.base),
                "connecting_plate_mm": r(d.plate),
                "riser_mm": r(d.riser),
                "z_carriage_stands_out_mm": r(d.reach),
                "stand": d.stand.as_ref().map(|k| json!({
                    "profile_mm": list(&k.section),
                    "column_length_mm": r(k.post),
                    "beam_length_mm": r(k.beam),
                    "column_distance_mm": r(k.span),
                    "free_width_mm": r(k.throat),
                    "height_of_beam_above_floor_mm": r(k.height),
                    "frame_of_z": k.frame.as_ref().map(|f| json!({
                        "beam_length_mm": r(f.beam[0]),
                        "upright_length_mm": r(f.upright[0]),
                        "brace_length_mm": f.brace.map(|b| r(b.long())),
                        "lower_edge_above_x_carriage_mm": r(f.under),
                    })),
                    "bending_mm": l.sag.as_ref().map(|s| r(s.total())),
                })),
                "mass_of_z_axis_with_load_kg": r(l.total),
                "blocks_of_x_axis": bearing(x),
                "blocks_of_y_axis": bearing(y),
                "blocks_of_z_axis": bearing(z),
            });
            for (k, name) in [(0, "x_axis"), (1, "y_axis"), (3, "z_axis")] {
                out[name] = t.nth(k).map_or(Value::Null, axis_report);
            }
            out
        }
    };
    let more = json!({
        "checks": m.checks().iter().map(|c| json!({ "name": c.name, "value": c.value, "limit": c.limit, "ok": c.ok })).collect::<Vec<_>>(),
        "mass_kg_without_load": r(m.mass()),
        "warnings": m.warnings(),
        "notes": m.notes(),
        "clashes": clashes,
        "parts": bom,
    });
    if let (Value::Object(out), Value::Object(more)) = (&mut out, more) {
        out.extend(more);
    }
    out
}

fn bearing(b: &crate::tablecalc::Bearing) -> Value {
    json!({ "mass_kg": r(b.mass), "lever_mm": list(&b.lever), "moment_Nm": list(&b.moment), "load_on_one_block_N": r(b.load), "life_km": r(b.life) })
}

fn table_report(t: &crate::table::Table) -> Value {
    let (d, l) = (&t.dims, &t.loads);
    json!({
                "table": {
                    "size_mm": list(&d.size),
                    "face_of_upper_carriage_above_floor_mm": r(d.face),
                    "connecting_plate_mm": r(d.plate),
                    "riser_mm": r(d.riser),
                    "leg_distance_mm": r(d.legs),
                    "link": d.link.as_ref().zip(t.link.as_ref()).map(|(k, c)| if k.kind == Link::Belt {
                        json!({ "kind": k.kind, "belt_teeth": k.belt_teeth, "stock_length": k.stock, "belt_length_mm": r(k.length), "pulley_teeth": k.teeth, "pull_N": r(c.pull), "allowed_pull_N": r(c.pull_allowed), "torque_Nm": r(c.torque), "rpm": r(c.rpm) })
                    } else {
                        json!({ "kind": k.kind, "shaft_diameter_mm": r(k.shaft), "shaft_length_mm": r(k.length), "coupling_mm": list(&k.coupler[..2]), "coupling_torque_Nm": r(k.coupler[2]), "torque_Nm": r(c.torque), "rpm": r(c.rpm), "critical_rpm": r(c.critical_rpm), "lag_mm": r(c.lag) })
                    }),
                    "mass_carried_by_one_x_axis_kg": r(l.carried),
                    "bending_of_y_axis_mm": r(l.bending),
                    "blocks_of_x_axis": bearing(&l.bearings[0]),
                    "blocks_of_y_axis": bearing(&l.bearings[1]),
                },
                "x_axis": axis_report(&t.axes[0]),
                "x2_axis": t.second.as_ref().map(axis_report),
                "y_axis": axis_report(&t.axes[1]),
    })
}

fn axis_report(m: &Model) -> Value {
    let (d, c) = (&m.layout.dims, &m.calc);
    json!({
        "size_mm": {
            "base": list(&[d.base_length, d.base_width, d.base_height]),
            "carriage": list(&d.carriage),
            "top_of_carriage_above_floor": r(d.base_height + d.carriage_z + d.carriage[2]),
            "guide_spacing": r(d.spacing),
            "end_plate_thickness": r(d.end_thickness),
        },
        "drive": {
            "ratio": r(d.ratio),
            "offset_teeth_motor_driven": d.offset_teeth,
            "offset_shaft_distance_mm": r(d.offset_distance),
            "coupler_diameter_length_mm": list(&d.coupler[..2]),
            "coupler_rated_torque_Nm": r(d.coupler[2]),
            "belt_length_mm": r(d.belt_length),
        },
        "calculation": {
            "travel_per_motor_turn_mm": r(c.per_turn),
            "steps_per_mm_at_16_microsteps": r(c.steps_per_mm),
            "motor_rpm": r(c.motor_rpm),
            "critical_screw_rpm": r(c.critical_rpm),
            "moving_mass_kg": r(c.moving_mass),
            "force_N": r(c.force),
            "torque_needed_Nm": r(c.torque),
            "torque_available_Nm": r(c.torque_available),
            "safety_factor": r(c.safety()),
            "motor_can_only_be_estimated": c.estimated,
            "torque_steady_Nm": r(c.torque_steady),
            "torque_rms_Nm": r(c.torque_rms),
            "torque_lasting_of_servo_Nm": r(c.torque_lasting),
            "inertia_ratio_load_to_rotor": r(c.inertia_ratio()),
            "buckling_load_of_screw_N": r(c.buckling),
            "life_of_guides_km": r(c.block_life),
            "life_of_ball_screw_km": r(c.screw_life),
            "pressure_in_trapezoidal_nut_N_mm2": r(c.thread_pressure),
            "shaft_deflection_mm": r(c.deflection),
            "time_for_travel_s": r(c.travel_time),
        },
    })
}

pub fn absolute(p: &Path) -> String {
    let s = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string();
    s.trim_start_matches(r"\\?\").to_string()
}

/// Path given by an agent. It may not know the name of the user: `~` stands for the home folder.
fn agent_path(p: &str) -> PathBuf {
    let rest = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\"));
    match (rest, std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => p.into(),
    }
}

fn base64(data: &[u8]) -> String {
    const CODE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { CODE[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExampleArgs {
    /// Which example; the first one if it is missing.
    example: Option<Example>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SpecArgs<S> {
    spec: S,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TableExampleArgs {
    /// Which example; the first one if it is missing.
    example: Option<TableExample>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct XyzExampleArgs {
    /// Which example; the first one if it is missing.
    example: Option<XyzExample>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderArgs<S> {
    spec: S,
    /// Direction to look from; iso if it is missing.
    view: Option<View>,
    /// Place of the carriage from the left end of the travel [mm]; for a machine with several axes that of the X axis. The middle if it is missing.
    position: Option<f64>,
    /// Not for a single axis: place of the Y carriage from the front end of its travel [mm].
    position_y: Option<f64>,
    /// Only with a Z axis: height of its carriage above the lower end of its travel [mm].
    position_z: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs<S> {
    spec: S,
    /// Folder for the files; `~` stands for the home folder. Files of the same names are replaced.
    folder: String,
    /// What to write; everything if it is missing.
    what: Option<Vec<What>>,
}

const INSTRUCTIONS: &str = "Generator for CNC linear axes, for tables with two of them and for machines with three. Workflow for one axis: 1) axis_example returns a valid spec. Change what the user wants: base.kind plate/extrusion, \
guide.kind rail/shaft, drive.kind screw/belt, drive.ends plates/units (units: bought FK/FF support units for the screw, not for t8 and tr10), drive.belt_plane vertical/horizontal (then motor.level above/below), motor.model (steppers mk…/so…/cs…, servos \
ecma…/sgm7j…, motor.brake for servos), motor.side left/right, motor.coupling direct/belt/gear with motor.ratio, motor.coupler.kind rigid/beam/jaw/disc, \
limits.left/right.face front/back, stops.kind none/urethane/nylon and stops.shape round/square for blocks at both ends of the travel. 0 means automatic for most sizes. 2) axis_calculate checks it: read warnings, notes and clashes and correct the spec. \
3) axis_render shows a picture. 4) axis_export writes STEP, STL, DXF, \
parts list (Excel, CSV), design calculation (Word) and pictures into a folder. Lengths are in mm. Front is -Y, right is +X. \
\
Tables work the same way with table_example, table_calculate, table_render and table_export: kind cross (Y lies across X) or h (two X axes carry \
the ends of Y), x_pose and y_pose flat or on_side (turned by 90° about the direction of travel), \
x2 (h only) lets the second X axis lie differently or have its motor elsewhere, raise base/carriage says how a flat X axis beside one on its side is raised, x and y are complete axis specs. y.load is the load \
of the table; the program adds the mass of the Y axis to x.load itself. \
\
Machines with a Z axis: xyz_example, xyz_calculate, xyz_render, xyz_export. table is the spec of X and Y as above, z that of the upright axis (load.mounting vertical; \
its left end is the lower one). mount says how they are combined: on_y (Z on the carriage of Y, which X carries), apart (Z on a stand of its own above the table), yz_apart (X alone moves the \
workpiece, Y stands on columns behind X and carries Z on a triangular frame to the front), xz_apart (Y alone moves the workpiece, X is fixed on a portal and carries Z). yz_apart needs table.kind cross, table.x_pose flat and table.y_pose flat, xz_apart \
table.kind cross and table.y_pose flat. stand: kind column/portal, series, wide, high, raise for higher columns, and on_floor (only yz_apart: no columns, the base of Y lies on the machine) and brace (only yz_apart: diagonal braces of the frame between Z and the Y carriage). room is the free height below the Z carriage, 0 = automatic.";

type ToolResult = Result<Vec<Value>, String>;

fn text(v: &Value) -> Value {
    json!({ "type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default() })
}

fn tools() -> Value {
    let tool = |name: &str, about: &str, schema: Value, reads: bool| json!({ "name": name, "description": about, "inputSchema": schema, "annotations": { "readOnlyHint": reads, "openWorldHint": false } });
    json!([
        tool("axis_example", "Returns a complete valid spec of a linear axis to start from.", schema_of::<ExampleArgs>(), true),
        tool("axis_calculate", "Builds the axis and returns dimensions, motor torque, warnings, clashes and the parts list.", schema_of::<SpecArgs<AxisSpec>>(), true),
        tool("axis_render", "Returns a picture (PNG) of the axis.", schema_of::<RenderArgs<AxisSpec>>(), true),
        tool("axis_export", "Writes STEP, STL, STEP and DXF of the machined parts, parts list (xlsx, csv), design calculation (docx) and pictures into a folder.", schema_of::<ExportArgs<AxisSpec>>(), false),
        tool("table_example", "Returns a complete valid spec of a table with two axes to start from.", schema_of::<TableExampleArgs>(), true),
        tool("table_calculate", "Builds the table and returns dimensions, loads of both axes, warnings, clashes and the parts list.", schema_of::<SpecArgs<TableSpec>>(), true),
        tool("table_render", "Returns a picture (PNG) of the table.", schema_of::<RenderArgs<TableSpec>>(), true),
        tool("table_export", "Writes the same files as axis_export for a table.", schema_of::<ExportArgs<TableSpec>>(), false),
        tool("xyz_example", "Returns a complete valid spec of a machine with three axes to start from.", schema_of::<XyzExampleArgs>(), true),
        tool("xyz_calculate", "Builds the machine and returns dimensions, loads of all axes, bending of the stand, warnings, clashes and the parts list.", schema_of::<SpecArgs<XyzSpec>>(), true),
        tool("xyz_render", "Returns a picture (PNG) of the machine.", schema_of::<RenderArgs<XyzSpec>>(), true),
        tool("xyz_export", "Writes the same files as axis_export for a machine with three axes.", schema_of::<ExportArgs<XyzSpec>>(), false),
    ])
}

/// Runs one of the tools that work on a spec.
fn work<S: DeserializeOwned>(what: &str, a: Value, of: fn(S) -> Spec) -> ToolResult {
    let build = |s: S| Machine::build(&of(s), TOLERANCE);
    match what {
        "calculate" => Ok(vec![text(&report(&build(args::<SpecArgs<S>>(a)?.spec)?))]),
        "render" => {
            let a: RenderArgs<S> = args(a)?;
            let m = build(a.spec)?;
            let half = m.reach();
            let mut pos = [0.0; 3];
            for (k, at) in [a.position, a.position_y, a.position_z].into_iter().enumerate() {
                let Some(at) = at else { continue };
                if !(0.0..=2.0 * half[k]).contains(&at) {
                    return Err(format!("{} must be between 0 and {} mm", ["position", "position_y", "position_z"][k], 2.0 * half[k]));
                }
                pos[k] = at - half[k];
            }
            let png = m.picture(a.view.unwrap_or(View::Iso), (1400, 800), pos)?;
            Ok(vec![json!({ "type": "image", "data": base64(&png), "mimeType": "image/png" })])
        }
        _ => {
            let a: ExportArgs<S> = args(a)?;
            let m = build(a.spec)?;
            let files = export(&m, &agent_path(&a.folder), &a.what.unwrap_or(What::ALL.into()))?;
            Ok(vec![text(&json!({ "files": files.iter().map(|f| absolute(f)).collect::<Vec<_>>(), "report": report(&m) }))])
        }
    }
}

fn args<T: DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(if v.is_null() { json!({}) } else { v }).map_err(|e| format!("arguments: {e}"))
}

/// `None`: there is no such tool.
fn run_tool(name: &str, a: Value) -> Option<ToolResult> {
    let (kind, what) = name.split_once('_')?;
    if !["axis", "table", "xyz"].contains(&kind) || !["example", "calculate", "render", "export"].contains(&what) {
        return None;
    }
    Some(match (kind, what) {
        ("axis", "example") => args::<ExampleArgs>(a).map(|a| vec![text(&json!(a.example.unwrap_or(Example::ALL[0]).spec()))]),
        ("xyz", "example") => args::<XyzExampleArgs>(a).map(|a| vec![text(&json!(a.example.unwrap_or(XyzExample::ALL[0]).spec()))]),
        (_, "example") => args::<TableExampleArgs>(a).map(|a| vec![text(&json!(a.example.unwrap_or(TableExample::ALL[0]).spec()))]),
        ("axis", _) => work(what, a, Spec::Axis),
        ("xyz", _) => work(what, a, |s| Spec::Xyz(Box::new(s))),
        _ => work(what, a, |s| Spec::Table(Box::new(s))),
    })
}

const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn call_tool(params: &Value) -> Result<Value, (i64, String)> {
    let name = params["name"].as_str().ok_or((-32602, "missing tool name".to_string()))?;
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    // a defect must not end the server
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_tool(name, args))).unwrap_or_else(|_| Some(Err("internal error".into())));
    match result {
        None => Err((-32602, format!("unknown tool: {name}"))),
        Some(Ok(content)) => Ok(json!({ "content": content })),
        Some(Err(e)) => Ok(json!({ "content": [{ "type": "text", "text": e }], "isError": true })),
    }
}

fn handle(msg: &Value) -> Option<Value> {
    // notifications get no answer
    let id = msg.get("id")?.clone();
    let result = match msg["method"].as_str().unwrap_or("") {
        "initialize" => {
            let asked = msg["params"]["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOLS.iter().find(|p| **p == asked).unwrap_or(&PROTOCOLS[0]);
            let server = json!({ "name": "cnc-gen", "version": env!("CARGO_PKG_VERSION") });
            Ok(json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": server, "instructions": INSTRUCTIONS }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => call_tool(&msg["params"]),
        m => Err((-32601, format!("method not found: {m}"))),
    };
    Some(match result {
        Ok(v) => json!({ "jsonrpc": "2.0", "id": id, "result": v }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    })
}

pub fn run_mcp() -> std::io::Result<()> {
    serve(std::io::stdin().lock(), std::io::stdout().lock())
}

fn serve(mut input: impl BufRead, mut out: impl Write) -> std::io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let answer = match serde_json::from_slice::<Value>(&line) {
            Ok(Value::Object(msg)) => handle(&Value::Object(msg)),
            Ok(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32600, "message": "invalid request" } })),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(a) = answer {
            writeln!(out, "{a}")?;
            out.flush()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: Value) -> Value {
        handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } })).unwrap()["result"].clone()
    }

    #[test]
    fn an_agent_can_design_an_axis() {
        let spec = call("axis_example", json!({ "example": "extrusion_rail_belt" }));
        let mut spec: Value = serde_json::from_str(spec["content"][0]["text"].as_str().unwrap()).unwrap();
        (spec["motor"]["pulley"], spec["motor"]["coupler"]["kind"]) = (json!("coupler"), json!("jaw"));
        let report = call("axis_calculate", json!({ "spec": spec }));
        let report: Value = serde_json::from_str(report["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["clashes"], json!([]));
        assert!(report["parts"].as_array().unwrap().iter().any(|p| p["name"] == "聯軸器（梅花）"));
        let picture = call("axis_render", json!({ "spec": spec, "view": "top" }));
        assert!(picture["content"][0]["data"].as_str().unwrap().starts_with("iVBOR"));
        spec["travle"] = json!(3);
        assert_eq!(call("axis_calculate", json!({ "spec": spec }))["isError"], true);
    }

    #[test]
    fn an_agent_can_design_a_table() {
        let spec = call("table_example", json!({ "example": "h_flat" }));
        let mut spec: Value = serde_json::from_str(spec["content"][0]["text"].as_str().unwrap()).unwrap();
        spec["x_pose"] = json!("on_side");
        let report = call("table_calculate", json!({ "spec": spec }));
        let report: Value = serde_json::from_str(report["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["clashes"], json!([]));
        assert!(report["table"]["leg_distance_mm"].as_f64().unwrap() > 100.0);
        assert!(report["parts"].as_array().unwrap().iter().any(|p| p["name"] == "腳座底板"));
        let render = |y: f64| call("table_render", json!({ "spec": spec, "position": 0, "position_y": y }));
        assert!(render(10.0)["content"][0]["data"].as_str().unwrap().starts_with("iVBOR"));
        assert_eq!(render(5000.0)["isError"], true);
    }

    #[test]
    fn an_agent_can_design_a_machine_with_three_axes() {
        let spec = call("xyz_example", json!({ "example": "xz_portal" }));
        let mut spec: Value = serde_json::from_str(spec["content"][0]["text"].as_str().unwrap()).unwrap();
        spec["stand"]["raise"] = json!(100);
        let report = call("xyz_calculate", json!({ "spec": spec }));
        let report: Value = serde_json::from_str(report["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["clashes"], json!([]));
        assert!(report["machine"]["stand"]["column_length_mm"].as_f64().unwrap() > 200.0);
        assert!(["x_axis", "y_axis", "z_axis"].iter().all(|a| report[a]["drive"].is_object()));
        let render = |z: f64| call("xyz_render", json!({ "spec": spec, "position_z": z }));
        assert!(render(10.0)["content"][0]["data"].as_str().unwrap().starts_with("iVBOR"));
        assert_eq!(render(5000.0)["isError"], true);
        spec["table"]["y_pose"] = json!("on_side");
        assert_eq!(call("xyz_calculate", json!({ "spec": spec }))["isError"], true);
    }

    #[test]
    fn a_machine_with_three_axes_can_be_exported() {
        let folder = std::env::temp_dir().join(format!("cnc-gen-test-xyz-{}", std::process::id()));
        for e in [XyzExample::XzPortal, XyzExample::TableColumn] {
            let spec = Spec::from(e.spec());
            let m = Machine::build(&spec, 0.1).unwrap();
            let files = export(&m, &folder, &What::ALL).unwrap();
            let of = |ext: &str| files.iter().filter(|f| f.extension().is_some_and(|e| e == ext)).count();
            let made = m.parts().iter().filter(|p| p.source == crate::asm::Source::Made).count();
            assert_eq!((of("step"), of("stl"), of("csv"), of("xlsx"), of("docx")), (made + 1, 1, 1, 1, 1));
            let step = std::fs::read_to_string(folder.join("xyz_machine.step")).unwrap();
            assert_eq!(step.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE").count(), m.items().len());
            assert_eq!(read_spec(&folder.join("xyz_machine.json")).unwrap(), spec);
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }

    #[test]
    fn a_table_can_be_exported() {
        let folder = std::env::temp_dir().join(format!("cnc-gen-test-table-{}", std::process::id()));
        let spec = Spec::from(TableExample::HOnSide.spec());
        let m = Machine::build(&spec, 0.1).unwrap();
        let files = export(&m, &folder, &What::ALL).unwrap();
        let of = |ext: &str| files.iter().filter(|f| f.extension().is_some_and(|e| e == ext)).count();
        let made = m.parts().iter().filter(|p| p.source == crate::asm::Source::Made).count();
        assert_eq!((of("step"), of("stl"), of("csv"), of("xlsx"), of("docx")), (made + 1, 1, 1, 1, 1));
        let step = std::fs::read_to_string(folder.join("xy_table.step")).unwrap();
        assert_eq!(step.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE").count(), m.items().len());
        assert_eq!(read_spec(&folder.join("xy_table.json")).unwrap(), spec);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_server_survives_bad_input() {
        let input = b"\n{oops\n[1]\n{\"method\":\"notifications/initialized\"}\n{\"id\":1,\"method\":\"tools/list\"}\n{\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"no\"}}\n{\"id\":3,\"method\":\"x\"}\n";
        let mut out = Vec::new();
        serve(&input[..], &mut out).unwrap();
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[2]["result"]["tools"].as_array().unwrap().len(), 12);
        assert_eq!([&lines[0], &lines[1], &lines[3], &lines[4]].map(|l| l["error"]["code"].as_i64().unwrap()), [-32700, -32600, -32602, -32601]);
    }

    #[test]
    fn files_in_any_encoding() {
        let text = serde_json::to_string(&Example::ShaftBeltGear.spec()).unwrap();
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(text.encode_utf16().flat_map(|u| u.to_le_bytes()));
        for bytes in [text.as_bytes().to_vec(), [b"\xEF\xBB\xBF", text.as_bytes()].concat(), utf16] {
            assert_eq!(Spec::parse(&decode(&bytes).unwrap()).unwrap(), Spec::Axis(Example::ShaftBeltGear.spec()));
        }
        assert_eq!([&b"M"[..], b"Ma", b"Man"].map(base64), ["TQ==", "TWE=", "TWFu"]);
    }

    #[test]
    fn everything_can_be_exported() {
        let folder = std::env::temp_dir().join(format!("cnc-gen-test-{}", std::process::id()));
        let mut spec = Example::HeavyBallScrew.spec();
        spec.travel = 200.0;
        let spec = Spec::Axis(spec);
        let m = Machine::build(&spec, 0.1).unwrap();
        let files = export(&m, &folder, &What::ALL).unwrap();
        let of = |ext: &str| files.iter().filter(|f| f.extension().is_some_and(|e| e == ext)).collect::<Vec<_>>();
        let made = m.parts().iter().filter(|p| p.source == crate::asm::Source::Made).count();
        assert_eq!((of("step").len(), of("png").len(), of("stl").len(), of("csv").len()), (made + 1, 2, 1, 1));
        assert_eq!((of("xlsx").len(), of("docx").len()), (1, 1));
        assert!(of("dxf").len() > 5 && files.iter().all(|f| f.metadata().unwrap().len() > 300));
        // every occurrence is in the assembly
        let step = std::fs::read_to_string(folder.join("linear_axis.step")).unwrap();
        assert_eq!(step.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE").count(), m.items().len());
        assert_eq!(read_spec(&folder.join("linear_axis.json")).unwrap(), spec);
        for f in of("dxf") {
            let text = std::fs::read_to_string(f).unwrap();
            assert!(text.contains("OUTLINE") && text.ends_with("EOF\n") && text.lines().count() % 2 == 0, "{}", f.display());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
