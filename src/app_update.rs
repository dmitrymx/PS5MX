use serde::Deserialize;
use std::process::Command;
use std::path::PathBuf;

use crate::app_info;

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub has_update: bool,
    pub release_url: String,
    pub download_url: Option<String>,
    pub notes: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn parse_ver(s: &str) -> (u32, u32, u32) {
    let trimmed = s.trim().trim_start_matches('v').trim_start_matches('V');
    let mut p = trimmed.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    (p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0))
}

pub fn check() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        app_info::GITHUB_REPO
    );
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent(app_info::user_agent())
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(&url).send().map_err(|e| format!("GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub вернул {}", resp.status()));
    }
    let rel: GhRelease = resp.json().map_err(|e| e.to_string())?;
    let latest = rel
        .tag_name
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();
    let download_url = rel.assets.iter().find_map(|a| {
        let n = a.name.to_ascii_lowercase();
        if n == "ps5mx.exe" || (n.ends_with(".exe") && n.contains("ps5mx")) {
            Some(a.browser_download_url.clone())
        } else {
            None
        }
    });
    let has_update = !latest.is_empty() && parse_ver(&latest) > parse_ver(&current);
    Ok(UpdateInfo {
        current,
        latest,
        has_update,
        release_url: rel.html_url,
        download_url,
        notes: rel.body.unwrap_or_default(),
    })
}

pub fn apply(download_url: &str) -> Result<(), String> {
    if !download_url.starts_with("https://github.com/") {
        return Err("Недопустимый URL обновления".into());
    }
    let cur_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new_exe: PathBuf = cur_exe.with_extension("new.exe");
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .user_agent(app_info::user_agent())
        .build()
        .map_err(|e| e.to_string())?;
    let bytes = client
        .get(download_url)
        .send()
        .map_err(|e| format!("Загрузка: {e}"))?
        .bytes()
        .map_err(|e| e.to_string())?;
    if bytes.len() < 100_000 {
        return Err("Скачанный файл слишком маленький".into());
    }
    std::fs::write(&new_exe, &bytes).map_err(|e| e.to_string())?;
    let ps = format!(
        "Start-Sleep -Seconds 1; Move-Item -Force '{}' '{}'; Start-Process '{}'",
        new_exe.display(),
        cur_exe.display(),
        cur_exe.display()
    );
    Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
        .spawn()
        .map_err(|e| format!("Не удалось запустить обновление: {e}"))?;
    std::process::exit(0);
}