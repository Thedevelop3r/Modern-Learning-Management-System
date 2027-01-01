use std::env;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("http") => {
            let Some(addr_str) = args.get(2) else {
                return ExitCode::FAILURE;
            };
            let Some(path) = args.get(3) else {
                return ExitCode::FAILURE;
            };
            let Ok(addr) = addr_str.parse::<SocketAddr>() else {
                return ExitCode::FAILURE;
            };
            let timeout = Duration::from_secs(2);
            let Ok(mut stream) = TcpStream::connect_timeout(&addr, timeout) else {
                return ExitCode::FAILURE;
            };
            let _ = stream.set_read_timeout(Some(timeout));
            let _ = stream.set_write_timeout(Some(timeout));
            let req = format!(
                "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
            );
            if stream.write_all(req.as_bytes()).is_err() {
                return ExitCode::FAILURE;
            }
            let mut buf = [0u8; 64];
            let Ok(n) = stream.read(&mut buf) else {
                return ExitCode::FAILURE;
            };
            let head = String::from_utf8_lossy(&buf[..n]);
            if head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200") {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("proc") => {
            if Path::new("/proc/1/stat").exists() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        _ => ExitCode::FAILURE,
    }
}
