//! Rewind (OwlTrainer 0.3): hold the use key (default R) or pad combo
//! (default LB+B) and you, or the vehicle you drive, go back along the
//! way you came, up to 30 seconds. Let go and you carry on from there as
//! fast as you were going. Only you and the vehicle go back: traffic,
//! police and everything else stay as they are. Toggle in
//! Player > Superpowers (off by default, saved); key, pad combo and
//! speed (default 2.0x) are editable on the rows under it.
//!
//! Adapted from Octane v2.2.0 by isolyrc (`refs/Octane/src/rewind.cpp`
//! and `rewind_logic.h`), MIT License, Copyright (c) 2026 isolyrc. The
//! tape, moment interpolation, quaternion rotation, refusal list,
//! mission-flag probe, damage mend and landing wait follow Octane; the
//! integration is ours (scriptthread natives, hotkey binds, menu toggle,
//! settings, toggles tick) - no ViceHook/VISE code. Deviations, all
//! deliberate: no HUD bar (our overlay only draws the menu; there is no
//! cheap in-world draw path to reuse), no input blocking while going
//! back (the subject is frozen with collision off and re-placed every
//! tick), refusals log instead of showing a toast, opening the menu
//! pauses recording without wiping the tape and refuses to start or
//! continue a rewind, and SET_ENTITY_COORDS_NO_OFFSET uses this
//! codebase's bench-verified argument tail (0, 1, 1, -1.0).
//!
//! Rotation units: Octane reads GET_ENTITY_ROTATION as radians (every
//! GTA VI build so far, per Riptide's unit learner). If a component ever
//! arrives past a full turn, the values must be degrees: that latches
//! degree mode, clears the tape and logs once, instead of twisting.
//!
//! Integration: `toggles::tick` calls `set_enabled` + `tick()` every
//! script-thread tick; tick self-gates but must keep being called after
//! switching off so a landing/push can finish releasing the subject.
//! `shutdown()` on unload releases a frozen subject.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

// --- natives (hash, source) -------------------------------------------------
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914; // jetpack.rs
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9; // jetpack.rs
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079; // toggles.rs (order 2)
const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2; // toggles.rs
const SET_ENTITY_COORDS_NO_OFFSET: u64 = 0x53E2_5C7A_DC65_CCAE; // jetpack.rs, toggles.rs, gravity_gun.rs
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484; // jetpack.rs, toggles.rs
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485; // toggles.rs, inspector.rs
const SET_ENTITY_COLLISION: u64 = 0xF6BA_C473_0990_7DF6; // toggles.rs; Riptide natives.h
const IS_ENTITY_DEAD: u64 = 0x18AF_B445_82A4_E077; // Riptide natives.h
const IS_ENTITY_ATTACHED: u64 = 0x40A6_3F48_1195_29C5; // esp.rs
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124; // jetpack.rs
const IS_PED_RAGDOLL: u64 = 0xA7E3_A4AA_B81B_1688; // runspeed.rs
const CLEAR_PED_TASKS_IMMEDIATELY: u64 = 0x834C_DF67_555C_B075; // jetpack.rs
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE; // toggles.rs
const GET_PED_IN_VEHICLE_SEAT: u64 = 0x8F49_AC99_44BF_22DD; // headbang.rs, world.rs (seat -1 = driver)
const GET_VEHICLE_ENGINE_HEALTH: u64 = 0xBC4D_DF7E_6F24_0053; // scriptthread.rs, toggles.rs (0..=1)
const GET_VEHICLE_BODY_HEALTH: u64 = 0x81CC_3E91_BDEE_C47A; // toggles.rs (0..=1)
const SET_VEHICLE_FIXED: u64 = 0x562E_51A9_867E_ED7D; // toggles.rs, player.rs
const SET_VEHICLE_ENGINE_HEALTH: u64 = 0x74B9_AB10_7423_A466; // Riptide natives.h
const SET_VEHICLE_BODY_HEALTH: u64 = 0x0D73_985F_AA33_551B; // Riptide natives.h
const IS_VEHICLE_TYRE_BURST: u64 = 0x0522_993D_5719_2214; // Riptide natives.h
const IS_SCREEN_FADED_OUT: u64 = 0x20D0_07B8_0AB8_D37F; // mission.rs, swap.rs
const REQUEST_COLLISION_AT_COORD: u64 = 0x9D5F_CC36_F5C8_DF0E; // positions.rs, scriptthread.rs
const HAS_COLLISION_LOADED_AROUND_ENTITY: u64 = 0xAD46_30A3_414E_9FF6; // Riptide natives.h

// --- tuning (Octane) ----------------------------------------------------------
const WAIT_AT_START: Duration = Duration::from_secs(3); // held at tape start before auto-release
const WAIT_FOR_GROUND: Duration = Duration::from_secs(4); // landing hold while collision loads
const RAMP_SECS: f64 = 0.3; // wind-up to full rewind speed
const REAPPLY_FLOATING: Duration = Duration::from_millis(500);
const TYRE_CHECK: Duration = Duration::from_millis(500);
/// The mission-flag setter Octane probes: `cmp [flag], cl; je; mov
/// [flag], cl; ret` at this RVA. Only believed when the bytes match and
/// both displacements name the same flag.
const MISSION_SETTER_RVA: u64 = 0x3E95_DE0;

static ENABLED: AtomicBool = AtomicBool::new(false);
/// Rewind speed x10 (20 = 2.0x), 1.0x..=4.0x in 0.5 steps, saved.
static SPEED_X10: AtomicU32 = AtomicU32::new(20);
const SPEEDS_X10: [u32; 7] = [10, 15, 20, 25, 30, 35, 40];

pub(crate) fn set_enabled(on: bool) {
    if ENABLED.swap(on, Ordering::Relaxed) != on {
        crate::log!("rewind: {}", if on { "on" } else { "off" });
    }
}

pub(crate) fn speed() -> f32 {
    SPEED_X10.load(Ordering::Relaxed) as f32 / 10.0
}

pub(crate) fn set_speed_x10(v: u32) {
    let snapped = SPEEDS_X10
        .into_iter()
        .min_by_key(|&s| s.abs_diff(v))
        .unwrap_or(20);
    SPEED_X10.store(snapped, Ordering::Relaxed);
}

pub(crate) fn cycle_speed(fwd: bool) -> f32 {
    let cur = SPEED_X10.load(Ordering::Relaxed);
    let i = SPEEDS_X10.iter().position(|&s| s == cur).unwrap_or(2);
    let next = if fwd {
        SPEEDS_X10[(i + 1) % SPEEDS_X10.len()]
    } else {
        SPEEDS_X10[(i + SPEEDS_X10.len() - 1) % SPEEDS_X10.len()]
    };
    SPEED_X10.store(next, Ordering::Relaxed);
    speed()
}

// --- tape (Octane rewind_logic.h) --------------------------------------------

type Point = [f32; 3];
/// Quaternion (w, x, y, z). Halfway between two sets of angles is not
/// halfway between the directions: a car that rolls over would tumble
/// the wrong way (Octane).
type Turn = [f32; 4];

fn apart(a: Point, b: Point) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn turn_times(a: Turn, b: Turn) -> Turn {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

/// Angles in radians, game order 2: around z, then x, then y.
fn turn_from_angles(a: Point) -> Turn {
    let z = [(a[2] / 2.0).cos(), 0.0, 0.0, (a[2] / 2.0).sin()];
    let x = [(a[0] / 2.0).cos(), (a[0] / 2.0).sin(), 0.0, 0.0];
    let y = [(a[1] / 2.0).cos(), 0.0, (a[1] / 2.0).sin(), 0.0];
    turn_times(turn_times(z, x), y)
}

fn turn_to_angles(q: Turn) -> Point {
    let up = (2.0 * (q[2] * q[3] + q[0] * q[1])).clamp(-1.0, 1.0); // sine of the x angle
    let mut a = [up.asin(), 0.0, 0.0];
    if up.abs() > 0.99999 {
        // Straight up or down: the other two are one and the same.
        a[2] = (2.0 * (q[1] * q[2] + q[0] * q[3])).atan2(1.0 - 2.0 * (q[2] * q[2] + q[3] * q[3]));
        return a;
    }
    a[1] = (-2.0 * (q[1] * q[3] - q[0] * q[2])).atan2(1.0 - 2.0 * (q[1] * q[1] + q[2] * q[2]));
    a[2] = (-2.0 * (q[1] * q[2] - q[0] * q[3])).atan2(1.0 - 2.0 * (q[1] * q[1] + q[3] * q[3]));
    a
}

fn turn_between(a: Turn, mut b: Turn, part: f32) -> Turn {
    if a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3] < 0.0 {
        b = b.map(|v| -v); // the short way around
    }
    let q: Turn = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part);
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len < 1e-6 {
        return a;
    }
    q.map(|v| v / len)
}

#[derive(Clone, Copy)]
struct Moment {
    time: f64, // on the tape
    at: Point,
    turn: Turn,
    engine: f32, // vehicle health 0..=1
    body: f32,
    burst: bool, // a tyre is burst
}

impl Default for Moment {
    fn default() -> Self {
        Self { time: 0.0, at: [0.0; 3], turn: [1.0, 0.0, 0.0, 0.0], engine: 1.0, body: 1.0, burst: false }
    }
}

#[derive(Default)]
struct Tape {
    moments: VecDeque<Moment>,
    end: f64,
    pending: f64,
}

impl Tape {
    const LENGTH: f64 = 30.0; // seconds kept
    const STEP: f64 = 1.0 / 30.0; // seconds between moments

    fn clear(&mut self) {
        self.moments.clear();
        self.end = 0.0;
        self.pending = 0.0;
    }
    fn is_empty(&self) -> bool {
        self.moments.is_empty()
    }
    fn start(&self) -> f64 {
        self.moments.front().map_or(0.0, |m| m.time)
    }
    fn end(&self) -> f64 {
        self.moments.back().map_or(0.0, |m| m.time)
    }
    fn length(&self) -> f64 {
        self.end() - self.start()
    }
    fn last_at(&self) -> Option<Point> {
        self.moments.back().map(|m| m.at)
    }

    /// `dt` later you are here. Standing still takes no tape, so a
    /// rewind never waits at a red light (Octane).
    fn add(&mut self, dt: f64, mut m: Moment) {
        self.pending += dt;
        if let Some(back) = self.moments.back()
            && (self.pending < Self::STEP || apart(back.at, m.at) < 0.03)
        {
            return;
        }
        self.end += self.pending.min(0.25); // longer than that for 3 cm is standing still
        self.pending = 0.0;
        m.time = self.end;
        self.moments.push_back(m);
        while self.moments.front().is_some_and(|f| f.time < self.end - Self::LENGTH) {
            self.moments.pop_front();
        }
    }

    fn at(&self, time: f64) -> Moment {
        let Some(&front) = self.moments.front() else { return Moment::default() };
        let idx = self.moments.partition_point(|m| m.time < time);
        if idx == 0 {
            return front;
        }
        if idx >= self.moments.len() {
            return *self.moments.back().unwrap();
        }
        let b = self.moments[idx];
        let mut m = self.moments[idx - 1]; // health is the one from before
        let part = ((time - m.time) / (b.time - m.time)) as f32;
        m.at = std::array::from_fn(|i| m.at[i] + (b.at[i] - m.at[i]) * part);
        m.turn = turn_between(m.turn, b.turn, part);
        m.time = time;
        m
    }

    /// How you were moving then, in metres a second.
    fn speed(&self, time: f64) -> Point {
        let from = self.start().max(time - 0.1);
        let to = self.end().min(time.max(from + 0.1));
        if to - from < 0.01 {
            return [0.0; 3];
        }
        let (a, b) = (self.at(from).at, self.at(to).at);
        let t = (to - from) as f32;
        std::array::from_fn(|i| (b[i] - a[i]) / t)
    }

    /// What came after is gone: you go on from here.
    fn cut(&mut self, time: f64) {
        let here = self.at(time);
        while self.moments.back().is_some_and(|m| m.time >= time) {
            self.moments.pop_back();
        }
        self.moments.push_back(here);
        self.end = here.time;
        self.pending = 0.0;
    }
}

// --- state --------------------------------------------------------------------

#[derive(Default)]
struct State {
    tape: Tape,
    body: [u64; 2],
    body_is_vehicle: bool,
    floating: bool, // freeze + no collision applied by us
    back: bool,     // going back right now
    prev_raw_held: bool,
    at: f64,   // where on the tape
    rate: f64, // how fast it runs
    last_tick: Option<Instant>,
    again_at: Option<Instant>,
    at_start_since: Option<Instant>,
    landing_until: Option<Instant>,
    push_frames: u32,
    pushing: Point,
    tyres_next: Option<Instant>,
    burst_cached: bool,
    rot_degrees: bool,
    mission_checked: bool,
    mission_flag: u64, // 0 = unknown build, no mission gate
    // How smoothly the game runs while going back, for the log (Octane).
    frames: u32,
    frame_time: f64,
    worst_frame: f64,
}

static STATE: Mutex<State> = Mutex::new(State {
    tape: Tape { moments: VecDeque::new(), end: 0.0, pending: 0.0 },
    body: [0; 2],
    body_is_vehicle: false,
    floating: false,
    back: false,
    prev_raw_held: false,
    at: 0.0,
    rate: 0.0,
    last_tick: None,
    again_at: None,
    at_start_since: None,
    landing_until: None,
    push_frames: 0,
    pushing: [0.0; 3],
    tyres_next: None,
    burst_cached: false,
    rot_degrees: false,
    mission_checked: false,
    mission_flag: 0,
    frames: 0,
    frame_time: 0.0,
    worst_frame: 0.0,
});

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn native(id: u64, args: &[u64]) -> Option<[u64; 4]> {
    crate::scriptthread::native(id, args)
}

fn ent(id: u64, h: [u64; 2], rest: &[u64]) {
    let mut args = [0u64; 16];
    args[0] = h[0];
    args[1] = h[1];
    args[2..2 + rest.len()].copy_from_slice(rest);
    native(id, &args[..2 + rest.len()]);
}

fn flag(id: u64, h: [u64; 2]) -> bool {
    native(id, &h).is_some_and(|r| r[0] & 0xff != 0)
}

fn exists(h: [u64; 2]) -> bool {
    h[0] != 0 && flag(DOES_ENTITY_EXIST, h)
}

fn finite3(v: Point) -> bool {
    v.iter().all(|x| x.is_finite())
}

fn coords(h: [u64; 2]) -> Option<Point> {
    native(GET_ENTITY_COORDS, &[h[0], h[1], 0])
        .map(|r| crate::scriptthread::to_v3(&r))
        .filter(|&p| finite3(p))
}

fn health(id: u64, h: [u64; 2]) -> f32 {
    native(id, &h)
        .map(|r| f32::from_bits(r[0] as u32))
        .filter(|v| v.is_finite())
        .unwrap_or(1.0)
}

fn player_ped() -> Option<[u64; 2]> {
    native(crate::scriptthread::PLAYER_PED_ID, &[])
        .map(|r| [r[0], r[1]])
        .filter(|p| p[0] != 0)
}

/// What goes back: the vehicle you drive, or you on foot. `None` as a
/// passenger - only the driver can rewind (Octane `subject()`).
fn subject(ped: [u64; 2]) -> Option<([u64; 2], bool)> {
    let veh = native(GET_VEHICLE_PED_IS_USING, &[ped[0], ped[1], 0])
        .map(|r| [r[0], r[1]])
        .filter(|v| v[0] != 0);
    let Some(veh) = veh else { return Some((ped, false)) };
    let driver = native(GET_PED_IN_VEHICLE_SEAT, &[veh[0], veh[1], u64::from((-1i32) as u32)])
        .map_or([0, 0], |r| [r[0], r[1]]);
    (driver == ped).then_some((veh, true))
}

/// Octane's mission probe: the game has a setter for "a mission is
/// running" and no getter. The setter is `cmp [flag], cl; je +6;
/// mov [flag], cl; ret`; both displacements must name the same flag,
/// and the flag must land inside the image and be readable. Anything
/// else means no gate - never guess.
fn mission_flag(s: &mut State) -> u64 {
    if s.mission_checked {
        return s.mission_flag;
    }
    let base = crate::scriptthread::game_base();
    if base == 0 {
        return 0; // not attached yet; check again next tick
    }
    s.mission_checked = true;
    let code = base + MISSION_SETTER_RVA;
    if let Some(bytes) = crate::mem::read_bytes(code, 15) {
        let compared = i32::from_le_bytes(bytes[2..6].try_into().unwrap());
        let written = i32::from_le_bytes(bytes[10..14].try_into().unwrap());
        let pattern = bytes[0] == 0x38
            && bytes[1] == 0x0d
            && bytes[6] == 0x74
            && bytes[7] == 0x06
            && bytes[8] == 0x88
            && bytes[9] == 0x0d
            && bytes[14] == 0xc3
            && compared == written + 8;
        if pattern {
            let flag_addr = (code as i64 + 6 + i64::from(compared)) as u64;
            if flag_addr > base
                && flag_addr < base + 0x4000_0000
                && crate::mem::read::<u8>(flag_addr).is_some()
            {
                s.mission_flag = flag_addr;
            }
        }
    }
    if s.mission_flag != 0 {
        crate::log!("rewind: off while a mission runs");
    } else {
        crate::log!("rewind: this game build doesn't tell when a mission runs, no mission gate");
    }
    s.mission_flag
}

fn on_mission(s: &mut State) -> bool {
    let flag_addr = mission_flag(s);
    flag_addr != 0 && crate::mem::read::<u8>(flag_addr).is_some_and(|v| v != 0)
}

fn flight_owned() -> bool {
    crate::toggles::is_on(crate::toggles::NOCLIP) || crate::toggles::is_on(crate::toggles::JETPACK)
}

/// Why there can be no rewind now; `None`: there can (Octane `refused`,
/// plus jetpack; teleport/race/perf have no equivalent here - a teleport
/// jump clears the tape in `record` instead).
fn refused(s: &mut State, ped: [u64; 2], subj: Option<([u64; 2], bool)>) -> Option<&'static str> {
    if on_mission(s) {
        return Some("no rewind during a mission");
    }
    if crate::toggles::is_on(crate::toggles::NOCLIP) {
        return Some("turn Noclip off first");
    }
    if crate::toggles::is_on(crate::toggles::JETPACK) {
        return Some("turn the jetpack off first");
    }
    let Some((body, is_vehicle)) = subj else {
        return Some("only the driver can rewind");
    };
    if native(IS_PED_DEAD_OR_DYING, &[ped[0], ped[1], 1]).is_some_and(|r| r[0] & 0xff != 0) {
        return Some("too late for a rewind");
    }
    if is_vehicle && flag(IS_ENTITY_DEAD, body) {
        return Some("this vehicle is beyond a rewind");
    }
    if flag(IS_ENTITY_ATTACHED, body) {
        return Some("no rewind while something carries you");
    }
    if native(IS_SCREEN_FADED_OUT, &[]).is_some_and(|r| r[0] & 0xff != 0) {
        return Some("not now (screen faded out)");
    }
    None
}

fn tyre_burst(veh: [u64; 2]) -> bool {
    (0..8).any(|tyre| {
        native(IS_VEHICLE_TYRE_BURST, &[veh[0], veh[1], tyre, 0]).is_some_and(|r| r[0] & 0xff != 0)
    })
}

fn set_floating(e: [u64; 2], on: bool) {
    ent(FREEZE_ENTITY_POSITION, e, &[u64::from(on)]);
    ent(SET_ENTITY_COLLISION, e, &[u64::from(!on), u64::from(!on), 0]);
}

fn place(s: &State, m: &Moment) {
    let at = crate::scriptthread::v3(m.at);
    ent(SET_ENTITY_COORDS_NO_OFFSET, s.body, &[at[0], at[1], 0, 1, 1, f(-1.0)]);
    let mut angles = turn_to_angles(m.turn);
    if s.rot_degrees {
        angles = angles.map(f32::to_degrees);
    }
    let rot = crate::scriptthread::v3(angles);
    ent(SET_ENTITY_ROTATION, s.body, &[rot[0], rot[1], 2, 1]);
}

fn record(s: &mut State, now: Instant, dt: f64) {
    let Some(pos) = coords(s.body) else { return };
    // Another place all at once: a teleport, a cutscene or a loaded
    // save. After a pause you are still where you were (Octane).
    if let Some(last) = s.tape.last_at()
        && apart(last, pos) > if dt > 1.0 { 3.0 } else { 3.0 + 150.0 * dt as f32 }
    {
        s.tape.clear();
    }
    let Some(rot) = native(GET_ENTITY_ROTATION, &[s.body[0], s.body[1], 2])
        .map(|r| crate::scriptthread::to_v3(&r))
        .filter(|&a| finite3(a))
    else {
        return;
    };
    if !s.rot_degrees && rot.iter().any(|a| a.abs() > 6.4 && a.abs() < 721.0) {
        // Past a full turn in radians: these are degrees after all.
        s.rot_degrees = true;
        s.tape.clear();
        crate::log!("rewind: entity rotations are degrees, tape restarted");
    }
    let angles = if s.rot_degrees { rot.map(f32::to_radians) } else { rot };
    let mut m = Moment { at: pos, turn: turn_from_angles(angles), ..Moment::default() };
    if s.body_is_vehicle {
        if s.tyres_next.is_none_or(|t| now >= t) || s.tape.is_empty() {
            s.burst_cached = tyre_burst(s.body);
            s.tyres_next = Some(now + TYRE_CHECK);
        }
        m.engine = health(GET_VEHICLE_ENGINE_HEALTH, s.body);
        m.body = health(GET_VEHICLE_BODY_HEALTH, s.body);
        m.burst = s.burst_cached;
    }
    s.tape.add(dt.min(0.1), m);
}

fn begin(s: &mut State, now: Instant) {
    if s.tape.length() < 0.5 {
        crate::log!("rewind: nothing to rewind yet");
        return;
    }
    s.back = true;
    s.floating = true;
    s.at = s.tape.end();
    s.rate = 0.0;
    s.at_start_since = None;
    s.again_at = Some(now + REAPPLY_FLOATING);
    s.push_frames = 0;
    s.frames = 0;
    s.frame_time = 0.0;
    s.worst_frame = 0.0;
    if !s.body_is_vehicle && flag(IS_PED_RAGDOLL, s.body) {
        ent(CLEAR_PED_TASKS_IMMEDIATELY, s.body, &[1, 1]); // on your feet again
    }
    set_floating(s.body, true);
    crate::log!(
        "rewind: going back {} ({:.1} s tape, {:.1}x)",
        if s.body_is_vehicle { "in a vehicle" } else { "on foot" },
        s.tape.length(),
        speed()
    );
}

/// What broke on the way is whole again, and what was broken before it
/// is not (Octane).
fn mend(s: &State, m: &Moment) {
    if !s.body_is_vehicle {
        return;
    }
    let engine = health(GET_VEHICLE_ENGINE_HEALTH, s.body);
    let body = health(GET_VEHICLE_BODY_HEALTH, s.body);
    if engine >= m.engine * 0.995 && body >= m.body * 0.995 && (m.burst || !tyre_burst(s.body)) {
        return;
    }
    ent(SET_VEHICLE_FIXED, s.body, &[]);
    ent(SET_VEHICLE_ENGINE_HEALTH, s.body, &[f(m.engine)]);
    ent(SET_VEHICLE_BODY_HEALTH, s.body, &[f(m.body)]);
    crate::log!("rewind: the damage of the way is undone");
}

fn let_go(s: &mut State) {
    if exists(s.body) {
        set_floating(s.body, false);
        s.push_frames = 3; // the game may take a frame to let go of it
    }
    s.floating = false;
    s.landing_until = None;
    crate::log!("rewind: released at {:.1} m/s", apart(s.pushing, [0.0; 3]));
}

fn finish(s: &mut State, now: Instant) {
    s.back = false;
    let m = s.tape.at(s.at);
    s.pushing = s.tape.speed(s.at);
    let went = s.tape.end() - s.at;
    s.tape.cut(s.at);
    if exists(s.body) {
        place(s, &m);
        mend(s, &m);
    }
    crate::log!(
        "rewind: {:.1} s back {}, on at {:.1} m/s, {:.0} frames a second, slowest {:.0} ms",
        went,
        if s.body_is_vehicle { "in a vehicle" } else { "on foot" },
        apart(s.pushing, [0.0; 3]),
        if s.frame_time > 0.0 { f64::from(s.frames) / s.frame_time } else { 0.0 },
        s.worst_frame * 1000.0
    );
    s.landing_until = Some(now + WAIT_FOR_GROUND);
}

fn go_back(s: &mut State, now: Instant, dt: f64, mut wanted: bool) {
    let subj = player_ped().and_then(subject);
    if !exists(s.body) || subj.map(|(b, _)| b) != Some(s.body) {
        // It is gone, or you were taken out of it (Octane).
        s.tape.clear();
        s.back = false;
        crate::log!("rewind: aborted, subject gone");
        let_go(s);
        return;
    }
    s.frames += 1;
    s.frame_time += dt;
    s.worst_frame = s.worst_frame.max(dt);
    if on_mission(s)
        || crate::menu::is_open()
        || flight_owned()
        || player_ped().is_some_and(|ped| {
            native(IS_PED_DEAD_OR_DYING, &[ped[0], ped[1], 1]).is_some_and(|r| r[0] & 0xff != 0)
        })
    {
        wanted = false;
    }
    if s.at <= s.tape.start() {
        let since = *s.at_start_since.get_or_insert(now);
        if now.duration_since(since) > WAIT_AT_START {
            wanted = false;
        }
    }
    if !wanted {
        finish(s, now);
        return;
    }
    let dt = dt.min(0.1);
    let top = f64::from(speed());
    s.rate = top.min(s.rate + top * dt / RAMP_SECS); // winds up instead of jerking back
    s.at = s.tape.start().max(s.at - s.rate * dt);
    if s.again_at.is_none_or(|t| now >= t) {
        // The game's scripts sometimes let go of you (Octane).
        set_floating(s.body, true);
        s.again_at = Some(now + REAPPLY_FLOATING);
    }
    let m = s.tape.at(s.at);
    place(s, &m);
    let at = crate::scriptthread::v3(m.at);
    native(REQUEST_COLLISION_AT_COORD, &at);
    // No HUD bar and no input block: see the module header.
}

pub(crate) fn tick() {
    let now = Instant::now();
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let dt = s.last_tick.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
    s.last_tick = Some(now);

    let menu_open = crate::menu::is_open();
    let raw_held = crate::hotkey::pressed_opt(&crate::hotkey::KEY_REWIND)
        || crate::hotkey::pad_bind_held(
            crate::hotkey::pad_mask(),
            crate::hotkey::PAD_REWIND.load(Ordering::Relaxed),
        );
    let held = raw_held && !menu_open;
    // Edge against the physical input: holding through a menu close is
    // not a fresh press.
    let pressed = held && !s.prev_raw_held;
    s.prev_raw_held = raw_held;

    if s.back {
        go_back(&mut s, now, dt, held && ENABLED.load(Ordering::Relaxed));
        return;
    }
    if let Some(until) = s.landing_until {
        if now < until && exists(s.body) && !flag(HAS_COLLISION_LOADED_AROUND_ENTITY, s.body) {
            return; // still held still for the ground to load
        }
        let_go(&mut s);
    }
    if s.push_frames > 0 {
        // Last, as turning a vehicle stops it (Octane).
        s.push_frames -= 1;
        if exists(s.body) {
            let vel = crate::scriptthread::v3(s.pushing);
            ent(SET_ENTITY_VELOCITY, s.body, &vel);
        }
    }
    if !ENABLED.load(Ordering::Relaxed) {
        s.tape.clear();
        if s.floating && exists(s.body) {
            set_floating(s.body, false);
            s.floating = false;
        }
        return;
    }
    if menu_open {
        return; // recording pauses, tape kept; no start while open
    }
    let Some(ped) = player_ped() else { return };
    let subj = subject(ped);
    if s.floating {
        // Left over from an interrupted rewind: never stay frozen.
        if let Some((body, _)) = subj {
            set_floating(body, false);
        }
        s.floating = false;
    }
    if crate::hotkey::KEY_REWIND.load(Ordering::Relaxed) == 0
        && crate::hotkey::PAD_REWIND.load(Ordering::Relaxed) == 0
    {
        s.tape.clear(); // no button, no tape (Octane)
        return;
    }
    if let Some(why) = refused(&mut s, ped, subj) {
        s.tape.clear();
        if pressed {
            crate::log!("rewind: refused, {why}");
        }
        return;
    }
    let (body, is_vehicle) = subj.unwrap();
    if body != s.body {
        s.tape.clear();
        s.body = body;
        s.body_is_vehicle = is_vehicle;
        s.push_frames = 0;
    }
    record(&mut s, now, dt);
    if pressed {
        begin(&mut s, now);
    }
}

/// Release a frozen subject on unload. Safe from any thread.
pub(crate) fn shutdown() {
    ENABLED.store(false, Ordering::Relaxed);
    let (body, floating) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let snapshot = (s.body, s.floating);
        s.back = false;
        s.floating = false;
        s.landing_until = None;
        s.tape.clear();
        snapshot
    };
    if floating {
        crate::scriptthread::call(move || {
            if exists(body) {
                set_floating(body, false);
            }
        });
    }
    crate::log!("rewind: shutdown, state restored");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(x: f32) -> Moment {
        Moment { at: [x, 0.0, 0.0], ..Moment::default() }
    }

    #[test]
    fn tape_keeps_thirty_seconds_and_skips_standing_still() {
        let mut tape = Tape::default();
        // Standing still takes no tape.
        for _ in 0..60 {
            tape.add(1.0 / 30.0, moment(0.0));
        }
        assert!(tape.length() < 0.1, "length {}", tape.length());
        // Moving 1 m per moment for 60 s of tape time keeps ~30 s.
        tape.clear();
        for i in 0..1800 {
            tape.add(1.0 / 30.0, moment(i as f32));
        }
        assert!((tape.length() - 30.0).abs() < 0.1, "length {}", tape.length());
        assert!(tape.moments.len() <= 902);
    }

    #[test]
    fn tape_interpolates_and_reports_speed() {
        let mut tape = Tape::default();
        for i in 0..=30 {
            tape.add(1.0 / 30.0, moment(i as f32)); // 30 m/s
        }
        let mid = tape.at(tape.end() - 0.5);
        assert!((mid.at[0] - 15.0).abs() < 0.6, "x {}", mid.at[0]);
        let v = tape.speed(tape.end());
        assert!((v[0] - 30.0).abs() < 1.0, "vx {}", v[0]);
        // Cut drops the future.
        let end_before = tape.end();
        tape.cut(end_before - 0.5);
        assert!((tape.end() - (end_before - 0.5)).abs() < 1e-9);
    }

    #[test]
    fn quaternion_round_trip() {
        for angles in [
            [0.0, 0.0, 0.0],
            [0.3, -0.2, 1.1],
            [-1.2, 0.5, -2.9],
            [1.5, 0.0, 3.1],
        ] {
            let back = turn_to_angles(turn_from_angles(angles));
            for i in 0..3 {
                let d = (back[i] - angles[i]).abs();
                assert!(d < 1e-4 || (d - std::f32::consts::TAU).abs() < 1e-4, "{angles:?} -> {back:?}");
            }
        }
        // Halfway between opposite yaws goes the short way.
        let a = turn_from_angles([0.0, 0.0, 3.0]);
        let b = turn_from_angles([0.0, 0.0, -3.0]);
        let mid = turn_to_angles(turn_between(a, b, 0.5));
        assert!(mid[2].abs() > 3.0, "mid yaw {}", mid[2]);
    }

    #[test]
    fn speed_steps() {
        set_speed_x10(20);
        assert_eq!(speed(), 2.0);
        assert_eq!(cycle_speed(true), 2.5);
        assert_eq!(cycle_speed(false), 2.0);
        set_speed_x10(999);
        assert_eq!(speed(), 4.0);
        set_speed_x10(20);
    }
}
