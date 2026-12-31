use super::*;
use std::io::{Read, Write};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
#[derive(Default)]
pub struct Meter {
    pub bytes: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
    pub phase: std::sync::Mutex<String>,
}
impl Meter {
    pub fn check(&self) -> std::io::Result<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("Остановлено пользователем"));
        }
        Ok(())
    }
    pub fn set_size(&self, n: u64) {
        self.total.store(n, Ordering::Relaxed);
    }
    pub fn compare(&self, n: u64) -> Result<(), String> {
        if self.bytes.load(Ordering::Relaxed) != n {
            return Err("Размер не совпадает. Проверьте неполный файл".into());
        }
        Ok(())
    }
    pub fn verify(&self) -> Result<(), String> {
        self.compare(self.total.load(Ordering::Relaxed))
    }
    pub fn copy(&self, r: &mut impl Read, w: &mut impl Write) -> Result<(), String> {
        self.chunk(r, w)?;
        if self.total.load(Ordering::Relaxed) > 0 {
            self.verify()?
        }
        Ok(())
    }
    pub fn chunk(&self, r: &mut impl Read, w: &mut impl Write) -> Result<(), String> {
        let mut buf = vec![0; 256 * 1024];
        loop {
            self.check().map_err(|e| e.to_string())?;
            let n = r.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            self.check().map_err(|e| e.to_string())?;
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            self.bytes.fetch_add(n as u64, Ordering::Relaxed);
        }

        Ok(())
    }
}
#[derive(Clone, PartialEq)]
pub enum Job {
    Github(updates::Change),
    Pkg(PathBuf),
    FolderUp(PathBuf, String),
    FolderDown(String, PathBuf),
    Up(PathBuf, String),
    Down(String, PathBuf, u64),
}
impl Job {
    pub fn label(&self) -> String {
        match self {
            Self::Github(change) => format!("Обновление   /   {}", change.path),
            Self::Pkg(p) => format!(
                "PKG   /   {}",
                p.file_name().unwrap_or_default().to_string_lossy()
            ),
            Self::FolderUp(_, p) | Self::Up(_, p) => format!("ПК > PS5   /   {p}"),
            Self::FolderDown(p, _) | Self::Down(p, _, _) => format!("PS5 > ПК   /   {p}"),
        }
    }
    pub fn run(&self, cfg: AppConfig, m: Arc<Meter>) -> Result<(), String> {
        let ftp = FtpConsole::new(&cfg.ps5_host, cfg.ftp_port);
        match self {
            Self::Github(change) => updates::apply(change, &cfg, &m),
            Self::Pkg(p) => NexHenClient::new(&cfg.ps5_host, cfg.pkg_port)
                .upload_pkg_stream(p, m)
                .map(|_| ()),
            Self::FolderUp(p, r) => ftp.tree(p, r, true, &m),
            Self::FolderDown(r, p) => ftp.tree(p, r, false, &m),
            Self::Up(p, r) => ftp.upload_file(p, r, &m),
            Self::Down(r, p, n) => {
                m.set_size(*n);
                ftp.download_file(r, p, &m)
            }
        }
    }
}
pub struct Active {
    pub job: Job,
    pub m: Arc<Meter>,
    stamp: Instant,
    last: Instant,
    n: u64,
    rate: f64,
    pub samples: [f64; 25],
}
impl Active {
    pub fn new(job: Job) -> Self {
        Self {
            job,
            m: Arc::default(),
            stamp: Instant::now(),
            last: Instant::now(),
            n: 0,
            rate: 0.,
            samples: [0.; 25],
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let n = self.m.bytes.load(Ordering::Relaxed);
        let size = self.m.total.load(Ordering::Relaxed);
        let dt = self.stamp.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let rate = n.saturating_sub(self.n) as f64 / dt;
            self.rate = if self.rate == 0. {
                rate
            } else {
                self.rate * 0.65 + rate * 0.35
            };
            if n != self.n {
                self.last = Instant::now();
            }
            self.samples.rotate_left(1);
            self.samples[24] = rate;
            self.stamp = Instant::now();
            self.n = n;
        }
        let idle = self.last.elapsed().as_secs();
        let pct = n as f64 / size.max(1) as f64;
        ui.horizontal(|ui| {
            if ui.button("Остановить").clicked() {
                self.m.stop.store(true, Ordering::Relaxed);
            }
            ui.add(egui::Label::new(egui::RichText::new(self.job.label()).strong()).truncate())
                .on_hover_text(self.job.label());
        });
        if let Ok(phase) = self.m.phase.lock() {
            if !phase.is_empty() {
                ui.add(
                    egui::Label::new(egui::RichText::new(phase.as_str()).color(ui_theme::ACCENT))
                        .truncate(),
                )
                .on_hover_text(phase.as_str());
            }
        }
        let status = if self.m.stop.load(Ordering::Relaxed) {
            "Остановка…".into()
        } else if size > 0 && n >= size {
            format!("Ожидание подтверждения  ·  {idle} с")
        } else if idle >= 5 {
            format!("Без прогресса  ·  {idle} с")
        } else if self.rate > 0. {
            let eta = (size.saturating_sub(n) as f64 / self.rate) as u64;
            let mut s = format!("{:.1} МиБ/с", self.rate / 1048576.);
            if size > 0 {
                s += &format!(
                    "    осталось {:02}:{:02}:{:02}",
                    eta / 3600,
                    eta / 60 % 60,
                    eta % 60
                );
            }
            s
        } else {
            "Подключение…".into()
        };
        let progress = if size == 0 {
            format_bytes(n)
        } else {
            format!(
                "{:.1}%    {}  /  {}",
                pct * 100.,
                format_bytes(n),
                format_bytes(size)
            )
        };
        ui.horizontal_wrapped(|ui| {
            ui.monospace(progress);
            ui.colored_label(if idle >= 5 { ui_theme::WARN } else { OK }, status);
        });
        ui.add(
            egui::ProgressBar::new(if size == 0 { 0. } else { pct.min(1.) as f32 })
                .desired_width(ui.available_width())
                .desired_height(7.)
                .fill(ui_theme::ACCENT),
        );
    }
}
