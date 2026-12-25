//! Command line.

use crate::agent;
use crate::export::{What, export};
use crate::gui;
use crate::machine::{Machine, Spec};
use crate::model::TOLERANCE;
use crate::params::{AxisSpec, Example, TableExample, TableSpec, XyzExample, XyzSpec};
use crate::render::View;
use clap::{Parser, Subcommand};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "cnc-gen", version, about = "CNC 產生器：單軸致動器、雙軸平台與三軸平台 (generator for CNC axes, tables and machines with three axes)。不加指令就開啟視窗", args_conflicts_with_subcommands = true)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
    /// 要開啟的參數檔 (JSON)
    spec: Option<String>,
    /// 視窗顯示完成後存成 PNG 並結束
    #[arg(long)]
    screenshot: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// 印出單軸的範例參數 (JSON)
    Example {
        #[arg(value_enum, default_value = "plate_rail_screw")]
        name: Example,
    },
    /// 印出雙軸平台的範例參數 (JSON)
    TableExample {
        #[arg(value_enum, default_value = "cross_flat")]
        name: TableExample,
    },
    /// 印出三軸平台的範例參數 (JSON)
    XyzExample {
        #[arg(value_enum, default_value = "cross_on_y")]
        name: XyzExample,
    },
    /// 計算尺寸、馬達扭矩、干涉與零件表 (JSON)
    Calculate {
        /// 參數檔、JSON 文字，或 - 代表標準輸入
        spec: String,
    },
    /// 輸出 STEP、STL、DXF、零件表、設計計算書與圖片到資料夾
    Export {
        spec: String,
        #[arg(short, long)]
        out: PathBuf,
        /// 只輸出這些，可以重複
        #[arg(long, value_enum)]
        only: Vec<What>,
    },
    /// 畫一張圖片 (PNG)
    Render {
        spec: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, value_enum, default_value = "iso")]
        view: View,
    },
    /// 參數的 JSON Schema
    Schema {
        /// 雙軸平台的參數
        #[arg(long)]
        table: bool,
        /// 三軸平台的參數
        #[arg(long, conflicts_with = "table")]
        xyz: bool,
    },
    /// 給 AI 代理使用的 MCP 伺服器 (stdio)
    Mcp,
}

/// Whether an argument is a command and not the name of a file.
pub fn is_command(arg: &str) -> bool {
    use clap::CommandFactory;
    arg.starts_with('-') || arg == "help" || Args::command().get_subcommands().any(|c| c.get_name() == arg)
}

fn run(a: Args) -> Result<(), String> {
    let print = |v: serde_json::Value| println!("{}", serde_json::to_string_pretty(&v).unwrap());
    let build = |s: &str| Machine::build(&agent::load_spec(s)?, TOLERANCE);
    match a.command {
        None => gui::run(gui::Options { spec: a.spec.as_deref().map(agent::load_spec).transpose()?, screenshot: a.screenshot })?,
        Some(Command::Example { name }) => print(json!(name.spec())),
        Some(Command::TableExample { name }) => print(json!(Spec::Table(Box::new(name.spec())))),
        Some(Command::XyzExample { name }) => print(json!(Spec::from(name.spec()))),
        Some(Command::Calculate { spec }) => print(agent::report(&build(&spec)?)),
        Some(Command::Export { spec, out, only }) => {
            let files = export(&build(&spec)?, &out, if only.is_empty() { &What::ALL } else { &only })?;
            print(json!({ "files": files.iter().map(|f| agent::absolute(f)).collect::<Vec<_>>() }));
        }
        Some(Command::Render { spec, out, view }) => {
            let png = build(&spec)?.picture(view, (1800, 1000), [0.0; 3])?;
            std::fs::write(&out, png).map_err(|e| format!("{}: {e}", out.display()))?;
        }
        Some(Command::Schema { table, xyz }) => print(if xyz { agent::schema_of::<XyzSpec>() } else if table { agent::schema_of::<TableSpec>() } else { agent::schema_of::<AxisSpec>() }),
        Some(Command::Mcp) => agent::run_mcp().map_err(|e| e.to_string())?,
    }
    Ok(())
}

pub fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
