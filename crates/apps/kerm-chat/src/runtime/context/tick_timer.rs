//! Periodic UI tick timer with `Delay` missed-tick policy and idle-to-active reset.

use std::time::Duration;

/// Periodic UI tick timer with `Delay` missed-tick policy and idle-to-active reset.
pub(in crate::runtime) struct UiTickTimer {
    interval: tokio::time::Interval,
    was_armed: bool,
}

impl UiTickTimer {
    pub(in crate::runtime) fn with_period(period: Duration) -> Self {
        let mut interval = tokio::time::interval(period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        Self {
            interval,
            was_armed: false,
        }
    }

    pub(in crate::runtime) fn sync(&mut self, needs_tick: bool) -> &mut tokio::time::Interval {
        if needs_tick && !self.was_armed {
            self.interval.reset();
        }
        self.was_armed = needs_tick;
        &mut self.interval
    }
}
