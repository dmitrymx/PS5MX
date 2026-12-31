use std::io::Read;
use std::net::TcpStream;
use std::time::Duration;

/// Чтение хвоста kernel log с nexHEN klogsrv (порт 3232).
pub fn fetch_tail(host: &str, port: u16, max_bytes: usize) -> Result<String, String> {
    let mut stream =
        TcpStream::connect((host.trim(), port)).map_err(|e| format!("klog {host}:{port}: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let mut buf = vec![0u8; max_bytes];
    let mut out = Vec::new();
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                if out.len() >= max_bytes {
                    break;
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                break;
            }
            Err(e) => return Err(format!("klog read: {e}")),
        }
    }
    if out.is_empty() {
        return Ok(
            "(нет данных — включи Kernel Log Server в nexHEN → Configuration → Services)".into(),
        );
    }
    let start = out.len().saturating_sub(max_bytes);
    Ok(String::from_utf8_lossy(&out[start..]).into_owned())
}
