use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use transfer::Meter;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
fn file(tag: &str, size: u64) -> Temp {
    let path = std::env::temp_dir().join(format!("ps5mx-{}-{tag}.pkg", std::process::id()));
    std::fs::File::create_new(&path)
        .unwrap()
        .set_len(size)
        .unwrap();
    Temp(path)
}
fn server() -> (TcpListener, u16) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    (l, port)
}
#[test]
fn http_over_4gib() {
    let size = (1u64 << 32) + 123;
    let f = file("large", size);
    let (l, port) = server();
    let recv = thread::spawn(move || {
        let (socket, _) = l.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        let mut r = BufReader::new(socket);
        let mut header = String::new();
        while !header.ends_with("\r\n\r\n") {
            assert!(r.read_line(&mut header).unwrap() > 0);
        }
        assert!(header
            .to_lowercase()
            .contains(&format!("content-length: {size}")));
        assert_eq!(
            std::io::copy(&mut r.by_ref().take(size), &mut std::io::sink()).unwrap(),
            size
        );
        let body = r#"{"items":[]}"#;
        write!(
            r.get_mut(),
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });
    let m = Arc::new(Meter::default());
    NexHenClient::new("127.0.0.1", port)
        .upload_pkg_stream(&f.0, m.clone())
        .unwrap();
    assert_eq!(m.bytes.load(Ordering::Relaxed), size);
    recv.join().unwrap();
}
#[test]
fn cancel_during_backpressure() {
    let (l, port) = server();
    let f = file("stop", 64 << 20);
    let m = Arc::new(Meter::default());
    let stop = m.clone();
    let recv = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        thread::sleep(Duration::from_millis(450));
        stop.stop.store(true, Ordering::Relaxed);
        s
    });
    let now = Instant::now();
    let e = NexHenClient::new("127.0.0.1", port)
        .upload_pkg_stream(&f.0, m)
        .unwrap_err();
    assert!(e.contains("Остановлено"));
    assert!(now.elapsed() < Duration::from_secs(3));
    recv.join().unwrap();
}
#[test]
fn truncated_copy() {
    let m = Meter::default();
    m.set_size(10);
    assert!(m.copy(&mut &b"short"[..], &mut std::io::sink()).is_err());
}
#[test]
fn ftp_roundtrip() {
    let (l, port) = server();
    let f = file("ftp", 0);
    std::fs::write(&f.0, b"abc\0\r\nxyz").unwrap();
    let dest = Temp(f.0.with_extension("download"));
    let worker = thread::spawn(move || {
        let mut data = Vec::new();
        for _ in 0..3 {
            let (mut socket, _) = l.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(6)))
                .unwrap();
            let mut passive = None;
            socket.write_all(b"220 Ready\r\n").unwrap();
            for line in BufReader::new(socket.try_clone().unwrap()).lines() {
                let cmd = line.unwrap();
                let response = match cmd.split_whitespace().next().unwrap() {
                    "USER" => "331 Password",
                    "PASS" => "230 ok",
                    "CWD" | "RNTO" => "250 ok",
                    "RNFR" => "350 ok",
                    "TYPE" => "200 ok",
                    "PASV" => {
                        let (p, port) = server();
                        passive = Some(p);
                        write!(
                            socket,
                            "227 Entering Passive Mode (127,0,0,1,{},{})\r\n",
                            port / 256,
                            port % 256
                        )
                        .unwrap();
                        continue;
                    }
                    "SIZE" => "213 9",
                    "RETR" | "STOR" | "NLST" | "LIST" => {
                        socket.write_all(b"150 data\r\n").unwrap();
                        let (mut d, _) = passive.take().unwrap().accept().unwrap();
                        if cmd.starts_with("STOR") {
                            assert!(cmd.ends_with(".ps5mx.part"));
                            d.read_to_end(&mut data).unwrap();
                        }
                        if cmd.starts_with("RETR") {
                            d.write_all(&data).unwrap();
                        }
                        if cmd.starts_with("LIST") {
                            d.write_all(b"-rw-r--r-- 1 root root 9 Jan 02 2026 test file.pkg\r\n")
                                .unwrap();
                        }
                        drop(d);
                        "226 done"
                    }
                    _ => panic!("{cmd}"),
                };
                write!(socket, "{response}\r\n").unwrap();
            }
        }
    });
    let ftp = FtpConsole::new("127.0.0.1", port);
    ftp.upload_file(&f.0, "/test file.pkg", &Meter::default())
        .unwrap();
    assert_eq!(ftp.list_dir("/").unwrap()[0].path, "/test file.pkg");
    ftp.download_file("/test file.pkg", &dest.0, &Meter::default())
        .unwrap();
    assert_eq!(std::fs::read(&dest.0).unwrap(), b"abc\0\r\nxyz");
    worker.join().unwrap();
}

#[test]
fn no_confirmation_is_not_success() {
    let (l, port) = server();
    let f = file("timeout", 512);
    let recv = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
        let _ = std::io::copy(&mut &s, &mut std::io::sink());
    });
    let now = Instant::now();
    let result = NexHenClient::new("127.0.0.1", port).upload_pkg_stream(&f.0, Arc::default());
    assert!(result.unwrap_err().contains("без прогресса"));
    assert!(now.elapsed() < Duration::from_secs(5));
    recv.join().unwrap();
}
