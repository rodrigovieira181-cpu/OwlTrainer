//! Superpowers (OwlTrainer 0.2, trimmed in 0.2.1/0.2.3, Shockwave Burst
//! removed in 0.3): slow-motion reflex only. The burst's nearby-ped scan
//! (`GET_PED_NEARBY_PEDS`) faults on Tequila, so the power, its guard and
//! every nearby/fling helper are gone rather than kept as a known crash.
//! Slow motion works on foot and in a vehicle; off by default. It is fired
//! by an editable use key (hotkey::KEY_POWER_SLOWMO, default Alt) or an
//! editable pad bind (hotkey::PAD_POWER_SLOWMO, default R3), rebound in
//! Player > Superpowers. The menu toggle only arms the power; the key or
//! pad combo uses it, held or toggled per the mode row.
//!
//! Concepts and measured values ported from Riptide's Superhuman
//! (`refs/Riptide/src/sh_powers.cpp`, itself the owner's Superhuman mod on
//! the Kerosene/ACDevkit base), MIT License, Copyright (c) 2026 ACDevkit
//! and the Kerosene contributors. Native hashes are cited per constant
//! below; all come from this codebase. No code from unlicensed mods.
//!
//! 0.3 slow-motion fixes: the Toggle edge is debounced (~250 ms) so a
//! bounce/double-tap cannot switch it straight back off; the latch
//! survives opening the menu (application pauses while the menu is open
//! and resumes on close, and holding the input through the close makes
//! no ghost edge); this module is the single owner of `SET_TIME_SCALE`
//! while the reflex is active - the older Slow Motion toggle (0.4) checks
//! `slowmo_active()` and neither re-applies nor restores over it.
//!
//! Integration: call `tick()` every script-thread tick (it self-gates and
//! returns immediately when the power is off and nothing needs
//! restoring, so keep calling it after switching the power off), and
//! `shutdown()` on unload. `set_enabled` only flips an atomic and is safe
//! from any thread; restoration happens on the next `tick()`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

// --- natives (hash, source) -------------------------------------------------
// Codebase: jetpack.rs / toggles.rs.
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914; // jetpack.rs
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124; // jetpack.rs
const SET_TIME_SCALE: u64 = 0xAF7A_B7A9_697D_509F; // toggles.rs (Slow Motion)

// --- tuning -----------------------------------------------------------------
const SLOWMO_SCALE: f32 = 0.25; // toggles' Slow Motion toggle uses 0.4
/// Toggle-mode edges closer together than this are one tap (bounce or an
/// accidental double-tap), not an on+off pair.
const TOGGLE_DEBOUNCE: Duration = Duration::from_millis(250);

// Use key and pad bind live in hotkey.rs (KEY_POWER_SLOWMO /
// PAD_POWER_SLOWMO) so the menu can rebind them.

pub(crate) struct PowerDef {
    pub name: &'static str,
    pub desc: &'static str,
}

pub(crate) const POWERS: &[PowerDef] = &[PowerDef {
    name: "Slow-Motion Reflex",
    desc: "Use key (default Alt) or pad combo (default R3) slows time to \
           quarter speed, held or toggled per the mode row below. Works \
           in vehicles too. Rebind both on the rows below.",
}];

const SLOWMO: usize = 0;

static ENABLED: AtomicU32 = AtomicU32::new(0);
/// Something we applied (time scale / latch) still needs a tick to
/// restore, even if the power was just switched off.
static DIRTY: AtomicBool = AtomicBool::new(false);
/// 0.2.3: false = Hold (use input held), true = Toggle (tap on/off).
static SLOWMO_TOGGLE_MODE: AtomicBool = AtomicBool::new(false);
/// True while the reflex is actually applying its time scale (0.3).
/// toggles' Slow Motion toggle checks this and stays out of the way.
static SLOW_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn slowmo_active() -> bool {
    SLOW_ACTIVE.load(Ordering::Relaxed)
}

pub(crate) fn slowmo_toggle_mode() -> bool {
    SLOWMO_TOGGLE_MODE.load(Ordering::Relaxed)
}

pub(crate) fn set_slowmo_toggle_mode(on: bool) {
    if SLOWMO_TOGGLE_MODE.swap(on, Ordering::Relaxed) != on {
        // Switching mode drops any latched slow motion on the next tick.
        // prev_slow is kept: it tracks the physical input, and clearing
        // it while the input is held would make a ghost edge.
        DIRTY.store(true, Ordering::Relaxed);
        if let Ok(mut s) = STATE.try_lock() {
            s.slow_latched = false;
        }
        crate::log!("superpowers: slow-motion mode {}", if on { "toggle" } else { "hold" });
    }
}

pub(crate) fn set_enabled(index: usize, on: bool) {
    if index >= POWERS.len() {
        return;
    }
    // Called every tick from toggles::tick: log only on a real transition
    // (0.2 logged unconditionally and flooded the log with 222k lines).
    let prev = if on {
        ENABLED.fetch_or(1 << index, Ordering::Relaxed)
    } else {
        ENABLED.fetch_and(!(1 << index), Ordering::Relaxed)
    };
    if (prev >> index & 1 == 1) != on {
        crate::log!("superpowers: {} {}", POWERS[index].name, if on { "on" } else { "off" });
    }
}

pub(crate) fn enabled(index: usize) -> bool {
    index < POWERS.len() && ENABLED.load(Ordering::Relaxed) >> index & 1 == 1
}

#[derive(Default)]
struct State {
    ped: [u64; 2],
    timescale_applied: bool,
    /// Physical use input last tick, sampled even while the menu is open
    /// so holding through a menu close cannot look like a fresh press.
    prev_slow: bool,
    slow_latched: bool,
    last_toggle_at: Option<Instant>,
    /// Last applied state, for one log line per on/off transition.
    was_active: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    ped: [0; 2],
    timescale_applied: false,
    prev_slow: false,
    slow_latched: false,
    last_toggle_at: None,
    was_active: false,
});

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn native(id: u64, args: &[u64]) -> Option<[u64; 4]> {
    crate::scriptthread::native(id, args)
}

fn exists(h: [u64; 2]) -> bool {
    h[0] != 0 && native(DOES_ENTITY_EXIST, &h).is_some_and(|r| r[0] & 0xff != 0)
}

/// Whether a Toggle-mode edge at `now` counts, given the last accepted
/// toggle. Edges inside the debounce window are the same tap.
fn toggle_accepted(now: Instant, last: Option<Instant>) -> bool {
    last.is_none_or(|t| now.duration_since(t) >= TOGGLE_DEBOUNCE)
}

pub(crate) fn tick() {
    let mask = ENABLED.load(Ordering::Relaxed);
    if mask == 0 && !DIRTY.load(Ordering::Relaxed) {
        return;
    }
    let now = Instant::now();
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());

    let Some(p) = native(crate::scriptthread::PLAYER_PED_ID, &[]) else { return };
    let ped = [p[0], p[1]];
    if ped[0] == 0 {
        return;
    }
    if s.ped != ped {
        if s.timescale_applied {
            native(SET_TIME_SCALE, &[f(1.0)]);
        }
        *s = State { ped, ..State::default() };
        SLOW_ACTIVE.store(false, Ordering::Relaxed);
    }
    if !exists(ped) || native(IS_PED_DEAD_OR_DYING, &[ped[0], ped[1], 1]).is_some_and(|r| r[0] & 0xff != 0) {
        if s.timescale_applied {
            native(SET_TIME_SCALE, &[f(1.0)]);
            s.timescale_applied = false;
        }
        s.slow_latched = false;
        s.prev_slow = false;
        if s.was_active {
            s.was_active = false;
            crate::log!("superpowers: slow-motion off");
        }
        SLOW_ACTIVE.store(false, Ordering::Relaxed);
        DIRTY.store(false, Ordering::Relaxed);
        return;
    }

    // --- slow-motion reflex -------------------------------------------------
    // Hold mode (default): active while the use input is held. Toggle mode
    // (0.2.3): each tap flips the latch, debounced (0.3). Turning the
    // power off or dying clears the latch; opening the menu only pauses
    // application, the latch survives and resumes on close (0.3). The
    // physical input is sampled even while the menu is open, so an input
    // held through the close produces no edge. While active this module
    // owns SET_TIME_SCALE: toggles' Slow Motion toggle checks
    // slowmo_active() and neither re-applies its 0.4 nor restores 1.0
    // over the reflex.
    let menu_open = crate::menu::is_open();
    let raw_down = crate::hotkey::pressed_opt(&crate::hotkey::KEY_POWER_SLOWMO)
        || crate::hotkey::pad_bind_held(
            crate::hotkey::pad_mask(),
            crate::hotkey::PAD_POWER_SLOWMO.load(Ordering::Relaxed),
        );
    let slow_edge = raw_down && !std::mem::replace(&mut s.prev_slow, raw_down);
    if mask >> SLOWMO & 1 == 0 {
        s.slow_latched = false;
    } else if slowmo_toggle_mode() && slow_edge && !menu_open && toggle_accepted(now, s.last_toggle_at) {
        s.last_toggle_at = Some(now);
        s.slow_latched = !s.slow_latched;
    }
    let slow_active = mask >> SLOWMO & 1 == 1
        && !menu_open
        && if slowmo_toggle_mode() { s.slow_latched } else { raw_down };
    if slow_active {
        native(SET_TIME_SCALE, &[f(SLOWMO_SCALE)]);
        s.timescale_applied = true;
    } else if s.timescale_applied {
        native(SET_TIME_SCALE, &[f(1.0)]);
        s.timescale_applied = false;
    }
    SLOW_ACTIVE.store(slow_active, Ordering::Relaxed);
    if slow_active != s.was_active {
        s.was_active = slow_active;
        crate::log!("superpowers: slow-motion {}", if slow_active { "on" } else { "off" });
    }

    DIRTY.store(s.timescale_applied || s.slow_latched, Ordering::Relaxed);
}

/// Switch everything off and restore whatever we applied (time scale).
/// Safe from any thread: the natives run via `scriptthread::call`,
/// which executes inline when already on the script thread.
pub(crate) fn shutdown() {
    ENABLED.store(0, Ordering::Relaxed);
    DIRTY.store(false, Ordering::Relaxed);
    SLOW_ACTIVE.store(false, Ordering::Relaxed);
    let timescale = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let snapshot = s.timescale_applied;
        *s = State::default();
        snapshot
    };
    if timescale {
        crate::scriptthread::call(move || {
            native(SET_TIME_SCALE, &[f(1.0)]);
        });
    }
    crate::log!("superpowers: shutdown, state restored");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powers_table_and_toggles() {
        assert_eq!(POWERS.len(), 1);
        assert_eq!(POWERS[0].name, "Slow-Motion Reflex");
        for i in 0..POWERS.len() {
            assert!(!enabled(i));
            set_enabled(i, true);
            assert!(enabled(i));
            set_enabled(i, false);
            assert!(!enabled(i));
        }
        set_enabled(99, true); // out of range: ignored, no panic
        assert!(!enabled(99));
        assert!(!slowmo_active());
    }

    #[test]
    fn slowmo_mode_defaults_to_hold() {
        assert!(!slowmo_toggle_mode());
        set_slowmo_toggle_mode(true);
        assert!(slowmo_toggle_mode());
        set_slowmo_toggle_mode(false);
        assert!(!slowmo_toggle_mode());
    }

    #[test]
    fn toggle_edge_debounce() {
        let t0 = Instant::now();
        assert!(toggle_accepted(t0, None));
        // Bounce / double-tap inside the window: same tap, ignored.
        assert!(!toggle_accepted(t0 + Duration::from_millis(50), Some(t0)));
        assert!(!toggle_accepted(t0 + Duration::from_millis(249), Some(t0)));
        // A deliberate second tap after the window counts.
        assert!(toggle_accepted(t0 + Duration::from_millis(250), Some(t0)));
        assert!(toggle_accepted(t0 + Duration::from_secs(2), Some(t0)));
    }
}
