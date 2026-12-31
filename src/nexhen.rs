use crate::transfer::Meter;
use futures_util::StreamExt;
use reqwest::blocking::Client;
use reqwest::header::HeaderMap;
use serde::Deserialize;
use serde_json::Value;
use std::io::Write;
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
pub struct QueueItem {
    pub id: i64,
    pub label: Option<String>,
    pub state: Option<String>,
    pub sent: Option<u64>,
    pub size: Option<u64>,
    pub pct: Option<f64>,
    pub msg: Option<String>,
    pub target: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QueueState {
    #[serde(rename = "deleteAfter")]
    pub delete_after: Option<bool>,
    pub items: Vec<QueueItem>,
}

pub struct NexHenClient {
    base: String,
    http: Client,
}

impl NexHenClient {
    pub fn new(host: &str, port: u16) -> Self {
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("http client");
        Self {
            base: format!("http://{}:{}", host.trim(), port),
            http,
        }
    }

    fn post_empty(&self, path: &str) -> Result<QueueState, String> {
        let url = format!("{}{}", self.base, path);
        let resp = self
            .http
            .post(&url)
            .headers(no_origin_headers())
            .send()
            .map_err(|e| e.to_string())?;
        parse_state(resp)
    }

    pub fn fetch_state(&self) -> Result<QueueState, String> {
        let url = format!("{}/state", self.base);
        let resp = self
            .http
            .get(&url)
            .timeout(Duration::from_secs(8))
            .send()
            .map_err(|e| e.to_string())?;
        parse_state(resp)
    }

    pub fn toggle_delete(&self) -> Result<QueueState, String> {
        self.post_empty("/toggle-delete")
    }

    pub fn clear_finished(&self) -> Result<QueueState, String> {
        self.post_empty("/clear")
    }

    pub fn pause(&self, id: i64) -> Result<QueueState, String> {
        self.post_empty(&format!("/pause?id={}", id))
    }

    pub fn resume(&self, id: i64) -> Result<QueueState, String> {
        self.post_empty(&format!("/resume?id={}", id))
    }

    pub fn cancel(&self, id: i64) -> Result<QueueState, String> {
        self.post_empty(&format!("/cancel?id={}", id))
    }

    pub fn remove(&self, id: i64) -> Result<QueueState, String> {
        self.post_empty(&format!("/remove?id={}", id))
    }

    pub fn retry(&self, id: i64) -> Result<QueueState, String> {
        self.post_empty(&format!("/retry?id={}", id))
    }

    pub fn add_target(&self, target: &str) -> Result<QueueState, String> {
        let url = format!("{}/add", self.base);
        let resp = self
            .http
            .post(&url)
            .headers(no_origin_headers())
            .body(target.trim().to_string())
            .send()
            .map_err(|e| e.to_string())?;
        parse_state(resp)
    }

    /// POST /api/install {"target": "..."} — PKG уже на консоли или URL (nexHEN 1.50).
    pub fn api_install(&self, target: &str) -> Result<QueueState, String> {
        let url = format!("{}/api/install", self.base);
        let body = serde_json::json!({ "target": target.trim() }).to_string();
        let resp = self
            .http
            .post(&url)
            .headers(no_origin_headers())
            .header("Content-Type", "application/json")
            .body(body)
            .timeout(Duration::from_secs(60))
            .send()
            .map_err(|e| e.to_string())?;
        parse_state(resp)
    }

    pub fn upload_pkg_stream(&self, path: &Path, m: Arc<Meter>) -> Result<QueueState, String> {
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("Нет имени")?;
        let url = format!("{}/upload?name={}", self.base, urlencoding::encode(name));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async {
            let count = m.clone();
            let request = async move {
                let file = tokio::fs::File::open(path)
                    .await
                    .map_err(|e| e.to_string())?;
                let size = file.metadata().await.map_err(|e| e.to_string())?.len();
                if size == 0 {
                    return Err("Пустой файл".into());
                }
                count.total.store(size, Ordering::Relaxed);
                let stream = tokio_util::io::ReaderStream::with_capacity(file, 256 * 1024).inspect(
                    move |r| {
                        if let Ok(bytes) = r {
                            count.bytes.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                        }
                    },
                );
                let client = reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .connect_timeout(Duration::from_secs(10))
                    .tcp_keepalive(Duration::from_secs(20))
                    .build()
                    .map_err(|e| e.to_string())?;
                let response = client
                    .post(url)
                    .header("Content-Length", size)
                    .body(reqwest::Body::wrap_stream(stream))
                    .send()
                    .await
                    .map_err(|e| format!("{e:?}"))?;
                let status = response.status();
                let text = response.text().await.map_err(|e| e.to_string())?;
                decode(status, &text)
            };
            let mut request = Box::pin(request);
            let mut last = std::time::Instant::now();
            let mut n = 0;
            loop {
                m.check().map_err(|e| e.to_string())?;
                if let Ok(result) =
                    tokio::time::timeout(Duration::from_millis(200), request.as_mut()).await
                {
                    let state = result?;
                    m.verify()?;
                    return Ok(state);
                }
                let current = m.bytes.load(Ordering::Relaxed);
                if n != current {
                    last = std::time::Instant::now();
                    n = current;
                }
                if last.elapsed()
                    >= if cfg!(test) {
                        Duration::from_secs(2)
                    } else {
                        Duration::from_secs(120)
                    }
                {
                    return Err("120 с без прогресса. Проверьте очередь PS5 перед повтором".into());
                }
            }
        })
    }
}
fn no_origin_headers() -> HeaderMap {
    HeaderMap::new()
}

fn parse_state(resp: reqwest::blocking::Response) -> Result<QueueState, String> {
    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    decode(status, &text)
}
fn decode(status: reqwest::StatusCode, text: &str) -> Result<QueueState, String> {
    if !status.is_success() {
        return Err(format!(
            "HTTP {}: {}",
            status,
            text.chars().take(200).collect::<String>()
        ));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| {
        format!(
            "JSON: {} — {}",
            e,
            text.chars().take(120).collect::<String>()
        )
    })?;
    if v.get("deleteAfter").is_some() || v.get("items").is_some() {
        serde_json::from_value(v).map_err(|e| e.to_string())
    } else {
        Err(format!(
            "не ответ nexHEN PKG: {}",
            text.chars().take(160).collect::<String>()
        ))
    }
}

pub fn send_elf(host: &str, port: u16, path: &Path) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let addr = format!("{}:{}", host.trim(), port);
    let mut stream = TcpStream::connect(&addr).map_err(|e| format!("{}: {}", addr, e))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .ok();
    stream.write_all(&data).map_err(|e| e.to_string())?;
    stream.shutdown(std::net::Shutdown::Write).ok();
    Ok(())
}

pub fn format_bytes(n: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if n >= 1_000_000_000 {
        format!("{:.2} ГиБ", n as f64 / GB)
    } else if n >= 1_000_000 {
        format!("{:.1} МиБ", n as f64 / MB)
    } else {
        format!("{} Б", n)
    }
}

pub fn item_fraction(item: &QueueItem) -> f32 {
    let state = item.state.as_deref().unwrap_or("");
    if state == "done" {
        return 1.0;
    }
    if let Some(p) = item
        .pct
        .filter(|_| state != "uploading" || item.size.unwrap_or(0) == 0)
    {
        return (p / 100.0) as f32;
    }
    let sent = item.sent.unwrap_or(0);
    let size = item.size.unwrap_or(0);
    if state == "uploading" && size > 0 {
        return (sent as f64 / size as f64) as f32;
    }
    if state == "installing" {
        return item.pct.map(|p| (p / 100.0) as f32).unwrap_or(0.0);
    }
    if state == "done" {
        return 1.0;
    }
    0.0
}

pub fn item_progress(item: &QueueItem) -> String {
    let state = item.state.as_deref().unwrap_or("?");
    let sent = item.sent.unwrap_or(0);
    let size = item.size.unwrap_or(0);
    if state == "uploading" && size > 0 {
        format!("{} · {}/{}", state, format_bytes(sent), format_bytes(size))
    } else if let Some(p) = item.pct {
        format!("{} · {:.0}%", state, p)
    } else {
        state.to_string()
    }
}
