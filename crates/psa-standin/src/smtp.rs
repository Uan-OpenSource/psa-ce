//! A stand-in SMTP server for tests (#56): speaks just enough SMTP for lettre, keeps every
//! message it accepts, and can be told to refuse recipients. No real mail ever leaves a test.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct StubSmtp {
    /// Where it listens, on 127.0.0.1.
    pub port: u16,
    /// The messages accepted, as they came over the wire.
    pub got: Arc<Mutex<Vec<String>>>,
    /// While true, every recipient is refused with 550.
    pub refuse: Arc<AtomicBool>,
}

impl StubSmtp {
    pub fn start() -> StubSmtp {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let got: Arc<Mutex<Vec<String>>> = Default::default();
        let refuse: Arc<AtomicBool> = Default::default();
        let (g, r) = (got.clone(), refuse.clone());
        std::thread::spawn(move || {
            for conn in l.incoming() {
                let Ok(mut out) = conn else { return };
                let (g, r) = (g.clone(), r.clone());
                std::thread::spawn(move || {
                    let mut inp = BufReader::new(out.try_clone().unwrap());
                    let _ = out.write_all(b"220 stub.example.com ESMTP\r\n");
                    let mut line = String::new();
                    loop {
                        line.clear();
                        if inp.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let cmd = line.trim_end().to_ascii_uppercase();
                        let reply: &[u8] = if cmd.starts_with("EHLO") || cmd.starts_with("HELO") {
                            b"250-stub.example.com\r\n250 8BITMIME\r\n"
                        } else if cmd.starts_with("MAIL FROM") {
                            b"250 OK\r\n"
                        } else if cmd.starts_with("RCPT TO") {
                            if r.load(Ordering::SeqCst) {
                                b"550 5.1.1 Mailbox unavailable\r\n"
                            } else {
                                b"250 OK\r\n"
                            }
                        } else if cmd == "DATA" {
                            let _ = out.write_all(b"354 Go ahead\r\n");
                            let mut msg = String::new();
                            loop {
                                line.clear();
                                if inp.read_line(&mut line).unwrap_or(0) == 0 {
                                    return;
                                }
                                if line == ".\r\n" {
                                    break;
                                }
                                msg.push_str(&line);
                            }
                            g.lock().unwrap().push(msg);
                            b"250 OK queued\r\n"
                        } else if cmd == "QUIT" {
                            let _ = out.write_all(b"221 Bye\r\n");
                            return;
                        } else {
                            b"250 OK\r\n"
                        };
                        let _ = out.write_all(reply);
                    }
                });
            }
        });
        StubSmtp { port, got, refuse }
    }

    pub fn count(&self) -> usize {
        self.got.lock().unwrap().len()
    }

    pub fn last(&self) -> String {
        self.got.lock().unwrap().last().cloned().unwrap_or_default()
    }
}
