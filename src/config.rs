use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    pub ps5_host: String,
    pub pkg_port: u16,
    pub elf_port: u16,
    #[serde(default = "default_ftp")]
    pub ftp_port: u16,
    #[serde(default = "default_klog")]
    pub klog_port: u16,
    pub games_dir: String,
    #[serde(default)]
    pub router_ssh_script: String,
    #[serde(default = "default_poll")]
    pub poll_interval_ms: u64,
}

fn default_poll() -> u64 {
    1500
}

fn default_ftp() -> u16 {
    2121
}

fn default_klog() -> u16 {
    3232
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ps5_host: "192.168.1.1".into(),
            pkg_port: 9090,
            elf_port: 9021,
            ftp_port: 2121,
            klog_port: 3232,
            games_dir: String::new(),
            router_ssh_script: String::new(),
            poll_interval_ms: 1500,
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let portable = dir.join("data");
            if portable.exists() || fs::create_dir_all(&portable).is_ok() {
                return portable;
            }
        }
    }
    let base = dirs_fallback();
    base.join("ps5mx")
}

fn dirs_fallback() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

impl AppConfig {
    pub fn path() -> PathBuf {
        config_dir().join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(c) = serde_json::from_str(&raw) {
                return c;
            }
        }
        let c = Self::default();
        c.save();
        c
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(p) = path.parent() {
            let _ = fs::create_dir_all(p);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, s);
        }
    }
}
