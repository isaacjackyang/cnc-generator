//! Write an entire revision on the destination volume before making it visible.
use crate::{
    export::{What, write_batch},
    machine::Machine,
    sweep,
};
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn parent(p: &Path) -> &Path {
    p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

pub fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(parent(path))?;
        f.write_all(bytes)?;
        f.as_file().sync_all()?;
        f.persist(path)?;
        Ok(())
    };
    run().map_err(|e| format!("{}: {e}", path.display()))
}

pub fn problems(m: &Machine, report: &sweep::Report) -> Vec<String> {
    if !report.matches(m) {
        return vec!["設計或檢查條件已變動，請重新執行全行程檢查".into()];
    }
    let mut why: Vec<_> = m.checks().into_iter().filter(|c| !c.ok).map(|c| c.name).collect();
    for c in m.capacity().iter().filter(|c| c.now.is_some() && !c.ok()) {
        why.push(format!("{} 負載超限 {}", c.name, c.limit));
    }
    if !m.clashes().is_empty() {
        why.push(format!("快檢 {} 處干涉", m.clashes().len()));
    }
    if !report.ok() {
        why.push(format!("全行程 {} 處干涉", report.clashes()));
    }
    if !report.config.include_overrun {
        why.push("正式出圖須包含額外行程".to_owned());
    }
    why
}

pub fn publish(m: &Machine, folder: &Path, what: &[What], strict: Option<&sweep::Report>) -> Result<Vec<PathBuf>, String> {
    if what.is_empty() {
        return Err("請選擇匯出內容".into());
    }
    if what.contains(&What::A4) && what.contains(&What::Drawings) {
        return Err("同一版次請選擇一種工程圖紙張大小（A3 或 A4）".into());
    }
    if let Some(report) = strict {
        let why = problems(m, report);
        if !why.is_empty() {
            return Err(format!("未通過正式出圖檢查。{}", why.join("、")));
        }
    }
    batch(folder, |dir| {
        let mut kinds = Vec::new();
        for &w in what {
            if !kinds.contains(&w) {
                kinds.push(w);
            }
        }
        let mut files = write_batch(m, dir, &kinds)?;
        if strict.is_some() || What::ALL.iter().all(|w| kinds.contains(w)) {
            let path = dir.join("出圖清單.json");
            let data = json!({
                "generator":env!("CARGO_PKG_VERSION"), "type":m.stem(), "spec":m.spec(),
                "review":if strict.is_some() {"checked"} else {"draft"},
                "sweep":strict, "warnings":m.warnings(),"notes":m.notes(),
                "checks_failed":m.checks().into_iter().filter(|c| !c.ok).map(|c| c.name).collect::<Vec<_>>(),
                "quick_clashes":m.clashes().len(),
                "files":files.iter().map(|p| p.strip_prefix(dir).unwrap()).collect::<Vec<_>>(),
            });
            save(&path, &serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?)?;
            files.push(path);
        }
        Ok(files)
    })
}

/// A new directory retains its requested name. Existing directories get a new
/// revision, even if they contain unrelated designs or hand-edited drawings.
pub(crate) fn batch(folder: &Path, writer: impl FnOnce(&Path) -> Result<Vec<PathBuf>, String>) -> Result<Vec<PathBuf>, String> {
    let err = |e: std::io::Error| format!("{}: {e}", folder.display());
    if folder.exists() && !folder.is_dir() {
        return Err("輸出目的地必須是資料夾".into());
    }
    let base = if folder.is_dir() { folder } else { parent(folder) };
    fs::create_dir_all(base).map_err(err)?;
    let stage = tempfile::Builder::new().prefix(".cnc-batch-").tempdir_in(base).map_err(err)?;
    let files = writer(stage.path())?;
    let mut relative = Vec::new();
    for file in files {
        if !file.is_file() || file.metadata().map_err(err)?.len() == 0 {
            return Err(format!("檔案未完成 {}", file.display()));
        }
        relative.push(file.strip_prefix(stage.path()).map_err(|e| e.to_string())?.to_owned());
    }
    let dest = if folder.is_dir() {
        (1u32..).map(|i| folder.join(format!("Rev-{i:03}"))).find(|d| !d.exists()).ok_or("無可用版次")?
    } else {
        folder.to_path_buf()
    };
    fs::rename(stage.path(), &dest).map_err(err)?;
    let _ = stage.keep();
    Ok(relative.into_iter().map(|p| dest.join(p)).collect())
}

#[test]
fn failed_batch_never_touches_previous_revision() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("設計");
    let write = |dir: &Path| {
        let p = dir.join("a.step");
        save(&p, b"new")?;
        Ok(vec![p])
    };
    assert_eq!(batch(&folder, write).unwrap()[0], folder.join("a.step"));
    save(&folder.join("a.step"), b"edited").unwrap();
    assert!(
        batch(&folder, |d| {
            write(d)?;
            Err("cancel".into())
        })
        .is_err()
    );
    assert_eq!(folder.read_dir().unwrap().count(), 1);
    let path = batch(&folder, write).unwrap().remove(0);
    assert_eq!(fs::read(path).unwrap(), b"new");
    assert_eq!(fs::read(folder.join("a.step")).unwrap(), b"edited");
}
