//! The clock of this computer, in its time zone.

use jiff::ZonedDateTime;
use riggy_domain::ports::Clock;

pub struct SystemClock;

fn seconds(time: &ZonedDateTime) -> u64 {
    u64::try_from(time.timestamp().as_second()).unwrap_or(0)
}

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        seconds(&ZonedDateTime::now())
    }

    fn midnight(&self) -> u64 {
        let now = ZonedDateTime::now();
        seconds(&now.start_of_day().unwrap_or(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_has_begun_less_than_a_day_ago() {
        let midnight = SystemClock.midnight();
        let now = SystemClock.now();
        // The day on which the clock is put back has 25 hours.
        assert!(midnight <= now && now - midnight <= 25 * 60 * 60);
    }
}
