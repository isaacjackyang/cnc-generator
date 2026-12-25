//! Writes the files of a machine: STEP and STL of the whole of it, STEP and DXF of every machined part, parts list,
//! design calculation and pictures.

use crate::asm::{Item, Part, Source};
use crate::dxf;
use crate::geom::plain;
use crate::machine::Machine;
use crate::mesh::write_stl;
use crate::model::Row;
use crate::office::{Cell, Sheet, workbook};
use crate::params::DriveKind;
use crate::render::View;
use crate::step::{Component, write_assembly, write_part};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum What {
    /// The whole machine as a STEP assembly, with every part under its name.
    Step,
    /// The whole machine as one STL file.
    Stl,
    /// Every machined part as a STEP file and, if it is a plate, as a DXF drawing.
    Parts,
    /// Parts list as an Excel workbook, and the same as a CSV file.
    Bom,
    /// Design calculation with formulas, numbers and checks as a Word document.
    Book,
    /// Pictures from two sides.
    Png,
    /// The parameters, which the program can open again.
    Spec,
}

impl What {
    pub const ALL: [What; 7] = [What::Step, What::Stl, What::Parts, What::Bom, What::Book, What::Png, What::Spec];
    pub fn label_zh(self) -> &'static str {
        match self {
            What::Step => "STEP 組合件",
            What::Stl => "STL 網格",
            What::Parts => "加工件 STEP＋DXF",
            What::Bom => "BOM 零件表 Excel＋CSV",
            What::Book => "設計計算書 Word",
            What::Png => "圖片 PNG",
            What::Spec => "參數 JSON",
        }
    }
}

fn save(path: &Path, write: impl FnOnce(&mut dyn Write) -> std::io::Result<()>) -> Result<PathBuf, String> {
    let go = || {
        let mut out = BufWriter::new(std::fs::File::create(path)?);
        write(&mut out)?;
        out.flush()
    };
    go().map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_path_buf())
}

/// Name that every file system accepts.
fn file_name(s: &str) -> String {
    let clean: String = s.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    clean.trim_matches([' ', '.']).to_string()
}

/// Assembly with the carriages in the middle.
pub fn step(m: &Machine, out: &mut dyn Write) -> std::io::Result<()> {
    let (parts, items) = (m.parts(), m.items());
    let names: Vec<String> = parts.iter().map(|p| if p.spec.is_empty() { p.name.clone() } else { format!("{} {}", p.name, p.spec) }).collect();
    let components: Vec<Component> = parts
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let places = items.iter().filter(|i| i.part == k).map(|i| (names[k].as_str(), i.placed([0.0; 3]))).collect();
            Component { name: &names[k], solid: &p.solid, places }
        })
        .collect();
    write_assembly(out, &components, m.stem())
}

const HEAD: [(&str, f64); 10] =
    [("項次", 6.0), ("類別", 10.0), ("名稱", 22.0), ("規格／型號", 38.0), ("材料", 9.0), ("數量", 7.0), ("單重 (kg)", 10.0), ("總重 (kg)", 10.0), ("圖檔", 26.0), ("備註", 34.0)];

/// Name of the file and a remark for a line of the parts list.
fn remarks(m: &Machine, r: &Row) -> (String, String) {
    // the axis from which the part comes
    let axes = m.axes();
    let m = axes.iter().find(|m| m.layout.parts.iter().any(|p| p.name == r.name && p.spec == r.spec)).unwrap_or(&axes[0]);
    let k = &m.layout.motor;
    let note = if r.name.ends_with("馬達") {
        let torque = if k.stepper() { format!("保持扭矩 {} N·m", plain(k.torque, 2)) } else { format!("{:.0} W，額定 {} N·m", k.power, plain(k.torque, 2)) };
        format!("{}，{}，{torque}", k.series.label_zh(), k.frame)
    } else if r.name.starts_with("滾珠螺") {
        // the shaft and the nut
        let k = crate::catalog::screw(m.spec.drive.screw);
        format!("TBI Motion {}，Ca = {:.1} kN", k.code, 1e-3 * k.rating)
    } else if r.name == "梯形螺帽" {
        let k = crate::catalog::screw(m.spec.drive.screw);
        if k.bronze { format!("尺寸同 Automotion {}", k.code) } else { k.code.to_string() }
    } else {
        String::new()
    };
    (r.file.clone(), note)
}

pub fn bom(m: &Machine) -> String {
    let cell = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    // the mark tells Excel that the text is UTF-8
    let mut out = format!("\u{feff}{}\r\n", HEAD.map(|h| h.0).join(","));
    for (i, r) in m.rows().iter().enumerate() {
        let (file, note) = remarks(m, r);
        out += &format!(
            "{},{},{},{},{},{},{:.4},{:.4},{},{}\r\n",
            i + 1,
            r.source.label_zh(),
            cell(&r.name),
            cell(&r.spec),
            r.material.label_zh(),
            r.count,
            r.mass / r.count as f64,
            r.mass,
            cell(&file),
            cell(&note)
        );
    }
    out
}

/// The parts list for Excel, whose masses are formulas.
fn sheet(m: &Machine) -> Sheet {
    let rows = m.rows();
    let mm = |v: f64| plain(v, 1);
    let mut about = Vec::new();
    if let Some(t) = m.xyz() {
        let (s, d) = (&t.spec, &t.dims);
        let stand = d.stand.as_ref().map_or(String::new(), |k| if s.on_floor() { format!("（{}）", s.stand_zh()) } else { format!("（{}，{} {}×{}，立柱 {} mm）", s.stand_zh(), s.stand.series.label_zh(), mm(k.section[0]), mm(k.section[1]), mm(k.post)) });
        about.push(("機台".into(), format!("{}{stand}，外形 {} mm", s.mount.label_zh(), d.size.map(|v| plain(v, 0)).join(" × "))));
    }
    if let Some(t) = m.table().or(m.xyz().and_then(|t| t.table.as_ref())) {
        let (s, d) = (&t.spec, &t.dims);
        let link = if s.linked() { format!("（{}）", s.link.label_zh()) } else { String::new() };
        let raise = if s.mixed() { format!("（後面那支{}，{}）", s.second().1.label_zh(), s.raise.label_zh()) } else { String::new() };
        about.push(("平台".into(), format!("{}{link}，X 軸{}{raise}、Y 軸{}，外形 {} mm", s.kind.label_zh(), s.x_pose.label_zh(), s.y_pose.label_zh(), d.size.map(|v| plain(v, 0)).join(" × "))));
    }
    for (name, a) in m.named() {
        let name = if name.is_empty() { String::new() } else { format!("{name} 軸") };
        let (s, d) = (&a.spec, &a.layout.dims);
        let drive = if s.drive.kind == DriveKind::Screw { s.drive.screw.label_zh() } else { s.drive.belt.label_zh() };
        about.push((format!("{name}機構"), format!("行程 {} mm，底座 {}，{}，{} {drive}", mm(s.travel), crate::book::base_text(s, d), s.guide.kind.label_zh(), s.drive.kind.label_zh())));
        about.push((format!("{name}外形"), format!("底座 {} × {} × {} mm，滑台 {} × {} × {} mm", mm(d.base_length), mm(d.base_width), mm(d.base_height), mm(d.carriage[0]), mm(d.carriage[1]), mm(d.carriage[2]))));
    }
    let mut sheet = Sheet {
        name: "BOM".into(),
        title: format!("{} 零件表 (BOM)", m.title()),
        about,
        head: HEAD.map(|(t, w)| (t.to_string(), w)).into(),
        rows: Vec::new(),
        sums: Vec::new(),
    };
    let first = sheet.first();
    let text = |t: &str| Cell::Text(t.into());
    let (mut count, mut mass) = (0, 0.0);
    for (i, r) in rows.iter().enumerate() {
        let (file, note) = remarks(m, r);
        // whole grams would not do for small screws
        let one = (r.mass / r.count as f64 * 1e5).round() / 1e5;
        (count, mass) = (count + r.count, mass + one * r.count as f64);
        let line = first + i;
        sheet.rows.push(vec![
            Cell::Count(i + 1),
            text(r.source.label_zh()),
            text(&r.name),
            text(&r.spec),
            text(r.material.label_zh()),
            Cell::Count(r.count),
            Cell::Number(one),
            Cell::Formula(format!("F{line}*G{line}"), one * r.count as f64),
            text(&file),
            text(&note),
        ]);
    }
    let last = first + rows.len() - 1;
    sheet.sums = ["合計", "", "", "", ""].map(text).into();
    // SUBTOTAL leaves out the lines that a filter hides
    sheet.sums.extend([Cell::Formula(format!("SUBTOTAL(9,F{first}:F{last})"), count as f64), text(""), Cell::Formula(format!("SUBTOTAL(9,H{first}:H{last})"), mass), text(""), text("")]);
    sheet
}

/// Names of the files of the machined parts, without their endings.
pub fn made_names(parts: &[Part], items: &[Item]) -> Vec<Option<String>> {
    let base = |p: &Part| file_name(&p.name);
    let made = |p: &&Part| p.source == Source::Made;
    let mut used: Vec<String> = Vec::new();
    let name = |(k, p): (usize, &Part)| {
        let count = items.iter().filter(|i| i.part == k).count();
        let base_name = Some(base(p)).filter(|_| made(&p))?;
        let same = parts.iter().filter(made).filter(|q| base(q) == base_name).count();
        let nth = used.iter().filter(|n| **n == base_name).count() + 1;
        used.push(base_name.clone());
        Some(if same > 1 { format!("{base_name}_{nth}_x{count}") } else { format!("{base_name}_x{count}") })
    };
    parts.iter().enumerate().map(name).collect()
}

/// Writes the wanted files into a folder, which is created if necessary. Returns their paths.
pub fn export(m: &Machine, folder: &Path, what: &[What]) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut files = Vec::new();
    for w in what {
        match w {
            What::Step => files.push(save(&folder.join(format!("{}.step", m.stem())), |out| step(m, out))?),
            What::Stl => {
                let meshes: Vec<_> = m.items().iter().map(|i| (&m.parts()[i.part].mesh, i.placed([0.0; 3]))).collect();
                files.push(save(&folder.join(format!("{}.stl", m.stem())), |out| write_stl(out, &meshes, m.stem()))?);
            }
            What::Bom => {
                files.push(save(&folder.join("零件表.xlsx"), |out| out.write_all(&workbook(&sheet(m))))?);
                files.push(save(&folder.join("零件表.csv"), |out| out.write_all(bom(m).as_bytes()))?);
            }
            What::Book => {
                let text = m.book()?;
                files.push(save(&folder.join("設計計算書.docx"), |out| out.write_all(&text))?);
            }
            What::Png => {
                for (view, name) in [(View::Iso, "圖片_前側.png"), (View::IsoBack, "圖片_後側.png")] {
                    let png = m.picture(view, (1800, 1000), [0.0; 3])?;
                    files.push(save(&folder.join(name), |out| out.write_all(&png))?);
                }
            }
            What::Spec => {
                let path = folder.join(format!("{}.json", m.stem()));
                crate::agent::write_spec(&m.spec(), &path)?;
                files.push(path);
            }
            What::Parts => {
                let dir = folder.join("加工件");
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                for (k, name) in made_names(m.parts(), m.items()).into_iter().enumerate() {
                    let (Some(name), p) = (name, &m.parts()[k]) else { continue };
                    files.push(save(&dir.join(format!("{name}.step")), |out| write_part(out, &p.solid, &p.name))?);
                    if let Some(text) = dxf::drawing(p) {
                        files.push(save(&dir.join(format!("{name}.dxf")), |out| out.write_all(text.as_bytes()))?);
                    }
                }
            }
        }
    }
    Ok(files)
}
