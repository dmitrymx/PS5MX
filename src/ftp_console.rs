use crate::transfer::Meter;
use chrono::{DateTime, Utc};
use std::path::PathBuf;
use std::{io::Read, net::ToSocketAddrs, time::Duration};
use suppaftp::FtpStream;

pub struct FtpConsole {
    host: String,
    port: u16,
}

#[derive(Clone, Debug)]
pub struct RemoteEntry {
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
}

pub const LOG_PATHS: &[(&str, &str)] = &[
    ("nexHEN daemon", "/data/nexHEN/logs/daemon.txt"),
    ("nexHEN bootstrapper", "/data/nexHEN/logs/bootstrapper.txt"),
    ("nexHEN shellui", "/data/nexHEN/logs/shellui.txt"),
    ("Leonida loader", "/data/leonida/logs/loader.log"),
    ("Leonida menu", "/data/leonida/logs/menu.log"),
    ("kstuff p3", "/data/kstuff_p3.log"),
];

pub const SAFE_PKG_DIR: &str = "/data/nexHEN/pkgs";

pub const BOOKMARKS: &[(&str, &str)] = &[
    ("PKG очередь", "/data/nexHEN/pkgs"),
    ("nexHEN логи", "/data/nexHEN/logs"),
    ("USB jailbreak", "/mnt/usb0"),
    ("USB pldmgr", "/mnt/usb0/pldmgr"),
    ("Leonida", "/data/leonida/logs"),
    ("autoload SSD", "/data/ps5_autoloader"),
];

/// ftpsrv отвечает на `SELF` кодом 226; расшифровка включается снова после двух переключений.
fn disable_ftpsrv_self_decrypt(ftp: &mut FtpStream) -> Result<(), String> {
    use suppaftp::Status;
    const EXPECTED: &[Status] = &[Status::CommandOk, Status::ClosingDataConnection];
    for _ in 0..2 {
        let response = ftp.custom_command("SELF", EXPECTED).map_err(err)?;
        let text = response.as_string().map_err(err)?;
        if text.contains("transfer mode disabled") || text.contains("SELF2ELF transfer mode disabled")
        {
            return Ok(());
        }
        if text.contains("transfer mode enabled") || text.contains("SELF2ELF transfer mode enabled")
        {
            continue;
        }
        return Err(format!("Неожиданный ответ SELF: {text}"));
    }
    Err("FTP: не удалось отключить SELF→ELF (сырые байты)".into())
}

pub fn parent_dir(path: &str) -> Option<String> {
    let p = path.trim_end_matches('/');
    if p.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 1 {
        return Some("/".to_string());
    }
    parts.pop();
    Some(format!("/{}", parts.join("/")))
}

impl FtpConsole {
    pub fn new(host: &str, port: u16) -> Self {
        Self {
            host: host.trim().to_string(),
            port,
        }
    }

    pub(crate) fn connect(&self) -> Result<FtpStream, String> {
        let addr = format!("{}:{}", self.host, self.port);

        let socket = addr
            .to_socket_addrs()
            .map_err(err)?
            .next()
            .ok_or("Адрес FTP")?;
        let mut ftp = FtpStream::connect_timeout(socket, Duration::from_secs(8))
            .map_err(err)?
            .passive_stream_builder(|address| {
                let socket = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(8))
                    .map_err(suppaftp::FtpError::ConnectionError)?;
                configure(&socket).map_err(suppaftp::FtpError::ConnectionError)?;
                Ok(socket)
            });
        configure(ftp.get_ref()).map_err(err)?;
        ftp.set_passive_nat_workaround(true);
        ftp.login("anonymous", "ps5mx@local").map_err(err)?;
        ftp.transfer_type(suppaftp::types::FileType::Binary)
            .map_err(err)?;
        // ftpsrv по умолчанию расшифровывает SELF при RETR — для ELF/PKG нужны сырые байты.
        if ftp
            .get_welcome_msg()
            .is_some_and(|s| s.contains("Welcome to ftpsrv.elf"))
        {
            disable_ftpsrv_self_decrypt(&mut ftp)?;
        }
        Ok(ftp)
    }
    pub fn list_dir(&self, remote_dir: &str) -> Result<Vec<RemoteEntry>, String> {
        validate(remote_dir)?;
        let mut ftp = self.connect()?;
        ftp.cwd(remote_dir).map_err(err)?;
        let base = remote_dir.trim_end_matches('/');
        let mut out = Vec::new();
        let list = ftp.list(None);
        if let Ok(lines) = &list {
            for line in lines {
                if let Ok(file) = suppaftp::list::File::try_from(line) {
                    let name = file.name();
                    if !safe(name) {
                        continue;
                    }
                    out.push(RemoteEntry {
                        path: format!("{base}/{name}"),
                        size: file.size() as u64,
                        is_dir: file.is_directory(),
                    });
                }
            }
        }
        if out.is_empty() && !list.is_ok_and(|v| v.is_empty()) {
            for name in ftp.nlst(None).map_err(err)? {
                let name = name.rsplit('/').next().unwrap_or("");
                if !safe(name) {
                    continue;
                }
                let size = ftp.size(name);
                out.push(RemoteEntry {
                    path: format!("{base}/{name}"),
                    is_dir: size.is_err(),
                    size: size.unwrap_or_default() as u64,
                });
            }
        }
        out.sort_by_cached_key(|e| (!e.is_dir, e.path.to_lowercase()));
        Ok(out)
    }
    pub fn read_file_tail(&self, path: &str, max: usize) -> Result<String, String> {
        let mut ftp = self.connect()?;
        if let Ok(size) = ftp.size(path) {
            if size > max {
                let _ = ftp.resume_transfer(size - max);
            }
        }
        let mut stream = ftp.retr_as_stream(path).map_err(err)?;
        let mut buf = Vec::new();
        let mut block = [0; 32768];
        loop {
            let n = stream.read(&mut block).map_err(err)?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&block[..n]);
            if buf.len() > max {
                buf.drain(..buf.len() - max);
            }
        }
        ftp.finalize_retr_stream(stream).map_err(err)?;
        Ok(String::from_utf8_lossy(&buf).into_owned())
    }
    pub fn upload_file(&self, local: &PathBuf, remote: &str, m: &Meter) -> Result<(), String> {
        validate(remote)?;
        let (dir, name) = remote.rsplit_once('/').ok_or("Путь FTP")?;
        if !safe(name) {
            return Err("Имя файла".into());
        }
        let mut file = std::fs::File::open(local).map_err(err)?;
        m.set_size(file.metadata().map_err(err)?.len());
        let mut ftp = self.connect()?;
        ftp.cwd(if dir.is_empty() { "/" } else { dir })
            .map_err(err)?;
        let tmp = format!("{name}.{}.ps5mx.part", Utc::now().timestamp_millis());
        let ensure_free = |ftp: &mut FtpStream| -> Result<(), String> {
            if ftp.nlst(None).map_err(err)?.iter().any(|entry| {
                let v = entry.rsplit('/').next().unwrap_or("");
                v.eq_ignore_ascii_case(name) || v.eq_ignore_ascii_case(&tmp)
            }) {
                return Err(format!("Уже существует {name} или {tmp}"));
            }
            Ok(())
        };
        ensure_free(&mut ftp)?;
        m.check().map_err(err)?;
        let mut stream = ftp.put_with_stream(&tmp).map_err(err)?;
        m.copy(&mut file, &mut stream)?;
        ftp.finalize_put_stream(stream).map_err(err)?;
        if let Ok(n) = ftp.size(&tmp) {
            m.compare(n as u64)?;
        }
        m.check().map_err(err)?;
        ftp.rename(tmp.as_str(), name)
            .map_err(|e| format!("{tmp} — {e}"))?;
        Ok(())
    }
    pub fn download_file(&self, remote: &str, local: &PathBuf, m: &Meter) -> Result<(), String> {
        validate(remote)?;
        let mut ftp = self.connect()?;
        if let Ok(n) = ftp.size(remote) {
            m.set_size(n as u64);
        }
        let mut temp = local.as_os_str().to_owned();
        temp.push(format!(".{}.ps5mx.part", Utc::now().timestamp_millis()));
        let mut stream = ftp.retr_as_stream(remote).map_err(err)?;
        let mut file = std::fs::File::create_new(&temp).map_err(err)?;
        m.copy(&mut stream, &mut file)?;
        ftp.finalize_retr_stream(stream).map_err(err)?;
        file.sync_all().map_err(err)?;
        drop(file);
        m.check().map_err(err)?;
        std::fs::rename(temp, local).map_err(err)
    }
    pub fn delete_file(&self, remote_path: &str) -> Result<(), String> {
        let mut ftp = self.connect()?;
        ftp.rm(remote_path)
            .map_err(|e| format!("rm {remote_path}: {e}"))?;
        let _ = ftp.quit();
        Ok(())
    }
}
fn safe(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\r', '\n', '\0'])
}
fn validate(path: &str) -> Result<(), String> {
    if !path.starts_with('/') || path.contains(['\r', '\n', '\0']) {
        Err("Укажите абсолютный путь FTP".into())
    } else {
        Ok(())
    }
}

fn allow_recursive_delete(path: &str) -> Result<(), String> {
    let p = path.trim_end_matches('/');
    if p.is_empty() || p == "/" {
        return Err("Нельзя удалить корень FTP".into());
    }
    let depth = p.split('/').filter(|s| !s.is_empty()).count();
    if depth < 2 {
        return Err("Слишком общий путь для удаления".into());
    }
    const BLOCKED: &[&str] = &[
        "/data/nexHEN",
        "/data/ps5_autoloader",
        "/data/pldmgr",
        "/mnt/usb0",
        "/user",
        "/data",
        "/mnt",
    ];
    if BLOCKED.iter().any(|b| p == *b) {
        return Err(format!("Запрещено удалять каталог {p} целиком"));
    }
    Ok(())
}
fn err(e: impl std::fmt::Display) -> String {
    format!("FTP · {e}")
}
fn configure(s: &std::net::TcpStream) -> std::io::Result<()> {
    let t = Some(Duration::from_secs(30));
    s.set_read_timeout(t)?;
    s.set_write_timeout(t)
}
pub fn default_download_dir() -> PathBuf {
    crate::config::config_dir().join("downloads")
}

pub fn stamp_file_name(prefix: &str) -> String {
    let now: DateTime<Utc> = Utc::now();
    format!("{}_{}.txt", prefix, now.format("%Y%m%d-%H%M%S"))
}

impl FtpConsole {
    pub fn remove_one(&self, path: &str, dir: bool) -> Result<(), String> {
        validate(path)?;
        if path.split('/').skip(1).any(|s| !safe(s)) {
            return Err("Проверьте путь".into());
        }
        if dir {
            self.remove_tree(path)
        } else {
            self.delete_file(path)
        }
    }

    /// Рекурсивное удаление каталога (оборванные `.ps5mx-*.part` и т.п.).
    pub fn remove_tree(&self, remote_root: &str) -> Result<(), String> {
        let root = remote_root.trim_end_matches('/');
        validate(root)?;
        allow_recursive_delete(root)?;
        let mut ftp = self.connect()?;
        Self::rmtree_inner(&mut ftp, root)?;
        let _ = ftp.quit();
        Ok(())
    }

    fn rmtree_inner(ftp: &mut FtpStream, path: &str) -> Result<(), String> {
        if path.split('/').skip(1).any(|s| !safe(s)) {
            return Err("Проверьте путь".into());
        }
        let lines = ftp.list(Some(path)).map_err(err)?;
        for line in lines {
            if line.starts_with("total ") {
                continue;
            }
            let f = suppaftp::list::File::try_from(line.as_str())
                .map_err(|_| format!("Не удалось прочитать LIST: {line}"))?;
            let name = f.name();
            if name == "." || name == ".." || !safe(name) {
                continue;
            }
            if line.starts_with('l') {
                return Err(format!("Ссылка не поддерживается: {name}"));
            }
            let child = format!("{path}/{name}");
            if f.is_directory() {
                Self::rmtree_inner(ftp, &child)?;
            } else {
                ftp.rm(&child).map_err(err)?;
            }
        }
        ftp.rmdir(path).map_err(err)
    }
    pub fn tree(&self, local: &PathBuf, remote: &str, up: bool, m: &Meter) -> Result<(), String> {
        use std::fs;
        use std::sync::atomic::Ordering::Relaxed;
        validate(remote)?;
        if remote.split('/').skip(1).any(|s| !safe(s)) {
            return Err("Недопустимый путь".into());
        }
        let mut ftp = self.connect()?;
        let mut dirs = vec![String::new()];
        let mut files = Vec::new();
        let mut total = 0u64;
        if up {
            for entry in walkdir::WalkDir::new(local)
                .follow_links(false)
                .follow_root_links(false)
            {
                m.check().map_err(err)?;
                let e = entry.map_err(err)?;
                let meta = fs::symlink_metadata(e.path()).map_err(err)?;
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return Err(format!("Ссылка или облачный файл: {}", e.path().display()));
                    }
                }
                if e.depth() == 0 {
                    continue;
                }
                let rel = e
                    .path()
                    .strip_prefix(local)
                    .map_err(err)?
                    .to_str()
                    .ok_or("Недопустимое имя")?
                    .replace('\\', "/");
                if rel.split('/').any(|s| !safe(s)) {
                    return Err("Недопустимое имя".into());
                }
                if meta.is_dir() {
                    dirs.push(rel)
                } else if meta.is_file() {
                    total += meta.len();
                    files.push((rel, meta.len()));
                } else {
                    return Err("Особый файл".into());
                }
            }
        } else {
            let mut i = 0;
            while i < dirs.len() {
                m.check().map_err(err)?;
                let prefix = if i == 0 {
                    String::new()
                } else {
                    format!("{}/", dirs[i])
                };
                if prefix.matches('/').count() > 80 {
                    return Err("Слишком глубокий каталог".into());
                }
                ftp.cwd(format!("{remote}/{}", dirs[i])).map_err(err)?;
                for line in ftp.list(None).map_err(err)? {
                    if line.starts_with("total ") {
                        continue;
                    }
                    let f = suppaftp::list::File::try_from(&line)
                        .map_err(|_| format!("Не удалось прочитать LIST: {line}"))?;
                    let name = f.name();
                    if name == "." || name == ".." {
                        continue;
                    }
                    if !super::panes::valid_leaf(name) || line.starts_with('l') {
                        return Err(format!("Неподдерживаемое имя или ссылка: {name}"));
                    }
                    let rel = format!("{prefix}{name}");
                    if f.is_directory() {
                        dirs.push(rel)
                    } else {
                        let size = f.size() as u64;
                        total += size;
                        files.push((rel, size));
                    }
                }
                i += 1;
            }
        }
        m.set_size(total);
        let stamp = format!(
            ".ps5mx-{}-{}.part",
            std::process::id(),
            Utc::now().timestamp_millis()
        );
        let pc = if up {
            local.clone()
        } else {
            local.with_file_name(&stamp)
        };
        let (parent, leaf) = remote.rsplit_once('/').ok_or("Путь")?;
        let dest = if up {
            format!("{parent}/{stamp}")
        } else {
            remote.into()
        };
        let check_free = |ftp: &mut FtpStream| -> Result<(), String> {
            ftp.cwd(if parent.is_empty() { "/" } else { parent })
                .map_err(err)?;
            if ftp.nlst(None).map_err(err)?.iter().any(|e| {
                e.rsplit('/')
                    .next()
                    .is_some_and(|x| x.eq_ignore_ascii_case(leaf))
            }) {
                return Err("Папка уже существует".into());
            }
            Ok(())
        };
        if up {
            check_free(&mut ftp)?;
        } else if local.exists() {
            return Err("Папка уже существует".into());
        }
        let dir_count = dirs.len();
        for (di, d) in dirs.into_iter().enumerate() {
            *m.phase.lock().unwrap() = format!("Создание папок   {} / {dir_count}", di + 1);
            m.check().map_err(err)?;
            if up {
                ftp.mkdir(if d.is_empty() {
                    dest.clone()
                } else {
                    format!("{dest}/{d}")
                })
                .map_err(err)?;
            } else {
                fs::create_dir(pc.join(d)).map_err(err)?;
            }
        }
        let count = files.len();
        for (idx, (rel, n)) in files.into_iter().enumerate() {
            *m.phase.lock().unwrap() = format!("Копирование   {} / {count}    ·    {rel}", idx + 1);
            m.check().map_err(err)?;
            let before = m.bytes.load(Relaxed);
            let path = format!("{dest}/{rel}");
            let file = pc.join(&rel);
            if up {
                let mut r = fs::File::open(file).map_err(err)?;
                let mut w = ftp.put_with_stream(&path).map_err(err)?;
                m.chunk(&mut r, &mut w)?;
                ftp.finalize_put_stream(w).map_err(err)?;
                let check = |ftp: &mut FtpStream, p: &str| -> Result<(), String> {
                    let actual = ftp.size(p).map_err(err)? as u64;
                    if actual != n {
                        return Err(format!(
                            "{rel} · ПК {n} байт, FTP {actual}. Передача остановлена"
                        ));
                    }
                    Ok(())
                };
                check(&mut ftp, &path)?;
            } else {
                let mut r = ftp.retr_as_stream(&path).map_err(err)?;
                let mut w = fs::File::create_new(file).map_err(err)?;
                m.chunk(&mut r, &mut w)?;
                ftp.finalize_retr_stream(r).map_err(err)?;
            }
            if m.bytes.load(Relaxed) - before != n {
                return Err(format!("Размер не совпал: {rel}"));
            }
        }
        m.verify()?;
        m.check().map_err(err)?;
        if up {
            check_free(&mut ftp)?;
            ftp.rename(dest.as_str(), remote).map_err(err)?;
        } else {
            fs::rename(pc, local).map_err(err)?;
        }
        Ok(())
    }
}
#[test]
#[ignore]
fn tree_local_test() {
    let dir = PathBuf::from(std::env::var("MX_TEST_DIR").unwrap());
    let src = dir.join("src");
    let dst = dir.join("dst");
    std::fs::create_dir_all(src.join("nested/empty")).unwrap();
    std::fs::write(src.join("nested/тест 1.bin"), [1, 2, 0, 4]).unwrap();
    std::fs::write(src.join("a"), []).unwrap();
    let ftp = FtpConsole::new(
        "127.0.0.1",
        std::env::var("MX_TEST_PORT").unwrap().parse().unwrap(),
    );
    ftp.tree(&src, "/demo", true, &Meter::default()).unwrap();
    assert!(ftp.tree(&src, "/demo", true, &Meter::default()).is_err());
    ftp.tree(&dst, "/demo", false, &Meter::default()).unwrap();
    assert_eq!(
        std::fs::read(dst.join("nested/тест 1.bin")).unwrap(),
        [1, 2, 0, 4]
    );
    assert!(dst.join("nested/empty").is_dir());
    ftp.remove_tree("/demo").unwrap();
}

#[test]
#[ignore]
fn live_original_bytes() {
    let mut f = FtpConsole::new("192.168.1.170", 2121).connect().unwrap();
    let p = std::env::var("MX_CHECK_FILE").unwrap();
    let n = f.size(&p).unwrap();
    assert_eq!(n, 32842509);
    let mut r = f.retr_as_stream(&p).unwrap();
    let mut b = vec![];
    r.read_to_end(&mut b).unwrap();
    f.finalize_retr_stream(r).unwrap();
    assert!(b == std::fs::read(std::env::var("MX_LOCAL_FILE").unwrap()).unwrap());
}
