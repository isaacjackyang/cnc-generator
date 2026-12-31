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
    /// 全行程掃描，列出行程座標、碰撞點和選定間隙內的接近事件
    Sweep {
        spec: String,
        #[arg(long, default_value_t = 5.0)]
        step: f64,
        #[arg(long, default_value_t = 0.08)]
        tolerance: f64,
        #[arg(long, default_value_t = 0.0)]
        clearance: f64,
        #[arg(long)]
        usable_only: bool,
    },
    /// 輸出 STEP、STL、DXF、零件表、設計計算書與圖片到資料夾
    Export {
        spec: String,
        #[arg(short, long)]
        out: PathBuf,
        /// 只輸出這些，可以重複
        #[arg(long, value_enum)]
        only: Vec<What>,
        /// 正式出圖，先檢查負載、模型及全行程干涉
        #[arg(long)]
        strict: bool,
    },
    /// 畫一張圖片 (PNG)
    Render {
        spec: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, value_enum, default_value = "iso")]
        view: View,
    },
    /// 比對零件庫報價並估算材料、加工與採購成本 (TWD)
    Cost {
        spec:String,
        #[arg(long)] library:Option<PathBuf>,
        /// 另存附加了本機 BOM 的規格檔，供編輯單價和供應商
        #[arg(long)] template:Option<PathBuf>,
        #[arg(long)] csv:Option<PathBuf>,
    },
    /// 在負載與尺寸限制下選型，輸出方案與完整參數
    Optimize {
        spec:String,
        #[arg(long)] library:Option<PathBuf>,
        #[arg(long,default_value="x",value_parser=["x","y","z"])] axis:String,
        #[arg(long,default_value_t=12)] trials:usize,
        #[arg(long,default_value_t=0.)] budget:f64,
        #[arg(long,default_value_t=0.)] width:f64,
        #[arg(long,default_value_t=0.)] accuracy:f64,
        #[arg(long)] full_scan:bool,
        /// 另存六種目標的代表方案 JSON
        #[arg(short,long)] out:Option<PathBuf>,
    },
    /// 建立 Inventor 轉檔包。Windows 加上 --native 會呼叫已安裝的 Inventor
    Inventor {
        spec:String,
        #[arg(short,long)] out:PathBuf,
        #[arg(long)] native:bool,
        #[arg(long)] strict:bool,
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
        Some(Command::Cost {spec,library,template,csv})=>{
            let mut lib=library.as_deref().map(crate::shop::Library::load).transpose()?.unwrap_or_default();
            let m=build(&spec)?;
            if let Some(p)=template {lib.add_bom(&m);lib.save(&p)?;}
            if let Some(p)=csv {lib.quote(&m,&p)?;}
            print(json!(lib.estimate(&m)));
        }
        Some(Command::Optimize{spec,library,axis,trials,budget,width,accuracy,full_scan,out})=>{
            let lib=library.as_deref().map(crate::shop::Library::load).transpose()?.unwrap_or_default();
            let opts=crate::optimize::Options{max_trials:trials,budget_twd:budget,max_width_mm:width,position_limit_mm:accuracy,full_scan};
            let k=match axis.as_str(){"y"=>1,"z"=>3,_=>0};
            let report=crate::optimize::search(&agent::load_spec(&spec)?,k,&opts,&lib,|_,_|true)?;
            let mut data=json!(report);
            if let Some(folder)=out && !report.winners.is_empty() {
                let files=crate::delivery::batch(&folder,|dir|{
                    report.winners.iter().enumerate().map(|(i,w)|{
                        let path=dir.join(format!("方案{:02}.json",i+1));
                        agent::write_spec(&w.spec,&path)?;
                        Ok(path)
                    }).collect()
                })?;
                data["files"]=json!(files);
            }
            print(data);
        }
        Some(Command::Inventor{spec,out,native,strict})=>{
            let m=build(&spec)?;
            let review=if strict{Some(crate::sweep::scan(&m,Default::default(),|_|true)?)}else{None};
            let files=crate::delivery::publish(&m,&out,&[What::Inventor],review.as_ref())?;
            let script=files.iter().find(|p|p.ends_with("Build.ps1")).ok_or("缺少 Inventor 轉檔腳本")?;
            let assembly=if native{Some(crate::inventor::convert(script)?)}else{None};
            print(json!({"script":script,"assembly":assembly,"files":files}));
        }
        Some(Command::Sweep { spec, step, tolerance, clearance, usable_only }) => {
            let cfg = crate::sweep::Config {step_mm:step, tolerance_mm:tolerance, clearance_mm:clearance, include_overrun:!usable_only};
            let m = build(&spec)?;
            let scan = crate::sweep::scan(&m, cfg, |_| true)?;
            print(json!({"ok": scan.ok(), "clashes":scan.clashes(),"report":scan}));
        }
        Some(Command::Export { spec, out, only, strict }) => {
            let m = build(&spec)?;
            let what = if only.is_empty() { &What::ALL[..] } else { &only[..] };
            let files = if strict {
                let scan = crate::sweep::scan(&m, Default::default(), |_|true)?;
                crate::delivery::publish(&m, &out, what, Some(&scan))?
            } else { export(&m, &out, what)? };
            print(json!({ "review": if strict {"checked"} else {"draft"}, "files": files.iter().map(|f| agent::absolute(f)).collect::<Vec<_>>() }));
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
