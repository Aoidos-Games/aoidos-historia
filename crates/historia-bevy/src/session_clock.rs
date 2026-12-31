//! 把窗口前台经过的时间换算为会话的整分钟意图。

use std::time::Duration;

pub(super) const RATES: [u16; 5] = [1, 10, 30, 60, 120];
const MINUTE_NANOS: u128 = Duration::from_secs(60).as_nanos();
const MAX_MINUTES_PER_FRAME: u32 = 8;

pub(super) struct ForegroundClock {
    focused: bool,
    running: bool,
}

impl Default for ForegroundClock {
    fn default() -> Self {
        Self {
            focused: false,
            running: true,
        }
    }
}

impl ForegroundClock {
    pub fn sample(
        &mut self,
        focused: bool,
        focus_changed: bool,
        running: Option<bool>,
        elapsed: Duration,
    ) -> Duration {
        let was_focused = std::mem::replace(&mut self.focused, focused);
        if let Some(running) = running {
            self.running = running;
            return Duration::ZERO;
        }
        if self.running && focused && was_focused && !focus_changed {
            elapsed
        } else {
            Duration::ZERO
        }
    }
}

pub(super) struct SessionClock {
    rate: u16,
    paused: bool,
    remainder: u128,
}

impl Default for SessionClock {
    fn default() -> Self {
        Self {
            rate: 10,
            paused: false,
            remainder: 0,
        }
    }
}

impl SessionClock {
    pub fn rate(&self) -> u16 {
        self.rate
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn set_rate(&mut self, rate: u16) {
        if RATES.contains(&rate) {
            self.rate = rate;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn stop_and_clear(&mut self) {
        self.paused = true;
        self.remainder = 0;
    }

    pub fn clear_remainder(&mut self) {
        self.remainder = 0;
    }

    /// 等待模拟结果时继续累计，线程空闲后再扣除到期分钟。
    pub fn record(&mut self, elapsed: Duration) {
        if self.paused {
            return;
        }
        self.remainder = self
            .remainder
            .saturating_add(elapsed.as_nanos() * u128::from(self.rate));
    }

    pub fn accumulate(&mut self, elapsed: Duration) -> u32 {
        self.record(elapsed);
        if self.paused {
            return 0;
        }
        let due = (self.remainder / MINUTE_NANOS).min(u128::from(MAX_MINUTES_PER_FRAME)) as u32;
        self.remainder -= u128::from(due) * MINUTE_NANOS;
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_and_rate_change_keep_fractional_minutes() {
        let mut clock = SessionClock::default();
        assert_eq!(clock.accumulate(Duration::from_secs(2)), 0);
        clock.set_paused(true);
        assert_eq!(clock.accumulate(Duration::from_secs(120)), 0);
        clock.set_rate(30);
        clock.set_paused(false);
        assert_eq!(clock.accumulate(Duration::from_secs(1)), 0);
        assert_eq!(clock.accumulate(Duration::from_millis(334)), 1);
    }

    #[test]
    fn frame_split_and_budget_preserve_remaining_time() {
        let mut divided = SessionClock::default();
        let split: u32 = (0..24)
            .map(|_| divided.accumulate(Duration::from_millis(500)))
            .sum();
        assert_eq!(split, 2);
        let mut clock = SessionClock::default();
        assert_eq!(clock.accumulate(Duration::from_secs(60)), 8);
        assert_eq!(clock.accumulate(Duration::ZERO), 2);
        clock.stop_and_clear();
        assert!(clock.paused());
    }

    #[test]
    fn foreground_slow_frames_count_and_notified_suspension_does_not() {
        let mut foreground = ForegroundClock::default();
        let mut clock = SessionClock::default();
        assert_eq!(
            foreground.sample(true, true, None, Duration::from_secs(2)),
            Duration::ZERO
        );
        let minute = (0..2)
            .map(|_| clock.accumulate(foreground.sample(true, false, None, Duration::from_secs(3))))
            .sum::<u32>();
        assert_eq!(minute, 1);
        assert_eq!(
            foreground.sample(true, false, Some(false), Duration::from_secs(20)),
            Duration::ZERO
        );
        assert_eq!(
            foreground.sample(true, false, Some(true), Duration::from_secs(20)),
            Duration::ZERO
        );
        assert_eq!(
            foreground.sample(true, false, None, Duration::from_secs(3)),
            Duration::from_secs(3)
        );
    }
}
