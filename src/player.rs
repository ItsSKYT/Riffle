use std::time::Instant;

use serde_json::Value;

use crate::model::Item;

/// Mirror of the MusicKit playback state.
pub struct Player {
    pub state: u64,
    pub shuffle: bool,
    pub repeat: u64,
    pub autoplay: bool,
    pub volume: f32,
    pub pos: f64,
    pub dur: f64,
    stamp: Instant,
    pub now: Option<Item>,
    pub queue: Vec<Item>,
    /// MusicKit index of `queue[0]`.
    pub base: usize,
    pub index: usize,
    /// 1 loved, -1 disliked.
    pub rating: i64,
}

impl Player {
    pub fn new(volume: f32) -> Self {
        Self {
            state: 0,
            shuffle: false,
            repeat: 0,
            autoplay: false,
            volume,
            pos: 0.,
            dur: 0.,
            stamp: Instant::now(),
            now: None,
            queue: vec![],
            base: 0,
            index: 0,
            rating: 0,
        }
    }

    pub fn playing(&self) -> bool {
        self.state == 2
    }

    pub fn loading(&self) -> bool {
        matches!(self.state, 1 | 8 | 9)
    }

    /// Smoothly interpolated position between the once-a-second reports.
    pub fn position(&self) -> f64 {
        let p = if self.playing() { self.pos + self.stamp.elapsed().as_secs_f64().min(2.) } else { self.pos };
        if self.dur > 0. { p.min(self.dur) } else { p }
    }

    pub fn set_position(&mut self, pos: f64) {
        self.pos = pos;
        self.stamp = Instant::now();
    }

    pub fn progress(&self) -> f32 {
        if self.dur > 0. { (self.position() / self.dur) as f32 } else { 0. }
    }

    fn queued(&self) -> Option<Item> {
        self.queue.get(self.index.checked_sub(self.base)?).cloned()
    }

    pub fn upcoming(&self) -> &[Item] {
        self.queue.get(self.index + 1 - self.base.min(self.index + 1)..).unwrap_or(&[])
    }

    /// Applies one bridge message; returns true when it was a playback message.
    pub fn apply(&mut self, m: &Value) -> bool {
        match m["t"].as_str().unwrap_or("") {
            "state" => {
                self.set_position(self.position());
                self.state = m["state"].as_u64().unwrap_or(0);
                self.shuffle = m["shuffle"] == true;
                self.repeat = m["repeat"].as_u64().unwrap_or(0);
                self.autoplay = m["autoplay"] == true;
            }
            "time" => {
                self.set_position(m["pos"].as_f64().unwrap_or(0.));
                self.dur = m["dur"].as_f64().unwrap_or(0.);
            }
            "now" => self.now = Item::parse(&m["item"]).or_else(|| self.queued()),
            "queue" => {
                self.base = m["base"].as_u64().unwrap_or(0) as usize;
                self.index = m["pos"].as_u64().unwrap_or(0) as usize;
                self.queue = Item::list(&m["items"]);
                // A restored queue has no playing item until the first play.
                if self.now.is_none() {
                    self.now = self.queued();
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mirrors_queue() {
        let mut p = Player::new(0.5);
        let song = |i: u32| json!({"id": i.to_string(), "type": "song", "attributes": {"name": "x"}});
        assert!(p.apply(&json!({"t":"queue","base":10,"pos":11,"items":[song(10), song(11), song(12)]})));
        assert_eq!(p.upcoming().len(), 1);
        assert_eq!(p.upcoming()[0].id.as_ref(), "12");
        p.apply(&json!({"t":"queue","base":0,"pos":-1,"items":[song(1), song(2)]}));
        assert_eq!(p.upcoming().len(), 1);
        p.apply(&json!({"t":"time","pos":30.0,"dur":60.0}));
        assert_eq!(p.progress(), 0.5);
        assert!(!p.apply(&json!({"t":"ready"})));
    }
}
