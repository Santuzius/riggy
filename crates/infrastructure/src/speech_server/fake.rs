//! A small speech server for tests: it answers like the real one, with a sound that is easy to recognise.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

pub struct FakeServer {
    port: u16,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl FakeServer {
    /// The length of every answer.
    pub const SAMPLES: usize = 2400;
    /// The first answer to this text is silence.
    pub const SKIPPED: &str = "Skipped.";

    pub fn started() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = asked.clone();
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let kept = kept.clone();
                std::thread::spawn(move || answer(client, &kept));
            }
        });
        Self { port, asked }
    }

    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The bodies of all requests for speech so far.
    pub fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
}

fn answer(mut client: TcpStream, asked: &Mutex<Vec<Value>>) {
    let mut request = BufReader::new(client.try_clone().unwrap());
    let mut first = String::new();
    request.read_line(&mut first).unwrap();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if request.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    request.read_exact(&mut body).unwrap();
    let answer = if first.contains("/v1/audio/speech") {
        let body: Value = serde_json::from_slice(&body).unwrap();
        // The real model skips a text now and then, always with the same seed.
        let is_skipped = body["input"] == FakeServer::SKIPPED && body["seed"] == 2;
        asked.lock().unwrap().push(body);
        let sample = if is_skipped { 3i16 } else { 8192 };
        sample.to_le_bytes().repeat(FakeServer::SAMPLES)
    } else if first.contains("/v1/audio/voices") {
        br#"{"voices":[{"name":"serena"},{"name":"ryan"}]}"#.to_vec()
    } else {
        b"{}".to_vec()
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        answer.len()
    );
    let _ = client.write_all(head.as_bytes());
    // In uneven pieces, as a network delivers them.
    for piece in answer.chunks(1001) {
        let _ = client.write_all(piece);
    }
}

/// What `state` gives once it is no longer `passing`, or after ten seconds.
pub fn waited_for<T: PartialEq>(state: impl Fn() -> T, passing: T) -> T {
    let start = Instant::now();
    loop {
        let present = state();
        if present != passing || start.elapsed() > Duration::from_secs(10) {
            return present;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
