pub(super) const MINUTE: i64 = 60_000;
pub(super) const HOUR: i64 = 60 * MINUTE;
pub(super) const DAY: i64 = 24 * HOUR;

/// The local day the sample world is placed around. Days are counted from it: 0 is
/// today, -1 yesterday, 9 the launch.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Today {
    now_ms: i64,
    midnight_ms: i64,
}

impl Today {
    pub fn new(now_ms: i64, utc_offset_min: i32) -> Self {
        let offset = i64::from(utc_offset_min) * MINUTE;
        Self {
            now_ms,
            midnight_ms: (now_ms + offset).div_euclid(DAY) * DAY - offset,
        }
    }

    pub(super) fn at(&self, day: i64, hour: i64, minute: i64) -> i64 {
        self.midnight_ms + day * DAY + hour * HOUR + minute * MINUTE
    }

    /// For things that have already happened. Someone starting AkashOS before this
    /// morning's mail is due finds it sent at midnight, not in the future.
    pub(super) fn past(&self, day: i64, hour: i64, minute: i64) -> i64 {
        let at = self.at(day, hour, minute);
        if at > self.now_ms {
            self.midnight_ms
        } else {
            at
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_follows_the_person_not_utc() {
        // 29 February 2024, 23:30 UTC. In Tokyo it is already 08:30 on 1 March.
        let now = 1_709_249_400_000;
        let tokyo = Today::new(now, 540);
        assert_eq!(tokyo.at(0, 8, 30), now);
        assert_eq!(Today::new(now, 0).at(1, 0, 0) - now, 30 * MINUTE);
        assert_eq!(tokyo.past(0, 8, 30), now);
        assert_eq!(tokyo.past(0, 8, 31), tokyo.at(0, 0, 0));
    }
}
