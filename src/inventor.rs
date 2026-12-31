//! STEP import kit with Inventor's right-handed local coordinate frames.
use crate::{geom::V3, machine::Machine};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn kit(m: &Machine, dir: &Path) -> Result<Vec<PathBuf>, String> {
    let d = dir.join("Inventor");
    fs::create_dir(&d).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    let mut parts = Vec::new();
    let xyz = |v: V3| [v.x, v.y, v.z];
    for (i, p) in m.parts().iter().enumerate() {
        let poses: Vec<_> = m
            .items()
            .iter()
            .filter(|item| item.part == i)
            .map(|item| {
                let t = item.placed([0.0; 3]);
                let [x, y, z] = t.frame();
                json!({"origin_mm":[t.x,t.y,t.z],"x":xyz(x),"y":xyz(y),"z":xyz(z)})
            })
            .collect();
        if poses.is_empty() {
            continue;
        }
        let id = format!("P{:04}", i + 1);
        let mut bytes = Vec::new();
        crate::step::write_part(&mut bytes, &p.solid, &p.name).map_err(|e| e.to_string())?;
        let path = d.join(format!("{id}.stp"));
        fs::write(&path, bytes).map_err(|e| e.to_string())?;
        files.push(path);
        parts.push(json!({"id":id,"name":p.name,"spec":p.spec,"poses":poses}));
    }
    let recipe = json!({"parts":parts,"instances":m.items().len(),"units":"mm","position":"midstroke"});
    for (name, data) in
        [("assembly.json", serde_json::to_vec_pretty(&recipe).map_err(|e| e.to_string())?), ("Build.ps1", include_bytes!("inventor.ps1").to_vec())]
    {
        let path = d.join(name);
        fs::write(&path, data).map_err(|e| e.to_string())?;
        files.push(path);
    }
    Ok(files)
}

pub fn convert(script: &Path) -> Result<PathBuf, String> {
    if !cfg!(windows) {
        return Err("請在安裝 Inventor 的 Windows 電腦執行 Build.ps1".into());
    }
    // Windows PowerShell 5.1 can treat a verbatim drive path (\\?\C:\...)
    // from canonicalize() as a remote location. Keep the original local drive.
    let script = std::path::absolute(script).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new("powershell.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd.args(["-NoProfile", "-NonInteractive", "-File"]).arg(&script).output().map_err(|e| e.to_string())?;
    let file = script.with_file_name("Native").join("CNC.iam");
    if !output.status.success() || !file.is_file() {
        return Err(format!("Inventor 轉檔失敗，保留原始轉檔包 {}。{}", script.display(), String::from_utf8_lossy(&output.stderr)));
    }
    Ok(file)
}
