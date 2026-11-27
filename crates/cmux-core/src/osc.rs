//! Minimal OSC (Operating System Command) scanner for the raw PTY byte
//! stream.
//!
//! cmux-style notifications are driven by the same terminal sequences the
//! original uses:
//!
//! * `OSC 9 ; <message>` — desktop notification (iTerm2/Ghostty convention).
//! * `OSC 99 ; <message>` — same, alternate number.
//! * `OSC 777 ; notify ; <title> ; <body>` — explicit notify sequence.
//! * `OSC 7 ; file://<host>/<path>` — current working directory report.
//! * `OSC 0/1/2 ; <title>` — window/tab title.
//!
//! Sequences end with BEL (`0x07`) or ST (`ESC \`). The scanner keeps a
//! small pending buffer so a sequence split across PTY reads is still
//! recognised. Bytes that are not part of an OSC sequence are ignored.

use std::path::PathBuf;

/// An event decoded from the terminal output stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OscEvent {
    /// An agent (or anything else) asks for attention.
    Notification { title: Option<String>, body: String },
    /// The shell reported its current working directory (OSC 7).
    Cwd(PathBuf),
    /// The shell set the window title (OSC 0/1/2).
    Title(String),
}

/// Incremental scanner over raw PTY output bytes.
#[derive(Debug, Default)]
pub struct OscScanner {
    /// Bytes of an OSC sequence not yet terminated.
    pending: Vec<u8>,
}

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
/// Maximum buffered size for one unterminated sequence; beyond this the
/// buffer is dropped so garbage can never grow it without bound.
const MAX_PENDING: usize = 64 * 1024;

impl OscScanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a chunk of PTY output. Returns every complete OSC event found
    /// in this chunk (in order).
    pub fn feed(&mut self, data: &[u8]) -> Vec<OscEvent> {
        self.pending.extend_from_slice(data);
        let mut events = Vec::new();
        let mut cursor = 0usize;

        loop {
            // Find the next OSC introducer `ESC ]`.
            let Some(rel) = find_subsequence(&self.pending[cursor..], &[ESC, b']']) else {
                break;
            };
            let start = cursor + rel;

            // Find the terminator after the introducer: BEL, or ST (`ESC \`).
            let mut end: Option<usize> = None; // index just past the terminator
            let mut i = start + 2;
            while i < self.pending.len() {
                if self.pending[i] == BEL {
                    end = Some(i + 1);
                    break;
                }
                if self.pending[i] == ESC
                    && i + 1 < self.pending.len()
                    && self.pending[i + 1] == b'\\'
                {
                    end = Some(i + 2);
                    break;
                }
                i += 1;
            }
            let Some(end) = end else {
                // Unterminated sequence: keep it for the next chunk.
                break;
            };

            let body_end = if self.pending[end - 1] == BEL {
                end - 1
            } else {
                end - 2
            };
            let body = &self.pending[start + 2..body_end];
            if let Some(event) = parse_osc(body) {
                events.push(event);
            }
            cursor = end;
        }

        // Drop consumed bytes, keep any trailing unterminated sequence.
        if cursor > 0 {
            self.pending.drain(..cursor);
        }
        if self.pending.len() > MAX_PENDING {
            self.pending.clear();
        }
        events
    }
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Decode one complete OSC body (without introducer or terminator).
fn parse_osc(body: &[u8]) -> Option<OscEvent> {
    let text = String::from_utf8_lossy(body);
    let mut parts = text.splitn(2, ';');
    let command = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("");
    match command {
        "0" | "1" | "2" => {
            let title = rest.trim().to_string();
            if title.is_empty() {
                None
            } else {
                Some(OscEvent::Title(title))
            }
        }
        "7" => parse_osc7(rest).map(OscEvent::Cwd),
        "9" | "99" => {
            let body = rest.trim().to_string();
            if body.is_empty() {
                None
            } else {
                Some(OscEvent::Notification { title: None, body })
            }
        }
        "777" => {
            let mut fields = rest.splitn(3, ';');
            let kind = fields.next().unwrap_or("");
            if kind != "notify" {
                return None;
            }
            let title = fields.next().unwrap_or("").trim().to_string();
            let body = fields.next().unwrap_or("").trim().to_string();
            if body.is_empty() {
                return None;
            }
            Some(OscEvent::Notification {
                title: if title.is_empty() { None } else { Some(title) },
                body,
            })
        }
        _ => None,
    }
}

/// Parse an OSC 7 URI (`file://host/path`) into a local path.
/// Percent-decoding is applied; the host part is ignored.
fn parse_osc7(uri: &str) -> Option<PathBuf> {
    let uri = uri.trim();
    let without_scheme = uri.strip_prefix("file://").unwrap_or(uri);
    // Drop the host part up to the first `/`.
    let path = match without_scheme.find('/') {
        Some(idx) => &without_scheme[idx..],
        None => return None,
    };
    Some(PathBuf::from(percent_decode(path)))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(scanner: &mut OscScanner, data: &[u8]) -> Vec<OscEvent> {
        scanner.feed(data)
    }

    #[test]
    fn osc9_bel_terminated() {
        let mut s = OscScanner::new();
        let events = feed_all(
            &mut s,
            b"hello \x1b]9;Claude is waiting for your input\x07 world",
        );
        assert_eq!(
            events,
            vec![OscEvent::Notification {
                title: None,
                body: "Claude is waiting for your input".to_string()
            }]
        );
    }

    #[test]
    fn osc9_st_terminated() {
        let mut s = OscScanner::new();
        let events = feed_all(&mut s, b"\x1b]9;done\x1b\\");
        assert_eq!(
            events,
            vec![OscEvent::Notification {
                title: None,
                body: "done".to_string()
            }]
        );
    }

    #[test]
    fn osc777_notify_with_title() {
        let mut s = OscScanner::new();
        let events = feed_all(
            &mut s,
            b"\x1b]777;notify;Build finished;All tests passed\x07",
        );
        assert_eq!(
            events,
            vec![OscEvent::Notification {
                title: Some("Build finished".to_string()),
                body: "All tests passed".to_string()
            }]
        );
    }

    #[test]
    fn osc7_cwd() {
        let mut s = OscScanner::new();
        let events = feed_all(
            &mut s,
            b"\x1b]7;file://DESKTOP-ABC/C:/Users/Duarte/project\x07",
        );
        assert_eq!(
            events,
            vec![OscEvent::Cwd(PathBuf::from("/C:/Users/Duarte/project"))]
        );
    }

    #[test]
    fn osc7_percent_decoding() {
        let mut s = OscScanner::new();
        let events = feed_all(&mut s, b"\x1b]7;file://host/home/user/my%20project\x07");
        assert_eq!(
            events,
            vec![OscEvent::Cwd(PathBuf::from("/home/user/my project"))]
        );
    }

    #[test]
    fn osc_title() {
        let mut s = OscScanner::new();
        let events = feed_all(&mut s, b"\x1b]0;my title\x07");
        assert_eq!(events, vec![OscEvent::Title("my title".to_string())]);
    }

    #[test]
    fn split_across_chunks() {
        let mut s = OscScanner::new();
        assert!(feed_all(&mut s, b"\x1b]9;Claude is").is_empty());
        let events = feed_all(&mut s, b" waiting\x07");
        assert_eq!(
            events,
            vec![OscEvent::Notification {
                title: None,
                body: "Claude is waiting".to_string()
            }]
        );
    }

    #[test]
    fn multiple_sequences_and_plain_text() {
        let mut s = OscScanner::new();
        let events = feed_all(&mut s, b"a\x1b]9;first\x07b\x1b]9;second\x07c");
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            OscEvent::Notification {
                title: None,
                body: "first".to_string()
            }
        );
        assert_eq!(
            events[1],
            OscEvent::Notification {
                title: None,
                body: "second".to_string()
            }
        );
    }

    #[test]
    fn unknown_osc_ignored() {
        let mut s = OscScanner::new();
        let events = feed_all(&mut s, b"\x1b]52;c;aGVsbG8=\x07");
        assert!(events.is_empty());
    }
}
