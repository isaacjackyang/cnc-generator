use cnc_gen::drawing::sheets;
use cnc_gen::machine::{Machine, Spec};

fn machine(text: &str) -> Machine {
    Machine::build(&Spec::parse(text).unwrap(), 0.05).unwrap()
}

fn verify_pdf(path: &std::path::Path, count: usize, a3: bool) {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.starts_with("%PDF-1.4") && text.ends_with("%%EOF\n"));
    let width = if a3 { "1190.55118" } else { "841.88976" };
    assert!(text.contains(&format!("/MediaBox [0 0 {width} ")));
    assert_eq!(text.matches("/Type /Page ").count(), count);
    assert!(!text.contains(" NaN "));
    let offset = text.split("startxref\n").last().unwrap().lines().next().unwrap().parse::<usize>().unwrap();
    let mut entries = text[offset..].lines();
    assert_eq!(entries.next(), Some("xref"));
    let n = entries.next().unwrap().split_whitespace().last().unwrap().parse::<usize>().unwrap();
    entries.next();
    for i in 1..n {
        let at = entries.next().unwrap()[..10].parse::<usize>().unwrap();
        assert!(text[at..].starts_with(&format!("{i} 0 obj")));
    }
    for (i, object) in text.split("\nendobj").enumerate() {
        if let Some((intro, body)) = object.split_once("\nstream\n") {
            let n = intro.split("/Length ").last().unwrap().split_whitespace().next().unwrap().parse::<usize>().unwrap();
            assert_eq!(body.strip_suffix("\nendstream").unwrap().len(), n, "wrong stream length in object {i}");
        }
    }
}

#[test]
fn drawing_uses_each_machined_part_and_paginates_real_hole_coordinates() {
    let model = machine(include_str!("../docs/範例/承靠細節_PIN位置與孔底間隙.json"));
    let t = tempfile::tempdir().unwrap();
    let files = sheets(&model, t.path(), false).unwrap();
    let dir = t.path().join("工程圖");
    let names = cnc_gen::export::made_names(model.parts(), model.items());
    assert!(files.iter().all(|p| p.parent() == Some(dir.as_path()) && p.is_file()));
    let mut total = 0;
    for (part, stem) in model.parts().iter().zip(names) {
        let Some(stem) = stem else { continue };
        let Some(body) = part.body.as_ref() else { continue };
        let count = 1 + body.cuts.len().div_ceil(20);
        verify_pdf(&dir.join(format!("{stem}.pdf")), count, false);
        let first = std::fs::read_to_string(dir.join(format!("{stem}_01.svg"))).unwrap();
        for marker in ["297mm", "210mm", "上視圖", "前視圖", "右視圖", "A–A", "圖號", "材料", "數量", "外包尺寸"] {
            assert!(first.contains(marker), "{stem} {marker}");
        }
        let mut holes = String::new();
        for i in 2..=count {
            let table = std::fs::read_to_string(dir.join(format!("{stem}_{i:02}.svg"))).unwrap();
            assert!(table.contains("進刀面") && table.contains("孔位表"));
            holes += &table;
        }
        for i in 1..=body.cuts.len() {
            assert_eq!(holes.matches(&format!(">H{i:02}</text>")).count(), 1);
        }
        if part.name == "底板" {
            assert!(holes.contains("PIN Ø5 深 7.3") && holes.contains(">-102.5</text>"));
        }
        if part.name == "滑台板" {
            assert!(holes.contains("PIN Ø4 深 6.75") && holes.contains("背面  +Z"));
        }
        total += count + 1;
    }
    assert_eq!(files.len(), total);
}

#[test]
fn a3_rack_plate_marks_the_thread_in_addition_to_the_tapping_drill() {
    let model = machine(r#"{"drive":{"kind":"rack","rack":"srfd3"},"base":{"thickness":30},"motor":{"face":"back"}}"#);
    let t = tempfile::tempdir().unwrap();
    let files = sheets(&model, t.path(), true).unwrap();
    let dir = t.path().join("工程圖");
    let pages: Vec<_> = files.iter().filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("底板_x1_")).collect();
    verify_pdf(&dir.join("底板_x1.pdf"), pages.len(), true);
    let text = pages.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect::<String>();
    assert!(text.contains("420mm") && text.contains("297mm") && text.contains("上側  -Y"));
    assert_eq!(text.matches("M10 攻牙  底孔 Ø8.5 深 17.3").count(), 3);
}
