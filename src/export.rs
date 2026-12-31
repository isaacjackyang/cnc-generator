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
    /// A3 dimensioned shop drawings (PDF and SVG).
    Drawings,
    /// A4 dimensioned shop drawings (PDF and SVG).
    A4,
    /// Individual STEP solids, poses and Windows Inventor conversion script.
    Inventor,
}

impl What {
    pub const ALL: [What; 8] = [What::Step, What::Stl, What::Parts, What::Bom, What::Book, What::Png, What::Spec, What::Drawings];
    pub fn label_zh(self) -> &'static str {
        match self {
            What::Step => "STEP 組合件",
            What::Stl => "STL 網格",
            What::Parts => "加工件 STEP＋DXF",
            What::Bom => "BOM 零件表 Excel＋CSV",
            What::Book => "設計計算書 Word",
            What::Png => "圖片 PNG",
            What::Spec => "參數 JSON",
            What::Drawings => "工程圖 A3 · PDF＋SVG",
            What::A4 => "工程圖 A4 · PDF＋SVG",
            What::Inventor => "Inventor 轉檔包",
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
    [("項次", 6.0), ("類別", 10.0), ("名稱", 22.0), ("規格／型號（尺寸 mm）", 38.0), ("材料", 9.0), ("數量 (件)", 9.0), ("單重 (kg)", 10.0), ("總重 (kg)", 10.0), ("圖檔", 26.0), ("備註", 34.0)];

/// The same dowel can be bought for several axes with different drilling positions.
fn shoulder_notes(m: &Machine, r: &Row, prefix: &str, name: &str) -> String {
    let mut notes = Vec::new();
    for (axis, model) in m.named() {
        // table::share labels separate plates X1 and X2, or X when both share a plate design.
        if !prefix.is_empty() && prefix != axis && !(prefix == "X1" && axis == "X") { continue; }
        if !model.layout.parts.iter().any(|p| p.name == name && p.spec == r.spec) { continue; }
        let (s, d) = (&model.spec, &model.layout.dims);
        let text = match name {
            "底板" => {
                let Some(rib) = d.rail_rib else { continue };
                let mut text = crate::book::rib_span_text(s.base.rib.mode, rib);
                if let Some(relief) = crate::book::rail_relief_text(s) {
                    text += &format!("，{relief}");
                }
                text
            }
            "滑台板" => {
                let Some(rib) = d.block_rib else { continue };
                crate::book::rib_span_text(s.carriage.rib.mode, rib)
            }
            "導軌定位銷" | "滑塊定位銷" => {
                let blocks = name == "滑塊定位銷";
                let (depth, clearance) = if blocks { (s.carriage.pin_depth, s.carriage.pin_clearance) } else { (s.base.pin_depth, s.base.pin_clearance) };
                let mut details = vec![crate::book::pin_hole_text(depth, clearance)];
                details.extend(crate::book::pin_offsets_text(s, d, blocks));
                details.join("，")
            }
            _ => continue,
        };
        notes.push(if axis.is_empty() || !prefix.is_empty() { text } else { format!("{axis} 軸 {text}") });
    }
    notes.join(" / ")
}

/// Name of the file and a remark for a line of the parts list.
fn remarks(m: &Machine, r: &Row) -> (String, String) {
    let (prefix, name) = r.name.split_once(" 軸 ").unwrap_or(("", &r.name));
    if matches!(name, "底板" | "滑台板" | "導軌定位銷" | "滑塊定位銷") {
        return (r.file.clone(), shoulder_notes(m, r, prefix, name));
    }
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
    } else if matches!(r.name.as_str(), "方形螺桿" | "方形螺帽") {
        crate::catalog::screw(m.spec.drive.screw).code.to_string()
    } else if r.name == "齒條" {
        let k = crate::catalog::rack_of(&m.spec.drive);
        let helix = if k.helix > 0.0 { format!("，{}{} β{}°", k.teeth.label_zh(), if k.teeth == crate::params::RackTeeth::Helical { "（右旋）" } else { "" }, plain(k.helix, 2)) } else { String::new() };
        let last = if k.custom { "，訂製".to_string() } else { format!("，背隙 {} ~ {} mm", k.backlash[0], k.backlash[1]) };
        format!("模數 {}，S45C，20°{helix}{last}", k.module)
    } else if r.name == "小齒輪" {
        if m.spec.drive.pinion_hard { "S45C，齒面淬硬，加止付螺絲或鍵固定在馬達軸".into() } else { "S45C，加止付螺絲或鍵固定在馬達軸".into() }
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
        let stand = d.stand.as_ref().map_or(String::new(), |k| if s.on_floor() { format!("（{}）", s.stand_zh()) } else { format!("（{}，{} {}×{} mm，立柱 {} mm）", s.stand_zh(), s.stand.series.label_zh(), mm(k.section[0]), mm(k.section[1]), mm(k.post)) });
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
        let drive = match s.drive.kind {
            DriveKind::Screw => s.drive.screw.label_zh(),
            DriveKind::Belt => s.drive.belt.label_zh(),
            DriveKind::Rack if s.drive.rack_teeth != crate::params::RackTeeth::Straight => {
                let k = crate::catalog::rack_of(&s.drive);
                &format!("{}{} 模數 {}", if k.custom { "訂製" } else { k.name }, s.drive.rack_teeth.label_zh(), k.module)
            }
            DriveKind::Rack => s.drive.rack.label_zh(),
        };
        let mode = if s.split_guide() { "低負載單軌（分置兩側）" } else if s.low_load() { "低負載單軌（螺桿置中）" } else { "雙軌" };
        about.push((format!("{name}機構"), format!("底座 {}，{mode} {}，{} {drive}", crate::book::base_text(s, d), s.guide.label_zh(), s.drive.label_zh())));
        about.push((
            format!("{name}行程"),
            format!(
                "以{}為準，可用行程 {} mm，機械行程 {} mm，單端預留 {} mm，底座內護罩兩端合計 {} mm",
                s.travel_mode.label_zh(), plain(d.usable_travel, 2), plain(d.mechanical_travel, 2), plain(s.room(), 2), plain(d.cover_extra, 2)
            ),
        ));
        let [base_stock, carriage_stock] = crate::book::plate_sizes(s, d);
        about.push((format!("{name}外形"), format!("底座 {} × {} × {base_stock} mm，滑台 {} × {} × {carriage_stock} mm", mm(d.base_length), mm(d.base_width), mm(d.carriage[0]), mm(d.carriage[1]))));
        for (label, text) in crate::book::shoulder_rows(s, d) {
            about.push((format!("{name}{label}"), text));
        }
        if let Some(cover) = crate::book::cover_summary(s, d) {
            about.push((format!("{name}伸縮護罩"), cover.join("，")));
            if let Some(detail) = crate::book::shared_cover_detail(&s.cover) {
                about.push((format!("{name}護罩規格"), detail));
            }
            for (label, value) in crate::book::cover_mounts(s, d) {
                about.push((format!("{name}{label}"), value));
            }
        }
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
    crate::delivery::publish(m, folder, what, None)
}

pub(crate) fn write_batch(m: &Machine, folder: &Path, what: &[What]) -> Result<Vec<PathBuf>, String> {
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
            What::Drawings | What::A4 => files.extend(crate::drawing::sheets(m, folder, *w == What::Drawings)?),
            What::Inventor => files.extend(crate::inventor::kit(m,folder)?),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::Spec;

    #[test]
    fn rail_shoulder_reports_distinguish_the_guide_seat_from_the_top_of_the_plate() {
        for (input, count, direction, label, height) in [
            (r#"{"base":{"rail_shoulder":true}}"#, 2, "inward", "兩支導軌內側", 2.0),
            (r#"{"base":{"rail_shoulder":true,"shoulder_height":1.25},"guide":{"kind":"shaft","shaft_mount":"supported","shaft_diameter":16,"low_load":true}}"#, 1, "toward_screw", "靠螺桿的一側", 1.25),
        ] {
            let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let edge = &report["guide"]["rail_shoulder"];
            assert_eq!(edge["kind"], "rib");
            assert_eq!(edge["side"], "inward");
            assert_eq!(edge["shoulder_width_mm"], 3.0);
            assert!(edge.get("pin_count").is_none());
            assert!(report["guide"].get("block_shoulder").is_none());
            assert_eq!(edge["count"], count);
            assert_eq!(edge["direction"], direction);
            assert_eq!(edge["height_mm"], height);
            assert_eq!(report["size_mm"]["base"][2], 12.0);
            assert_eq!(report["size_mm"]["base_total_height"], 12.0 + height);
            let (_, text) = sheet(&m).about.into_iter().find(|(key, _)| key == "導軌承靠邊").unwrap();
            assert!(text.contains(label) && text.contains(&format!("凸高 {height} mm")));
            assert!(text.contains(&format!("含承靠邊總厚 {} mm", 12.0 + height)));
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            assert!(doc.contains(&text));
        }
    }

    #[test]
    fn shoulder_reference_rows_round_trip_and_honor_legacy_files() {
        for (legacy, row, contact) in [("front", "left", "right"), ("back", "right", "left")] {
            let input = serde_json::json!({
                "motor": {"side": "left", "face": "back"},
                "carriage": {"block_shoulder": true, "datum_rail": legacy}
            });
            let spec = Spec::parse(&input.to_string()).unwrap();
            let saved = serde_json::to_value(&spec).unwrap();
            assert_eq!(saved["carriage"]["datum_rail"], row);
            assert_eq!(saved["motor"]["face"], "back");
            assert_eq!(Spec::parse(&saved.to_string()).unwrap(), spec);
            let m = Machine::build(&spec, 0.1).unwrap();
            let guide = &crate::agent::report(&m)["guide"]["block_shoulder"];
            assert_eq!(guide["datum_rail"], row);
            assert_eq!(guide["contact_side"], contact);
            assert_eq!(guide["side"], "inward");
        }
    }

    #[test]
    fn block_shoulder_reports_include_the_spacer_but_only_ribs_increase_plate_thickness() {
        for (kind, rail, row) in [("pin", "right", "右側一排"), ("rib", "left", "左側一排")] {
            let input = serde_json::json!({
                "base": {"rail_shoulder": true, "shoulder_kind": "pin", "shoulder_side": "outward"},
                "carriage": {"block_shoulder": true, "shoulder_kind": kind, "shoulder_side": "outward", "datum_rail": rail},
                "guide": {"blocks": 3}
            });
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let axis = m.axis().unwrap();
            let d = &axis.layout.dims;
            let report = crate::agent::report(&m);
            let (base, block, size) = (&report["guide"]["rail_shoulder"], &report["guide"]["block_shoulder"], &report["size_mm"]);
            assert_eq!(base["kind"], "pin");
            assert_eq!(base["side"], "outward");
            assert_eq!(base["pin_count"], 4);
            assert_eq!(base["pin_diameter_mm"], 4.0);
            assert_eq!(base["pin_depth_mm"], 6.0);
            assert_eq!(base["pin_hole_depth_mm"], 6.5);
            assert_eq!(base["pin_length_mm"], 8.0);
            assert_eq!(size["base_total_height"], d.base_height);
            assert_eq!(block["kind"], kind);
            assert_eq!(block["side"], "outward");
            assert_eq!(block["count"], 1);
            assert_eq!(block["datum_rail"], rail);
            assert_eq!(block["contact_side"], rail);
            assert_eq!(block["blocks"], 3);
            assert_eq!(block["height_mm"], 2.0);
            assert!(d.block_datum_drop > 2.0);
            assert_eq!(block["drop_mm"], d.block_datum_drop);
            assert_eq!(block["spacer_height_mm"], d.block_datum_drop - 2.0);
            let about = sheet(&m).about;
            let text = |key: &str| about.iter().find(|(k, _)| k == key).unwrap().1.as_str();
            let lower = text("導軌承靠邊");
            let upper = text("滑塊承靠邊");
            assert!(lower.contains("兩支導軌外側") && lower.contains("共 4 支"));
            assert!(upper.contains(row) && upper.contains("3 個滑塊外側") && upper.contains("有效凸高 2 mm"));
            assert!(upper.contains(&format!("向下總凸高 {} mm", d.block_datum_drop)));
            let doc = format!("{:?}", crate::book::blocks(axis, None));
            assert!(doc.contains(lower) && doc.contains(upper));
            if kind == "pin" {
                assert_eq!(block["pin_count"], 6);
                assert_eq!(block["pin_diameter_mm"], 4.0);
                assert_eq!(block["pin_depth_mm"], 6.0);
                assert_eq!(block["pin_hole_depth_mm"], 6.5);
                assert_eq!(block["pin_length_mm"], d.block_datum_drop + 6.0);
                assert!(upper.contains("共 6 支"));
                assert_eq!(size["carriage_total_thickness"], d.carriage[2]);
            } else {
                assert!(block.get("pin_count").is_none() && upper.contains("一體式凸邊"));
                assert_eq!(block["shoulder_width_mm"], 3.0);
                assert_eq!(size["carriage_total_thickness"], d.carriage[2] + d.block_datum_drop);
            }
        }
    }

    #[test]
    fn shoulder_reports_use_each_plates_own_pin_and_rib_sizes() {
        for kind in ["pin", "rib"] {
            let input = serde_json::json!({
                "base": {"rail_shoulder": true, "shoulder_kind": kind, "shoulder_side": "outward",
                    "pin_diameter": 3.5, "pin_depth": 5.25, "shoulder_width": 2.5},
                "carriage": {"block_shoulder": true, "shoulder_kind": kind, "shoulder_side": "outward",
                    "pin_diameter": 3, "pin_depth": 4.5, "shoulder_width": 2.75}
            });
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let axis = m.axis().unwrap();
            let report = crate::agent::report(&m);
            let doc = format!("{:?}", crate::book::blocks(axis, None));
            let about = sheet(&m).about;
            let csv = bom(&m);
            for (key, edge, pins, diameter, depth, projection, width) in [
                ("rail_shoulder", "導軌承靠邊", "導軌定位銷", 3.5, 5.25, 2.0, 2.5),
                ("block_shoulder", "滑塊承靠邊", "滑塊定位銷", 3.0, 4.5, axis.layout.dims.block_datum_drop, 2.75),
            ] {
                let datum = &report["guide"][key];
                let text = |label: &str| about.iter().find(|(k, _)| k == label).unwrap().1.as_str();
                if kind == "pin" {
                    let hole = depth + 0.5;
                    let length = depth + projection;
                    assert_eq!(datum["pin_diameter_mm"], diameter);
                    assert_eq!(datum["pin_depth_mm"], depth);
                    assert_eq!(datum["pin_hole_depth_mm"], hole);
                    assert_eq!(datum["pin_length_mm"], length);
                    assert!(datum.get("shoulder_width_mm").is_none());
                    assert_eq!(text(pins), format!("Ø{diameter} mm，全長 {length} mm，埋入 {depth} mm，孔底間隙 0.5 mm，銷孔深 {hole} mm"));
                    assert!(doc.contains(text(pins)));
                    let row = csv.lines().find(|line| line.contains(pins)).unwrap();
                    assert!(row.contains(&format!("Ø{diameter}×{length}")) && row.contains(&format!("銷孔深 {hole} mm")), "{row}");
                } else {
                    assert_eq!(datum["shoulder_width_mm"], width);
                    assert!(datum.get("pin_diameter_mm").is_none() && datum.get("pin_depth_mm").is_none());
                    assert!(text(edge).contains(&format!("寬 {width} mm")) && doc.contains(text(edge)));
                    assert!(!about.iter().any(|(name, _)| name == pins));
                }
            }
        }
    }

    #[test]
    fn shoulder_reports_use_resolved_rib_lengths_setbacks_and_relief() {
        let input = serde_json::json!({
            "travel": 120, "guide": {"rail": "mgn9h"}, "motor": {"side": "left"},
            "base": {"rail_shoulder": true, "shoulder_land": 0.25, "shoulder_clearance": 0.3,
                "rib": {"mode": "ends", "tail": 10, "motor": 15}},
            "carriage": {"block_shoulder": true, "length": 105,
                "rib": {"mode": "length", "length": 80, "offset": 3}}
        });
        let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
        let axis = m.axis().unwrap();
        let report = crate::agent::report(&m);
        let rail = &report["guide"]["rail_shoulder"];
        assert_eq!(rail["rib_mode"], "ends");
        assert_eq!(rail["rib_length_mm"], axis.layout.dims.base_length - 25.0);
        assert_eq!(rail["rib_offset_mm"], -2.5);
        assert_eq!(rail["shoulder_land_mm"], 0.25);
        assert_eq!(rail["shoulder_clearance_mm"], 0.3);
        assert_eq!(rail["relief_height_mm"], 1.7);
        let block = &report["guide"]["block_shoulder"];
        assert_eq!(block["rib_mode"], "length");
        assert_eq!(block["rib_length_mm"], 80.0);
        assert_eq!(block["rib_offset_mm"], 3.0);
        assert_eq!(block["rib_tail_mm"], 15.5);
        assert_eq!(block["rib_motor_mm"], 9.5);
        assert!(block.get("shoulder_land_mm").is_none());
        let about = sheet(&m).about;
        let doc = format!("{:?}", crate::book::blocks(axis, None));
        let csv = bom(&m);
        for (label, expected) in [
            ("底板凸邊長度", "中心向尾端偏移 2.5 mm，尾端退縮 10 mm，馬達端退縮 15 mm"),
            ("底板凸邊避讓", "貼軌保留寬 0.25 mm，滑塊底部間隙至少 0.3 mm，避讓面高 1.7 mm"),
            ("滑台凸邊長度", "長 80 mm，中心向馬達端偏移 3 mm，尾端退縮 15.5 mm，馬達端退縮 9.5 mm"),
        ] {
            let (_, text) = about.iter().find(|(k, _)| k == label).unwrap();
            assert!(text.contains(expected) && doc.contains(text) && csv.contains(text), "{label} {text}");
        }
    }

    #[test]
    fn shoulder_reports_give_actual_pin_centers_and_independent_hole_clearances() {
        let input = serde_json::json!({
            "base": {"rail_shoulder": true, "shoulder_kind": "pin", "pin_motor": 25, "pin_clearance": 0.3},
            "carriage": {"block_shoulder": true, "shoulder_kind": "pin", "pin_tail": 6, "pin_clearance": 0.75}
        });
        let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
        let axis = m.axis().unwrap();
        let d = &axis.layout.dims;
        let report = crate::agent::report(&m);
        let about = sheet(&m).about;
        let doc = format!("{:?}", crate::book::blocks(axis, None));
        let csv = bom(&m);
        for (key, name, positions, input, clearance, projection) in [
            ("rail_shoulder", "導軌銷位置", &d.rail_pin_offsets, [0.0, 25.0], 0.3, 2.0),
            ("block_shoulder", "滑塊銷位置", &d.block_pin_offsets, [6.0, 0.0], 0.75, d.block_datum_drop),
        ] {
            let datum = &report["guide"][key];
            assert_eq!(datum["pin_clearance_mm"], clearance);
            assert_eq!(datum["pin_hole_depth_mm"], 6.0 + clearance);
            assert_eq!(datum["pin_length_mm"], 6.0 + projection);
            assert_eq!(datum["pin_tail_input_mm"], input[0]);
            assert_eq!(datum["pin_motor_input_mm"], input[1]);
            let hole = format!("孔底間隙 {clearance} mm，銷孔深 {} mm", 6.0 + clearance);
            assert!(doc.contains(&hole) && csv.contains(&hole));
            let rows: Vec<_> = about.iter().filter(|(label, _)| label == name).collect();
            assert!(!positions.is_empty());
            assert_eq!(rows.len(), positions.len());
            assert_eq!(datum["pin_offsets_mm"].as_array().unwrap().len(), positions.len());
            for (i, pair) in positions.iter().enumerate() {
                let text = &rows[i].1;
                assert!(doc.contains(text) && csv.contains(text), "{text}");
                for (end, label) in ["尾端", "馬達端"].iter().enumerate() {
                    let mode = if input[end] == 0.0 { "自動" } else { "指定" };
                    assert!((datum["pin_offsets_mm"][i][end].as_f64().unwrap() - pair[end]).abs() < 1e-4);
                    assert!(text.contains(&format!("{label} {} mm（{mode}）", plain(pair[end], 4))));
                }
            }
        }
    }

    #[test]
    fn travel_modes_agree_across_reports() {
        for (mode, label, input) in [("usable", "可用行程", 300.0), ("mechanical", "機械行程（絕對）", 520.0)] {
            let spec = serde_json::json!({"travel_mode": mode, "travel": input, "cover": {"kind": "roof"}});
            let m = Machine::build(&Spec::parse(&spec.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let size = &report["size_mm"];
            assert_eq!(report["travel_mode"], mode);
            assert_eq!(size["travel_input"], input);
            assert_eq!(size["travel"], 300.0);
            assert_eq!(size["usable_travel"], 300.0);
            assert_eq!(size["mechanical_travel"], 520.0);
            assert_eq!(size["end_allowance_per_side"], 10.0);
            assert_eq!(size["cover_extra"], 200.0);
            assert_eq!(size["base"][0], 625.0);
            assert_eq!(report["calculation"]["time_for_travel_s"], 6.1);
            let (_, summary) = sheet(&m).about.into_iter().find(|(k, _)| k == "行程").unwrap();
            for field in [label, "可用行程 300 mm", "機械行程 520 mm", "護罩兩端合計 200 mm"] {
                assert!(summary.contains(field), "{summary}");
            }
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            assert!(doc.contains(&format!("{label} {input} mm")));
            for field in ["625 mm − 105 mm", "520 mm − 2 × 10 mm − 200 mm", "300 mm / (50 mm/s) − 50 mm/s / (500 mm/s²)"] {
                assert!(doc.contains(field), "{mode} {field}");
            }
        }
    }

    #[test]
    fn manual_cover_length_is_per_side_in_both_travel_modes() {
        for (mode, input, usable, mechanical, open) in [("usable", 300.0, 300.0, 440.0, 380.0), ("mechanical", 520.0, 380.0, 520.0, 460.0)] {
            let spec = serde_json::json!({"travel_mode": mode, "travel": input, "cover": {
                "kind": "bellows", "closed": 60, "packed_pitch_tail": 0.1, "packed_pitch_motor": 20
            }});
            let m = Machine::build(&Spec::parse(&spec.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let (cover, size) = (&report["cover"], &report["size_mm"]);
            assert_eq!(cover["economy"], false);
            assert_eq!(cover["extension_mm"], 0.0);
            assert_eq!(cover["closed_mode"], "manual");
            for value in [cover, &cover["tail"], &cover["motor"]] {
                assert!(value.get("packed_pitch_mm").unwrap().is_null());
            }
            assert_eq!(cover["closed_input_mm"], 60.0);
            assert_eq!(cover["closed_mm"], 60.0);
            assert_eq!(cover["open_mm"], open);
            assert_eq!(size["cover_extra"], 120.0);
            assert_eq!(size["usable_travel"], usable);
            assert_eq!(size["mechanical_travel"], mechanical);
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let about = sheet(&m).about;
            assert!(!doc.contains("每褶收合厚度") && !about.iter().any(|(_, value)| value.contains("每褶收合厚度")));
            let (_, summary) = about.into_iter().find(|(k, _)| k == "伸縮護罩").unwrap();
            let dimensions = format!("單側收合 60 mm（手動輸入），展開 {open} mm");
            assert!(summary.contains(&dimensions) && doc.contains(&dimensions), "{mode} {dimensions}");
        }
    }

    #[test]
    fn reported_mechanical_travel_round_trips_at_a_section_boundary() {
        // The bellows adds a repeating decimal to the stroke. Rounding the
        // report to 4 decimals would turn 5 automatic roof sections into 6.
        let mut spec = serde_json::json!({"travel": 300, "margin": 10, "cover": {
            "kind_tail": "roof", "kind_motor": "bellows", "overlap_tail": 12,
            "sections_tail": 0, "economy": true, "extension_tail": 30, "extension_motor": 20
        }});
        let report = |input: &serde_json::Value| {
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            crate::agent::report(&m)
        };
        let initial = report(&spec);
        assert_eq!(initial["cover"]["tail"]["count"], 5);
        spec["travel_mode"] = "mechanical".into();
        spec["travel"] = initial["size_mm"]["mechanical_travel"].clone();
        let fixed = report(&spec);
        assert_eq!(initial["cover"], fixed["cover"]);
        assert!((fixed["size_mm"]["usable_travel"].as_f64().unwrap() - 300.0).abs() < 1e-8);
    }

    #[test]
    fn scissor_reports_use_the_resolved_link_length_only_at_enabled_steel_ends() {
        for (input, active) in [
            (r#"{"cover":{"kind":"u_shape","scissors":true,"scissors_tail":null,"scissors_motor":false}}"#, 0),
            (r#"{"cover":{"kind_tail":"bellows","kind_motor":"roof","scissors_motor":true}}"#, 1),
        ] {
            let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
            let axis = m.axis().unwrap();
            let lengths = axis.layout.dims.cover.as_ref().unwrap().scissors_length;
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            let about = sheet(&m).about;
            let doc = format!("{:?}", crate::book::blocks(axis, None));
            for (i, end, label) in [(0, "tail", "尾端剪刀機構"), (1, "motor", "馬達端剪刀機構")] {
                if i == active {
                    assert_eq!(c[end]["scissors"], true);
                    assert!(lengths[i] > 0.0);
                    assert!((c[end]["scissors_link_mm"].as_f64().unwrap() - lengths[i]).abs() < 1e-4);
                    assert_eq!(c["scissors_link_mm"], c[end]["scissors_link_mm"]);
                    let text = format!("單支連桿兩端孔中心距 {} mm", plain(lengths[i], 4));
                    assert!(about.iter().any(|(k, v)| k == label && v == &text));
                    assert!(doc.contains(label) && doc.contains(&text));
                } else {
                    assert_eq!(lengths[i], 0.0);
                    assert!(c[end].get("scissors_link_mm").unwrap().is_null());
                    assert!(!about.iter().any(|(k, _)| k == label) && !doc.contains(label));
                }
            }
            if active == 0 {
                assert_eq!(c["motor"]["scissors"], false);
                assert!(c["scissors"].is_null());
            } else {
                assert!(c["tail"].get("scissors").unwrap().is_null());
                assert_eq!(c["scissors"], true);
            }
        }
    }

    #[test]
    fn section_clearance_splits_identical_steel_covers_without_changing_axial_overlap() {
        for kind in ["u_shape", "roof"] {
            let input = serde_json::json!({"cover": {
                "kind": kind, "sections": 5, "section_clearance": 1.125,
                "section_clearance_tail": 0, "section_clearance_motor": null
            }});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            assert!(c.get("section_clearance_mm").unwrap().is_null());
            assert_eq!(c["tail"]["section_clearance_mm"], 0.0);
            assert_eq!(c["motor"]["section_clearance_mm"], 1.125);
            assert_eq!(c["count_per_side"], 5);
            assert_eq!(c["overlap_mm"], 15.0);
            for field in ["open_mm", "closed_mm"] {
                assert_eq!(c["tail"][field], c["motor"][field]);
            }
            for field in ["width_mm", "height_mm"] {
                assert!(c["motor"][field].as_f64().unwrap() > c["tail"][field].as_f64().unwrap(), "{kind} {field}");
            }
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let about = sheet(&m).about;
            for (key, gap) in [("尾端護罩規格", 0.0), ("馬達端護罩規格", 1.125)] {
                let text = format!("節間間隙 {gap} mm（側邊水平、頂部垂直）");
                assert!(about.iter().any(|(k, v)| k == key && v.contains(&text)), "{kind} {key}");
                assert!(doc.contains(key) && doc.contains(&text), "{kind} {key}");
            }
        }
    }

    #[test]
    fn steel_covers_with_identical_counts_and_lengths_still_report_distinct_settings() {
        // Each setting can require separate rows even at the same count and length.
        for (sections, thickness, overlap, rise) in [
            (0, 1.2, 15.0, 8.0), (5, 1.5, 15.0, 8.0), (5, 1.2, 25.0, 8.0),
            (5, 1.201, 15.001, 8.0), (5, 1.2, 15.0, 8.001),
        ] {
            let input = serde_json::json!({"cover": {
                "kind": "roof", "closed": 120, "sections": 5, "thickness": 1.2, "overlap": 15,
                "sections_tail": sections, "sections_motor": null,
                "thickness_tail": thickness, "thickness_motor": null,
                "overlap_tail": null, "overlap_motor": overlap,
                "rise": 8, "rise_tail": rise, "rise_motor": null
            }});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            assert_eq!(c["count_per_side"], 5);
            assert_eq!(c["tail"]["sections_input"], sections);
            assert_eq!(c["tail"]["sections_mode"], if sections == 0 { "auto" } else { "manual" });
            assert_eq!(c["motor"]["sections_input"], 5);
            assert_eq!(c["motor"]["sections_mode"], "manual");
            assert_eq!(c["tail"]["thickness_mm"], thickness);
            assert_eq!(c["motor"]["thickness_mm"], 1.2);
            assert_eq!(c["tail"]["overlap_mm"], 15.0);
            assert_eq!(c["motor"]["overlap_mm"], overlap);
            assert_eq!(c["tail"]["rise_mm"], rise);
            assert_eq!(c["motor"]["rise_mm"], 8.0);
            for field in ["sections_mode", "sections_input", "thickness_mm", "overlap_mm", "rise_mm"] {
                let tail = &c["tail"][field];
                let expected = if tail == &c["motor"][field] { tail } else { &serde_json::Value::Null };
                assert_eq!(c.get(field).unwrap(), expected, "{field}");
            }
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let about = sheet(&m).about;
            let tail_mode = if sections == 0 { "自動計算" } else { "手動輸入" };
            for (key, value) in [
                ("尾端護罩", format!("山形，5 節（{tail_mode}）")),
                ("馬達端護罩", "山形，5 節（手動輸入）".into()),
                ("尾端護罩規格", format!("板厚 {thickness} mm，搭接 15 mm，屋脊高 {rise} mm")),
                ("馬達端護罩規格", format!("板厚 1.2 mm，搭接 {overlap} mm，屋脊高 8 mm")),
            ] {
                assert!(about.iter().any(|(k, v)| k == key && v.contains(&value)), "{key} {value}");
                assert!(doc.contains(key) && doc.contains(&value), "{key} {value}");
            }
        }
    }

    #[test]
    fn equal_fold_counts_preserve_per_end_mode_and_pitch() {
        for (folds, pitch) in [(0, 20.0), (19, 20.001)] {
            let input = serde_json::json!({"cover": {
                "kind": "bellows", "closed": 60, "folds": 19, "folds_tail": folds, "folds_motor": null,
                "pitch": 20, "pitch_tail": null, "pitch_motor": pitch
            }});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            assert_eq!(c["count_per_side"], 19);
            assert_eq!(c["tail"]["folds_input"], folds);
            assert_eq!(c["tail"]["folds_mode"], if folds == 0 { "auto" } else { "manual" });
            assert_eq!(c["tail"]["pitch_mm"], 20.0);
            assert_eq!(c["motor"]["folds_input"], 19);
            assert_eq!(c["motor"]["folds_mode"], "manual");
            assert_eq!(c["motor"]["pitch_mm"], pitch);
            if folds == 0 {
                assert!(c["folds_input"].is_null() && c["folds_mode"].is_null());
                assert_eq!(c["pitch_mm"], 20.0);
            } else {
                assert_eq!(c["folds_input"], 19);
                assert_eq!(c["folds_mode"], "manual");
                assert!(c["pitch_mm"].is_null());
            }
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let about = sheet(&m).about;
            let mode = if folds == 0 { "自動計算" } else { "手動輸入" };
            for (key, value) in [
                ("尾端護罩", format!("風琴罩，19 褶（{mode}）")),
                ("馬達端護罩", "風琴罩，19 褶（手動輸入）".into()),
                ("尾端護罩規格", "每褶最大展開節距 20 mm".into()),
                ("馬達端護罩規格", format!("每褶最大展開節距 {pitch} mm")),
            ] {
                assert!(about.iter().any(|(k, v)| k == key && v.contains(&value)), "{key} {value}");
                assert!(doc.contains(key) && doc.contains(&value), "{key} {value}");
            }
        }
    }

    #[test]
    fn bellows_skin_and_depth_keep_travel_and_distinguish_equal_depths_with_different_modes() {
        // Change only the mode, only the skin, then only the manual depth.
        for (skin, depth) in [(0.6, 0.0), (0.601, 8.0), (0.6, 8.001)] {
            let input = serde_json::json!({"cover": {
                "kind": "bellows", "skin": 0.6, "skin_tail": skin, "skin_motor": null,
                "depth": 8, "depth_tail": null, "depth_motor": depth
            }});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            let actual = if depth == 0.0 { 8.0 } else { depth };
            assert_eq!(c["tail"]["skin_mm"], skin);
            assert_eq!(c["motor"]["skin_mm"], 0.6);
            assert_eq!(c["tail"]["depth_input_mm"], 8.0);
            assert_eq!(c["tail"]["depth_mode"], "manual");
            assert_eq!(c["tail"]["depth_mm"], 8.0);
            assert_eq!(c["motor"]["depth_input_mm"], depth);
            assert_eq!(c["motor"]["depth_mode"], if depth == 0.0 { "auto" } else { "manual" });
            assert_eq!(c["motor"]["depth_mm"], actual);
            for field in ["skin_mm", "depth_input_mm", "depth_mode", "depth_mm"] {
                let tail = &c["tail"][field];
                let expected = if tail == &c["motor"][field] { tail } else { &serde_json::Value::Null };
                assert_eq!(c.get(field).unwrap(), expected, "{field}");
            }
            assert_eq!(c["packed_pitch_mm"], 2.0);
            assert_eq!(c["closed_mm"], 37.7778);
            assert_eq!(report["size_mm"]["usable_travel"], 300.0);
            assert!((report["size_mm"]["mechanical_travel"].as_f64().unwrap() - (320.0 + 2.0 * 340.0 / 9.0)).abs() < 1e-4);
            let about = sheet(&m).about;
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let mode = if depth == 0.0 { "自動計算" } else { "手動輸入" };
            for (key, dims) in [
                ("尾端護罩規格", format!("膜厚 {skin} mm，褶深 8 mm（手動輸入）")),
                ("馬達端護罩規格", format!("膜厚 0.6 mm，褶深 {actual} mm（{mode}）")),
            ] {
                let detail = format!("每褶最大展開節距 20 mm，每褶收合厚度 2 mm，{dims}");
                assert!(about.iter().any(|(k, v)| k == key && v.contains(&detail)), "{key} {detail}");
                assert!(doc.contains(key) && doc.contains(&detail), "{key} {detail}");
            }
        }
    }

    #[test]
    fn automatic_bellows_depth_clamps_each_pitch_even_with_manual_closed_length() {
        let input = r#"{"cover":{"kind":"bellows","closed":100,"pitch_tail":8,"pitch_motor":40}}"#;
        let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
        let report = crate::agent::report(&m);
        let c = &report["cover"];
        assert_eq!(c["skin_mm"], 0.6);
        assert_eq!(c["depth_input_mm"], 0.0);
        assert_eq!(c["depth_mode"], "auto");
        assert!(c["depth_mm"].is_null());
        assert_eq!(c["tail"]["depth_mm"], 4.0);
        assert_eq!(c["motor"]["depth_mm"], 12.0);
        assert!(c["packed_pitch_mm"].is_null());
        let about = sheet(&m).about;
        let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
        for (key, pitch, depth) in [("尾端護罩規格", 8, 4), ("馬達端護罩規格", 40, 12)] {
            let detail = format!("每褶最大展開節距 {pitch} mm，膜厚 0.6 mm，褶深 {depth} mm（自動計算）");
            assert!(about.iter().any(|(k, v)| k == key && v.contains(&detail)));
            assert!(doc.contains(&detail));
        }
    }

    #[test]
    fn per_end_packed_pitch_preserves_precision_for_manual_and_automatic_folds() {
        for folds in [20, 0] {
            let input = serde_json::json!({"cover": {
                "kind": "bellows", "folds": folds, "pitch": 20,
                "packed_pitch": 1.501, "packed_pitch_tail": null, "packed_pitch_motor": 1.5
            }});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            assert!(c.get("packed_pitch_mm").unwrap().is_null());
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let about = sheet(&m).about;
            for (end, key, packed) in [("tail", "尾端護罩規格", 1.501), ("motor", "馬達端護罩規格", 1.5)] {
                assert_eq!(c[end]["packed_pitch_mm"], packed);
                let closed = if folds == 0 { packed * 340.0 / (20.0 - packed) } else { packed * 20.0 };
                assert!((c[end]["closed_mm"].as_f64().unwrap() - closed).abs() < 1e-4);
                let detail = format!("每褶最大展開節距 20 mm，每褶收合厚度 {packed} mm");
                assert!(about.iter().any(|(k, v)| k == key && v.contains(&detail)), "{key} {detail}");
                assert!(doc.contains(key) && doc.contains(&detail), "{key} {detail}");
            }
        }
    }

    #[test]
    fn manual_folds_determine_estimated_stack_and_allow_exact_opening() {
        let input = r#"{"cover":{"kind":"bellows","folds_tail":20,"folds_motor":22,"pitch":18}}"#;
        let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
        let report = crate::agent::report(&m);
        let c = &report["cover"];
        assert_eq!(c["folds_mode"], "manual");
        assert!(c["folds_input"].is_null());
        assert_eq!(c["closed_mode"], "auto");
        assert_eq!(report["size_mm"]["cover_extra"], 84.0);
        for (end, count, closed, opening) in [("tail", 20, 40.0, 360.0), ("motor", 22, 44.0, 364.0)] {
            assert_eq!(c[end]["count"], count);
            assert_eq!(c[end]["closed_mm"], closed);
            assert_eq!(c[end]["open_mm"], opening);
        }
    }

    #[test]
    fn bottom_clearance_preserves_automatic_top_or_manual_cover_height() {
        for height in [0.0, 200.0] {
            let input = serde_json::json!({"cover": {
                "kind": "u_shape", "height": height, "bottom_clearance": 3.125,
                "bottom_clearance_tail": null, "bottom_clearance_motor": 0
            }});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let axis = m.axis().unwrap();
            let dims = axis.layout.dims.cover.as_ref().unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            assert!(c.get("bottom_clearance_mm").unwrap().is_null());
            assert_eq!(dims.bottoms, [3.125, 0.0]);
            let about = sheet(&m).about;
            let doc = format!("{:?}", crate::book::blocks(axis, None));
            for (i, end, label) in [(0, "tail", "尾端護罩間隙"), (1, "motor", "馬達端護罩間隙")] {
                assert_eq!(c[end]["bottom_clearance_mm"], dims.bottoms[i]);
                let text = format!("底部間隙 {} mm（裙邊下緣至底座頂面）", dims.bottoms[i]);
                assert!(about.iter().any(|(k, v)| k == label && v.contains(&text)));
                assert!(doc.contains(label) && doc.contains(&text));
            }
            let top = |i: usize| dims.bottoms[i] + dims.heights[i];
            if height == 0.0 {
                assert!((top(0) - top(1)).abs() < 1e-8);
            } else {
                assert_eq!(dims.heights, [height; 2]);
                assert_eq!(top(0) - top(1), 3.125);
            }
        }
    }

    #[test]
    fn cover_reports_keep_requested_clearances_with_oversized_manual_envelopes() {
        // Vary one requirement at a time. Zero overrides the shared minimum.
        for (motor_side, tail_top) in [(0.0, 3.125), (2.751, 0.0)] {
            let input = serde_json::json!({"cover": {
                "kind": "roof", "width": 400, "height": 200,
                "side_clearance": 2.751, "side_clearance_tail": null, "side_clearance_motor": motor_side,
                "top_clearance": 3.125, "top_clearance_tail": tail_top, "top_clearance_motor": null
            }});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            let about = sheet(&m).about;
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            for (end, label, side, top) in [
                ("tail", "尾端護罩間隙", 2.751, tail_top),
                ("motor", "馬達端護罩間隙", motor_side, 3.125),
            ] {
                assert_eq!(c[end]["width_mm"], 400.0);
                assert_eq!(c[end]["height_mm"], 200.0);
                assert_eq!(c[end]["side_clearance_mm"], side);
                assert_eq!(c[end]["top_clearance_mm"], top);
                let text = format!("側邊間隙要求左右各至少 {side} mm，上方間隙要求至少 {top} mm，底部間隙 1 mm（裙邊下緣至底座頂面）");
                assert!(about.iter().any(|(k, v)| k == label && v == &text));
                assert!(doc.contains(label) && doc.contains(&text));
            }
            for field in ["side_clearance_mm", "top_clearance_mm"] {
                let tail = &c["tail"][field];
                let expected = if tail == &c["motor"][field] { tail } else { &serde_json::Value::Null };
                assert_eq!(c.get(field).unwrap(), expected, "{field}");
            }
        }
    }

    #[test]
    fn identical_envelopes_preserve_independent_width_and_height_modes() {
        let baseline = Machine::build(&Spec::parse(r#"{"cover":{"kind":"bellows"}}"#).unwrap(), 0.1).unwrap();
        let dims = baseline.axis().unwrap().layout.dims.cover.as_ref().unwrap();
        let input = serde_json::json!({"cover": {
            "kind": "bellows", "width": dims.width, "height": dims.height,
            "width_tail": null, "width_motor": 0, "height_tail": 0, "height_motor": null
        }});
        let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
        let report = crate::agent::report(&m);
        let c = &report["cover"];
        for field in ["width_mode", "width_input_mm", "height_mode", "height_input_mm"] {
            assert!(c.get(field).unwrap().is_null(), "{field}");
        }
        for (end, axis, input, other) in [("tail", "width", dims.width, "motor"), ("motor", "height", dims.height, "tail")] {
            let mode = format!("{axis}_mode");
            let requested = format!("{axis}_input_mm");
            let actual = format!("{axis}_mm");
            assert_eq!(c[end][&mode], "manual");
            assert_eq!(c[other][&mode], "auto");
            assert!((c[end][&requested].as_f64().unwrap() - input).abs() < 1e-8);
            assert_eq!(c[other][&requested], 0.0);
            assert_eq!(c[end][&actual], c[other][&actual]);
            assert_eq!(c[&actual], c[end][&actual]);
        }
        let about = sheet(&m).about;
        let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
        for (label, width_mode, height_mode) in [
            ("尾端護罩外形", "手動輸入", "自動計算"),
            ("馬達端護罩外形", "自動計算", "手動輸入"),
        ] {
            let row = format!("外寬 {} mm（{width_mode}），外高 {} mm（{height_mode}）", plain(dims.width, 6), plain(dims.height, 6));
            assert!(about.iter().any(|(k, v)| k == label && v == &row), "{label} {row}");
            assert!(doc.contains(label) && doc.contains(&row));
        }
    }

    #[test]
    fn mixed_covers_report_each_ends_type_units_and_envelope() {
        // Equal packed lengths do not imply the same cover, even with no common kind.
        let input = r#"{"cover":{"kind_tail":"roof","kind_motor":"bellows","closed":100,"sections":5,"rise":8,"pitch":20,
            "width":400.125,"width_motor":380.25,"height":200.5,"height_tail":180.75}}"#;
        let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
        let axis = m.axis().unwrap();
        let dims = axis.layout.dims.cover.as_ref().unwrap();
        let report = crate::agent::report(&m);
        let c = &report["cover"];
        assert_eq!(c["kind"], "mixed");
        assert_eq!(c["sides"], "both");
        assert_eq!(c["width_mode"], "manual");
        assert_eq!(c["height_mode"], "manual");
        assert!(c["width_input_mm"].is_null() && c["height_input_mm"].is_null());
        assert_eq!(c["width_mm"], 400.125);
        assert_eq!(c["height_mm"], 200.5);
        assert_eq!(c["tail"]["height_mm"], 180.75);
        assert_eq!(c["motor"]["width_mm"], 380.25);
        assert!(c["count_per_side"].is_null());
        assert_eq!(c["tail"]["kind"], "roof");
        assert_eq!(c["tail"]["count_unit"], "section");
        assert_eq!(c["tail"]["count"], 5);
        assert_eq!(c["tail"]["sections_input"], 5);
        assert_eq!(c["tail"]["sections_mode"], "manual");
        assert_eq!(c["sections_mode"], "manual");
        assert_eq!(c["sections_input"], 5);
        assert_eq!(c["tail"]["thickness_mm"], 1.0);
        assert_eq!(c["tail"]["overlap_mm"], 15.0);
        assert_eq!(c["tail"]["section_clearance_mm"], 0.6);
        assert_eq!(c["section_clearance_mm"], 0.6);
        assert_eq!(c["tail"]["rise_mm"], 8.0);
        assert_eq!(c["rise_mm"], 8.0);
        for field in ["pitch_mm", "packed_pitch_mm", "folds_input", "folds_mode", "skin_mm", "depth_mode", "depth_input_mm", "depth_mm"] {
            assert!(c["tail"].get(field).unwrap().is_null(), "{field}");
        }
        assert_eq!(c["motor"]["kind"], "bellows");
        assert_eq!(c["motor"]["count_unit"], "fold");
        assert_eq!(c["motor"]["count"], 21);
        assert_eq!(c["motor"]["pitch_mm"], 20.0);
        assert_eq!(c["skin_mm"], 0.6);
        assert_eq!(c["depth_mode"], "auto");
        assert_eq!(c["depth_input_mm"], 0.0);
        assert_eq!(c["depth_mm"], 8.0);
        assert_eq!(c["folds_mode"], "auto");
        assert_eq!(c["folds_input"], 0);
        assert_eq!(c["pitch_mm"], 20.0);
        for field in ["thickness_mm", "overlap_mm", "section_clearance_mm", "rise_mm", "sections_mode", "sections_input"] {
            assert!(c["motor"].get(field).unwrap().is_null(), "{field}");
        }
        let about = sheet(&m).about;
        let doc = format!("{:?}", crate::book::blocks(axis, None));
        for (i, end, label, description, detail) in [
            (0, "tail", "尾端護罩", "山形，5 節", "板厚 1 mm，搭接 15 mm，屋脊高 8 mm，節間間隙 0.6 mm（側邊水平、頂部垂直）"),
            (1, "motor", "馬達端護罩", "風琴罩，21 褶（自動計算）", "每褶最大展開節距 20 mm，膜厚 0.6 mm，褶深 8 mm（自動計算）"),
        ] {
            for (key, v) in [("width_mm", dims.widths[i]), ("height_mm", dims.heights[i])] {
                assert!(v > 0.0 && (c[end][key].as_f64().unwrap() - v).abs() < 1e-4);
            }
            let envelope = format!("外寬 {} mm（手動輸入），外高 {} mm（手動輸入）", dims.widths[i], dims.heights[i]);
            assert!(about.iter().any(|(k, v)| k == label && v.contains(description)));
            assert!(about.iter().any(|(k, v)| k == &format!("{label}規格") && v == detail));
            assert!(about.iter().any(|(k, v)| k == &format!("{label}外形") && v == &envelope));
            assert!(doc.contains(description) && doc.contains(detail) && doc.contains(&envelope));
        }
    }

    #[test]
    fn installed_kind_and_sides_override_the_common_cover_in_reports() {
        for input in [
            r#"{"cover":{"kind":"roof","kind_tail":"none","kind_motor":"bellows"}}"#,
            r#"{"cover":{"kind":"bellows","kind_tail":"roof","kind_motor":null,"sides":"motor","side_clearance_tail":9,"top_clearance_tail":7,"bottom_clearance_tail":5}}"#,
        ] {
            let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let c = &report["cover"];
            assert_eq!(c["kind"], "bellows");
            assert_eq!(c["sides"], "motor");
            assert_eq!(c["tail"]["kind"], "none");
            assert_eq!(c["tail"]["width_mm"], 0.0);
            assert_eq!(c["tail"]["height_mm"], 0.0);
            for field in ["width_mode", "width_input_mm", "height_mode", "height_input_mm", "side_clearance_mm", "top_clearance_mm", "bottom_clearance_mm"] {
                assert!(c["tail"].get(field).unwrap().is_null(), "{field}");
                assert_eq!(c[field], c["motor"][field]);
            }
            assert_eq!(c["side_clearance_mm"], 1.5);
            assert_eq!(c["top_clearance_mm"], 1.5);
            assert_eq!(c["bottom_clearance_mm"], 1.0);
            assert!(c["tail"]["count_unit"].is_null());
            for field in ["folds_input", "folds_mode", "pitch_mm", "packed_pitch_mm", "rise_mm", "skin_mm", "depth_mode", "depth_input_mm", "depth_mm", "section_clearance_mm", "scissors", "scissors_link_mm"] {
                assert!(c["tail"].get(field).unwrap().is_null(), "{field}");
            }
            assert!(c["rise_mm"].is_null() && c["thickness_mm"].is_null());
            assert_eq!(c["pitch_mm"], 20.0);
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let label = "風琴罩，僅安裝於馬達端";
            assert!(doc.contains(label) && doc.contains("每褶最大展開節距") && !doc.contains("屋脊高"));
            assert!(doc.contains("馬達端護罩間隙") && !doc.contains("尾端護罩間隙"));
            assert!(sheet(&m).about.iter().any(|(k, v)| k == "伸縮護罩" && v.contains(label)));
        }
    }

    #[test]
    fn automatic_end_overrides_default_while_null_inherits_it() {
        let input = r#"{"cover":{"kind":"bellows","closed":60,"closed_tail":0,"closed_motor":null,"packed_pitch_motor":40}}"#;
        let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
        let report = crate::agent::report(&m);
        let cover = &report["cover"];
        assert_eq!(cover["sides"], "both");
        assert_eq!(cover["closed_mm"], 60.0);
        assert_eq!(cover["open_mm"], 380.0);
        assert_eq!(cover["max_count"], 19);
        for key in ["closed_mode", "closed_input_mm", "count_per_side"] {
            assert!(cover.get(key).unwrap().is_null(), "{key}");
        }
        assert_eq!(cover["tail"]["closed_mode"], "auto");
        assert_eq!(cover["packed_pitch_mm"], 2.0);
        assert_eq!(cover["tail"]["packed_pitch_mm"], 2.0);
        assert!(cover["motor"]["packed_pitch_mm"].is_null());
        assert_eq!(cover["tail"]["closed_input_mm"], 0.0);
        assert_eq!(cover["tail"]["closed_mm"], 37.7778);
        assert_eq!(cover["tail"]["count"], 18);
        assert_eq!(cover["motor"]["closed_mode"], "manual");
        assert_eq!(cover["motor"]["closed_input_mm"], 60.0);
        assert_eq!(cover["motor"]["count"], 19);
        assert_eq!(report["size_mm"]["cover_extra"], 97.7778);
        let about = sheet(&m).about;
        let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
        for (key, value) in [
            ("尾端護罩", "風琴罩，18 褶（自動計算），收合 37.78 mm（自動計算），底座內預留 37.78 mm，所需展開 357.78 mm"),
            ("馬達端護罩", "風琴罩，19 褶（自動計算），收合 60 mm（手動輸入），底座內預留 60 mm，所需展開 380 mm"),
        ] {
            assert!(about.iter().any(|(k, v)| k == key && v == value), "{key}");
            assert!(doc.contains(key) && doc.contains(value), "{key}");
        }
        assert!(about.iter().any(|(k, v)| k == "尾端護罩規格" && v.contains("每褶收合厚度 2 mm")));
        assert!(about.iter().any(|(k, v)| k == "馬達端護罩規格" && !v.contains("每褶收合厚度")));
        assert!(doc.contains("每褶收合厚度 2 mm") && !doc.contains("每褶收合厚度 40 mm"));
    }

    #[test]
    fn cover_mounts_report_each_installed_connection_and_drilling_location() {
        for (input, end, label, target, part, inactive) in [
            (r#"{"cover":{"kind":"roof","sides":"tail"}}"#, "tail", "尾端", "end_plate", "端板", "motor"),
            (r#"{"cover":{"kind":"bellows","sides":"motor","economy":true}}"#, "motor", "馬達端", "extension_arm", "延伸支架", "tail"),
        ] {
            let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            assert!(report["cover"][inactive].get("mounts").is_none());
            let mounts = &report["cover"][end]["mounts"];
            assert_eq!(mounts["frame"], "axis_at_midstroke");
            let about = sheet(&m).about;
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            for (connection, name, target, part) in [
                ("fixed", "固定孔", target, part),
                ("carriage", "隨動孔", "carriage_plate", "滑台板"),
            ] {
                assert_eq!(mounts[connection]["target"], target);
                let holes = mounts[connection]["holes"].as_array().unwrap();
                assert_eq!(holes.len(), 4);
                let key = format!("{label}{name}");
                let (_, value) = about.iter().find(|(k, _)| k == &key).unwrap();
                assert!(value.contains(part) && value.contains("共 4 孔") && doc.contains(value));
                let (_, spacing) = about.iter().find(|(k, _)| k == &format!("{key}距")).unwrap();
                assert!(spacing.contains("孔口中心距") && doc.contains(spacing));
                for (n, h) in holes.iter().enumerate() {
                    assert_eq!(h["id"], ["A1", "A2", "B1", "B2"][n]);
                    assert!(holes[..n].iter().all(|other| other["entry_xyz_mm"] != h["entry_xyz_mm"]));
                    let thread = h["thread"].as_str().unwrap();
                    assert!(thread.starts_with('M') && value.contains(thread));
                    assert_eq!(h["entry_xyz_mm"].as_array().unwrap().len(), 3);
                    assert_eq!(h["drill_direction"].as_array().unwrap().len(), 3);
                    assert!(h["through"].is_boolean());
                    for field in ["clearance_diameter_mm", "tap_drill_depth_mm", "screw_length_mm"] {
                        assert!(h[field].as_f64().unwrap() > 0.0, "{end} {connection} {field}");
                    }
                }
            }
        }
    }

    #[test]
    fn cover_reports_keep_different_hole_sizes_and_unequal_tab_pitches() {
        use crate::geom::v3;
        use crate::layout::{CoverBolt, CoverDims};

        let mut k = CoverDims::default();
        let a = CoverBolt {
            at: v3(0., 0., 0.), dir: v3(0., 0., 1.), diameter: 3., clearance: 3.4, length: 8., depth: 10., through: false,
        };
        let b = CoverBolt {
            at: v3(0., 12., 0.), diameter: 4., clearance: 4.5, length: 12., through: true, ..a
        };
        k.mounts[0][0] = [
            Some(a), Some(CoverBolt { at: v3(5., 0., 0.), ..a }),
            Some(b), Some(CoverBolt { at: v3(10., 12., 0.), ..b }),
        ];
        for compact in [true, false] {
            let rows = crate::book::cover_holes(&k, 0, compact);
            let value = &rows[0].1;
            for expected in ["共 4 孔", "A1、A2 Ø3.4 mm 通孔配 M3", "B1、B2 Ø4.5 mm 通孔配 M4"] {
                assert!(value.contains(expected), "{value}");
            }
            if !compact {
                assert!(value.contains("底孔深 10 mm") && value.contains("貫穿"));
                assert!(value.contains("M3×8 mm") && value.contains("M4×12 mm"));
                for pitch in ["A1–A2 5 mm", "B1–B2 10 mm", "A1–B1 12 mm", "A2–B2 13 mm"] {
                    assert!(rows[1].1.contains(pitch), "{rows:?}");
                }
            }
        }
    }

    #[test]
    fn one_sided_cover_excludes_the_unused_end_from_reports_and_travel() {
        for (side, installed, absent, unused, length, center) in [
            ("tail", "尾端", "motor", "馬達端護罩", 80.0, 40.0),
            ("motor", "馬達端", "tail", "尾端護罩", 40.0, -20.0),
        ] {
            let input = serde_json::json!({"cover": {"kind": "bellows", "sides": side, "closed_tail": 80, "closed_motor": 40}});
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let (cover, size) = (&report["cover"], &report["size_mm"]);
            assert_eq!(cover["sides"], side);
            assert_eq!(cover[side]["enabled"], true);
            assert_eq!(cover[side]["closed_mm"], length);
            assert_eq!(cover["closed_mm"], length);
            assert_eq!(cover["open_mm"], length + 320.0);
            assert_eq!(cover[absent]["enabled"], false);
            assert_eq!(cover[absent]["count"], 0);
            assert!(cover[absent]["closed_mode"].is_null() && cover[absent]["closed_input_mm"].is_null());
            for field in ["closed_mm", "open_mm", "extra_mm", "extension_mm"] {
                assert_eq!(cover[absent][field], 0.0, "{absent} {field}");
            }
            assert_eq!(size["cover_extra"], length);
            assert_eq!(size["travel_center"], center);
            assert_eq!(size["mechanical_travel"], length + 320.0);
            let about = sheet(&m).about;
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let label = format!("僅安裝於{installed}");
            assert!(about.iter().any(|(k, v)| k == "伸縮護罩" && v.contains(&label)));
            assert!(about.iter().any(|(k, v)| k == unused && v == "未安裝"));
            assert!(doc.contains(&label) && doc.contains(unused) && doc.contains("未安裝"));
            assert!(!doc.contains("伸縮護罩為一對外購件"));
        }
    }

    #[test]
    fn economy_cover_reports_external_space_separately_from_travel() {
        for (input, offset, mechanical, open) in [
            (r#"{"travel":300,"cover":{"kind":"bellows","closed":60,"economy":true}}"#, 60.0, 320.0, 380.0),
            // Each 10 mm urethane stop still occupies 7.5 mm at maximum compression.
            (r#"{"travel_mode":"mechanical","travel":328,"stops":{"kind":"urethane","length":10},"cover":{"kind":"bellows","closed":60,"economy":true}}"#, 52.5, 328.0, 373.0),
        ] {
            let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let (cover, size) = (&report["cover"], &report["size_mm"]);
            assert_eq!(cover["economy"], true);
            assert_eq!(cover["extension_mm"], offset);
            assert_eq!(cover["closed_mm"], 60.0);
            assert_eq!(cover["open_mm"], open);
            assert_eq!(size["cover_extra"], 0.0);
            assert_eq!(size["usable_travel"], 300.0);
            assert_eq!(size["mechanical_travel"], mechanical);
            assert_eq!(size["base"][0], mechanical + 105.0);
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let about = sheet(&m).about;
            assert_eq!(size["travel_center"], 0.0);
            let automatic = format!("外移 {offset} mm（自動）");
            for end in ["尾端護罩", "馬達端護罩"] {
                assert!(about.iter().any(|(k, v)| k == end && v.contains(&automatic)));
            }
            assert!(about.iter().any(|(k, v)| k == "伸縮護罩" && v.contains("節省模式")));
            assert!(about.iter().any(|(k, v)| k == "行程" && v.contains("底座內護罩兩端合計 0 mm")));
            assert!(doc.contains(&automatic) && doc.contains("底座內兩端合計 0 mm") && doc.contains("延伸支架"));
        }
    }

    #[test]
    fn independent_cover_mounts_follow_the_motor_and_shift_the_usable_midpoint() {
        for (mode, travel, side, center, direction) in [("usable", 300, "right", -20.0, "左"), ("mechanical", 360, "left", 20.0, "右")] {
            let input = serde_json::json!({
                "travel_mode": mode, "travel": travel, "motor": {"side": side},
                "cover": {"kind": "bellows", "closed": 60, "economy": true, "extension_tail": null, "extension_motor": 20}
            });
            let m = Machine::build(&Spec::parse(&input.to_string()).unwrap(), 0.1).unwrap();
            let report = crate::agent::report(&m);
            let (cover, size) = (&report["cover"], &report["size_mm"]);
            assert!(cover["extension_mm"].is_null());
            assert!(cover["tail"]["extension_input_mm"].is_null());
            assert_eq!(cover["motor"]["extension_input_mm"], 20.0);
            for (end, extension, extra) in [("tail", 60.0, 0.0), ("motor", 20.0, 40.0)] {
                assert_eq!(cover[end]["extension_mm"], extension);
                assert_eq!(cover[end]["extra_mm"], extra);
                assert_eq!(cover[end]["open_mm"], 380.0);
            }
            assert_eq!(size["cover_extra"], 40.0);
            assert_eq!(size["usable_travel"], 300.0);
            assert_eq!(size["mechanical_travel"], 360.0);
            assert_eq!(size["base"][0], 465.0);
            assert_eq!(size["travel_center"], center);
            let about = sheet(&m).about;
            let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
            let shift = format!("相對底座中心向{direction}偏移 20 mm");
            for (key, value) in [
                ("尾端護罩", "19 褶（自動計算），收合 60 mm（手動輸入），外移 60 mm（自動），底座內補回 0 mm，所需展開 380 mm"),
                ("馬達端護罩", "19 褶（自動計算），收合 60 mm（手動輸入），外移 20 mm（手動），底座內補回 40 mm，所需展開 380 mm"),
                ("可用行程中心", shift.as_str()),
            ] {
                assert!(about.iter().any(|(k, v)| k == key && v == value), "{side} {key}");
                assert!(doc.contains(key) && doc.contains(value), "{side} {key}");
            }
        }
    }

    #[test]
    fn longer_bracket_cannot_make_up_for_the_missing_one_at_the_other_end() {
        let input = r#"{"travel":300,"cover":{"kind":"bellows","closed":60,"economy":true,"extension_tail":80,"extension_motor":0}}"#;
        let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
        let report = crate::agent::report(&m);
        let (cover, size) = (&report["cover"], &report["size_mm"]);
        assert_eq!(cover["motor"]["extension_input_mm"], 0.0);
        assert_eq!(cover["motor"]["extension_mm"], 0.0);
        assert_eq!(cover["motor"]["open_mm"], 380.0);
        assert_eq!(cover["tail"]["open_mm"], 400.0);
        assert_eq!(cover["open_mm"], 400.0);
        assert_eq!(size["cover_extra"], 60.0);
        assert_eq!(size["mechanical_travel"], 380.0);
        let about = sheet(&m).about;
        let doc = format!("{:?}", crate::book::blocks(m.axis().unwrap(), None));
        for (key, value) in [("伸縮護罩", "最大所需展開 400 mm"), ("馬達端護罩", "外移 0 mm（無支架），底座內補回 60 mm")] {
            assert!(about.iter().any(|(k, v)| k == key && v.contains(value)));
            assert!(doc.contains(value));
        }
    }

    #[test]
    fn disabled_cover_preserves_the_setting_without_using_it() {
        let spec = Spec::parse(r#"{"cover":{"kind":"none","closed":60,"economy":true}}"#).unwrap();
        let m = Machine::build(&spec, 0.1).unwrap();
        let report = crate::agent::report(&m);
        let axis = m.axis().unwrap();
        assert_eq!(axis.spec.cover.closed, 60.0);
        assert!(axis.spec.cover.economy);
        assert!(report["cover"].is_null());
        assert_eq!(report["size_mm"]["cover_extra"], 0.0);
        assert_eq!(report["size_mm"]["mechanical_travel"], 320.0);
        assert!(!sheet(&m).about.iter().any(|(key, _)| key == "伸縮護罩"));
        assert!(!format!("{:?}", crate::book::blocks(axis, None)).contains("單側收合"));
    }

    #[test]
    fn cover_dimensions_agree_across_reports() {
        for (input, kind, unit, setting) in [
            (r#"{"cover":{"kind":"u_shape","sections":0,"closed":0,"thickness":1,"overlap":15}}"#, "u_shape", "節", "板厚 1 mm"),
            (r#"{"cover":{"kind":"roof","sections":5,"rise":8}}"#, "roof", "節", "屋脊高 8 mm"),
            (r#"{"cover":{"kind":"bellows","pitch":20}}"#, "bellows", "褶", "最大展開節距 20 mm"),
        ] {
            let m = Machine::build(&Spec::parse(input).unwrap(), 0.1).unwrap();
            let axis = m.axis().unwrap();
            let dims = axis.layout.dims.cover.as_ref().unwrap();
            let report = crate::agent::report(&m);
            assert_eq!(report["travel_mode"], "usable");
            assert_eq!(report["size_mm"]["travel"], 300.0);
            let c = &report["cover"];
            assert_eq!(c["kind"], kind);
            assert_eq!(c["width_mode"], "auto");
            assert_eq!(c["height_mode"], "auto");
            assert_eq!(c["width_input_mm"], 0.0);
            assert_eq!(c["height_input_mm"], 0.0);
            for value in [c, &c["tail"], &c["motor"]] {
                assert_eq!(value["side_clearance_mm"], 1.5);
                assert_eq!(value["top_clearance_mm"], 1.5);
                assert_eq!(value["bottom_clearance_mm"], 1.0);
            }
            assert_eq!(c["count_per_side"], dims.count);
            assert_eq!(c["closed_mode"], "auto");
            assert_eq!(c["closed_input_mm"], 0.0);
            if kind == "bellows" {
                assert!(c.get("section_clearance_mm").unwrap().is_null());
                assert!(c.get("scissors").unwrap().is_null());
                assert!(c["sections_mode"].is_null() && c["sections_input"].is_null());
                assert_eq!(c["folds_mode"], "auto");
                assert_eq!(c["folds_input"], 0);
                assert_eq!(c["packed_pitch_mm"], 2.0);
            } else {
                assert!(c["packed_pitch_mm"].is_null());
                assert!(c["folds_mode"].is_null() && c["folds_input"].is_null());
                for field in ["skin_mm", "depth_mode", "depth_input_mm", "depth_mm"] {
                    assert!(c.get(field).unwrap().is_null(), "{field}");
                }
                let manual = kind == "roof";
                assert_eq!(c["sections_mode"], if manual { "manual" } else { "auto" });
                assert_eq!(c["sections_input"], if manual { 5 } else { 0 });
                assert_eq!(c["thickness_mm"], 1.0);
                assert_eq!(c["overlap_mm"], 15.0);
                assert_eq!(c["section_clearance_mm"], 0.6);
                assert_eq!(c["scissors"], false);
            }
            assert!(c.get("scissors_link_mm").unwrap().is_null());
            for (key, v) in [("closed_mm", dims.closed), ("open_mm", dims.open), ("width_mm", dims.width), ("height_mm", dims.height)] {
                assert!((c[key].as_f64().unwrap() - v).abs() < 1e-4, "{kind} {key}");
            }
            let doc = format!("{:?}", crate::book::blocks(axis, None));
            let about = sheet(&m).about;
            assert!(about.iter().any(|(k, v)| k == "護罩規格" && v.contains(setting)), "{kind}");
            let steel = kind != "bellows";
            assert_eq!(doc.contains("節間間隙 0.6 mm"), steel);
            assert_eq!(about.iter().any(|(k, v)| k == "護罩規格" && v.contains("節間間隙 0.6 mm")), steel);
            let (_, summary) = about.into_iter().find(|(k, _)| k == "伸縮護罩").unwrap();
            let selection = match kind {
                "roof" => "節（手動輸入）",
                "bellows" => "褶（自動計算）",
                _ => "節（自動計算）",
            };
            assert!(summary.contains(selection) && doc.contains(selection));
            assert!(doc.contains(setting), "{kind}");
            for field in [format!("兩端各 {} {unit}", dims.count), format!("單側收合 {} mm（自動計算）", plain(dims.closed, 2)), format!("展開 {} mm", plain(dims.open, 2))] {
                assert!(summary.contains(&field) && doc.contains(&field), "{kind} {field}");
            }
        }
    }
}
