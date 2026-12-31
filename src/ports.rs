use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

#[derive(Clone, Default, Debug)]
pub struct PortProbe {
    pub pkg_9090: bool,
    pub elf_9021: bool,
    pub ftp_2121: bool,
    pub pm_8084: bool,
    pub klog_3232: bool,
}

pub fn probe_host(host: &str, ftp_port: u16) -> PortProbe {
    let h = host.trim();
    PortProbe {
        pkg_9090: tcp_open(h, 9090),
        elf_9021: tcp_open(h, 9021),
        ftp_2121: tcp_open(h, ftp_port),
        pm_8084: tcp_open(h, 8084),
        klog_3232: tcp_open(h, 3232),
    }
}

fn tcp_open(host: &str, port: u16) -> bool {
    let addr: SocketAddr = match format!("{host}:{port}").parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(900)).is_ok()
}
