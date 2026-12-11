//! Synthetic loopback HTTP fixtures only. Never contacts a remote endpoint.
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: serde_json::Value,
}
pub struct Reply {
    pub method: &'static str,
    pub path: &'static str,
    pub status: u16,
    pub headers: Vec<(&'static str, &'static str)>,
    pub body: String,
    pub gate: Option<(
        crossbeam_channel::Sender<()>,
        crossbeam_channel::Receiver<()>,
    )>,
}
impl Reply {
    pub fn json(method: &'static str, path: &'static str, body: serde_json::Value) -> Self {
        Self {
            method,
            path,
            status: 200,
            headers: Vec::new(),
            body: body.to_string(),
            gate: None,
        }
    }
}
pub fn accept(listener: &TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                return socket;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "fixture accept timeout");
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("fixture accept failed: {e}"),
        }
    }
}
pub fn http(replies: Vec<Reply>) -> (String, JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        replies.into_iter().map(|reply| {
            let mut socket = accept(&listener);
            let mut bytes = Vec::new();
            let head_end = loop {
                let mut b = [0; 1];
                socket.read_exact(&mut b).unwrap();
                bytes.push(b[0]);
                assert!(bytes.len() < 64 * 1024);
                if bytes.ends_with(b"\r\n\r\n") { break bytes.len(); }
            };
            let head = String::from_utf8(bytes.clone()).unwrap();
            let mut lines = head.split("\r\n");
            let first = lines.next().unwrap().split_whitespace().collect::<Vec<_>>();
            assert_eq!(first[0], reply.method);
            assert_eq!(first[1], reply.path);
            let headers = lines.filter_map(|s| s.split_once(':'))
                .map(|(key, value)| (key.to_ascii_lowercase(), value.trim().to_owned())).collect::<BTreeMap<_, _>>();
            let length = headers.get("content-length").map(|s| s.parse::<usize>().unwrap()).unwrap_or(0);
            assert!(length < 2 * 1024 * 1024);
            bytes.resize(head_end + length, 0);
            socket.read_exact(&mut bytes[head_end..]).unwrap();
            let request = Request {method: first[0].into(), path: first[1].into(), headers,
                body: serde_json::from_slice(&bytes[head_end..]).unwrap_or(serde_json::Value::Null)};
            if let Some((started, release)) = reply.gate {
                started.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            let extra = reply.headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect::<String>();
            write!(socket, "HTTP/1.1 {} fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}", reply.status, reply.body.len(), extra, reply.body).unwrap();
            request
        }).collect()
    });
    (base, worker)
}
