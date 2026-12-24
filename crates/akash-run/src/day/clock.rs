//! Where the day lies in real time, and the clock times in its sentences.

use serde_json::Value;

use super::when::{DAY, MINUTE, Moment, Time, since_midnight};

/// The moment the day is opened at is the minute in which the first window opens. Everything
/// else keeps its distance to it.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub moment: Moment,
    now_ms: i64,
    utc_offset_min: i32,
}

impl Clock {
    pub fn new(moment: Moment, now_ms: i64, utc_offset_min: i32) -> Self {
        Self {
            moment,
            // Moved by whole minutes, a sentence names the minute of the step it is about.
            now_ms: now_ms - now_ms.rem_euclid(MINUTE),
            utc_offset_min,
        }
    }

    /// Everything happens when it is written down.
    #[cfg(test)]
    pub fn unmoved(moment: &str) -> Self {
        let moment: Moment = moment.parse().unwrap();
        Self::new(moment, moment.at.0, 0)
    }

    pub fn real(&self, at: Time) -> i64 {
        self.now_ms + at.0 - self.moment.at.0
    }

    /// The other way round.
    pub fn time(&self, real_ms: i64) -> Time {
        Time(real_ms - self.now_ms + self.moment.at.0)
    }

    /// Moves the clock times in all texts. A time that stands alone is when something
    /// happens, and that stays as it is written.
    pub fn moves(&self, file: &mut Value) {
        match file {
            Value::String(text) if since_midnight(text).is_none() => *text = self.moved(text),
            Value::Array(values) => values.iter_mut().for_each(|value| self.moves(value)),
            Value::Object(values) => values.values_mut().for_each(|value| self.moves(value)),
            _ => {}
        }
    }

    fn moved(&self, text: &str) -> String {
        let more = |c: char| c.is_ascii_digit() || c == ':';
        let mut moved = String::with_capacity(text.len());
        let mut done = 0;
        for (colon, _) in text.match_indices(':') {
            let (start, end) = (colon.saturating_sub(2), colon + 3);
            let Some(time) = text.get(start..end).and_then(since_midnight) else {
                continue;
            };
            if text[..start].ends_with(more) || text[end..].starts_with(more) {
                continue;
            }
            moved.push_str(&text[done..start]);
            moved.push_str(&self.shows(Time::of_the_day(time)));
            done = end;
        }
        moved.push_str(&text[done..]);
        moved
    }

    /// What a clock shows when this happens.
    fn shows(&self, written: Time) -> String {
        let at = self.moment.when(written).unwrap_or(written);
        let local = self.real(at) + i64::from(self.utc_offset_min) * MINUTE;
        let minutes = local.rem_euclid(DAY) / MINUTE;
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_clock_times_inside_a_text_move() {
        // 14:45 is 00:20 in the zone of the window.
        let clock = Clock::new("14:45".parse().unwrap(), 20 * MINUTE + 37_000 - DAY, 0);
        for (text, moved) in [
            ("In one step since 13:51.", "In one step since 23:26."),
            ("14:45, 22:14 and 00:00", "00:20, 07:49 and 09:35"),
            ("“13:51”: 14:45…", "“23:26”: 00:20…"),
            ("127.0.0.1:4173 and 0:07", "127.0.0.1:4173 and 0:07"),
            ("12:34:56, 112:34, 12:345", "12:34:56, 112:34, 12:345"),
            ("light: 60 pictures a second", "light: 60 pictures a second"),
            ("ä:51 :12 24:10 13:60 x:", "ä:51 :12 24:10 13:60 x:"),
        ] {
            assert_eq!(clock.moved(text), moved);
        }

        let mut file = serde_json::json!({"at": "13:51", "why": ["Since 13:51.", 3]});
        clock.moves(&mut file);
        let expected = serde_json::json!({"at": "13:51", "why": ["Since 23:26.", 3]});
        assert_eq!(file, expected);
    }
}
