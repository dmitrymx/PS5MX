use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Clone)]
pub struct PkgEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
}

pub fn scan_pkgs(root: &Path, max_depth: u32) -> Vec<PkgEntry> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return out;
    }
    for entry in WalkDir::new(root)
        .max_depth(max_depth as usize)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let p = entry.path();
        if p.is_file() {
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("pkg") {
                    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                    out.push(PkgEntry {
                        name: p
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("?")
                            .to_string(),
                        path: p.to_path_buf(),
                        size,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
