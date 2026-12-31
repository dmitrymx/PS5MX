use super::*;
use egui::{Button, RichText, TextEdit, Ui};
use std::collections::BTreeSet;
#[derive(Default)]
pub struct Browser {
    dir: PathBuf,
    local: Vec<(PathBuf, bool, u64)>,
    query: String,
    selected: BTreeSet<PathBuf>,
    pub remote_selected: BTreeSet<String>,
    pub ready: bool,
    err: String,
    pub review: Vec<Job>,
    pub loaded: bool,
}
impl Browser {
    pub fn refresh(&mut self) {
        self.loaded = true;
        self.selected.clear();
        self.local.clear();
        self.err.clear();
        if self.dir.as_os_str().is_empty() {
            self.dir = default_download_dir();
            if let Err(e) = std::fs::create_dir_all(&self.dir) {
                self.err = e.to_string();
                return;
            }
        }
        match std::fs::read_dir(&self.dir) {
            Ok(list) => {
                for e in list.flatten() {
                    if let Ok(m) = e.metadata() {
                        self.local.push((e.path(), m.is_dir(), m.len()));
                    }
                }
                self.local.sort_by_cached_key(|(p, d, _)| {
                    (
                        !*d,
                        p.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase(),
                    )
                });
            }
            Err(e) => self.err = e.to_string(),
        }
    }
    fn go(&mut self, p: PathBuf) {
        self.dir = p;
        self.query.clear();
        self.refresh();
    }
}
#[derive(Clone)]
enum Drag {
    Local(Vec<PathBuf>),
    Remote(Vec<(String, u64)>),
}
fn row(ui: &mut Ui, name: &str, size: u64, dir: bool, sel: bool) -> egui::Response {
    let w = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(w, 29.), egui::Sense::click_and_drag());
    if sel || response.hovered() {
        ui.painter().rect_filled(
            rect,
            6.,
            if sel {
                egui::Color32::from_rgb(28, 78, 94)
            } else {
                ui_theme::SURFACE2
            },
        );
    }
    let color = if dir {
        ui_theme::ACCENT
    } else {
        ui.visuals().text_color()
    };
    let mut clip = rect;
    clip.max.x -= 89.;
    ui.painter().with_clip_rect(clip).text(
        rect.left_center() + egui::vec2(6., 0.),
        egui::Align2::LEFT_CENTER,
        if dir {
            format!("[+]  {name}")
        } else {
            format!("      {name}")
        },
        egui::FontId::proportional(14.),
        color,
    );
    ui.painter().text(
        rect.right_center() - egui::vec2(5., 0.),
        egui::Align2::RIGHT_CENTER,
        if dir {
            "папка".into()
        } else {
            format_bytes(size)
        },
        egui::FontId::proportional(12.),
        egui::Color32::LIGHT_GRAY,
    );
    response.on_hover_text(name)
}
fn select<T: Ord + Clone>(set: &mut BTreeSet<T>, p: &T, r: &egui::Response) {
    if r.clicked() {
        if !r.ctx.input(|i| i.modifiers.ctrl) {
            set.clear();
        }
        if !set.insert(p.clone()) {
            set.remove(p);
        }
    }
    if r.drag_started() && !set.contains(p) {
        set.clear();
        set.insert(p.clone());
    }
}
pub(crate) fn valid_leaf(s: &str) -> bool {
    !s.is_empty()
        && !s.ends_with(['.', ' '])
        && !s.contains(['/', '\\', ':', '?', '*', '"', '<', '>', '|'])
        && !s.chars().any(|c| c.is_control())
        && !matches!(
            s.split('.')
                .next()
                .unwrap_or_default()
                .to_uppercase()
                .as_str(),
            "CON" | "AUX" | "PRN" | "NUL"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            s.to_uppercase().starts_with(prefix) && s.chars().nth(3).is_some_and(|c| c.is_numeric())
        })
}
impl Ps5MxApp {
    pub(super) fn stage_local(&mut self, p: PathBuf) {
        if !self.panes.ready {
            self.last_action = "Сначала откройте папку PS5".into();
            return;
        }
        if !p.is_file() && !p.is_dir() {
            self.last_action = "Не удаётся открыть путь".into();
            return;
        }
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let dest = format!("{}/{}", self.ftp_dir_edit.trim_end_matches('/'), name);
        if self
            .ftp_remote_list
            .iter()
            .any(|e| e.path.eq_ignore_ascii_case(&dest))
        {
            self.last_action = format!("Уже существует · {name}");
            return;
        }
        let j = if p.is_dir() {
            Job::FolderUp(p, dest)
        } else {
            Job::Up(p, dest)
        };
        if !self.panes.review.contains(&j) {
            self.panes.review.push(j);
        }
    }
    fn stage_remote(&mut self, p: String, n: u64) {
        let name = p.rsplit('/').next().unwrap_or("");
        if !valid_leaf(name) || !self.panes.err.is_empty() {
            self.last_action = "Проверьте папку ПК или имя файла".into();
            return;
        }
        let dst = self.panes.dir.join(name);
        if dst.exists() {
            self.last_action = format!("Уже существует · {name}");
            return;
        }
        let j = if self.ftp_remote_list.iter().any(|e| e.path == p && e.is_dir) {
            Job::FolderDown(p, dst)
        } else {
            Job::Down(p, dst, n)
        };
        if !self.panes.review.contains(&j) {
            self.panes.review.push(j);
        }
    }
    pub(super) fn browser(&mut self, ui: &mut Ui) {
        if !self.panes.loaded {
            self.panes.refresh();
        }
        ui.horizontal_wrapped(|ui|{
 ui.small("Двойной щелчок открывает папку. Ctrl выделяет несколько файлов. Перетащите файлы и папки между панелями.");
 if !self.pending.is_empty()||self.paused{if ui.button(if self.paused{"Очередь на паузе"}else{"К очереди"}).clicked(){self.tab=Tab::Monitor;}}
 });
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("PS5   /").clicked() {
                self.list_ftp("/".into());
            }
            for (name, path) in BOOKMARKS {
                if ui.small_button(*name).clicked() {
                    self.list_ftp(path.to_string());
                }
            }
        });
        self.delete_prompt(ui);
        let mut open = None;
        let mut pick = None;
        let mut drag = None;
        let mut remove = None;
        let b = &mut self.panes;

        ui.columns(2, |cols| {
            let left = egui::Frame::new()
                .fill(egui::Color32::from_rgb(13, 20, 33))
                .corner_radius(10)
                .inner_margin(9)
                .show(&mut cols[0], |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(ui_theme::ACCENT, "ПК");
                        if ui.small_button("Вверх").clicked() {
                            if let Some(p) = b.dir.parent() {
                                pick = Some(p.to_owned());
                            }
                        }
                        if ui.small_button("Папка…").clicked() {
                            pick = rfd::FileDialog::new().pick_folder();
                        }
                        if ui.small_button("Обновить").clicked() {
                            b.refresh();
                        }
                        if ui.small_button("Проводник").clicked() {
                            let _ = open::that(&b.dir);
                        }
                    });
                    ui.add(egui::Label::new(b.dir.display().to_string()).truncate())
                        .on_hover_text(b.dir.display().to_string());
                    ui.add(
                        TextEdit::singleline(&mut b.query)
                            .hint_text("Поиск на ПК")
                            .desired_width(f32::INFINITY),
                    );
                    if !b.err.is_empty() {
                        ui.colored_label(ERR, &b.err);
                    }
                    let q = b.query.to_lowercase();
                    let list: Vec<_> = b
                        .local
                        .iter()
                        .filter(|(p, _, _)| {
                            q.is_empty()
                                || p.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_lowercase()
                                    .contains(&q)
                        })
                        .collect();
                    egui::ScrollArea::vertical()
                        .id_salt(("pc", &b.dir))
                        .max_height(280.)
                        .auto_shrink([false, false])
                        .show_rows(ui, 29., list.len(), |ui, range| {
                            for idx in range {
                                let (p, dir, size) = list[idx];
                                let r = row(
                                    ui,
                                    &p.file_name().unwrap_or_default().to_string_lossy(),
                                    *size,
                                    *dir,
                                    b.selected.contains(p),
                                );
                                if *dir && r.double_clicked() {
                                    pick = Some(p.clone());
                                    continue;
                                }
                                select(&mut b.selected, p, &r);
                                if r.drag_started() {
                                    r.dnd_set_drag_payload(Drag::Local(
                                        b.selected.iter().cloned().collect(),
                                    ));
                                }
                                if r.double_clicked() {
                                    drag = Some(Drag::Local(vec![p.clone()]));
                                }
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !b.selected.is_empty() && b.ready,
                                Button::new(format!("На PS5   {}", b.selected.len())),
                            )
                            .clicked()
                        {
                            drag = Some(Drag::Local(b.selected.iter().cloned().collect()));
                        }
                        if ui.button("+ Папка").clicked() {
                            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                drag = Some(Drag::Local(vec![d]));
                            }
                        }
                        if ui.button("Файлы…").clicked() {
                            if let Some(v) = rfd::FileDialog::new().pick_files() {
                                drag = Some(Drag::Local(v));
                            }
                        }
                    });
                });
            if let Some(payload) = left.response.dnd_release_payload::<Drag>() {
                if matches!(*payload, Drag::Remote(_)) {
                    drag = Some((*payload).clone());
                }
            }
            let right = egui::Frame::new()
                .fill(egui::Color32::from_rgb(13, 20, 33))
                .corner_radius(10)
                .inner_margin(9)
                .show(&mut cols[1], |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(ui_theme::ACCENT, "PS5");
                        if ui.small_button("Вверх").clicked() {
                            open = parent_dir(&self.ftp_dir_edit);
                        }
                        if ui.small_button("Обновить").clicked() {
                            open = Some(self.ftp_dir_edit.clone());
                        }
                        if ui.small_button("Копировать путь").clicked() {
                            ui.ctx().copy_text(self.ftp_dir_edit.clone());
                        }
                    });
                    let edit = ui.add_enabled(
                        !self.listing,
                        TextEdit::singleline(&mut self.ftp_dir_edit).desired_width(f32::INFINITY),
                    );
                    if edit.changed() {
                        b.ready = false;
                        b.remote_selected.clear();
                        self.ftp_remote_list.clear();
                        self.confirm = None;
                    }
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        open = Some(self.ftp_dir_edit.clone());
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.search)
                            .hint_text("Поиск на PS5")
                            .desired_width(f32::INFINITY),
                    );
                    if self.listing {
                        ui.spinner();
                    }
                    let q = self.search.to_lowercase();
                    let list: Vec<_> = self
                        .ftp_remote_list
                        .iter()
                        .filter(|e| {
                            q.is_empty()
                                || e.path
                                    .rsplit('/')
                                    .next()
                                    .unwrap_or("")
                                    .to_lowercase()
                                    .contains(&q)
                        })
                        .collect();
                    egui::ScrollArea::vertical()
                        .id_salt(("ps", &self.ftp_dir_edit))
                        .max_height(280.)
                        .auto_shrink([false, false])
                        .show_rows(ui, 29., list.len(), |ui, range| {
                            for idx in range {
                                let e = list[idx];
                                let name = e.path.rsplit('/').next().unwrap_or("");
                                let r = row(
                                    ui,
                                    name,
                                    e.size,
                                    e.is_dir,
                                    b.remote_selected.contains(&e.path),
                                );
                                r.context_menu(|ui| {
                                    if ui.button("Копировать путь").clicked() {
                                        ui.ctx().copy_text(e.path.clone());
                                        ui.close_menu();
                                    }
                                    if !e.is_dir && ui.button("Сохранить как…").clicked()
                                    {
                                        if let Some(p) =
                                            rfd::FileDialog::new().set_file_name(name).save_file()
                                        {
                                            b.review.push(Job::Down(e.path.clone(), p, e.size));
                                        }
                                        ui.close_menu();
                                    }
                                    if ui.button("Удалить…").clicked() {
                                        remove = Some(e.path.clone());
                                        ui.close_menu();
                                    }
                                });
                                if e.is_dir && r.double_clicked() {
                                    open = Some(e.path.clone());
                                    continue;
                                }
                                select(&mut b.remote_selected, &e.path, &r);
                                if r.drag_started() {
                                    r.dnd_set_drag_payload(Drag::Remote(
                                        self.ftp_remote_list
                                            .iter()
                                            .filter(|e| b.remote_selected.contains(&e.path))
                                            .map(|e| (e.path.clone(), e.size))
                                            .collect(),
                                    ));
                                }
                                if r.double_clicked() {
                                    drag = Some(Drag::Remote(vec![(e.path.clone(), e.size)]));
                                }
                            }
                        });
                    if ui
                        .add_enabled(b.remote_selected.len() == 1, Button::new("Удалить…"))
                        .clicked()
                        || (b.remote_selected.len() == 1
                            && !ui.ctx().wants_keyboard_input()
                            && ui.input(|i| i.key_pressed(egui::Key::Delete)))
                    {
                        remove = b.remote_selected.first().cloned();
                    }
                    if ui
                        .add_enabled(
                            !b.remote_selected.is_empty(),
                            Button::new(format!("На ПК   {}", b.remote_selected.len())),
                        )
                        .clicked()
                    {
                        drag = Some(Drag::Remote(
                            self.ftp_remote_list
                                .iter()
                                .filter(|e| b.remote_selected.contains(&e.path))
                                .map(|e| (e.path.clone(), e.size))
                                .collect(),
                        ));
                    }
                });
            if let Some(payload) = right.response.dnd_release_payload::<Drag>() {
                if matches!(*payload, Drag::Local(_)) {
                    drag = Some((*payload).clone());
                }
            }
        });
        if let Some(p) = pick {
            self.panes.go(p);
        }
        if let Some(dir) = open {
            self.list_ftp(dir);
        }
        if remove.is_some() {
            self.confirm = remove;
        }
        match drag {
            Some(Drag::Local(v)) => {
                for p in v {
                    self.stage_local(p)
                }
            }
            Some(Drag::Remote(v)) => {
                for (p, n) in v {
                    self.stage_remote(p, n)
                }
            }
            _ => {}
        }
        if !self.panes.review.is_empty() {
            ui.label(RichText::new("Проверьте направление копирования").color(ui_theme::WARN));
            let mut rm = None;
            egui::ScrollArea::vertical()
                .id_salt("review")
                .max_height(100.)
                .show(ui, |ui| {
                    for (i, j) in self.panes.review.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.small_button("×").clicked() {
                                rm = Some(i);
                            }
                            ui.label(match j {
                                Job::FolderUp(p, r) | Job::Up(p, r) => {
                                    format!("ПК   {} → PS5   {r}", p.display())
                                }
                                Job::FolderDown(r, p) | Job::Down(r, p, _) => {
                                    format!("PS5   {r} → ПК   {}", p.display())
                                }
                                _ => j.label(),
                            });
                        });
                    }
                });
            if let Some(i) = rm {
                self.panes.review.remove(i);
            }
            ui.horizontal(|ui| {
                if ui
                    .button(format!("Копировать   {}", self.panes.review.len()))
                    .clicked()
                {
                    for j in std::mem::take(&mut self.panes.review) {
                        self.enqueue(j);
                    }
                }
                if ui.button("Отмена").clicked() {
                    self.panes.review.clear();
                }
            });
        }
    }
}
#[test]
fn windows_names() {
    assert!(valid_leaf("Игра 01.pkg"));
    for s in ["..", "x:y", "aux.log", "a/b", "a\\b", "CON"] {
        assert!(!valid_leaf(s));
    }
}

#[cfg(test)]
#[test]
fn drag_both_ways() {
    use egui::{Event, Modifiers, PointerButton, Pos2};
    let mut app = Ps5MxApp::default();
    let local = std::env::current_exe().unwrap();
    let tmp = std::env::temp_dir();
    app.panes.loaded = true;
    app.panes.ready = true;
    app.panes.dir = tmp;
    app.panes.local = vec![(local.clone(), false, 10)];
    app.ftp_dir_edit = "/demo".into();
    app.ftp_remote_list = vec![ftp_console::RemoteEntry {
        path: "/demo/mx-test-remote123.pkg".into(),
        is_dir: false,
        size: 32,
    }];
    let ctx = egui::Context::default();
    ui_theme::apply(&ctx);
    let mut frame = |events: Vec<Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(920., 760.),
            )),
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.browser(ui));
        });
        let mut positions = vec![];
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                let text = t.galley.text();
                if text.contains("mx-test-remote123")
                    || text.contains(local.file_name().unwrap().to_str().unwrap())
                {
                    positions.push(t.pos + egui::vec2(35., 7.));
                }
            }
        }
        positions
    };
    frame(vec![]);
    let points = frame(vec![]);
    assert_eq!(points.len(), 2);
    for (a, b) in [(points[0], points[1]), (points[1], points[0])] {
        let click = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(a), click(a, true)]);
        frame(vec![Event::PointerMoved(a + egui::vec2(14., 0.))]);
        frame(vec![Event::PointerMoved(b)]);
        frame(vec![click(b, false)]);
    }
    assert_eq!(app.panes.review.len(), 2);
    assert!(matches!(app.panes.review[0], Job::Up(..)));
    assert!(matches!(app.panes.review[1], Job::Down(..)));
    assert!(app.pending.is_empty());
}
