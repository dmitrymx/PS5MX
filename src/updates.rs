use super::*;
use ring::digest::{Context, SHA256};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use transfer::Meter;

#[derive(Clone, Debug)]
pub struct App {
    id: String,
    name: String,
    version: String,
}
#[derive(Clone, Deserialize, Debug)]
pub struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}
#[derive(Clone, Deserialize, Debug, PartialEq)]
pub struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    source: String,
    old: Option<String>,
    expected: String,
    size: u64,
}
#[derive(Default)]
pub struct Updates {
    pub busy: bool,
    info: String,
    report: Report,
    confirm: Option<Change>,
    cheats: bool,
}
#[derive(Default)]
pub struct Report {
    tools: Vec<(String, String, String)>,
    games: Vec<String>,
    changes: Vec<Change>,
}
pub enum Event {
    Done(Result<Report, String>),
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn parse_meta(id: &str, bytes: &[u8]) -> Option<App> {
    let json: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if json["titleId"].as_str().is_some_and(|s| s != id) {
        return None;
    }
    let loc = &json["localizedParameters"];
    let mut name = id;
    for lang in [
        "ru-RU",
        "en-US",
        loc["defaultLanguage"].as_str().unwrap_or(""),
    ] {
        if let Some(s) = loc[lang]["titleName"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        {
            name = s;
            break;
        }
    }
    Some(App {
        id: id.to_string(),
        name: name.into(),
        version: json["contentVersion"].as_str().unwrap_or("").into(),
    })
}
fn scan(cfg: &AppConfig) -> Result<Vec<App>, String> {
    let mut ftp = FtpConsole::new(&cfg.ps5_host, cfg.ftp_port).connect()?;
    let mut ids = BTreeSet::new();
    for dir in ["/user/app", "/user/appmeta"] {
        if let Ok(entries) = ftp.nlst(Some(dir)) {
            for entry in entries {
                let id = entry.rsplit('/').next().unwrap_or("");
                if id.len() == 9
                    && id.bytes().take(4).all(|c| c.is_ascii_uppercase())
                    && id.bytes().skip(4).all(|c| c.is_ascii_digit())
                    && !id.starts_with("NPXS")
                {
                    ids.insert(id.to_owned());
                }
            }
        }
    }
    if ids.is_empty() {
        return Err("Нет доступных каталогов приложений".into());
    }
    let mut apps = Vec::new();
    for id in ids {
        let mut entry = App {
            id: id.clone(),
            name: id.clone(),
            version: String::new(),
        };
        for path in [
            format!("/user/appmeta/{id}/param.json"),
            format!("/user/app/{id}/sce_sys/param.json"),
        ] {
            let mut s = match ftp.retr_as_stream(&path) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let mut buf = Vec::new();
            Read::by_ref(&mut s)
                .take(1024 * 1024 + 1)
                .read_to_end(&mut buf)
                .map_err(err)?;
            if buf.len() > 1024 * 1024 {
                return Err("Слишком большой param.json".into());
            }
            ftp.finalize_retr_stream(s).map_err(err)?;
            if let Some(app) = parse_meta(&id, &buf) {
                entry = app;
                break;
            }
        }
        apps.push(entry);
    }
    apps.sort_by_cached_key(|a| (a.name == a.id, a.name.to_lowercase()));
    Ok(apps)
}
fn normalize(input: &str) -> Result<String, String> {
    let raw = input.trim().trim_end_matches('/');
    let s = raw
        .strip_prefix("https://github.com/")
        .unwrap_or(raw)
        .trim_end_matches(".git");
    let parts: Vec<_> = s.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|s| {
            s.is_empty()
                || s.starts_with('.')
                || !s
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
    {
        return Err(
            "Укажите github.com в формате https://github.com/автор/проект или автор/проект".into(),
        );
    }
    Ok(s.to_owned())
}
fn version(s: &str) -> Option<[u64; 4]> {
    let mut v = [0; 4];
    let s = s.trim().trim_start_matches(['v', 'V']);
    for (i, x) in s.split('.').enumerate() {
        if !x.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *v.get_mut(i)? = x.parse().ok()?;
    }
    Some(v)
}
fn compare(a: &str, b: &str) -> &'static str {
    match (version(a), version(b)) {
        (Some(a), Some(b)) if b > a => "Новая версия",
        (Some(a), Some(b)) if b == a => "Совпадает",
        (Some(_), Some(_)) => "Установлена более новая",
        _ => "Сравните версии вручную",
    }
}
fn latest(repo: &str) -> Result<Release, String> {
    let repo = normalize(repo)?;
    let c = reqwest::blocking::Client::builder()
        .user_agent(&crate::app_info::user_agent())
        .https_only(true)
        .timeout(Duration::from_secs(18))
        .build()
        .map_err(err)?;
    let r = c
        .get(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .send()
        .map_err(err)?;
    match r.status().as_u16() {
        404 => return Err("Нет стабильного релиза или репозиторий недоступен".into()),
        403 | 429 => return Err("Лимит GitHub. Повторите позже".into()),
        _ => {}
    }
    let r = r.error_for_status().map_err(err)?;
    serde_json::from_reader(r.take(4 * 1024 * 1024)).map_err(err)
}

const CHEATS: &str = "TeeKay87/HEN-Cheats-Collection";
const SAVE: &str = "earthonion/garlic-savemgr";
const MAX: u64 = 32 * 1024 * 1024;
fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(&crate::app_info::user_agent())
        .https_only(true)
        .timeout(Duration::from_secs(40))
        .build()
        .map_err(err)
}
fn get_json(path: &str) -> Result<serde_json::Value, String> {
    let r = client()?
        .get(format!("https://api.github.com/repos/{path}"))
        .send()
        .map_err(err)?
        .error_for_status()
        .map_err(err)?;
    serde_json::from_reader(r.take(12 * 1024 * 1024)).map_err(err)
}
fn bytes(ftp: &mut suppaftp::FtpStream, path: &str) -> Result<Vec<u8>, String> {
    let mut stream = ftp.retr_as_stream(path).map_err(err)?;
    let mut buf = Vec::new();
    Read::by_ref(&mut stream)
        .take(MAX + 1)
        .read_to_end(&mut buf)
        .map_err(err)?;
    if buf.len() as u64 > MAX {
        return Err("Превышен размер файла".into());
    }
    ftp.finalize_retr_stream(stream).map_err(err)?;
    Ok(buf)
}
fn hash(data: &[u8]) -> String {
    let mut h = Context::new(&SHA256);
    h.update(data);
    format!(
        "sha256:{}",
        h.finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}
fn logged(cfg: &AppConfig, path: &str, key: &str) -> String {
    FtpConsole::new(&cfg.ps5_host, cfg.ftp_port)
        .read_file_tail(path, 256 * 1024)
        .ok()
        .and_then(|s| {
            s.rsplit_once(key)
                .map(|(_, x)| x.split_whitespace().next().unwrap_or("").to_string())
        })
        .filter(|v| version(v).is_some())
        .unwrap_or_default()
}
fn tools(cfg: &AppConfig) -> Result<Report, String> {
    let mut out = Report::default();
    let daemon = logged(cfg, "/data/nexHEN/logs/daemon.txt", "[Daemon] v");
    let runner = logged(cfg, "/data/cheatrunner/logs.txt", "--- CheatRunner ");
    for (name, repo, ver) in [
        ("nexHEN", "ItsJokerZz/nexHEN", daemon),
        ("CheatRunner", "notmaj0r/CheatRunner", runner),
    ] {
        let line = match latest(repo) {
            Ok(rel) => format!(
                "Журнал   {}    /    GitHub   {}    ·    {}",
                if ver.is_empty() { "—" } else { &ver },
                rel.tag_name,
                compare(&ver, &rel.tag_name)
            ),
            Err(e) => format!("Журнал   {ver}   /   {e}"),
        };
        out.tools.push((name.into(), repo.into(), line));
    }
    let mut cache = BTreeMap::new();
    for (path, repo) in [
        ("/data/nexHEN/payloads/garlic-savemgr.elf", SAVE),
        ("/mnt/usb0/payloads/garlic-savemgr.elf", SAVE),
        (
            "/mnt/usb0/payloads/web-file-mgr-v1.19.elf",
            "owendswang/ps5-web-file-manager",
        ),
        (
            "/mnt/usb0/payloads/ftpsrv-ps5.elf",
            "ps5-payload-dev/ftpsrv",
        ),
        ("/data/ps5_autoloader/pldmgr.elf", "itsPLK/pldmgr"),
        ("/mnt/usb0/pldmgr/pldmgr.elf", "itsPLK/pldmgr"),
        (
            "/data/ps5_autoloader/shadowmountplus.elf",
            "drakmor/ShadowMountPlus",
        ),
    ] {
        let result = (|| -> Result<String, String> {
            let mut ftp = FtpConsole::new(&cfg.ps5_host, cfg.ftp_port).connect()?;
            let local = hash(&bytes(&mut ftp, path)?);
            drop(ftp);
            let releases = cache
                .entry(repo)
                .or_insert_with(|| get_json(&format!("{repo}/releases?per_page=30")))
                .as_ref()
                .map_err(err)?;
            let all = releases.as_array().ok_or("Нет списка релизов")?;
            let new = all
                .iter()
                .find(|r| r["prerelease"] == false && r["draft"] == false)
                .ok_or("Нет стабильного релиза")?;
            let tag = new["tag_name"].as_str().unwrap_or("?");
            let installed = all
                .iter()
                .find(|r| {
                    r["assets"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|a| a["digest"] == local))
                })
                .and_then(|v| v["tag_name"].as_str());
            let Some(old) = installed else {
                return Ok(format!("SHA-256 не опознан    /    GitHub   {tag}"));
            };
            if repo == SAVE && compare(old, tag) == "Новая версия" {
                let rel: Release = serde_json::from_value(new.clone()).map_err(err)?;
                if let Some(a) = rel.assets.into_iter().find(|a| {
                    a.name == "garlic-savemgr.elf"
                        && a.browser_download_url
                            .starts_with(&format!("https://github.com/{SAVE}/releases/download/"))
                        && a.size > 0
                        && a.size < MAX
                }) {
                    if let Some(d) = a
                        .digest
                        .filter(|d| d.starts_with("sha256:") && d.len() == 71)
                    {
                        out.changes.push(Change {
                            path: path.into(),
                            old: Some(local),
                            source: a.browser_download_url,
                            expected: d,
                            size: a.size,
                        });
                    }
                }
            }
            Ok(format!(
                "SHA-256   {old}    /    GitHub   {tag}    ·    {}",
                if old == tag {
                    "Совпадает"
                } else {
                    compare(old, tag)
                }
            ))
        })();
        out.tools.push((
            path.into(),
            repo.into(),
            result.unwrap_or_else(|e| format!("Нет данных · {e}")),
        ));
    }
    Ok(out)
}
fn check_game(data: &[u8], id: &str, ver: &str) -> bool {
    serde_json::from_slice::<serde_json::Value>(data).is_ok_and(|j| {
        j["id"] == id && j["version"] == ver && j["mods"].as_array().is_some_and(|v| !v.is_empty())
    })
}
fn games(cfg: &AppConfig) -> Result<Report, String> {
    let mut out = Report::default();
    let apps = scan(cfg)?;
    let index = get_json(&format!("{CHEATS}/git/trees/master?recursive=1"))?;
    if index["truncated"] != false {
        return Err("Неполный индекс GitHub".into());
    }
    let rev = "master";
    let names: Vec<_> = index["tree"]
        .as_array()
        .ok_or("Нет дерева")?
        .iter()
        .filter_map(|x| x["path"].as_str()?.strip_prefix("cheats/json/"))
        .filter(|s| {
            s.ends_with(".json")
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
        .collect();
    let mut ftp = FtpConsole::new(&cfg.ps5_host, cfg.ftp_port).connect()?;
    let mut dirs = Vec::new();
    for dir in ["/data/nexHEN/cheats/json", "/data/cheatrunner/cheats/json"] {
        match ftp.nlst(Some(dir)) {
            Ok(v) => dirs.push((dir, v)),
            Err(_) => out.games.push(format!("Недоступно   {dir}")),
        }
    }
    for app in apps
        .iter()
        .filter(|a| a.id.starts_with("PPSA") && version(&a.version).is_some())
    {
        let label = format!("{}   ·   {}   {}", app.name, app.id, app.version);
        let choices: Vec<_> = names
            .iter()
            .filter(|n| n.starts_with(&format!("{}_", app.id)))
            .collect();
        let exact: Vec<_> = choices
            .iter()
            .filter(|n| {
                n.starts_with(&format!("{}_{}_", app.id, app.version))
                    || ***n == format!("{}_{}.json", app.id, app.version)
            })
            .collect();
        if exact.is_empty() {
            out.games.push(format!(
                "{label}    /    {}",
                if choices.is_empty() {
                    "Нет в базе"
                } else {
                    "Только другие версии"
                }
            ));
            continue;
        }
        if exact.len() != 1 {
            out.games.push(format!(
                "{label}   /   Несколько вариантов, нужен ручной выбор"
            ));
            continue;
        }
        let file = ***exact.first().unwrap();
        let url = format!("https://raw.githubusercontent.com/{CHEATS}/{rev}/cheats/json/{file}");
        let mut data = Vec::new();
        client()?
            .get(&url)
            .send()
            .map_err(err)?
            .error_for_status()
            .map_err(err)?
            .take(4 * 1024 * 1024)
            .read_to_end(&mut data)
            .map_err(err)?;
        if !check_game(&data, &app.id, &app.version) {
            out.games
                .push(format!("{label}   /   Метаданные не совпали"));
            continue;
        }
        let mut states = Vec::new();
        for (dir, existing) in &dirs {
            let path = format!("{dir}/{file}");
            let old = if existing.iter().any(|s| s.rsplit('/').next() == Some(file)) {
                Some(hash(&bytes(&mut ftp, &path)?))
            } else {
                None
            };
            let digest = hash(&data);
            let target = if dir.contains("nexHEN") {
                "nexHEN"
            } else {
                "CheatRunner"
            };
            if old.as_ref() == Some(&digest) {
                states.push(format!("{target} совпадает"));
                continue;
            }
            if old.is_none()
                && existing.iter().any(|s| {
                    s.rsplit('/')
                        .next()
                        .is_some_and(|n| n.starts_with(&format!("{}_{}", app.id, app.version)))
                })
            {
                states.push(format!("{target} другая копия"));
                continue;
            }
            states.push(format!("{target} отличается"));
            out.changes.push(Change {
                path,
                old,
                source: url.clone(),
                expected: digest,
                size: data.len() as u64,
            });
        }
        out.games
            .push(format!("{label}   /   {}", states.join(", ")));
    }
    Ok(out)
}

pub fn apply(c: &Change, cfg: &AppConfig, m: &Meter) -> Result<(), String> {
    m.check().map_err(err)?;
    let mut data = Vec::new();
    client()?
        .get(&c.source)
        .send()
        .map_err(err)?
        .error_for_status()
        .map_err(err)?
        .take(MAX + 1)
        .read_to_end(&mut data)
        .map_err(err)?;
    if data.len() as u64 != c.size || hash(&data) != c.expected {
        return Err("Файл изменился. Проверьте релиз заново".into());
    }
    if c.path.ends_with(".elf") && !data.starts_with(b"\x7fELF") {
        return Err("Неверный формат".into());
    }
    let ftp = FtpConsole::new(&cfg.ps5_host, cfg.ftp_port);
    let mut conn = ftp.connect()?;
    let (dir, name) = c.path.rsplit_once('/').ok_or("Неверный путь")?;
    let stamp = chrono::Utc::now().timestamp_millis();
    let backup = config::config_dir().join("backups").join(stamp.to_string());
    std::fs::create_dir_all(&backup).map_err(err)?;
    if let Some(expected) = &c.old {
        let original = bytes(&mut conn, &c.path)?;
        if hash(&original) != *expected {
            return Err("Файл на PS5 изменился. Повторите проверку".into());
        }
        std::fs::File::create_new(backup.join(format!("{name}.bak")))
            .map_err(err)?
            .write_all(&original)
            .map_err(err)?;
    }
    std::fs::write(backup.join("path.txt"), &c.path).map_err(err)?;
    let tmp = format!("{dir}/.mx-{stamp}.part");
    let bak = format!("{dir}/.mx-{stamp}.bak");
    let local = backup.join("download.part");
    std::fs::write(&local, &data).map_err(err)?;
    drop(conn);
    ftp.upload_file(&local, &tmp, m)?;
    let mut conn = ftp.connect()?;
    if hash(&bytes(&mut conn, &tmp)?) != c.expected {
        return Err("Не совпала сумма на PS5".into());
    }
    m.check().map_err(err)?;
    if let Some(old) = &c.old {
        if hash(&bytes(&mut conn, &c.path)?) != *old {
            return Err("Файл изменился".into());
        }
        conn.rename(&c.path, &bak).map_err(err)?;
    } else if conn
        .nlst(Some(dir))
        .map_err(err)?
        .iter()
        .any(|n| n.rsplit('/').next() == Some(name))
    {
        return Err("Файл уже появился".into());
    }
    if let Err(e) = conn.rename(&tmp, &c.path) {
        if c.old.is_some() {
            conn.rename(&bak, &c.path)
                .map_err(|e| format!("Нужен откат из {bak} · {e}"))?;
        }
        return Err(err(e));
    }
    let _ = std::fs::remove_file(local);
    Ok(())
}
impl Updates {
    pub fn receive(&mut self, Event::Done(r): Event) {
        self.busy = false;
        self.confirm = None;
        match r {
            Ok(report) => {
                self.info = format!("Предложений   {}", report.changes.len());
                self.report = report
            }
            Err(e) => self.info = e,
        }
    }
}
impl Ps5MxApp {
    pub(super) fn update_center(&mut self, ui: &mut egui::Ui) {
        let u = &mut self.updates;
        let idle = self.active.is_none() && self.pending.is_empty() && !u.busy;
        ui.horizontal_wrapped(|ui| {
            for (games, label) in [(false, "Проверить ELF"), (true, "Проверить читы PS5")]
            {
                if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
                    u.cheats = games;
                    u.busy = true;
                    u.confirm = None;
                    u.report = Report::default();
                    u.info = "Чтение FTP и GitHub…".into();
                    let cfg = self.cfg.clone();
                    let tx = self.bg_tx.clone();
                    thread::spawn(move || {
                        let r = if games {
                            self::games(&cfg)
                        } else {
                            tools(&cfg)
                        };
                        let _ = tx.send(BgMsg::Update(Event::Done(r)));
                    });
                }
            }
            if u.busy {
                ui.spinner();
            }
            ui.small(&u.info);
        });
        if u.cheats {
            ui.label("TeeKay87   /   JSON для PPSA с точным ID и версией. Совпадение не гарантирует стабильность игры.");
        } else {
            ui.label("Проверка известных путей на SSD и USB. Версии из журнала относятся к последнему запуску. Системные ELF и автозагрузка доступны только для сверки.");
        }
        let mut queue = None;
        for c in &u.report.changes {
            ui.separator();
            ui.label(&c.path);
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(if c.old.is_some() {
                        "Сравнить и заменить…"
                    } else {
                        "Добавить файл…"
                    }),
                )
                .clicked()
            {
                u.confirm = Some(c.clone());
            }
        }
        if let Some(c) = u.confirm.clone() {
            ui.colored_label(
                ui_theme::WARN,
                format!("{}   ·   {}", c.path, format_bytes(c.size)),
            );
            ui.label("Закройте игру и утилиту. Исходный файл будет сохранён на ПК и PS5. Запуска после копирования нет.");
            if ui
                .add_enabled(idle, egui::Button::new("Подтверждаю копирование"))
                .clicked()
            {
                queue = Some(Job::Github(c));
                u.confirm = None;
                u.report = Report::default();
                u.info = "После передачи повторите проверку".into();
            }
            if ui.button("Отмена").clicked() {
                u.confirm = None;
            }
        }
        for (name, repo, line) in &u.report.tools {
            ui.separator();
            ui.strong(name);
            ui.horizontal_wrapped(|ui| {
                ui.label(line);
                ui.hyperlink_to("Релизы", format!("https://github.com/{repo}/releases"));
            });
        }
        for g in &u.report.games {
            ui.separator();
            ui.label(g);
        }
        if let Some(j) = queue {
            self.enqueue(j);
        }
    }
}
#[test]
#[ignore]
fn live_reports() {
    let c = AppConfig::default();
    let r = tools(&c).unwrap();
    for (a, _, msg) in r.tools {
        println!("{a}   {msg}");
    }
    println!("tools changes {}", r.changes.len());
    let g = games(&c).unwrap();
    println!("games {} changes {}", g.games.len(), g.changes.len());
    for game in g.games {
        if !game.contains("Нет в базе") {
            println!("{game}");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert_eq!(compare("00.017.000", "v0.18.0"), "Новая версия");
        assert_eq!(compare("", "1.2"), "Сравните версии вручную");
        assert_eq!(compare("1.2", "v1.2.0"), "Совпадает");
        assert!(version("1.0-beta").is_none());
    }
    #[test]
    fn urls() {
        assert!(normalize("https://evil.example/owner/repo").is_err());
        assert!(normalize("foo/..").is_err());
        assert_eq!(normalize("https://github.com/foo/bar/").unwrap(), "foo/bar");
    }
    #[test]
    #[ignore]
    fn live_inventory() {
        let c = AppConfig::default();
        let v = scan(&c).unwrap();
        println!(
            "metadata {} with versions {}",
            v.len(),
            v.iter().filter(|a| !a.version.is_empty()).count()
        );
        assert!(!v.is_empty());
    }
}

#[test]
#[ignore]
fn github_smoke() {
    let release = latest("veeso/termscp").unwrap();
    assert!(!release.tag_name.is_empty());
    println!(
        "GitHub {} assets {}",
        release.tag_name,
        release.assets.len()
    );
}
