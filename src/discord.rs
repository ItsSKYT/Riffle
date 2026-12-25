//! Discord status: tells the Discord app on this computer what is playing, over its local pipe.
//! Off until the user enters the id of their own Discord application in Settings.

use std::{
    io::{Error, Read, Result, Write},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

use crate::model::Item;

/// How often to look for Discord while it is not running.
const RETRY: Duration = Duration::from_secs(15);
/// Discord ignores more than a few updates in a row.
const GAP: Duration = Duration::from_secs(3);
/// A start that moved by less than this is the same playback, not a seek.
const DRIFT_MS: u64 = 3000;

#[derive(Clone, PartialEq, Debug)]
struct Song {
    name: String,
    artist: String,
    album: String,
    art: Option<String>,
    start: u64,
    /// Zero when the length is not known, as in live radio.
    length: u64,
}

struct Update {
    id: String,
    song: Option<Song>,
}

pub struct Discord {
    tx: Sender<Update>,
    last: Option<(String, Song)>,
}

/// Application ids are plain numbers.
pub fn valid(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

impl Discord {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("riffle-discord".into()).stack_size(256 * 1024).spawn(move || run(rx));
        Self { tx, last: None }
    }

    /// Shows the playing item, or clears the status when there is none. Cheap to call with every tick.
    pub fn show(&mut self, id: &str, item: Option<&Item>, pos: f64, dur: f64) {
        let song = item.filter(|_| valid(id)).map(|i| Song {
            name: i.name.to_string(),
            artist: i.artist.to_string(),
            album: i.album.to_string(),
            art: i.art(512).filter(|u| u.starts_with("https://")),
            start: now_ms().saturating_sub((pos.max(0.) * 1000.) as u64),
            length: (dur.max(0.) * 1000.) as u64,
        });
        let next = song.map(|s| (id.to_string(), s));
        if same(&self.last, &next) {
            return;
        }
        self.last = next.clone();
        let _ = self.tx.send(Update { id: id.to_string(), song: next.map(|n| n.1) });
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn same(a: &Option<(String, Song)>, b: &Option<(String, Song)>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some((ia, a)), Some((ib, b))) => ia == ib && a.start.abs_diff(b.start) < DRIFT_MS && *a == Song { start: a.start, ..b.clone() },
        _ => false,
    }
}

fn activity(s: &Song) -> Value {
    // Discord wants at least two characters and at most 128.
    let clip = |s: &str| format!("{:<2}", s.chars().take(120).collect::<String>());
    let mut a = json!({
        "type": 2,
        "details": clip(&s.name),
        "state": clip(if s.artist.is_empty() { "Apple Music" } else { &s.artist }),
        "timestamps": { "start": s.start },
    });
    if s.length > 0 {
        a["timestamps"]["end"] = json!(s.start + s.length);
    }
    if let Some(url) = &s.art {
        a["assets"] = json!({ "large_image": url });
        if !s.album.is_empty() {
            a["assets"]["large_text"] = json!(clip(&s.album));
        }
    }
    a
}

fn run(rx: Receiver<Update>) {
    let mut pipe = None;
    let mut todo: Option<Update> = None;
    loop {
        let next = if todo.is_some() { rx.recv_timeout(RETRY) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match next {
            Ok(u) => todo = Some(u),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Ok(newer) = rx.try_recv() {
            todo = Some(newer);
        }
        let Some(u) = todo.take() else { continue };
        if pipe.as_ref().is_some_and(|(id, _)| *id != u.id) {
            pipe = None; // closing the pipe clears the status
        }
        if pipe.is_none() && u.song.is_none() {
            continue;
        }
        if deliver(&mut pipe, &u) {
            std::thread::sleep(GAP);
        } else if u.song.is_some() {
            todo = Some(u);
        }
    }
}

/// Discord may have been restarted since the last update, so a dead pipe gets one fresh try.
fn deliver(pipe: &mut Option<(String, std::fs::File)>, u: &Update) -> bool {
    for _ in 0..2 {
        if pipe.is_none() {
            *pipe = open(&u.id).map(|p| (u.id.clone(), p));
        }
        let Some((_, p)) = pipe else { return false };
        let message = json!({
            "cmd": "SET_ACTIVITY",
            "nonce": now_ms().to_string(),
            "args": { "pid": std::process::id(), "activity": u.song.as_ref().map(activity) },
        });
        if send(p, 1, &message).is_ok() {
            return true;
        }
        *pipe = None;
    }
    false
}

fn open(id: &str) -> Option<std::fs::File> {
    (0..10).find_map(|n| {
        let mut p = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok()?;
        send(&mut p, 0, &json!({ "v": 1, "client_id": id })).ok()?;
        Some(p)
    })
}

/// Writes one frame and reads the reply, since Discord answers every frame. Opcode 2 means it hung up.
fn send(p: &mut (impl Read + Write), op: u32, v: &Value) -> Result<()> {
    let body = v.to_string();
    let mut frame = Vec::with_capacity(body.len() + 8);
    frame.extend(op.to_le_bytes());
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body.as_bytes());
    p.write_all(&frame)?;
    let (mut op, mut len) = ([0u8; 4], [0u8; 4]);
    p.read_exact(&mut op)?;
    p.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len > 1 << 20 {
        return Err(Error::other("oversized reply"));
    }
    std::io::copy(&mut p.take(len as u64), &mut std::io::sink())?;
    if u32::from_le_bytes(op) == 2 { Err(Error::other("Discord closed the connection")) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        reply: std::io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }
    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> Result<usize> {
            self.reply.read(b)
        }
    }
    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> Result<usize> {
            self.sent.write(b)
        }
        fn flush(&mut self) -> Result<()> {
            Ok(())
        }
    }

    fn song() -> Song {
        Song {
            name: "So What".into(),
            artist: "Miles Davis".into(),
            album: "Kind of Blue".into(),
            art: Some("https://x/512x512bb.jpg".into()),
            start: 1_000_000,
            length: 545_000,
        }
    }

    #[test]
    fn describes_a_song() {
        let a = activity(&song());
        assert_eq!((&a["type"], &a["details"], &a["state"]), (&json!(2), &json!("So What"), &json!("Miles Davis")));
        assert_eq!(a["timestamps"], json!({ "start": 1_000_000, "end": 1_545_000 }));
        assert_eq!(a["assets"], json!({ "large_image": "https://x/512x512bb.jpg", "large_text": "Kind of Blue" }));
        let live = activity(&Song { name: "X".into(), artist: String::new(), art: None, length: 0, ..song() });
        assert_eq!((&live["details"], &live["state"]), (&json!("X "), &json!("Apple Music")));
        assert!(live["timestamps"].get("end").is_none() && live.get("assets").is_none());
    }

    #[test]
    fn repeats_only_what_changed() {
        let at = |start| Some(("1".to_string(), Song { start, ..song() }));
        assert!(same(&None, &None) && !same(&None, &at(0)) && !same(&at(0), &None));
        assert!(same(&at(10_000), &at(11_500)));
        assert!(!same(&at(10_000), &at(40_000)));
        assert!(!same(&at(0), &Some(("2".into(), Song { start: 0, ..song() }))));
        assert!(!same(&at(0), &Some(("1".into(), Song { start: 0, name: "Other".into(), ..song() }))));
    }

    #[test]
    fn talks_in_frames() {
        let reply = |op: u32| [&op.to_le_bytes()[..], &2u32.to_le_bytes(), b"{}"].concat();
        let mut p = Fake { reply: std::io::Cursor::new(reply(1)), sent: vec![] };
        assert!(send(&mut p, 1, &json!({ "a": 1 })).is_ok());
        assert_eq!(p.sent, [&1u32.to_le_bytes()[..], &7u32.to_le_bytes(), br#"{"a":1}"#].concat());
        assert!(send(&mut p, 1, &json!({})).is_err());
        let mut closed = Fake { reply: std::io::Cursor::new(reply(2)), sent: vec![] };
        assert!(send(&mut closed, 0, &json!({})).is_err());
    }

    #[test]
    fn knows_an_id() {
        assert!(valid("123456789012345678"));
        assert!(!valid("") && !valid("12345") && !valid("12345678901234567a"));
    }
}
