#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_info;
mod app_update;
mod config;
mod panes;
mod transfer;
mod updates;
mod workspace;
use std::collections::VecDeque;
use transfer::{Active, Job};
mod ftp_console;
mod klog;
mod library;
mod nexhen;
mod ports;
mod ui_theme;

use config::AppConfig;
use eframe::egui;
use ftp_console::{
    default_download_dir, parent_dir, stamp_file_name, FtpConsole, BOOKMARKS, LOG_PATHS,
    SAFE_PKG_DIR,
};
use library::{scan_pkgs, PkgEntry};
use nexhen::{
    format_bytes, item_fraction, item_progress, send_elf, NexHenClient, QueueItem, QueueState,
};
use ports::PortProbe;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use ui_theme::{
    draw_logo, outline_button, primary_button, progress_bar, section_heading, state_color, ACCENT,
    ERR, OK, SURFACE2,
};

enum BgMsg {
    AppUpdate(Result<app_update::UpdateInfo, String>),
    Update(updates::Event),
    StateOk(QueueState),
    StateErr(String),
    Finished(Result<(), String>),
    Polled(String, u16, Result<QueueState, String>),
    RouterMsg(String),
    ScanDone(Vec<PkgEntry>),
    FtpLogText(String),
    FtpList(
        String,
        String,
        Result<Vec<ftp_console::RemoteEntry>, String>,
    ),
    Removed(Result<(), String>),
    FtpAction(String),
    Ports(PortProbe),
    KlogText(String),
}

struct Ps5MxApp {
    panes: panes::Browser,
    updates: updates::Updates,
    cfg: AppConfig,
    host_edit: String,
    pkg_port_edit: String,
    elf_port_edit: String,
    games_edit: String,
    add_target_edit: String,

    queue: Option<QueueState>,
    last_state_err: Option<String>,
    last_action: String,
    connected: bool,

    library: Vec<PkgEntry>,
    library_filter: String,
    selected_pkg: Option<usize>,

    bg_tx: Sender<BgMsg>,
    bg_rx: Receiver<BgMsg>,

    pending: VecDeque<Job>,
    active: Option<Active>,
    paused: bool,
    history: VecDeque<(Job, String, bool)>,
    polling: bool,
    listing: bool,
    search: String,
    confirm: Option<String>,
    close_prompt: bool,
    ftp_edit: String,
    kl_edit: String,
    poll_edit: String,
    poll_at: Instant,

    tab: Tab,

    ftp_dir_edit: String,
    ftp_log_view: String,
    ftp_remote_list: Vec<ftp_console::RemoteEntry>,
    ports: Option<PortProbe>,

    app_update_busy: bool,
    app_update: Option<Result<app_update::UpdateInfo, String>>,
    app_update_err: Option<String>,
    app_update_auto_check: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Monitor,
    Library,
    Tools,
    Ftp,
    Updates,
    Settings,
    About,
}

impl Default for Ps5MxApp {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        let cfg = AppConfig::load();
        let host_edit = cfg.ps5_host.clone();
        let pkg_port_edit = cfg.pkg_port.to_string();
        let elf_port_edit = cfg.elf_port.to_string();
        let games_edit = cfg.games_dir.clone();
        Self {
            panes: panes::Browser::default(),
            updates: updates::Updates::default(),
            ftp_edit: cfg.ftp_port.to_string(),
            kl_edit: cfg.klog_port.to_string(),
            poll_edit: cfg.poll_interval_ms.to_string(),
            cfg,
            host_edit,
            pkg_port_edit,
            elf_port_edit,
            games_edit,
            add_target_edit: String::new(),
            queue: None,
            last_state_err: None,
            last_action: String::new(),
            connected: false,
            library: Vec::new(),
            library_filter: String::new(),
            selected_pkg: None,
            bg_tx: tx,
            bg_rx: rx,
            pending: VecDeque::new(),
            active: None,
            paused: false,
            history: VecDeque::new(),
            polling: false,
            listing: false,
            search: String::new(),
            confirm: None,
            close_prompt: false,
            poll_at: Instant::now() - Duration::from_secs(61),
            tab: Tab::Dashboard,
            ftp_dir_edit: SAFE_PKG_DIR.to_string(),
            ftp_log_view: String::new(),
            ftp_remote_list: Vec::new(),
            ports: None,
            app_update_busy: false,
            app_update: None,
            app_update_err: None,
            app_update_auto_check: false,
        }
    }
}

impl Ps5MxApp {
    fn apply_settings_from_ui(&mut self) {
        if self.active.is_some()
            || self.updates.busy
            || !self.pending.is_empty()
            || self.listing
            || self.confirm.is_some()
        {
            self.last_action = "Дождитесь окончания операций".into();
            return;
        }
        let (Ok(pkg), Ok(elf), Ok(ftp), Ok(kl), Ok(ms)) = (
            self.pkg_port_edit.parse::<u16>(),
            self.elf_port_edit.parse::<u16>(),
            self.ftp_edit.parse::<u16>(),
            self.kl_edit.parse::<u16>(),
            self.poll_edit.parse::<u64>(),
        ) else {
            self.last_action = "Проверьте порты и интервал".into();
            return;
        };
        if [pkg, elf, ftp, kl].contains(&0)
            || self.host_edit.trim().parse::<std::net::Ipv4Addr>().is_err()
            || !(1000..=60000).contains(&ms)
        {
            self.last_action = "Проверьте IPv4, порты и интервал 1000–60000 мс".into();
            return;
        }
        if self.cfg.ps5_host != self.host_edit.trim()
            || self.cfg.ftp_port != ftp
            || self.cfg.pkg_port != pkg
        {
            self.history.clear();
            self.paused = false;
        }
        self.cfg.ftp_port = ftp;
        self.cfg.klog_port = kl;
        self.cfg.poll_interval_ms = ms;
        self.connected = false;
        self.queue = None;
        self.ports = None;
        self.ftp_remote_list.clear();
        self.panes = Default::default();
        self.updates = Default::default();
        self.library.clear();
        self.selected_pkg = None;
        self.last_action = "Настройки сохранены".into();
        self.cfg.ps5_host = self.host_edit.trim().to_string();
        if let Ok(p) = self.pkg_port_edit.trim().parse() {
            self.cfg.pkg_port = p;
        }
        if let Ok(p) = self.elf_port_edit.trim().parse() {
            self.cfg.elf_port = p;
        }
        self.cfg.games_dir = self.games_edit.trim().to_string();
        self.cfg.save();
    }

    fn spawn_poll(&mut self) {
        if self.polling {
            return;
        }
        self.polling = true;
        let tx = self.bg_tx.clone();
        let host = self.cfg.ps5_host.clone();
        let port = self.cfg.pkg_port;
        thread::spawn(move || {
            let c = NexHenClient::new(&host, port);
            let _ = tx.send(BgMsg::Polled(host, port, c.fetch_state()));
        });
    }

    fn spawn_ports(&self) {
        let tx = self.bg_tx.clone();
        let host = self.cfg.ps5_host.clone();
        let ftp = self.cfg.ftp_port;
        thread::spawn(move || {
            let p = ports::probe_host(&host, ftp);
            let _ = tx.send(BgMsg::Ports(p));
        });
    }

    fn spawn_scan(&self) {
        let tx = self.bg_tx.clone();
        let dir = self.cfg.games_dir.clone();
        thread::spawn(move || {
            let v = scan_pkgs(std::path::Path::new(&dir), 6);
            let _ = tx.send(BgMsg::ScanDone(v));
        });
    }

    fn enqueue(&mut self, j: Job) {
        if self.pending.contains(&j) || self.active.as_ref().is_some_and(|a| a.job == j) {
            self.last_action = "Уже в очереди".into();
            return;
        }
        if !matches!(
            j,
            Job::FolderUp(..) | Job::Up(..) | Job::FolderDown(..) | Job::Down(..)
        ) || self.tab != Tab::Ftp
        {
            self.tab = Tab::Monitor;
        }
        self.pending.push_back(j);
    }
    fn next_job(&mut self) {
        if self.active.is_some() || self.paused {
            return;
        }
        if matches!(self.pending.front(), Some(Job::Pkg(_)))
            && self.connected
            && self.has_remote_uploading()
        {
            return;
        }
        let Some(job) = self.pending.pop_front() else {
            return;
        };
        let active = Active::new(job.clone());
        let meter = active.m.clone();
        self.active = Some(active);
        let cfg = self.cfg.clone();
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            let result = std::panic::catch_unwind(|| job.run(cfg, meter))
                .unwrap_or_else(|_| Err("Сбой потока передачи".into()));
            let _ = tx.send(BgMsg::Finished(result));
        });
    }
    fn has_remote_uploading(&self) -> bool {
        self.queue.as_ref().is_some_and(|q| {
            q.items
                .iter()
                .any(|i| i.state.as_deref() == Some("uploading"))
        })
    }

    fn queue_action<F>(&mut self, label: &str, f: F)
    where
        F: FnOnce(&NexHenClient) -> Result<QueueState, String> + Send + 'static,
    {
        let tx = self.bg_tx.clone();
        let host = self.cfg.ps5_host.clone();
        let port = self.cfg.pkg_port;
        let label = label.to_string();
        let label_err = label.clone();
        thread::spawn(move || {
            let c = NexHenClient::new(&host, port);
            match f(&c) {
                Ok(s) => {
                    let _ = tx.send(BgMsg::StateOk(s));
                }
                Err(e) => {
                    let _ = tx.send(BgMsg::StateErr(format!("{}: {}", label_err, e)));
                }
            }
        });
        self.last_action = label;
    }

    fn drain_bg(&mut self) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BgMsg::AppUpdate(r) => {
                    self.app_update_busy = false;
                    self.app_update = Some(r);
                }
                BgMsg::Update(e) => self.updates.receive(e),
                BgMsg::StateOk(s) => {
                    self.connected = true;
                    self.last_state_err = None;
                    self.queue = Some(s);
                }
                BgMsg::StateErr(e) => {
                    self.connected = false;
                    self.last_state_err = Some(e);
                }
                BgMsg::Polled(host, port, result) => {
                    self.polling = false;
                    if host != self.cfg.ps5_host || port != self.cfg.pkg_port {
                        continue;
                    }
                    self.connected = result.is_ok();
                    match result {
                        Ok(q) => {
                            self.queue = Some(q);
                            self.last_state_err = None;
                        }
                        Err(e) => self.last_state_err = Some(e),
                    }
                }
                BgMsg::Finished(result) => {
                    if let Some(a) = self.active.take() {
                        let ok = result.is_ok();
                        if !ok {
                            self.paused = true
                        }
                        self.last_action = result
                            .err()
                            .unwrap_or_else(|| format!("Подтверждено · {}", a.job.label()));
                        if ok && matches!(a.job, Job::FolderDown(..) | Job::Down(..)) {
                            self.panes.refresh();
                        }
                        if ok && matches!(a.job, Job::FolderUp(..) | Job::Up(..)) {
                            self.list_ftp(self.ftp_dir_edit.clone());
                        }
                        self.history.push_front((
                            a.job,
                            format!(
                                "{}   {}",
                                chrono::Local::now().format("%H:%M:%S"),
                                self.last_action
                            ),
                            ok,
                        ));
                        self.history.truncate(50);
                        self.spawn_poll();
                    }
                }
                BgMsg::RouterMsg(m) => self.last_action = m,
                BgMsg::ScanDone(v) => {
                    self.selected_pkg = None;
                    self.library = v;
                    self.last_action = format!("Найдено .pkg: {}", self.library.len());
                }
                BgMsg::FtpLogText(t) => {
                    self.ftp_log_view = t;
                }
                BgMsg::FtpList(host, dir, v) => {
                    self.listing = false;
                    if host == self.cfg.ps5_host {
                        match v {
                            Ok(entries) => {
                                self.ftp_dir_edit = dir;
                                self.panes.ready = true;
                                self.ftp_remote_list = entries;
                                self.search.clear();
                                self.last_action =
                                    format!("FTP · объектов {}", self.ftp_remote_list.len());
                            }
                            Err(e) => {
                                self.ftp_remote_list.clear();
                                self.last_action = e;
                            }
                        }
                    }
                }
                BgMsg::Removed(res) => {
                    self.listing = false;
                    match res {
                        Ok(()) => {
                            self.list_ftp(self.ftp_dir_edit.clone());
                        }
                        Err(e) => self.last_action = e,
                    }
                }
                BgMsg::FtpAction(m) => self.last_action = m,
                BgMsg::Ports(p) => self.ports = Some(p),
                BgMsg::KlogText(t) => self.ftp_log_view = t,
            }
        }
    }

    fn spawn_klog(&self) {
        let tx = self.bg_tx.clone();
        let host = self.cfg.ps5_host.clone();
        let port = self.cfg.klog_port;
        thread::spawn(move || match klog::fetch_tail(&host, port, 96 * 1024) {
            Ok(t) => {
                let _ = tx.send(BgMsg::KlogText(t));
            }
            Err(e) => {
                let _ = tx.send(BgMsg::FtpAction(e));
            }
        });
    }
}

impl Ps5MxApp {
    fn ui_monitor(&mut self, ui: &mut egui::Ui) {
        self.local_queue(ui);
        section_heading(ui, "Установка на PS5", Some("Данные nexHEN"));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Обновить").clicked() {
                self.spawn_poll();
            }
            if ui.button("Очистить завершённые").clicked() {
                self.queue_action("clear", |c| c.clear_finished());
            }
            let del = self
                .queue
                .as_ref()
                .and_then(|q| q.delete_after)
                .unwrap_or(false);
            let label = if del {
                "✓ Удалять .pkg после установки"
            } else {
                "Удалять .pkg после установки (выкл)"
            };
            if ui.button(label).clicked() {
                self.queue_action("toggle-delete", |c| c.toggle_delete());
            }
        });

        let items = self
            .queue
            .as_ref()
            .map(|q| q.items.clone())
            .unwrap_or_default();
        if items.is_empty() && self.queue.is_none() {
            ui.label("Нет данных — проверь nexHEN и порт PKG (обычно 9090).");
            return;
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            for item in &items {
                self.ui_queue_item(ui, item);
            }
        });
    }

    fn ui_queue_item(&mut self, ui: &mut egui::Ui, item: &QueueItem) {
        let label = item
            .label
            .as_deref()
            .or(item.target.as_deref())
            .unwrap_or("(без имени)");
        let progress = item_progress(item);
        let state = item.state.as_deref().unwrap_or("?");
        let frac = item_fraction(item);
        ui.group(|ui| {
            ui.strong(label);
            ui.horizontal(|ui| {
                ui.colored_label(state_color(state), state);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("✕").clicked() {
                        let id = item.id;
                        self.queue_action("remove", move |c| c.remove(id));
                    }
                    if ui.button("Повтор").clicked() {
                        let id = item.id;
                        self.queue_action("retry", move |c| c.retry(id));
                    }
                    if ui.button("Пауза").clicked() {
                        let id = item.id;
                        self.queue_action("pause", move |c| c.pause(id));
                    }
                    if ui.button("Продолжить").clicked() {
                        let id = item.id;
                        self.queue_action("resume", move |c| c.resume(id));
                    }
                    if ui.button("Стоп").clicked() {
                        let id = item.id;
                        self.queue_action("cancel", move |c| c.cancel(id));
                    }
                });
            });
            if frac > 0.0 || state == "uploading" || state == "installing" {
                progress_bar(ui, frac, &progress);
            } else {
                ui.label(progress);
            }
            if let Some(m) = &item.msg {
                if !m.is_empty() {
                    ui.colored_label(ERR, m);
                }
            }
        });
    }

    fn ui_library(&mut self, ui: &mut egui::Ui) {
        section_heading(
            ui,
            "Каталог на ПК",
            Some("Файлы .pkg для отправки на консоль"),
        );
        ui.horizontal(|ui| {
            if ui.button("Сканировать папку игр").clicked() {
                self.spawn_scan();
            }
            if ui.button("+  Выбрать PKG").clicked() {
                self.pick_pkg();
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.library_filter).hint_text("Фильтр по имени…"));

        let filter = self.library_filter.to_lowercase();
        egui::ScrollArea::vertical()
            .max_height(400.0)
            .show(ui, |ui| {
                for (idx, entry) in self.library.iter().enumerate() {
                    if !filter.is_empty() && !entry.name.to_lowercase().contains(&filter) {
                        continue;
                    }
                    let sel = self.selected_pkg == Some(idx);
                    if ui
                        .selectable_label(
                            sel,
                            format!("{}  ({})", entry.name, format_bytes(entry.size)),
                        )
                        .clicked()
                    {
                        self.selected_pkg = Some(idx);
                    }
                }
            });

        ui.separator();
        ui.horizontal(|ui| {
            let can_send = self.selected_pkg.is_some();
            ui.add_enabled_ui(can_send, |ui| {
                if ui.button("Отправить на PS5").clicked() {
                    if let Some(i) = self.selected_pkg {
                        if let Some(e) = self.library.get(i) {
                            self.enqueue(Job::Pkg(e.path.clone()));
                        }
                    }
                }
            });
            if self.has_remote_uploading() {
                ui.small("Дождитесь завершения текущей передачи в очереди.");
            }
        });
    }

    fn ui_ftp(&mut self, ui: &mut egui::Ui) {
        self.browser(ui);
        ui.separator();
        ui.label("Логи и диагностика (хвост ~128 КБ):");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Kernel log (3232)").clicked() {
                self.spawn_klog();
            }
            for (label, path) in LOG_PATHS {
                if ui.button(*label).clicked() {
                    let p = (*path).to_string();
                    let tx = self.bg_tx.clone();
                    let host = self.cfg.ps5_host.clone();
                    let port = self.cfg.ftp_port;
                    thread::spawn(move || {
                        let ftp = FtpConsole::new(&host, port);
                        match ftp.read_file_tail(&p, 128 * 1024) {
                            Ok(t) => {
                                let _ = tx.send(BgMsg::FtpLogText(t));
                            }
                            Err(e) => {
                                let _ = tx.send(BgMsg::FtpAction(e));
                            }
                        }
                    });
                }
            }
            if ui.button("Скачать просмотр").clicked() {
                let dir = default_download_dir();
                let name = stamp_file_name("ps5-log");
                let path = dir.join(&name);
                let content = self.ftp_log_view.clone();
                if content.is_empty() {
                    self.last_action = "Сначала открой лог".into();
                } else if std::fs::create_dir_all(&dir).is_ok() {
                    if std::fs::write(&path, &content).is_ok() {
                        self.last_action = format!("Сохранено: {}", path.display());
                    }
                }
            }
        });
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.ftp_log_view)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );
            });
    }

    fn ui_tools(&mut self, ui: &mut egui::Ui) {
        section_heading(ui, "Инструменты", None);
        ui.label("Путь на консоли или URL пакета:");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.add_target_edit)
                    .hint_text("/data/nexHEN/pkgs/… или https://…"),
            );
            if ui.button("Добавить (/add)").clicked() {
                let t = self.add_target_edit.clone();
                self.queue_action("add", move |c| c.add_target(&t));
            }
            if ui.button("Установить (/api/install)").clicked() {
                let t = self.add_target_edit.clone();
                self.queue_action("install", move |c| c.api_install(&t));
            }
        });

        ui.separator();
        ui.label("Обслуживание консоли:");
        ui.small(
            "Очистка системных crash/dump — отдельный payload (CostelaCNX/ps5-clear-logs). \
             Только после бэкапа; не трогать сейвы и /data/nexHEN вручную.",
        );
        if ui.button("Отправить clear_logs.elf…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("ELF", &["elf"])
                .pick_file()
            {
                let host = self.cfg.ps5_host.clone();
                let port = self.cfg.elf_port;
                match send_elf(&host, port, &path) {
                    Ok(()) => {
                        self.last_action =
                            "clear_logs отправлен — смотри /data/clear_logs.log".into()
                    }
                    Err(e) => self.last_action = format!("ELF: {e}"),
                }
            }
        }

        ui.separator();
        if ui.button("Открыть веб-очередь в браузере").clicked() {
            let url = format!("http://{}:{}/", self.cfg.ps5_host, self.cfg.pkg_port);
            let _ = open::that(url);
        }
        if ui.button("Открыть папку загрузок").clicked() {
            let dir = ftp_console::default_download_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = open::that(&dir);
        }
        if ui.button("Отправить ELF на :9021…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("ELF", &["elf"])
                .pick_file()
            {
                let host = self.cfg.ps5_host.clone();
                let port = self.cfg.elf_port;
                match send_elf(&host, port, &path) {
                    Ok(()) => self.last_action = format!("ELF отправлен: {}", path.display()),
                    Err(e) => self.last_action = format!("ELF: {}", e),
                }
            }
        }

        ui.separator();
        ui.label("Блокировка WAN для консоли (OpenWrt, SSH):");
        ui.horizontal(|ui| {
            if ui.button("Включить блок").clicked() {
                self.run_router_cmd(true);
            }
            if ui.button("Выключить блок").clicked() {
                self.run_router_cmd(false);
            }
        });
        ui.small(
            "Локальная сеть (PKG, FTP, ELF) не блокируется. Нужен путь к SSH-скрипту в настройках.",
        );
    }

    fn run_router_cmd(&self, enable: bool) {
        let script = self.cfg.router_ssh_script.clone();
        let on = if enable { "'1'" } else { "'0'" };
        let cmd = format!(
            "uci set firewall.block_ps5_inet.enabled={0} && uci set firewall.block_ps5_inet6.enabled={0} && uci set firewall.block_ps5_inet_wifi_mac.enabled={0} && uci set firewall.block_ps5_inet_lan_mac.enabled={0} && uci set firewall.block_ps5_inet6_lan.enabled={0} && uci commit firewall && fw4 check && /etc/init.d/firewall reload && echo OK",
            on
        );
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            let out = std::process::Command::new("py")
                .args([&script, &cmd])
                .output();
            let msg = match out {
                Ok(o) => {
                    let s = String::from_utf8_lossy(&o.stdout).to_string();
                    if s.contains("OK") {
                        if enable {
                            "Блок WAN PS5 включён".into()
                        } else {
                            "Блок WAN PS5 выключен".into()
                        }
                    } else {
                        format!("Роутер: {} {}", s, String::from_utf8_lossy(&o.stderr))
                    }
                }
                Err(e) => format!("py: {}", e),
            };
            let _ = tx.send(BgMsg::RouterMsg(msg));
        });
    }

    fn ui_settings(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("settings_grid")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("IP PS5");
                ui.text_edit_singleline(&mut self.host_edit);
                ui.end_row();
                ui.label("Порт PKG (nexHEN)");
                ui.text_edit_singleline(&mut self.pkg_port_edit);
                ui.end_row();
                ui.label("Порт ELF (elfldr)");
                ui.text_edit_singleline(&mut self.elf_port_edit);
                ui.end_row();
                ui.label("Порт FTP");
                ui.text_edit_singleline(&mut self.ftp_edit);
                ui.end_row();
                ui.label("Порт klog");
                ui.text_edit_singleline(&mut self.kl_edit);
                ui.end_row();
                ui.label("Каталог .pkg на ПК");
                ui.add(
                    egui::TextEdit::singleline(&mut self.games_edit)
                        .hint_text("Путь к папке с файлами .pkg"),
                );
                ui.end_row();
                ui.label("SSH-скрипт роутера");
                let mut router = self.cfg.router_ssh_script.clone();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut router)
                            .hint_text("Необязательно: путь к Python-скрипту SSH"),
                    )
                    .changed()
                {
                    self.cfg.router_ssh_script = router;
                }
                ui.end_row();
                ui.label("Опрос очереди (мс)");
                ui.text_edit_singleline(&mut self.poll_edit);
            });
        if ui.button("Выбрать папку игр").clicked() {
            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                self.games_edit = d.display().to_string();
            }
        }
        if ui.button("Сохранить").clicked() {
            self.apply_settings_from_ui();
        }
    }
    fn spawn_app_update_check(&mut self) {
        if self.app_update_busy {
            return;
        }
        self.app_update_busy = true;
        self.app_update_err = None;
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            let _ = tx.send(BgMsg::AppUpdate(app_update::check()));
        });
    }

    fn ui_about(&mut self, ui: &mut egui::Ui) {
        if !self.app_update_auto_check {
            self.app_update_auto_check = true;
            self.spawn_app_update_check();
        }
        let t = ui.ctx().input(|i| i.time);
        let card = |margin: f32| {
            egui::Frame::new()
                .fill(SURFACE2)
                .corner_radius(12)
                .inner_margin(margin)
        };

        card(18.).show(ui, |ui| {
            ui.horizontal(|ui| {
                draw_logo(ui, 52.);
                ui.add_space(14.);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("PS5MX")
                            .size(26.)
                            .strong()
                            .color(egui::Color32::WHITE),
                    );
                    let pulse = 0.85 + 0.15 * (t * 2.2).sin() as f32;
                    ui.label(
                        egui::RichText::new(format!("Версия {}", env!("CARGO_PKG_VERSION")))
                            .size(15.)
                            .color(ACCENT.gamma_multiply(pulse)),
                    );
                    ui.add_space(4.);
                    ui.label(
                        egui::RichText::new(
                            "Клиент nexHEN Package Installer для PlayStation 5 в локальной сети",
                        )
                        .weak(),
                    );
                });
            });
        });
        ui.add_space(12.);

        card(16.).show(ui, |ui| {
            section_heading(ui, "Возможности", None);
            ui.label("• Очередь установки PKG, прогресс и история (API etaHEN / nexHEN, порт 9090 по умолчанию)");
            ui.label("• FTP: две панели ПК ↔ консоль, перетаскивание файлов, безопасное удаление");
            ui.label("• Вкладка «Обновления»: сверка ELF и читов с релизами на GitHub");
            ui.label("• Диагностика портов, klog, библиотека .pkg на диске ПК");
            ui.add_space(6.);
            ui.label(
                egui::RichText::new(
                    "Одновременно выполняется одна активная передача PKG на консоль.",
                )
                .small()
                .weak(),
            );
        });
        ui.add_space(12.);

        card(16.).show(ui, |ui| {
            section_heading(
                ui,
                "Обновление программы",
                Some("Сравнение с последним релизом на GitHub"),
            );
            ui.horizontal(|ui| {
                if primary_button(ui, "Проверить обновления", !self.app_update_busy) {
                    self.spawn_app_update_check();
                }
                if self.app_update_busy {
                    ui.spinner();
                    ui.label(egui::RichText::new("Проверка…").weak());
                }
            });
            if let Some(e) = &self.app_update_err {
                ui.colored_label(ERR, e);
            }
            match &self.app_update {
                Some(Ok(info)) => {
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        ui.label(format!("Установлено: {}", info.current));
                        ui.label("·");
                        ui.label(format!("На GitHub: {}", info.latest));
                    });
                    if info.has_update {
                        let glow = 0.9 + 0.1 * (t * 3.5).sin() as f32;
                        ui.colored_label(
                            OK.gamma_multiply(glow),
                            format!("Доступна новая версия {}", info.latest),
                        );
                        if let Some(url) = &info.download_url {
                            if primary_button(ui, "Обновить и перезапустить", true) {
                                match app_update::apply(url) {
                                    Ok(()) => {}
                                    Err(e) => self.app_update_err = Some(e),
                                }
                            }
                        } else {
                            ui.small("В релизе нет файла PS5MX.exe — откройте страницу релиза.");
                            if outline_button(ui, "Открыть релиз на GitHub") {
                                let _ = open::that(&info.release_url);
                            }
                        }
                    } else {
                        ui.colored_label(OK, "У вас последняя версия.");
                    }
                    let notes = info.notes.trim();
                    if !notes.is_empty() && notes.len() > 20 {
                        ui.add_space(8.);
                        ui.label(egui::RichText::new("Заметки к релизу").small().strong());
                        egui::ScrollArea::vertical()
                            .max_height(130.)
                            .show(ui, |ui| ui.label(notes));
                    }
                }
                Some(Err(e)) => {
                    ui.colored_label(ERR, e);
                }
                None => {
                    ui.label(
                        egui::RichText::new("Нажмите «Проверить обновления» или дождитесь автоматической проверки.")
                            .small()
                            .weak(),
                    );
                }
            }
        });
        ui.add_space(12.);

        card(16.).show(ui, |ui| {
            section_heading(ui, "Разработчик", None);
            ui.label(
                egui::RichText::new("Максимов Д.А.")
                    .size(16.)
                    .strong(),
            );
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                if outline_button(ui, "GitHub") {
                    let _ = open::that(app_info::repo_url());
                }
                if outline_button(ui, "Релизы PS5MX.exe") {
                    let _ = open::that(app_info::releases_url());
                }
                if outline_button(ui, "Telegram @dmitrymx") {
                    let _ = open::that("https://t.me/dmitrymx");
                }
                if outline_button(ui, "mxmvdev.ru") {
                    let _ = open::that("https://mxmvdev.ru");
                }
            });
        });
    }
}

fn window_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../branding/icon.png"))
        .expect("branding/icon.png");
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([930., 610.])
            .with_title("PS5MX")
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "PS5MX",
        opts,
        Box::new(|cc| {
            ui_theme::apply(&cc.egui_ctx);
            Ok(Box::new(Ps5MxApp::default()))
        }),
    )
}

#[cfg(test)]
mod tests;
