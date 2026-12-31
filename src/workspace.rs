use super::*;
use egui::{vec2, Button, Color32 as C, Frame, RichText as R};
use ui_theme::{ACCENT, SURFACE, WARN};
const NAV: [(Tab, &str); 8] = [
    (Tab::Dashboard, "Обзор"),
    (Tab::Monitor, "Передачи"),
    (Tab::Library, "Библиотека"),
    (Tab::Ftp, "Файлы FTP"),
    (Tab::Updates, "Обновления"),
    (Tab::Tools, "Инструменты"),
    (Tab::Settings, "Настройки"),
    (Tab::About, "О программе"),
];
fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .corner_radius(14)
        .inner_margin(16)
}
fn action(ui: &mut egui::Ui, s: &str) -> bool {
    ui.add(
        Button::new(R::new(s).strong().color(C::from_rgb(10, 22, 32)))
            .fill(ACCENT)
            .min_size(vec2(0., 36.)),
    )
    .clicked()
}
impl eframe::App for Ps5MxApp {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.drain_bg();
        self.next_job();
        if self.poll_at.elapsed()
            >= Duration::from_millis(self.cfg.poll_interval_ms.clamp(1000, 60000))
        {
            self.poll_at = Instant::now();
            self.spawn_poll();
        }
        ctx.request_repaint_after(Duration::from_millis(if self.active.is_some() {
            125
        } else {
            400
        }));
        if ctx.input(|i| i.viewport().close_requested())
            && (self.active.is_some() || !self.pending.is_empty())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
        }
        if self.close_prompt {
            egui::Window::new("Есть незавершённые передачи")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("Текущая передача прервётся, очередь ПК будет потеряна.");
                    if ui.button("Продолжить работу").clicked() {
                        self.close_prompt = false;
                    }
                    if ui.button("Закрыть программу").clicked() {
                        self.pending.clear();
                        if let Some(a) = self.active.take() {
                            a.m.stop.store(true, Ordering::Relaxed);
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
        }
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            if self.tab == Tab::Ftp {
                if let Some(p) = f.path {
                    self.stage_local(p);
                }
                continue;
            }
            if let Some(p) = f
                .path
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pkg")))
            {
                self.enqueue(Job::Pkg(p));
                self.paused = true;
                self.tab = Tab::Monitor;
                self.last_action = "Проверьте список и нажмите «Продолжить»".into();
            }
        }
        egui::SidePanel::left("nav")
            .exact_width(212.)
            .resizable(false)
            .frame(Frame::new().fill(SURFACE).inner_margin(15))
            .show(ctx, |ui| {
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(36., 36.), egui::Sense::hover());
                    ui.painter().rect_filled(r, 10., ACCENT);
                    for i in 0..3 {
                        let o = r.left_top() + vec2(7. + i as f32 * 7., 25.);
                        ui.painter()
                            .line_segment([o, o + vec2(7., -14.)], (3., SURFACE));
                    }
                    ui.label(R::new("PS5MX").size(23.).strong());
                });
                ui.add_space(26.);
                for (i, (tab, name)) in NAV.iter().enumerate() {
                    if i == 0 || i == 5 {
                        if i == 5 {
                            ui.add_space(13.)
                        }
                        ui.small(if i == 0 {
                            "РАБОЧАЯ ОБЛАСТЬ"
                        } else {
                            "СИСТЕМА"
                        });
                    }
                    let sel = *tab == self.tab;
                    let label = format!("  {:02}     {name}", i + 1);
                    if ui
                        .add_sized(
                            [ui.available_width(), 40.],
                            Button::new(R::new(label).color(if sel {
                                ACCENT
                            } else {
                                C::from_rgb(178, 190, 213)
                            }))
                            .fill(if sel {
                                C::from_rgb(31, 56, 74)
                            } else {
                                SURFACE
                            }),
                        )
                        .clicked()
                    {
                        self.tab = *tab;
                        if *tab == Tab::Ftp && !self.panes.ready {
                            self.list_ftp(self.ftp_dir_edit.clone());
                        }
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.small(format!("PS5MX    /    v{}", env!("CARGO_PKG_VERSION")));
                    ui.monospace(&self.cfg.ps5_host);
                    ui.colored_label(
                        if self.connected { OK } else { WARN },
                        if self.connected {
                            "PKG в сети"
                        } else if self.last_state_err.is_some() {
                            "PKG недоступен"
                        } else {
                            "Подключение"
                        },
                    );
                });
            });
        egui::TopBottomPanel::bottom("footer")
            .frame(Frame::new().inner_margin(12).fill(SURFACE))
            .show(ctx, |ui| {
                if let Some(a) = &mut self.active {
                    a.show(ui);
                }
                if self.paused && self.active.is_none() {
                    ui.colored_label(WARN, "Пауза  ·  передача не идёт");
                    if let Some((_, e, false)) = self.history.front() {
                        ui.colored_label(ERR, e);
                    }
                } else if !self.last_action.is_empty() && self.active.is_none() {
                    ui.add(egui::Label::new(&self.last_action).truncate())
                        .on_hover_text(&self.last_action);
                }
                if let Some(e) = &self.last_state_err {
                    ui.add(
                        egui::Label::new(R::new(format!("PKG   /   {e}")).small().color(WARN))
                            .truncate(),
                    )
                    .on_hover_text(e);
                }
            });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(C::from_rgb(12, 16, 26)).inner_margin(22))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        R::new(NAV.iter().find(|x| x.0 == self.tab).unwrap().1)
                            .size(27.)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action(ui, "+   Отправить PKG") {
                            self.pick_pkg();
                        }
                        if ui
                            .button(format!(
                                "Передачи   {}",
                                self.pending.len() + usize::from(self.active.is_some())
                            ))
                            .clicked()
                        {
                            self.tab = Tab::Monitor;
                        }
                    });
                });
                ui.add_space(10.);
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as usize)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if self.tab == Tab::Dashboard {
                            self.home(ui);
                            return;
                        }
                        card().show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            match self.tab {
                                Tab::Monitor => self.ui_monitor(ui),
                                Tab::Library => self.ui_library(ui),
                                Tab::Ftp => self.ui_ftp(ui),
                                Tab::Updates => self.update_center(ui),
                                Tab::Tools => self.ui_tools(ui),
                                Tab::Settings => self.ui_settings(ui),
                                Tab::About => self.ui_about(ui),
                                _ => {}
                            }
                        });
                    });
            });
    }
}
impl Ps5MxApp {
    pub(super) fn pick_pkg(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("PKG", &["pkg"])
            .pick_files()
        {
            for p in files {
                self.enqueue(Job::Pkg(p));
            }
        }
    }
    fn home(&mut self, ui: &mut egui::Ui) {
        Frame::new()
            .fill(C::from_rgb(23, 40, 67))
            .inner_margin(23)
            .corner_radius(16)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let r = ui.available_rect_before_wrap();
                let painter = ui
                    .painter()
                    .with_clip_rect(egui::Rect::from_min_size(r.min, vec2(r.width(), 125.)));
                for i in 0..25 {
                    let x = i as f32;
                    let start = r.right_top() + vec2(-220. + x * 9., 115.);
                    let h = if let Some(a) = &self.active {
                        let peak = a.samples.iter().copied().fold(1., f64::max);
                        3. + 90. * (a.samples[i as usize] / peak) as f32
                    } else {
                        24. + (x * 0.36).sin() * 19. + x * 2.
                    };
                    painter.line_segment(
                        [start, start + vec2(0., -h)],
                        (4., C::from_rgb(55, 105 + i * 4, 185 + i * 2)),
                    );
                }
                ui.colored_label(ACCENT, "PLAYSTATION  5     /     LAN");
                ui.label(R::new(&self.cfg.ps5_host).size(30.).strong());
                ui.horizontal(|ui| {
                    if action(ui, "Открыть FTP") {
                        self.tab = Tab::Ftp;
                        self.list_ftp(self.ftp_dir_edit.clone());
                    }
                    if ui.button("Библиотека игр").clicked() {
                        self.tab = Tab::Library;
                        self.spawn_scan();
                    }
                    if ui.button("Проверить сервисы").clicked() {
                        self.spawn_ports();
                        self.spawn_poll();
                    }
                });
            });
        ui.columns(3, |cols| {
            let count = self
                .queue
                .as_ref()
                .map(|q| q.items.len().to_string())
                .unwrap_or("—".into());
            for (col, (label, value)) in cols.iter_mut().zip([
                ("Очередь ПК", self.pending.len().to_string()),
                ("Задачи PS5", count),
                (
                    "Передано за сеанс",
                    self.history.iter().filter(|x| x.2).count().to_string(),
                ),
            ]) {
                card().show(col, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.small(label);
                    ui.label(R::new(value).size(24.).color(ACCENT));
                });
            }
        });
        if let Some(p) = &self.ports {
            ui.horizontal_wrapped(|ui| {
                for (name, up) in [
                    ("PKG 9090", p.pkg_9090),
                    ("FTP", p.ftp_2121),
                    ("ELF 9021", p.elf_9021),
                    ("PM 8084", p.pm_8084),
                    ("klog 3232", p.klog_3232),
                ] {
                    ui.colored_label(
                        if up { OK } else { WARN },
                        format!("{name} {}", if up { "ON" } else { "OFF" }),
                    );
                }
            });
        }
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(
                ui,
                "Передачи",
                Some("Перетащите PKG в окно, чтобы собрать очередь перед отправкой."),
            );
            self.local_queue(ui);
        });
        if let Some(q) = &self.queue {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.strong(if self.connected {
                    "На консоли"
                } else {
                    "Последние данные PS5"
                });
                if q.items.is_empty() {
                    ui.small("Нет задач установки");
                }
                for item in q.items.iter().take(4) {
                    ui.label(
                        item.label
                            .as_deref()
                            .or(item.target.as_deref())
                            .unwrap_or("PKG"),
                    );
                    ui.small(item_progress(item));
                    ui.add(
                        egui::ProgressBar::new(item_fraction(item).clamp(0., 1.))
                            .desired_height(6.)
                            .fill(ACCENT),
                    );
                }
            });
        }
        if self.active.is_none() && self.pending.is_empty() && self.history.is_empty() {
            ui.columns(2,|cols|{
        card().show(&mut cols[0],|ui|{
        ui.set_min_width(ui.available_width());ui.colored_label(ACCENT,"01    /    PKG");
        ui.heading("Установка игр");
        ui.label("Выберите несколько пакетов. ПК отправит их по одному, ход установки покажет консоль.");
        if ui.button("Выбрать пакеты…").clicked(){self.pick_pkg();}
        });
        card().show(&mut cols[1],|ui|{
        ui.set_min_width(ui.available_width());ui.colored_label(ACCENT,"02    /    FTP");
        ui.heading("Файлы консоли");
        ui.label("Откройте каталог, чтобы скачать или отправить файлы без запуска установки.");
        if ui.button("Обзор папок").clicked(){self.tab=Tab::Ftp;self.list_ftp("/".into());}
        });
        });
        }
    }
    pub(super) fn local_queue(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Ожидают на ПК   {}", self.pending.len()));
            if self.paused {
                if action(ui, "Продолжить") {
                    self.paused = false;
                }
            } else if !self.pending.is_empty() && ui.button("Пауза после текущей").clicked()
            {
                self.paused = true;
            }
            if !self.pending.is_empty() && ui.button("Убрать ожидающие").clicked() {
                self.pending.clear();
                self.paused = false;
            }
        });
        if self.active.is_none()
            && self.connected
            && self.has_remote_uploading()
            && matches!(self.pending.front(), Some(Job::Pkg(_)))
        {
            ui.colored_label(WARN, "Ожидание окончания передачи на PS5");
        }
        let mut remove = None;
        for (i, j) in self.pending.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("Убрать").clicked() {
                    remove = Some(i);
                }
                ui.label(j.label());
            });
        }
        if let Some(i) = remove {
            self.pending.remove(i);
        }
        let mut retry = None;
        for (job, msg, ok) in &self.history {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if !ok && ui.button("В очередь заново").clicked() {
                    retry = Some(job.clone());
                }
                ui.colored_label(
                    if *ok { OK } else { ERR },
                    if *ok {
                        msg.clone()
                    } else {
                        format!("{} · {msg}", job.label())
                    },
                );
            });
        }
        if let Some(j) = retry {
            self.enqueue(j);
        }
        ui.add_space(8.);
    }

    pub(super) fn list_ftp(&mut self, dir: String) {
        if self.listing {
            return;
        }
        self.panes.ready = false;
        self.panes.remote_selected.clear();
        self.listing = true;
        self.ftp_remote_list.clear();
        self.ftp_dir_edit = dir.clone();
        self.confirm = None;
        let host = self.cfg.ps5_host.clone();
        let port = self.cfg.ftp_port;
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            let res = FtpConsole::new(&host, port).list_dir(&dir);
            let _ = tx.send(BgMsg::FtpList(host, dir, res));
        });
    }
    pub(super) fn delete_prompt(&mut self, ui: &mut egui::Ui) {
        if let Some(path) = self.confirm.clone() {
            let Some(e) = self.ftp_remote_list.iter().find(|e| e.path == path) else {
                self.confirm = None;
                return;
            };
            let dir = e.is_dir;
            ui.colored_label(
                WARN,
                format!(
                    "Удалить {} с PS5 навсегда?   {path}",
                    if dir {
                        "папку (включая всё внутри)"
                    } else {
                        "файл"
                    }
                ),
            );
            ui.horizontal_wrapped(|ui|{
 if ui.button("Отмена").clicked(){self.confirm=None;}
 let idle=self.active.is_none()&&self.pending.is_empty()&&!self.listing&&self.panes.review.is_empty()&&!self.updates.busy;
 let busy=self.ftp_dir_edit==SAFE_PKG_DIR&&(!self.connected||self.queue.as_ref().is_some_and(|q|!q.items.is_empty()));
 if ui.add_enabled(idle&&!busy,Button::new("Да, удалить")).clicked(){
 self.confirm=None;self.listing=true;
 let cfg=self.cfg.clone();let tx=self.bg_tx.clone();
 thread::spawn(move||{let ftp=FtpConsole::new(&cfg.ps5_host,cfg.ftp_port);let _=tx.send(BgMsg::Removed(ftp.remove_one(&path,dir)));});
 }
 if !idle||busy{ui.small("Завершите операции и очистите список копирования. Для каталога PKG нужна пустая очередь консоли.");}
 });
        }
    }
}
