//! Gravity gun: grab what the crosshair points at, carry it floating in
//! front of the player, drop it or launch it along the aim direction.
//!
//! Ported from VI-Trainer's gravity gun (`src/features.cpp`, `guns_step` /
//! `start_probe` / `release_grab`, and the "Throw strength" slider in
//! `src/ui.cpp`), Copyright (c) 2026 IkBrian, MIT License. The grab / carry /
//! throw logic, the 120 ms probe cadence, the velocity servo for non-peds,
//! the teleport carry for peds, the +4 m/s upward throw bias, the impulse
//! force on thrown peds and the wait-for-release latch after a throw are
//! VI-Trainer's. Adaptations for this codebase are marked inline; the main
//! ones are the bench-verified shape-test and ped-carry natives, gamepad
//! triggers, gravity switched off while held (VI-Trainer leaves gravity on
//! and lets the servo fight it), and refusing player-flagged or dead peds.
//!
//! Controls (for the menu text):
//! - Hold Right Mouse Button (or gamepad LT, or the editable use key,
//!   default G - OwlTrainer 0.2.1): grab the ped / vehicle / object under
//!   the crosshair and carry it; release to drop it. The mouse/pad
//!   controls are unchanged; the key is an alternative hold.
//! - Left Mouse Button click (or gamepad RT) while carrying: launch it
//!   along the aim direction at `launch_speed()` m/s.
//! Opening the menu, disabling the feature, dying or `shutdown()` drops
//! whatever is held, with gravity restored.
//!
//! Integration: call `tick()` every script-thread tick while `needs_tick()`
//! is true (it stays true after `set_enabled(false)` until a held entity
//! has been dropped). `shutdown()` also releases the held entity and must
//! run on the script thread, like `tick()`, because it calls natives.
//! Nothing here is persisted; the parent owns settings/menu wiring.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

// Native hashes. Every hash below is copied from VI-Trainer's
// `src/natives.hpp` (Scarlett 1.0.2.1) and/or already used in this bench;
// the comment on each line says which. Argument layouts follow the source
// named there. Entities are the bench's usual two-cell handles.
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914; // (entity) -> bool; jetpack.rs, people.rs, VI-Trainer
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9; // (entity, 0) -> Vec3; jetpack.rs (VI-Trainer passes true)
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484; // (entity, Vec3); jetpack.rs, VI-Trainer
const SET_ENTITY_COORDS_NO_OFFSET: u64 = 0x53E2_5C7A_DC65_CCAE; // (entity, Vec3, 0, 1, 1, -1.0f); jetpack.rs, toggles.rs
const GET_GAMEPLAY_CAM_ROT: u64 = 0xA7D6_A859_FDAD_2D4A; // (2) -> Vec3; toggles.rs, radio.rs, VI-Trainer
const START_SHAPE_TEST_LOS_PROBE: u64 = 0xC22B_06F1_8116_0A27; // (Vec3 from, Vec3 to, u32::MAX, ignore entity, 7) -> handle; esp/chams/sample.rs
const GET_SHAPE_TEST_RESULT: u64 = 0xAEF7_04E2_1217_5383; // (handle, hit*, end*, normal*, entity*, 0) -> status; esp/chams/sample.rs, VI-Trainer
const IS_ENTITY_A_PED: u64 = 0xD225_B15A_307E_896E; // (entity) -> bool; people.rs, VI-Trainer
const IS_PED_A_PLAYER: u64 = 0x7393_4974_EDAC_B3CB; // (entity) -> bool; esp/chams/sample.rs
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124; // (entity, 1) -> bool; jetpack.rs, people.rs
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE; // (ped, 0) -> entity; toggles.rs (VI-Trainer: GET_VEHICLE_PED_IS_IN)
const SET_PED_GRAVITY: u64 = 0x4952_69F5_600B_B849; // (ped, bool); jetpack.rs, VI-Trainer
const SET_ENTITY_HAS_GRAVITY: u64 = 0x5EF7_C058_F312_48D7; // (entity, bool); jetpack.rs (on the player ped there)
const SET_VEHICLE_GRAVITY: u64 = 0x588A_DBCC_60B3_3179; // (vehicle, bool); VI-Trainer only, not used elsewhere in this bench
const APPLY_FORCE_TO_ENTITY: u64 = 0xCCC0_F63B_0EA1_70A2; // (entity, type, Vec3 force, Vec3 offset, bone, rel, ignore-up, mass-scaled, 0, clamp); jetpack.rs, VI-Trainer
// The player ped comes from crate::scriptthread::PLAYER_PED_ID, called with
// no arguments as in toggles.rs / esp/chams/sample.rs. That hash differs
// from VI-Trainer's PLAYER_PED_ID; the bench one is the verified one here.

/// Virtual-key codes read through `crate::pressed` (game focus required).
const VK_LBUTTON: u16 = 0x01; // throw (click while carrying)
const VK_RBUTTON: u16 = 0x02; // grab / carry (hold); release drops

/// How far the grab ray reaches, in metres. VI-Trainer casts 150 m; 60 m
/// keeps the servo from dragging things through half the map.
const RAY_RANGE: f32 = 60.0;
/// Carried distance from the player, clamped to this range in metres
/// (VI-Trainer: 5..=25).
const HOLD_DISTANCE: (f32, f32) = (4.0, 20.0);
/// Aim point sits this far above the straight-ahead point (VI-Trainer).
const HOLD_LIFT: f32 = 0.5;
/// Non-ped carry servo: velocity = error * gain, capped (VI-Trainer).
const SERVO_GAIN: f32 = 8.0;
const SERVO_MAX_SPEED: f32 = 40.0;
/// Extra upward velocity added to every throw (VI-Trainer).
const THROW_LIFT: f32 = 4.0;
/// While the grab button is held and nothing is carried, re-probe the
/// crosshair at most this often (VI-Trainer).
const PROBE_INTERVAL: Duration = Duration::from_millis(120);
/// Ticks to wait for an async shape-test result before discarding it
/// (VI-Trainer gives up after 8 frames).
const PROBE_MAX_FRAMES: u32 = 10;

/// Launch speed limits and default, in metres per second. VI-Trainer's
/// slider is 20..=150 m/s with a 60 m/s default; the lower bound here is
/// 5 m/s so a gentle toss is possible. 60 m/s is about 216 km/h.
const LAUNCH_SPEED_MIN: f32 = 5.0;
const LAUNCH_SPEED_MAX: f32 = 150.0;
const LAUNCH_SPEED_DEFAULT: f32 = 60.0;

static ENABLED: AtomicBool = AtomicBool::new(false);
static LAUNCH_SPEED_BITS: AtomicU32 = AtomicU32::new(LAUNCH_SPEED_DEFAULT.to_bits());

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ped,
    /// Vehicle or object/prop. No sourced native distinguishes the two, so
    /// both get the same gravity treatment (see `set_gravity`).
    Other,
}

#[derive(Clone, Copy)]
struct Grab {
    entity: [u64; 2],
    kind: Kind,
    distance: f32,
    /// True once gravity was switched off for this entity, so release
    /// paths know there is something to restore.
    gravity_off: bool,
}

#[derive(Clone, Copy)]
struct Probe {
    handle: u32,
    frames: u32,
}

struct State {
    grab: Option<Grab>,
    probe: Option<Probe>,
    /// After a throw, no new grab until the grab button is released
    /// (VI-Trainer), so one hold cannot chain-grab the next thing.
    wait_release: bool,
    throw_was_down: bool,
    next_probe: Option<Instant>,
}

impl State {
    const fn new() -> Self {
        Self { grab: None, probe: None, wait_release: false, throw_was_down: false, next_probe: None }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Turn the gravity gun on or off. Off by default. Turning it off drops
/// any held entity (gravity restored) on the next `tick()`; call
/// `shutdown()` from the script thread to drop it immediately.
pub(crate) fn set_enabled(on: bool) {
    // Called every tick from toggles::tick: log only on a transition.
    if ENABLED.swap(on, Ordering::Relaxed) != on {
        crate::log!("gravity gun: {}", if on { "on" } else { "off" });
    }
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// True while `tick()` still has work: enabled, carrying something, or
/// waiting on a shape-test result. Gate the per-tick call on this, the
/// same way toggles.rs gates the jetpack.
pub(crate) fn needs_tick() -> bool {
    enabled() || {
        let s = lock();
        s.grab.is_some() || s.probe.is_some()
    }
}

/// True while an entity is being carried.
pub(crate) fn holding() -> bool {
    lock().grab.is_some()
}

/// Set the throw speed in metres per second, clamped to
/// `LAUNCH_SPEED_MIN..=LAUNCH_SPEED_MAX` (5..=150 m/s). Non-finite values
/// are ignored, keeping the previous speed.
pub(crate) fn set_launch_speed(ms: f32) {
    if let Some(speed) = clamp_launch_speed(ms) {
        LAUNCH_SPEED_BITS.store(speed.to_bits(), Ordering::Relaxed);
    }
}

/// Current throw speed in metres per second.
pub(crate) fn launch_speed() -> f32 {
    f32::from_bits(LAUNCH_SPEED_BITS.load(Ordering::Relaxed))
}

fn clamp_launch_speed(ms: f32) -> Option<f32> {
    ms.is_finite().then(|| ms.clamp(LAUNCH_SPEED_MIN, LAUNCH_SPEED_MAX))
}

fn native(id: u64, args: &[u64]) -> Option<[u64; 4]> {
    crate::scriptthread::native(id, args)
}

fn ent(id: u64, entity: [u64; 2], rest: &[u64]) {
    native(id, &[&entity[..], rest].concat());
}

fn flag(id: u64, args: &[u64]) -> bool {
    native(id, args).is_some_and(|r| r[0] & 0xff != 0)
}

fn exists(entity: [u64; 2]) -> bool {
    entity[0] != 0 && flag(DOES_ENTITY_EXIST, &entity)
}

fn finite3(v: [f32; 3]) -> bool {
    v.iter().all(|x| x.is_finite())
}

fn coords(entity: [u64; 2]) -> Option<[f32; 3]> {
    native(GET_ENTITY_COORDS, &[entity[0], entity[1], 0])
        .map(|r| crate::scriptthread::to_v3(&r))
        .filter(|&p| finite3(p))
}

fn set_velocity(entity: [u64; 2], v: [f32; 3]) {
    if finite3(v) {
        ent(SET_ENTITY_VELOCITY, entity, &crate::scriptthread::v3(v));
    }
}

/// Switch gravity on or off for a carried entity. Peds get the same pair
/// jetpack.rs uses on the player. Vehicles/objects get both the vehicle
/// and the generic setter because no sourced native tells them apart;
/// whichever does not apply is expected to be ignored by the game (this
/// is the one part not exercised anywhere in this bench). Collision is
/// never touched: a carried thing still swings and bumps into the world,
/// as in VI-Trainer.
fn set_gravity(entity: [u64; 2], kind: Kind, on: bool) {
    let v = u64::from(on);
    match kind {
        Kind::Ped => {
            ent(SET_PED_GRAVITY, entity, &[v]);
            ent(SET_ENTITY_HAS_GRAVITY, entity, &[v]);
        }
        Kind::Other => {
            ent(SET_VEHICLE_GRAVITY, entity, &[v]);
            ent(SET_ENTITY_HAS_GRAVITY, entity, &[v]);
        }
    }
}

/// Aim direction from `GET_GAMEPLAY_CAM_ROT(2)`. The bench treats the
/// returned rotation as degrees (toggles.rs fly/freecam, radio.rs convert
/// with `to_radians`); VI-Trainer treats its value as radians. The bench
/// convention wins here, with VI-Trainer's direction formula
/// (-sin yaw * cos pitch, cos yaw * cos pitch, sin pitch).
fn aim_dir_from_rot_deg(rot_deg: [f32; 3]) -> Option<[f32; 3]> {
    if !finite3(rot_deg) {
        return None;
    }
    let pitch = rot_deg[0].to_radians();
    let yaw = rot_deg[2].to_radians();
    normalize3([-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin()])
}

fn normalize3(v: [f32; 3]) -> Option<[f32; 3]> {
    if !finite3(v) {
        return None;
    }
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (len > 1e-4).then(|| [v[0] / len, v[1] / len, v[2] / len])
}

/// Where the player is looking. The ESP camera axes are memory-derived
/// and already trusted for projection, so they come first; the gameplay
/// camera rotation native is the fallback.
fn aim_direction() -> Option<[f32; 3]> {
    if let Some((fwd, _right)) = crate::esp::camera_axes()
        && let Some(dir) = normalize3(fwd)
    {
        return Some(dir);
    }
    native(GET_GAMEPLAY_CAM_ROT, &[2])
        .map(|r| crate::scriptthread::to_v3(&r))
        .and_then(aim_dir_from_rot_deg)
}

/// Ray / carry origin: just above the ped's centre (VI-Trainer: +0.6 m).
fn aim_origin(ped: [u64; 2]) -> Option<[f32; 3]> {
    coords(ped).map(|p| [p[0], p[1], p[2] + 0.6])
}

fn hold_distance(raw: f32) -> f32 {
    if raw.is_finite() { raw.clamp(HOLD_DISTANCE.0, HOLD_DISTANCE.1) } else { HOLD_DISTANCE.0 }
}

/// Carry servo for vehicles/objects (VI-Trainer): velocity toward the aim
/// point, proportional to the error and capped, so the thing follows
/// under physics instead of being teleported.
fn servo_velocity(at: [f32; 3], target: [f32; 3]) -> [f32; 3] {
    let mut v = [
        (target[0] - at[0]) * SERVO_GAIN,
        (target[1] - at[1]) * SERVO_GAIN,
        (target[2] - at[2]) * SERVO_GAIN,
    ];
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > SERVO_MAX_SPEED {
        let s = SERVO_MAX_SPEED / len;
        v = [v[0] * s, v[1] * s, v[2] * s];
    }
    v
}

/// Throw velocity along the aim direction with VI-Trainer's upward bias.
fn throw_velocity(dir: [f32; 3], speed: f32) -> [f32; 3] {
    [dir[0] * speed, dir[1] * speed, dir[2] * speed + THROW_LIFT]
}

/// Drop the held entity, restoring gravity if it was switched off.
/// Non-peds are stopped dead (VI-Trainer) so a drop does not fling them;
/// peds already have zero velocity from the carry. Safe when the entity
/// no longer exists: there is nothing left to restore.
fn release(s: &mut State, why: &str) {
    let Some(grab) = s.grab.take() else { return };
    if exists(grab.entity) {
        if grab.gravity_off {
            set_gravity(grab.entity, grab.kind, true);
        }
        if grab.kind == Kind::Other {
            set_velocity(grab.entity, [0.0; 3]);
        }
    }
    crate::log!("gravity gun: dropped ({why})");
}

/// Launch the held entity along `dir`. Gravity is restored first so the
/// throw flies under normal physics. Peds also get VI-Trainer's type-1
/// (impulse, mass-scaled) force with the same vector, which is what
/// knocks them over; velocity alone lets a ped stay on its feet.
fn throw(s: &mut State, dir: [f32; 3]) {
    let Some(grab) = s.grab.take() else { return };
    s.wait_release = true;
    if !exists(grab.entity) {
        return;
    }
    if grab.gravity_off {
        set_gravity(grab.entity, grab.kind, true);
    }
    let speed = launch_speed();
    let v = throw_velocity(dir, speed);
    set_velocity(grab.entity, v);
    if grab.kind == Kind::Ped {
        let force = crate::scriptthread::v3(v);
        let zero = crate::scriptthread::v3([0.0; 3]);
        // Same layout as VI-Trainer; jetpack.rs passes 1 for the last
        // (clamp) argument where VI-Trainer passes 0.
        ent(APPLY_FORCE_TO_ENTITY, grab.entity, &[1, force[0], force[1], zero[0], zero[1], 0, 0, 1, 1, 0, 0]);
    }
    crate::log!("gravity gun: launched at {speed:.0} m/s");
}

/// Start an async ray from just in front of the player's head along the
/// aim direction (VI-Trainer starts 1 m out so the ray does not hit the
/// player; the player ped is also the ignored entity). Uses the bench's
/// LOS-probe native and call shape from esp/chams/sample.rs instead of
/// VI-Trainer's START_SHAPE_TEST, which this bench has never exercised.
fn start_probe(s: &mut State, ped: [u64; 2]) {
    let (Some(dir), Some(origin)) = (aim_direction(), aim_origin(ped)) else { return };
    let from = [origin[0] + dir[0], origin[1] + dir[1], origin[2] + dir[2]];
    let to = [
        origin[0] + dir[0] * RAY_RANGE,
        origin[1] + dir[1] * RAY_RANGE,
        origin[2] + dir[2] * RAY_RANGE,
    ];
    if !finite3(from) || !finite3(to) {
        return;
    }
    let [a, b] = crate::scriptthread::v3(from);
    let [c, d] = crate::scriptthread::v3(to);
    if let Some([id, ..]) = native(START_SHAPE_TEST_LOS_PROBE, &[a, b, c, d, u64::from(u32::MAX), ped[0], ped[1], 7])
        && !matches!(id as u32, 0 | u32::MAX)
    {
        s.probe = Some(Probe { handle: id as u32, frames: 0 });
    }
}

/// Poll a probe started earlier. Returns the entity under the crosshair
/// once the result is ready, or `None` while waiting / on a miss / on
/// ground (hit with no entity). Out-parameter handling copies
/// esp/chams/sample.rs: 16-byte-aligned two-cell outputs, no pointer
/// outlives the call. Status 1 = still waiting, 2 = ready, anything
/// else = invalid.
fn poll_probe(s: &mut State) -> Option<[u64; 2]> {
    let probe = s.probe?;
    #[repr(C, align(16))]
    struct Out([u64; 2]);
    let [mut hit, mut end, mut normal, mut entity] = [const { Out([0; 2]) }; 4];
    let status = native(
        GET_SHAPE_TEST_RESULT,
        &[
            u64::from(probe.handle),
            hit.0.as_mut_ptr() as u64,
            end.0.as_mut_ptr() as u64,
            normal.0.as_mut_ptr() as u64,
            entity.0.as_mut_ptr() as u64,
            0,
        ],
    )
    .map_or(0, |r| r[0] as u32);
    match status {
        1 if probe.frames < PROBE_MAX_FRAMES => {
            s.probe = Some(Probe { frames: probe.frames + 1, ..probe });
            None
        }
        2 => {
            s.probe = None;
            let end = crate::scriptthread::to_v3(&end.0);
            (hit.0[0] & 0xff != 0 && finite3(end) && entity.0[0] != 0).then_some(entity.0)
        }
        _ => {
            s.probe = None;
            None
        }
    }
}

/// Try to start carrying `entity`. Refuses the player, the player's own
/// vehicle, player-flagged peds (the other protagonist), dead peds and
/// anything that no longer exists or sits implausibly far away. The last
/// three refusals are additions to VI-Trainer, which grabs whatever the
/// ray hits.
fn try_grab(s: &mut State, ped: [u64; 2], entity: [u64; 2]) {
    if entity == ped || !exists(entity) {
        return;
    }
    let own_vehicle = native(GET_VEHICLE_PED_IS_USING, &[ped[0], ped[1], 0])
        .map(|r| [r[0], r[1]])
        .filter(|v| v[0] != 0);
    if own_vehicle == Some(entity) {
        return;
    }
    let kind = if flag(IS_ENTITY_A_PED, &entity) { Kind::Ped } else { Kind::Other };
    if kind == Kind::Ped
        && (flag(IS_PED_A_PLAYER, &entity) || flag(IS_PED_DEAD_OR_DYING, &[entity[0], entity[1], 1]))
    {
        return;
    }
    let (Some(origin), Some(at)) = (aim_origin(ped), coords(entity)) else { return };
    let raw = ((at[0] - origin[0]).powi(2) + (at[1] - origin[1]).powi(2) + (at[2] - origin[2]).powi(2)).sqrt();
    if !raw.is_finite() || raw > RAY_RANGE + 10.0 {
        return;
    }
    let distance = hold_distance(raw);
    set_gravity(entity, kind, false);
    s.grab = Some(Grab { entity, kind, distance, gravity_off: true });
    crate::log!(
        "gravity gun: grabbed {} at {raw:.1} m, carrying at {distance:.1} m",
        if kind == Kind::Ped { "a ped" } else { "a vehicle/object" }
    );
}

/// One tick of carry: float the held entity at the aim point. Peds are
/// teleported there with zero velocity (VI-Trainer uses its MOVE_ENTITY
/// native for this; the bench-verified SET_ENTITY_COORDS_NO_OFFSET with
/// jetpack.rs's argument layout does the same job and keeps the ped's
/// heading). Vehicles/objects are servoed under physics. Gravity-off is
/// re-asserted every tick, as jetpack.rs re-asserts it for flight, in
/// case the game resets it under us.
fn carry(grab: Grab, ped: [u64; 2]) {
    let (Some(dir), Some(origin)) = (aim_direction(), aim_origin(ped)) else { return };
    let target = [
        origin[0] + dir[0] * grab.distance,
        origin[1] + dir[1] * grab.distance,
        origin[2] + dir[2] * grab.distance + HOLD_LIFT,
    ];
    if !finite3(target) {
        return;
    }
    if grab.gravity_off {
        set_gravity(grab.entity, grab.kind, false);
    }
    match grab.kind {
        Kind::Ped => {
            let at = crate::scriptthread::v3(target);
            ent(SET_ENTITY_COORDS_NO_OFFSET, grab.entity, &[at[0], at[1], 0, 1, 1, u64::from((-1.0f32).to_bits())]);
            set_velocity(grab.entity, [0.0; 3]);
        }
        Kind::Other => {
            if let Some(at) = coords(grab.entity) {
                set_velocity(grab.entity, servo_velocity(at, target));
            }
        }
    }
}

/// Per-script-tick step. Returns immediately when disabled and nothing
/// is held; when disabled with something held, drops it first.
pub(crate) fn tick() {
    let mut s = lock();
    if !enabled() {
        if s.grab.is_some() {
            release(&mut s, "disabled");
        }
        s.probe = None;
        s.wait_release = false;
        s.throw_was_down = false;
        return;
    }

    // Input, gated like jetpack.rs: menu open means no buttons reach the
    // gun, which also drops anything carried. Mouse via crate::pressed
    // (focus-gated), gamepad triggers via hotkey::pad_mask (focus-gated).
    let menu_open = crate::menu::is_open();
    let pad = crate::hotkey::pad_mask();
    let grab_held = !menu_open
        && (crate::pressed(VK_RBUTTON)
            || crate::hotkey::pad_bind_held(pad, crate::hotkey::PAD_GRAVITY_GRAB.load(Ordering::Relaxed))
            || crate::hotkey::pressed_opt(&crate::hotkey::KEY_GRAVITY_GUN));
    let throw_down = !menu_open
        && (crate::pressed(VK_LBUTTON)
            || crate::hotkey::pad_bind_held(pad, crate::hotkey::PAD_GRAVITY_THROW.load(Ordering::Relaxed)));
    let throw_clicked = throw_down && !s.throw_was_down;
    s.throw_was_down = throw_down;
    if !grab_held {
        s.wait_release = false;
    }

    // A dead or missing player drops everything (VI-Trainer's alive gate).
    let Some(ped) = native(crate::scriptthread::PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|&p| exists(p))
    else {
        release(&mut s, "no player ped");
        s.probe = None;
        return;
    };
    if flag(IS_PED_DEAD_OR_DYING, &[ped[0], ped[1], 1]) {
        release(&mut s, "player dead");
        s.probe = None;
        return;
    }

    // Collect a finished probe first (VI-Trainer order). The grab only
    // happens if the button is still held when the answer arrives.
    if s.probe.is_some()
        && let Some(entity) = poll_probe(&mut s)
        && grab_held
        && !s.wait_release
        && s.grab.is_none()
    {
        try_grab(&mut s, ped, entity);
        return;
    }
    if s.probe.is_some() {
        return; // still waiting on the ray; do not stack probes
    }

    if let Some(grab) = s.grab {
        if !exists(grab.entity) {
            // Despawned under us: nothing left to restore.
            s.grab = None;
            crate::log!("gravity gun: held entity vanished, state cleared");
            return;
        }
        if grab.kind == Kind::Ped && flag(IS_PED_DEAD_OR_DYING, &[grab.entity[0], grab.entity[1], 1]) {
            release(&mut s, "held ped died");
            return;
        }
        if throw_clicked {
            match aim_direction() {
                Some(dir) => throw(&mut s, dir),
                // No trustworthy aim: drop instead of launching blind.
                None => release(&mut s, "no aim direction"),
            }
            return;
        }
        if !grab_held {
            release(&mut s, if menu_open { "menu opened" } else { "button released" });
            return;
        }
        carry(grab, ped);
        return;
    }

    // Not carrying: while the grab button is held, look for something
    // under the crosshair a few times a second (VI-Trainer).
    if grab_held && !s.wait_release {
        let now = Instant::now();
        if s.next_probe.is_none_or(|t| now >= t) {
            s.next_probe = Some(now + PROBE_INTERVAL);
            start_probe(&mut s, ped);
        }
    }
}

/// Drop any held entity (gravity restored), forget any pending probe and
/// switch the feature off. Idempotent. Must run on the script thread,
/// like `tick()`, because releasing calls natives; if the entity already
/// despawned there is nothing to restore and state is simply cleared.
pub(crate) fn shutdown() {
    ENABLED.store(false, Ordering::Relaxed);
    let mut s = lock();
    release(&mut s, "shutdown");
    s.probe = None;
    s.wait_release = false;
    s.throw_was_down = false;
    s.next_probe = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    #[test]
    fn aim_direction_cardinals() {
        // Yaw 0 faces +Y (north); yaw +90 deg faces -X (west), matching
        // VI-Trainer's formula; pitch +90 deg faces straight up.
        assert!(close(aim_dir_from_rot_deg([0.0, 0.0, 0.0]).unwrap(), [0.0, 1.0, 0.0]));
        assert!(close(aim_dir_from_rot_deg([0.0, 0.0, 90.0]).unwrap(), [-1.0, 0.0, 0.0]));
        assert!(close(aim_dir_from_rot_deg([90.0, 0.0, 0.0]).unwrap(), [0.0, 0.0, 1.0]));
        assert!(close(aim_dir_from_rot_deg([-90.0, 0.0, 180.0]).unwrap(), [0.0, 0.0, -1.0]));
        assert!(aim_dir_from_rot_deg([f32::NAN, 0.0, 0.0]).is_none());
    }

    #[test]
    fn servo_is_proportional_then_capped() {
        // 1 m of error -> 8 m/s toward the target.
        assert!(close(servo_velocity([0.0; 3], [1.0, 0.0, 0.0]), [8.0, 0.0, 0.0]));
        // 100 m of error saturates at the 40 m/s cap, direction kept.
        let v = servo_velocity([0.0; 3], [60.0, 80.0, 0.0]);
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((len - SERVO_MAX_SPEED).abs() < 1e-3);
        assert!(close(v, [24.0, 32.0, 0.0]));
        assert!(close(servo_velocity([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]), [0.0; 3]));
    }

    #[test]
    fn throw_adds_upward_bias() {
        assert!(close(throw_velocity([0.0, 1.0, 0.0], 60.0), [0.0, 60.0, THROW_LIFT]));
        assert!(close(throw_velocity([0.0, 0.0, 1.0], 10.0), [0.0, 0.0, 10.0 + THROW_LIFT]));
    }

    #[test]
    fn launch_speed_clamps_and_rejects_non_finite() {
        assert_eq!(clamp_launch_speed(60.0), Some(60.0));
        assert_eq!(clamp_launch_speed(0.0), Some(LAUNCH_SPEED_MIN));
        assert_eq!(clamp_launch_speed(1_000.0), Some(LAUNCH_SPEED_MAX));
        assert_eq!(clamp_launch_speed(f32::NAN), None);
        assert_eq!(clamp_launch_speed(f32::INFINITY), None);
    }

    #[test]
    fn hold_distance_clamps() {
        assert_eq!(hold_distance(1.0), HOLD_DISTANCE.0);
        assert_eq!(hold_distance(10.0), 10.0);
        assert_eq!(hold_distance(59.0), HOLD_DISTANCE.1);
        assert_eq!(hold_distance(f32::NAN), HOLD_DISTANCE.0);
    }
}
