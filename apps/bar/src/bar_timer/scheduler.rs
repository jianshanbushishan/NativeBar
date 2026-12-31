//! Absolute deadlines. Wall time drives reminders, monotonic time drives periodic work.
use crate::pomodoro::Countdown;

#[derive(Default)]
pub(super) struct Scheduler {
    status: u64,
    reconcile: u64,
    minute: Option<[u16; 5]>,
    second: Option<u16>,
    pomo: Option<u64>,
}

#[derive(Clone, Copy)]
pub(super) struct Demand {
    pub status_ms: u32,
    pub seconds: bool,
    pub trial: bool,
}

pub(super) struct Work {
    pub status: bool,
    pub reconcile: bool,
    pub minute: bool,
    pub clock: bool,
    pub pomo: bool,
}

// Collapse missed intervals. Other events must not postpone pending work.
fn advance(deadline: &mut u64, now: u64, period: u32) -> bool {
    let period = u64::from(period);
    *deadline = (*deadline).min(now + period);
    if now < *deadline { return false; }
    if *deadline == 0 { *deadline = now; }
    *deadline += ((now - *deadline) / period + 1) * period;
    true
}

impl Scheduler {
    pub fn start(&mut self, now: u64) {
        self.status = now + 1000;
        self.reconcile = now + 30_000;
    }

    pub fn due(&mut self, now: u64, stamp: [u16; 5], second: u16, demand: Demand, changed: bool) -> Work {
        let minute = self.minute.replace(stamp) != Some(stamp);
        let new_second = self.second.replace(second) != Some(second);
        Work {
            status: advance(&mut self.status, now, demand.status_ms),
            reconcile: advance(&mut self.reconcile, now, 30_000),
            minute: minute || changed,
            clock: minute || changed || (new_second && demand.seconds),
            pomo: changed || minute || self.pomo.is_some_and(|at| at <= now),
        }
    }

    pub fn next(&mut self, now: u64, wall_ms: u32, demand: Demand, countdown: Option<Countdown>) -> u32 {
        self.pomo = countdown.map(|c| now + u64::from(c.display_ms));
        // A one-second cadence already checks every periodic deadline. Keep their
        // absolute phase in due(), but don't arm separate timers between pulses.
        // Always honor the countdown's actual end, even between wall seconds.
        let dense = demand.seconds || demand.trial || countdown.is_some()
            || demand.status_ms == 1000;
        let delay = if dense {
            let second = 1000 - wall_ms % 1000;
            countdown.map_or(second, |c| second.min(c.finish_ms))
        } else {
            // After an interactive burst the 3 s sweep may be out of phase with
            // the 30 s scan. Bring one sweep forward to the scan so subsequent
            // scans share a wakeup, without postponing either deadline.
            self.status = self.status.min(self.reconcile);
            self.status.saturating_sub(now).min(u64::from(60_000 - wall_ms % 60_000)) as u32
        };
        delay.clamp(10, 60_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Demand = Demand { status_ms: 3000, seconds: false, trial: false };

    #[test]
    fn standalone_maintenance_halves_after_startup_even_with_clock_seconds() {
        for seconds in [true, false] {
            let mut s = Scheduler::default();
            s.start(0);
            let (mut at, mut status, mut scans, mut clocks) = (0, 0, 0, 0);
            while at < 660_000 {
                let demand = Demand { status_ms: if at < 60_000 { 1000 } else { 2000 }, seconds, trial: false };
                let stamp = [2026, 12, 31, 9, (at / 60000) as u16];
                let work = s.due(at, stamp, (at / 1000 % 60) as u16, demand, false);
                if at >= 60_000 {
                    status += u32::from(work.status);
                    scans += u32::from(work.reconcile);
                    clocks += u32::from(work.clock);
                }
                at += u64::from(s.next(at, (at % 60000) as u32, demand, None));
            }
            assert_eq!((status, scans, clocks), (300, 20, if seconds { 600 } else { 10 }));
        }
    }

    #[test]
    fn idle_wakes_only_for_maintenance_and_wall_boundaries() {
        let mut s = Scheduler::default();
        s.start(0);
        let (mut at, mut minutes, mut status, mut scans) = (0, 0, 0, 0);
        while at < 600_000 {
            let mut stamp = [0; 5];
            stamp[4] = (at / 60000) as u16;
            let work = s.due(at, stamp, (at / 1000 % 60) as u16, IDLE, false);
            minutes += work.minute as usize;
            status += work.status as usize;
            scans += work.reconcile as usize;
            at += u64::from(s.next(at, at as u32 % 60000, IDLE, None));
        }
        assert_eq!((minutes, status, scans), (10, 200, 19));
    }

    #[test]
    fn idle_after_interaction_shares_scan_wakeups_without_delaying_status() {
        let mut s = Scheduler::default();
        s.start(0);
        let fast = Demand { status_ms: 1000, ..IDLE };
        // Return to idle one second out of phase with the next scan.
        let stamp = |at: u64| [2026, 12, 29, 8, ((at + 317) / 60_000) as u16];
        s.due(60_000, stamp(60_000), 0, fast, false);
        let (mut at, mut last_status, mut scans) = (61_000, 60_000, 0);
        let mut wakes = 0;
        while at <= 660_000 {
            let wall = at + 317;
            let work = s.due(at, stamp(at), (wall / 1000 % 60) as u16, IDLE, false);
            assert_eq!(work.clock, wall.is_multiple_of(60_000));
            if work.status {
                assert!(at - last_status <= 3000);
                last_status = at;
            }
            if work.reconcile {
                scans += 1;
                assert_eq!(at, 60_000 + scans * 30_000);
                assert!(work.status);
            }
            wakes += 1;
            let now = at + 17;
            at = now + u64::from(s.next(now, ((now + 317) % 60_000) as u32, IDLE, None));
        }
        // 201 status sweeps (one brought forward) and 10 minute boundaries.
        assert_eq!((scans, wakes), (20, 211));
    }

    #[test]
    fn deadlines_survive_sleep_and_are_not_postponed_by_other_messages() {
        let mut s = Scheduler::default();
        let fast = Demand { seconds: true, ..IDLE };
        s.start(1);
        let end = |ms| Some(Countdown { display_ms: ms, finish_ms: ms });
        assert_eq!(s.next(1, 12_930, fast, end(500)), 70);
        assert_eq!(s.next(71, 13_000, fast, end(430)), 430);
        let overdue = s.due(91_111, [1; 5], 44, fast, false);
        assert!(overdue.reconcile && overdue.status && overdue.pomo);
        let again = s.due(91_112, [1; 5], 44, fast, false);
        assert!(!again.status && !again.reconcile);
        s.next(91_112, 44_000, IDLE, None);
        assert!(!s.due(91_500, [1; 5], 44, IDLE, false).pomo);
        assert_eq!(s.next(91_500, 59_905, IDLE, None), 95);
    }

    #[test]
    fn phase_offset_and_handler_cost_do_not_add_another_one_second_timer() {
        for (seconds, running) in [
            (true, false), (false, true), (true, true)
        ] {
            let demand = Demand { seconds, ..IDLE };
            let mut s = Scheduler::default();
            s.start(0);
            let (mut at, mut callbacks, mut status, mut minutes, mut scans) = (0, 0, 0, 0, 0);
            while at < 660_000 {
                let wall = at + 317;
                let stamp = [2026, 12, 29, 8, (wall / 60_000) as u16];
                let work = s.due(at, stamp, (wall / 1000 % 60) as u16, demand, false);
                if at >= 60_000 {
                    callbacks += 1;
                    status += u32::from(work.status);
                    minutes += u32::from(work.minute);
                    scans += u32::from(work.reconcile);
                    if running { assert!(work.pomo); }
                }
                let now = at + 7 + at % 19;
                let countdown = running.then_some(Countdown {
                    display_ms: (1000 - now % 1000) as u32,
                    finish_ms: (1_500_000 - now) as u32,
                });
                at = now + u64::from(s.next(now, ((now + 317) % 60_000) as u32, demand, countdown));
            }
            assert_eq!((callbacks, status, minutes, scans), (600, 200, 10, 20));
        }
    }
}
