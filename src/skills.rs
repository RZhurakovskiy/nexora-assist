use serde_json::Value;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Skills {
    pub open: bool,
    pub items: Vec<Value>,
    pub selected: Option<Value>,
    pub status: String,
    pub offered: Option<PathBuf>,
    pub pending: Option<u64>,
    pub cwd: PathBuf,
}
impl Skills {
    pub fn receive(&mut self, result: &Value) {
        self.pending = None;
        self.items.clear();
        let mut errors = 0;
        for entry in result["data"].as_array().into_iter().flatten() {
            errors += entry["errors"].as_array().map_or(0, Vec::len);
            for skill in entry["skills"].as_array().into_iter().flatten() {
                if skill["enabled"] == true
                    && skill["name"].is_string()
                    && skill["path"].is_string()
                {
                    self.items.push(skill.clone());
                }
            }
        }
        self.items
            .sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        if errors > 0 {
            self.status = format!("Не удалось прочитать навыков — {errors}. Проверьте SKILL.md.");
        }
        if let Some(active) = &self.selected {
            if !self.items.iter().any(|s| s["path"] == active["path"]) {
                self.selected = None;
            }
        }
    }
}
fn checked(path: &Path) -> Result<fs::Metadata, String> {
    let info = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let link = info.file_attributes() & 0x400 != 0;
    #[cfg(not(windows))]
    let link = info.file_type().is_symlink();
    if link {
        return Err("Ссылки и точки повторной обработки не поддерживаются".into());
    }
    Ok(info)
}
fn collect(src: &Path, rel: &Path, out: &mut Vec<PathBuf>, bytes: &mut u64) -> Result<(), String> {
    if rel.components().count() > 16 {
        return Err("Слишком много вложенных папок".into());
    }
    for entry in fs::read_dir(src.join(rel)).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name.to_string_lossy().eq_ignore_ascii_case(".git") {
            continue;
        }
        let sub = rel.join(&name);
        let info = checked(&entry.path())?;
        if info.is_dir() {
            collect(src, &sub, out, bytes)?;
        } else if info.is_file() {
            *bytes = bytes.saturating_add(info.len());
            if out.len() >= 1024 || *bytes > 64 * 1024 * 1024 {
                return Err("Папка превышает 1024 файла или 64 МБ".into());
            }
            out.push(sub);
        }
    }
    Ok(())
}
pub fn install(src: &Path, cwd: &Path) -> Result<PathBuf, String> {
    if !checked(src)?.is_dir() || !cwd.is_dir() {
        return Err("Выберите папку навыка и доступный проект".into());
    }
    let name = src.file_name().ok_or("У папки нет имени")?;
    let manifest = src.join("SKILL.md");
    if !checked(&manifest).is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024) {
        return Err("Нужен SKILL.md в корне выбранной папки".into());
    }
    let text = fs::read_to_string(&manifest).map_err(|e| e.to_string())?;
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next() != Some("---") {
        return Err("В начале SKILL.md нужен блок метаданных".into());
    }
    let (mut has_name, mut has_desc, mut closed) = (false, false, false);
    for line in lines {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        has_name |= line.starts_with("name:") && !line[5..].trim().is_empty();
        has_desc |= line.starts_with("description:") && !line[12..].trim().is_empty();
    }
    if !(has_name && has_desc && closed) {
        return Err("Проверьте поля name и description в SKILL.md".into());
    }
    let mut files = Vec::new();
    collect(src, Path::new(""), &mut files, &mut 0)?;
    let mut root = cwd.to_path_buf();
    for component in [".agents", "skills"] {
        root.push(component);
        if !root.exists() {
            fs::create_dir(&root).map_err(|e| e.to_string())?;
        }
        if !checked(&root)?.is_dir() {
            return Err("Папка навыков недоступна".into());
        }
    }
    let destination = root.join(name);
    if destination.try_exists().map_err(|e| e.to_string())? {
        return Err("Папка с таким именем уже установлена".into());
    }
    let staging = cwd.join(format!(".nexora-import-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&staging).map_err(|e| e.to_string())?;
    let result = (|| -> std::io::Result<()> {
        for rel in &files {
            let target = staging.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(src.join(rel), target)?;
        }
        fs::rename(&staging, &destination)
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(e.to_string());
    }
    Ok(destination)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_once() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let src = root.join("example");
        fs::create_dir_all(&src).unwrap();
        assert!(install(&src, &root).is_err());
        fs::write(
            src.join("SKILL.md"),
            "---\nname: example\ndescription: Sample skill\n---\nTest",
        )
        .unwrap();
        let dest = install(&src, &root).unwrap();
        assert!(dest.join("SKILL.md").is_file());
        assert!(install(&src, &root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
