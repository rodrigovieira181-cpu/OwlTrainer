//! Safe Exit: confirm before Alt+F4 or a window close quits the game.
//!
//! Adapted from SafeExit by hamzahadu (MIT License, Copyright (c) 2026
//! hamzahadu; see refs/SafeExit/LICENSE). Only the interception idea is
//! reused -- swallow the close request, ask, then either re-post the close
//! or do nothing. SafeExit's in-game overlay, audio handling, input
//! blocking and ViceHook save call are deliberately not ported: this module
//! runs on native Tequila without ViceHook, and no save native has been
//! verified from this codebase (the `_QUEUE_SAVEGAME_OPERATION` hash in
//! SafeExit / the ViceHook SDK queues in-memory story-save operations, which
//! is not proof of a disk write), so the prompt never claims to save. It
//! offers close-without-saving vs. return to the game and tells the player
//! to save from the game's own menu.
//!
//! Technique (two fail-open layers, either one alone still helps):
//!
//! 1. A `WH_KEYBOARD_LL` hook on its own thread (the pattern menu.rs
//!    already uses) swallows Alt+F4 while the game window is foreground.
//!    This covers Alt+F4 even before/without a subclass, e.g. while the
//!    game window is being recreated.
//! 2. A guarded subclass (`GWLP_WNDPROC`) of the one validated game window
//!    swallows `WM_CLOSE`, `WM_SYSCOMMAND/SC_CLOSE` (the X button, taskbar
//!    Close) and Alt+F4 `WM_SYSKEYDOWN`, then forwards everything else to
//!    the original procedure unchanged. This is the only way to veto a
//!    *sent* `WM_CLOSE`; `WH_CALLWNDPROC`/`WH_GETMESSAGE` observation
//!    (custom_radio's exit_restore) cannot reliably veto sent messages.
//!
//! Safety invariants:
//! - Nothing is swallowed unless the feature is enabled, a prompt can
//!   actually be shown (watcher thread alive), no confirmed-exit window is
//!   active, and shutdown has not started. Every failure path passes the
//!   close through: a broken Safe Exit must never trap the player.
//! - Only a window from `shot::game_window()` that revalidates as a
//!   top-level, visible, non-overlay window of this process is subclassed,
//!   and only after it is seen stable across several polls (splash screens
//!   are transient). The subclass is replaced only after the old window is
//!   gone, never switched live, so the stored original procedure always
//!   belongs to the subclassed window.
//! - The confirmation is a native `MessageBoxW` on the watcher thread,
//!   never on the game window's thread or inside a hook callback, so the
//!   game keeps pumping messages and rendering while it is up. The game
//!   window is not disabled, destroyed or otherwise touched on Cancel.
//! - Confirming sets a short-lived allow window and posts one `WM_CLOSE`
//!   to the game window, so the game closes through its own normal path
//!   (including any save/cleanup it does itself). No `ExitProcess`.
//! - `WM_DESTROY`, `WM_QUERYENDSESSION` and `WM_ENDSESSION` are never
//!   intercepted: Windows shutdown/logoff and an already-closing window
//!   always proceed.
//! - Shutdown restores the original WndProc if ours is still on top,
//!   dismisses an open prompt, unhooks, joins both threads and drains
//!   in-flight callbacks before returning, so the DLL is not unloaded
//!   under a live callback. If another mod subclassed on top of us, the
//!   original procedure is kept and our procedure stays as a pure
//!   pass-through in their chain (logged loudly); in that state the DLL
//!   must stay resident -- do not unload it.
//!
//! Integration (parent): `mod safe_exit;`, call `install()` from the
//! worker thread after the game is located (not from DllMain), ideally
//! after settings load so a saved "off" is applied before interception
//! starts; persist `enabled()` in settings (default on, see below) and
//! call `set_enabled()` from the menu toggle; call `shutdown()` early in
//! `mk_stop`, after the worker join and before menu/esp removal.
//! `install()`/`shutdown()` must be called sequentially, not concurrently.
//! The two prompt strings go through `lang::tr`, so add them to the
//! translation tables (pt-BR at least) or the box shows English. Known
//! interaction: if the trainer menu is open when the prompt shows, the
//! menu's keyboard hook may eat Enter/Esc meant for the box (the box is
//! same-process, so `game_focused()` stays true); mouse clicks still
//! work. Closing the menu before prompting, or excluding the prompt from
//! `game_focused()`, is an integration-side fix if testing shows it bites.

use crate::log;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;
use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F4;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, DefWindowProcW, DispatchMessageW, EnumThreadWindows,
    GA_ROOT, GWLP_WNDPROC, GetAncestor, GetClassNameW, GetClientRect, GetForegroundWindow,
    GetMessageW, GetWindowLongPtrW, GetWindowThreadProcessId, HC_ACTION, HHOOK, IDOK,
    IsIconic, IsWindow, IsWindowVisible, KBDLLHOOKSTRUCT, KF_ALTDOWN, LLKHF_ALTDOWN,
    MB_DEFBUTTON2, MB_ICONWARNING, MB_OKCANCEL, MB_SETFOREGROUND, MB_TOPMOST, MSG, MessageBoxW,
    PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW, SC_CLOSE, SetWindowLongPtrW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_CLOSE,
    WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP,
};
use windows_sys::core::BOOL;

/// Default on: the feature only exists to catch accidental closes, and
/// every failure path fails open. The menu toggle / saved setting can turn
/// it off; while off both layers are pure pass-through.
static ENABLED: AtomicBool = AtomicBool::new(true);
static STOPPING: AtomicBool = AtomicBool::new(false);
/// True only while the watcher thread that shows the prompt is running.
/// Interception requires it, so a dead watcher can never swallow a close
/// that nobody will ever confirm or cancel.
static PROMPT_ALIVE: AtomicBool = AtomicBool::new(false);
static PROMPT_REQUESTED: AtomicBool = AtomicBool::new(false);
static PROMPT_OPEN: AtomicBool = AtomicBool::new(false);
static PROMPT_SOURCE: AtomicU32 = AtomicU32::new(0);
/// Confirmed-exit window: closes pass through until this tick (ms).
static ALLOW_CLOSE: AtomicBool = AtomicBool::new(false);
static ALLOW_UNTIL: AtomicU64 = AtomicU64::new(0);
/// After a prompt closes, ignore new requests briefly so a held Alt+F4
/// (key repeat) does not instantly re-open it after Cancel.
static COOLDOWN_UNTIL: AtomicU64 = AtomicU64::new(0);
/// Alt+F4 repeat suppression for the low-level hook.
static F4_DOWN: AtomicBool = AtomicBool::new(false);

static GAME_HWND: AtomicUsize = AtomicUsize::new(0);
static ORIG_PROC: AtomicIsize = AtomicIsize::new(0);
static SUBCLASSED: AtomicBool = AtomicBool::new(false);
/// A window we subclassed and were displaced from, or failed to subclass:
/// never fight over it again; the keyboard layer still covers Alt+F4.
static GIVEN_UP_HWND: AtomicUsize = AtomicUsize::new(0);

static IN_FLIGHT_WNDPROC: AtomicUsize = AtomicUsize::new(0);
static IN_FLIGHT_HOOK: AtomicUsize = AtomicUsize::new(0);
static HOOK_TID: AtomicU32 = AtomicU32::new(0);
static PROMPT_TID: AtomicU32 = AtomicU32::new(0);

#[derive(Default)]
struct Threads {
    hook: Option<JoinHandle<()>>,
    watcher: Option<JoinHandle<()>>,
}

static THREADS: Mutex<Threads> = Mutex::new(Threads {
    hook: None,
    watcher: None,
});

const ALLOW_WINDOW: Duration = Duration::from_secs(10);
const PROMPT_COOLDOWN: Duration = Duration::from_millis(750);
/// The candidate game window must be seen this many polls in a row before
/// subclassing, so a transient splash/launcher window is not subclassed.
const STABLE_POLLS: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    AltF4 = 1,
    WindowClose = 2,
    SystemClose = 3,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Source::AltF4 => "Alt+F4",
            Source::WindowClose => "WM_CLOSE",
            Source::SystemClose => "SC_CLOSE",
        }
    }

    fn from_u32(v: u32) -> Option<Self> {
        match v {
            1 => Some(Source::AltF4),
            2 => Some(Source::WindowClose),
            3 => Some(Source::SystemClose),
            _ => None,
        }
    }
}

pub(crate) fn set_enabled(on: bool) {
    if ENABLED.swap(on, Ordering::SeqCst) != on {
        log!("safe exit: {}", if on { "on" } else { "off" });
    }
    if !on {
        // Escape hatch: turning it off also dismisses a prompt that is up
        // (e.g. hidden behind exclusive fullscreen), treated as Cancel.
        PROMPT_REQUESTED.store(false, Ordering::SeqCst);
        dismiss_prompt_box();
    }
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::SeqCst)
}

fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

fn allow_active_at(flag: bool, until: u64, now: u64) -> bool {
    flag && now < until
}

fn allow_active() -> bool {
    allow_active_at(
        ALLOW_CLOSE.load(Ordering::SeqCst),
        ALLOW_UNTIL.load(Ordering::SeqCst),
        now_ms(),
    )
}

fn intercept_decision(enabled: bool, stopping: bool, prompt_alive: bool, allow: bool) -> bool {
    enabled && !stopping && prompt_alive && !allow
}

fn should_intercept() -> bool {
    intercept_decision(
        enabled(),
        STOPPING.load(Ordering::SeqCst),
        PROMPT_ALIVE.load(Ordering::SeqCst),
        allow_active(),
    )
}

/// Ask the watcher thread to show the prompt. Called from the game
/// window's thread and from the keyboard hook, so it must never block,
/// allocate or do file IO: atomics only. The watcher logs when it shows.
fn request_prompt(source: Source) {
    if PROMPT_OPEN.load(Ordering::SeqCst) || now_ms() < COOLDOWN_UNTIL.load(Ordering::SeqCst) {
        return;
    }
    PROMPT_SOURCE.store(source as u32, Ordering::SeqCst);
    PROMPT_REQUESTED.store(true, Ordering::SeqCst);
}

/// Which messages count as a close request, if any. Pure for testing.
/// `WM_SYSKEYDOWN` F4 only counts with Alt actually down and not as a
/// key repeat (the first press already asked).
fn close_source(msg: u32, wp: WPARAM, lp: LPARAM) -> Option<Source> {
    match msg {
        WM_CLOSE => Some(Source::WindowClose),
        WM_SYSCOMMAND if wp & 0xfff0 == SC_CLOSE as usize => Some(Source::SystemClose),
        WM_SYSKEYDOWN if wp == usize::from(VK_F4) => {
            let flags = (lp as u32) >> 16;
            let alt_down = flags & KF_ALTDOWN != 0;
            let repeat = (lp as u32) >> 30 & 1 != 0;
            (alt_down && !repeat).then_some(Source::AltF4)
        }
        _ => None,
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())])
}

/// A window we may subclass, or accept as "the game" for Alt+F4: a
/// top-level, visible, reasonably sized, non-overlay, non-dialog window
/// of this process. Returns its thread id. Anything else is left alone.
fn validate_window(hwnd: HWND) -> Option<u32> {
    if hwnd.is_null() || crate::menu::is_overlay(hwnd) || crate::esp::is_overlay(hwnd) {
        return None;
    }
    let tid = unsafe {
        if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(hwnd, &mut pid);
        // A zero thread id or another process's window is never ours.
        if tid == 0 || pid != GetCurrentProcessId() {
            return None;
        }
        if GetAncestor(hwnd, GA_ROOT) != hwnd {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetClientRect(hwnd, &mut r) == 0 || r.right - r.left <= 320 || r.bottom - r.top <= 200
        {
            return None;
        }
        tid
    };
    // Dialogs (folder picker, our own prompt) are not the game window;
    // Alt+F4 on them must keep its normal meaning.
    if class_name(hwnd) == "#32770" {
        return None;
    }
    Some(tid)
}

fn window_alive(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        IsWindow(hwnd) != 0
            && GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == GetCurrentProcessId()
    }
}

fn our_proc() -> isize {
    game_wndproc as *const () as isize
}

fn call_original(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let orig = ORIG_PROC.load(Ordering::SeqCst);
    if orig != 0 && orig != our_proc() {
        let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(f), hwnd, msg, wp, lp) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }
}

unsafe extern "system" fn game_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    IN_FLIGHT_WNDPROC.fetch_add(1, Ordering::SeqCst);
    // Fast path: every non-close message goes straight to the original
    // procedure. No locks, no allocation, no logging, no panic guard --
    // this runs for high-frequency input messages too.
    let result = match close_source(msg, wp, lp) {
        Some(source) => {
            let swallow = std::panic::catch_unwind(|| {
                if should_intercept() {
                    request_prompt(source);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if swallow {
                0
            } else {
                call_original(hwnd, msg, wp, lp)
            }
        }
        None => call_original(hwnd, msg, wp, lp),
    };
    IN_FLIGHT_WNDPROC.fetch_sub(1, Ordering::SeqCst);
    result
}

fn foreground_is_game() -> bool {
    if crate::custom_radio::picking_folder() {
        return false;
    }
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() {
        return false;
    }
    if fg as usize == GAME_HWND.load(Ordering::SeqCst) && window_alive(fg) {
        return true;
    }
    // Covers the gap while the game window is recreated and not yet
    // subclassed: any validated game-like window of this process counts.
    validate_window(fg).is_some()
}

unsafe fn ll_keyboard_inner(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lp != 0 {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let down = wp == WM_SYSKEYDOWN as usize || wp == WM_KEYDOWN as usize;
        let up = wp == WM_SYSKEYUP as usize || wp == WM_KEYUP as usize;
        if k.vkCode == u32::from(VK_F4) {
            if up {
                F4_DOWN.store(false, Ordering::SeqCst);
            } else if down && k.flags & LLKHF_ALTDOWN != 0 {
                let repeat = F4_DOWN.swap(true, Ordering::SeqCst);
                if should_intercept() && foreground_is_game() {
                    if !repeat {
                        request_prompt(Source::AltF4);
                    }
                    // Swallow repeats too, so holding Alt+F4 through a
                    // Cancel does not generate a fresh close on release
                    // of the prompt. The key-up is never swallowed.
                    return 1;
                }
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

unsafe extern "system" fn ll_keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    IN_FLIGHT_HOOK.fetch_add(1, Ordering::SeqCst);
    let result = match std::panic::catch_unwind(|| unsafe { ll_keyboard_inner(code, wp, lp) }) {
        Ok(r) => r,
        Err(_) => unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) },
    };
    IN_FLIGHT_HOOK.fetch_sub(1, Ordering::SeqCst);
    result
}

fn hook_thread() {
    crate::guard("safe exit keyboard hook", || unsafe {
        // Create the message queue before installing, as menu.rs does:
        // low-level hook callbacks are delivered through this thread.
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        let inst = GetModuleHandleW(std::ptr::null());
        let hook: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard), inst, 0);
        if hook.is_null() {
            log!(
                "safe exit: Alt+F4 keyboard hook not set (error {}), window-close guard only",
                unsafe { GetLastError() }
            );
            HOOK_TID.store(u32::MAX, Ordering::SeqCst);
            return;
        }
        HOOK_TID.store(GetCurrentThreadId(), Ordering::SeqCst);
        log!("safe exit: Alt+F4 keyboard hook set");
        while !STOPPING.load(Ordering::SeqCst)
            && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0
        {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWindowsHookEx(hook);
        HOOK_TID.store(u32::MAX, Ordering::SeqCst);
    });
}

fn try_subclass(hwnd: HWND, tid: u32) -> bool {
    let orig = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
    if orig == 0 || orig == our_proc() {
        log!(
            "safe exit: game window {:#x} has no usable WndProc to subclass, Alt+F4 guard only",
            hwnd as usize
        );
        return false;
    }
    // Publish the original before our procedure can be reached.
    ORIG_PROC.store(orig, Ordering::SeqCst);
    GAME_HWND.store(hwnd as usize, Ordering::SeqCst);
    let prev = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, our_proc()) };
    if prev == 0 {
        log!(
            "safe exit: subclassing game window {:#x} failed (error {}), Alt+F4 guard only",
            hwnd as usize,
            unsafe { GetLastError() }
        );
        GAME_HWND.store(0, Ordering::SeqCst);
        ORIG_PROC.store(0, Ordering::SeqCst);
        return false;
    }
    if prev != orig {
        // Someone subclassed between our read and write; chain to the
        // procedure that was actually displaced, not the stale read.
        log!("safe exit: WndProc changed during subclass, chaining to the displaced procedure");
        ORIG_PROC.store(prev, Ordering::SeqCst);
    }
    SUBCLASSED.store(true, Ordering::SeqCst);
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut r) };
    log!(
        "safe exit: guarding game window {:#x} (class {:?}, {}x{}, thread {})",
        hwnd as usize,
        class_name(hwnd),
        r.right - r.left,
        r.bottom - r.top,
        tid
    );
    true
}

enum Restore {
    Restored,
    AlreadyGone,
    /// Another procedure is on top of ours; ours stays in their chain as
    /// a pass-through and the DLL must stay resident.
    Chained,
}

fn restore_subclass() -> Restore {
    let hwnd = GAME_HWND.load(Ordering::SeqCst) as HWND;
    if hwnd.is_null() || !window_alive(hwnd) {
        SUBCLASSED.store(false, Ordering::SeqCst);
        GAME_HWND.store(0, Ordering::SeqCst);
        ORIG_PROC.store(0, Ordering::SeqCst);
        return Restore::AlreadyGone;
    }
    let cur = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
    if cur == our_proc() {
        let orig = ORIG_PROC.load(Ordering::SeqCst);
        unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig) };
        SUBCLASSED.store(false, Ordering::SeqCst);
        GAME_HWND.store(0, Ordering::SeqCst);
        ORIG_PROC.store(0, Ordering::SeqCst);
        log!("safe exit: original WndProc restored");
        Restore::Restored
    } else if cur == ORIG_PROC.load(Ordering::SeqCst) {
        // Already restored over us; our procedure is out of the chain.
        SUBCLASSED.store(false, Ordering::SeqCst);
        GAME_HWND.store(0, Ordering::SeqCst);
        ORIG_PROC.store(0, Ordering::SeqCst);
        Restore::AlreadyGone
    } else {
        // Do not clear GAME_HWND/ORIG_PROC: our procedure may still be
        // called through the chain and must keep forwarding correctly.
        SUBCLASSED.store(false, Ordering::SeqCst);
        log!(
            "safe exit: another WndProc ({cur:#x}) is on top of ours on window {:#x}; \
             leaving a pass-through in the chain, the DLL must stay resident",
            hwnd as usize
        );
        Restore::Chained
    }
}

/// Watcher-side subclass upkeep. `candidate` tracks stability of the
/// window `shot::game_window()` currently reports.
fn maintain_subclass(candidate: &mut Option<(usize, u8)>, chained_logged: &mut bool) {
    if SUBCLASSED.load(Ordering::SeqCst) {
        let hwnd = GAME_HWND.load(Ordering::SeqCst) as HWND;
        if !window_alive(hwnd) {
            log!("safe exit: guarded game window is gone, watching for a new one");
            SUBCLASSED.store(false, Ordering::SeqCst);
            GAME_HWND.store(0, Ordering::SeqCst);
            ORIG_PROC.store(0, Ordering::SeqCst);
            GIVEN_UP_HWND.store(0, Ordering::SeqCst);
            *candidate = None;
            *chained_logged = false;
            return;
        }
        let cur = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
        if cur == our_proc() {
            return;
        }
        if cur == ORIG_PROC.load(Ordering::SeqCst) {
            log!(
                "safe exit: subclass was removed from game window {:#x}, \
                 window-close guard off for it (Alt+F4 guard stays)",
                hwnd as usize
            );
            GIVEN_UP_HWND.store(hwnd as usize, Ordering::SeqCst);
            SUBCLASSED.store(false, Ordering::SeqCst);
            GAME_HWND.store(0, Ordering::SeqCst);
            ORIG_PROC.store(0, Ordering::SeqCst);
            *candidate = None;
        } else if !*chained_logged {
            // Someone subclassed on top of us. Interception can still
            // work through the chain if they forward close messages;
            // never fight them for the top slot.
            *chained_logged = true;
            log!(
                "safe exit: another WndProc ({cur:#x}) subclassed on top of ours; \
                 close interception now depends on it forwarding WM_CLOSE"
            );
        }
        return;
    }

    // Not subclassed. If a chained pass-through is still published, do
    // not subclass a second window on top of that state.
    if GAME_HWND.load(Ordering::SeqCst) != 0 {
        return;
    }
    // A given-up window that has since died may have its HWND reused by
    // the real game window; only give up on a window while it lives.
    let given_up = GIVEN_UP_HWND.load(Ordering::SeqCst);
    if given_up != 0 && !window_alive(given_up as HWND) {
        GIVEN_UP_HWND.store(0, Ordering::SeqCst);
    }
    let Some(hwnd) = crate::shot::game_window() else {
        *candidate = None;
        return;
    };
    if hwnd as usize == GIVEN_UP_HWND.load(Ordering::SeqCst) {
        *candidate = None;
        return;
    }
    let Some(tid) = validate_window(hwnd) else {
        *candidate = None;
        return;
    };
    let count = match *candidate {
        Some((h, n)) if h == hwnd as usize => n.saturating_add(1),
        _ => 1,
    };
    if count < STABLE_POLLS {
        *candidate = Some((hwnd as usize, count));
        return;
    }
    *candidate = None;
    if !try_subclass(hwnd, tid) {
        GIVEN_UP_HWND.store(hwnd as usize, Ordering::SeqCst);
    }
}

fn expire_allow() {
    if ALLOW_CLOSE.load(Ordering::SeqCst) && !allow_active() {
        ALLOW_CLOSE.store(false, Ordering::SeqCst);
        let hwnd = GAME_HWND.load(Ordering::SeqCst) as HWND;
        if window_alive(hwnd) {
            log!("safe exit: confirmed close did not quit the game, guard re-armed");
        }
    }
}

fn show_prompt() {
    let source = Source::from_u32(PROMPT_SOURCE.load(Ordering::SeqCst));
    log!(
        "safe exit: close requested via {}, asking before quitting",
        source.map_or("unknown", Source::name)
    );
    PROMPT_OPEN.store(true, Ordering::SeqCst);
    let text = wide(crate::lang::tr(
        "Close the game without saving?\n\n\
         OwlTrainer does not save the game for you. If you need to save, \
         cancel and save from the game's own menu first.\n\n\
         OK: close the game now, without saving.\n\
         Cancel: return to the game.",
    ));
    let caption = wide(crate::lang::tr("OwlTrainer - Safe Exit"));
    // No owner window: the game window stays enabled and keeps running;
    // Cancel is the default button, so Enter/Esc/the X all mean "stay".
    // OK/Cancel (not Yes/No) keeps Esc and the X working as Cancel and
    // lets shutdown dismiss the box reliably.
    let result = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    PROMPT_OPEN.store(false, Ordering::SeqCst);
    PROMPT_REQUESTED.store(false, Ordering::SeqCst);
    COOLDOWN_UNTIL.store(now_ms() + PROMPT_COOLDOWN.as_millis() as u64, Ordering::SeqCst);

    if result != IDOK {
        // Cancel, Esc, X, dismissal by toggle-off/shutdown, or the box
        // failing to show (result 0): the game stays open and playable.
        log!("safe exit: close cancelled, game stays open");
        return;
    }
    if STOPPING.load(Ordering::SeqCst) {
        log!("safe exit: exit confirmed during shutdown, not posting a close");
        return;
    }
    // Re-resolve the target: the guarded window may have been recreated
    // while the prompt was up.
    let guarded = GAME_HWND.load(Ordering::SeqCst) as HWND;
    let target = if window_alive(guarded) {
        Some(guarded)
    } else {
        crate::shot::game_window().filter(|h| validate_window(*h).is_some())
    };
    let Some(target) = target else {
        log!("safe exit: exit confirmed but no game window found to close");
        return;
    };
    ALLOW_UNTIL.store(now_ms() + ALLOW_WINDOW.as_millis() as u64, Ordering::SeqCst);
    ALLOW_CLOSE.store(true, Ordering::SeqCst);
    if unsafe { PostMessageW(target, WM_CLOSE, 0, 0) } == 0 {
        ALLOW_CLOSE.store(false, Ordering::SeqCst);
        log!(
            "safe exit: posting WM_CLOSE to game window {:#x} failed (error {})",
            target as usize,
            unsafe { GetLastError() }
        );
    } else {
        log!("safe exit: exit confirmed, WM_CLOSE posted to the game window");
    }
}

unsafe extern "system" fn enum_dismiss(hwnd: HWND, _lp: LPARAM) -> BOOL {
    if class_name(hwnd) == "#32770" {
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
        return 0;
    }
    1
}

/// Dismiss our open prompt (as Cancel) from another thread. Only windows
/// on the prompt thread are touched, and only the dialog class.
fn dismiss_prompt_box() {
    if !PROMPT_OPEN.load(Ordering::SeqCst) {
        return;
    }
    let tid = PROMPT_TID.load(Ordering::SeqCst);
    if tid != 0 {
        unsafe { EnumThreadWindows(tid, Some(enum_dismiss), 0) };
    }
}

fn watcher_thread() {
    PROMPT_TID.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    PROMPT_ALIVE.store(true, Ordering::SeqCst);
    crate::guard("safe exit watcher", || {
        let mut candidate: Option<(usize, u8)> = None;
        let mut chained_logged = false;
        let mut pass = 0u32;
        while !STOPPING.load(Ordering::SeqCst) {
            // Subclass upkeep about every 250 ms; prompt requests are
            // picked up within one 50 ms pass.
            if pass % 5 == 0 {
                maintain_subclass(&mut candidate, &mut chained_logged);
                expire_allow();
            }
            pass = pass.wrapping_add(1);
            if PROMPT_REQUESTED.swap(false, Ordering::SeqCst)
                && enabled()
                && !allow_active()
            {
                show_prompt();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    // From here interception is off (PROMPT_ALIVE gates it) even if the
    // subclass restore below has to leave a chained pass-through.
    PROMPT_ALIVE.store(false, Ordering::SeqCst);
    PROMPT_OPEN.store(false, Ordering::SeqCst);
    let _ = restore_subclass();
    PROMPT_TID.store(0, Ordering::SeqCst);
}

/// Install both layers. Idempotent; safe to call again after `shutdown()`.
/// Any failure is logged and leaves the game closing normally.
pub(crate) fn install() {
    crate::guard("safe exit install", || {
        let mut threads = THREADS.lock().unwrap_or_else(|p| p.into_inner());
        if threads.watcher.is_some() || threads.hook.is_some() {
            return;
        }
        STOPPING.store(false, Ordering::SeqCst);
        ALLOW_CLOSE.store(false, Ordering::SeqCst);
        PROMPT_REQUESTED.store(false, Ordering::SeqCst);
        PROMPT_OPEN.store(false, Ordering::SeqCst);
        COOLDOWN_UNTIL.store(0, Ordering::SeqCst);
        F4_DOWN.store(false, Ordering::SeqCst);
        HOOK_TID.store(0, Ordering::SeqCst);

        // Watcher first: without it there is no prompt, and without a
        // prompt nothing may be swallowed, so no watcher = no install.
        match std::thread::Builder::new()
            .name("owl-safe-exit".into())
            .spawn(watcher_thread)
        {
            Ok(handle) => threads.watcher = Some(handle),
            Err(e) => {
                log!("safe exit: watcher thread not started ({e}), Safe Exit unavailable");
                return;
            }
        }
        match std::thread::Builder::new()
            .name("owl-safe-exit-keys".into())
            .spawn(hook_thread)
        {
            Ok(handle) => threads.hook = Some(handle),
            Err(e) => {
                log!("safe exit: keyboard hook thread not started ({e}), window-close guard only");
            }
        }
        log!(
            "safe exit: installed ({}; Alt+F4 and window close ask first)",
            if enabled() { "on" } else { "off" }
        );
    });
}

/// Remove both layers and restore the original WndProc if subclassed.
/// Idempotent. Blocks until both threads have exited and in-flight
/// callbacks have drained, so it is safe to unload the DLL afterwards
/// (except the logged chained-subclass case, where it is not).
pub(crate) fn shutdown() {
    crate::guard("safe exit shutdown", || {
        STOPPING.store(true, Ordering::SeqCst);
        PROMPT_REQUESTED.store(false, Ordering::SeqCst);
        ALLOW_CLOSE.store(false, Ordering::SeqCst);
        dismiss_prompt_box();
        // Restore now, without waiting for a prompt the user may be
        // looking at; the watcher restores again (no-op) on exit.
        let chained = matches!(restore_subclass(), Restore::Chained);

        let (hook, watcher) = {
            let mut threads = THREADS.lock().unwrap_or_else(|p| p.into_inner());
            (threads.hook.take(), threads.watcher.take())
        };
        if let Some(handle) = hook {
            // Keep posting quit until the thread exits, so a hook thread
            // that was still starting up cannot miss it and block join.
            while !handle.is_finished() {
                let tid = HOOK_TID.load(Ordering::SeqCst);
                if tid != 0 && tid != u32::MAX {
                    unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = handle.join();
        }
        if let Some(handle) = watcher {
            // The watcher may be blocked in the prompt box; keep asking
            // it to dismiss (as Cancel) until it exits. Joining is not
            // optional: the thread must not return into an unloaded DLL.
            let mut waited = Duration::ZERO;
            while !handle.is_finished() {
                dismiss_prompt_box();
                std::thread::sleep(Duration::from_millis(100));
                waited += Duration::from_millis(100);
                if waited == Duration::from_secs(5) {
                    log!("safe exit: waiting for the prompt to close before shutdown completes");
                }
            }
            let _ = handle.join();
        }
        // Unhook/restore can return while a callback is still returning
        // to Windows; drain before the caller unloads anything.
        for _ in 0..2000 {
            if IN_FLIGHT_WNDPROC.load(Ordering::SeqCst) == 0
                && IN_FLIGHT_HOOK.load(Ordering::SeqCst) == 0
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        if IN_FLIGHT_WNDPROC.load(Ordering::SeqCst) != 0
            || IN_FLIGHT_HOOK.load(Ordering::SeqCst) != 0
        {
            log!("safe exit: callbacks still in flight at shutdown, unloading is unsafe");
        }
        if chained {
            log!("safe exit: shutdown done, but a chained pass-through remains; keep the DLL resident");
        } else {
            log!("safe exit: shutdown done, close interception removed");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_messages_are_recognised_and_nothing_else_is() {
        assert_eq!(close_source(WM_CLOSE, 0, 0), Some(Source::WindowClose));
        for flags in 0..=15 {
            assert_eq!(
                close_source(WM_SYSCOMMAND, SC_CLOSE as usize | flags, 0),
                Some(Source::SystemClose)
            );
        }
        // Alt+F4: KF_ALTDOWN sits in the high word of lParam (bit 29).
        let alt_f4 = (1isize << 29) | (0x3e << 16) | 1;
        assert_eq!(
            close_source(WM_SYSKEYDOWN, usize::from(VK_F4), alt_f4),
            Some(Source::AltF4)
        );
        // F4 without Alt, Alt+F4 repeat, and unrelated messages pass.
        assert_eq!(close_source(WM_SYSKEYDOWN, usize::from(VK_F4), 0), None);
        assert_eq!(
            close_source(WM_SYSKEYDOWN, usize::from(VK_F4), alt_f4 | (1 << 30)),
            None
        );
        assert_eq!(close_source(WM_SYSCOMMAND, 0xf020, 0), None); // SC_MINIMIZE
        assert_eq!(close_source(WM_KEYDOWN, usize::from(VK_F4), alt_f4), None);
        assert_eq!(close_source(0x0011, 0, 0), None); // WM_QUERYENDSESSION
        assert_eq!(close_source(0x0016, 1, 0), None); // WM_ENDSESSION
        assert_eq!(close_source(0x0002, 0, 0), None); // WM_DESTROY
    }

    #[test]
    fn interception_fails_open_unless_everything_is_in_place() {
        assert!(intercept_decision(true, false, true, false));
        assert!(!intercept_decision(false, false, true, false)); // disabled
        assert!(!intercept_decision(true, true, true, false)); // shutting down
        assert!(!intercept_decision(true, false, false, false)); // no prompt thread
        assert!(!intercept_decision(true, false, true, true)); // exit confirmed
    }

    #[test]
    fn confirmed_exit_window_expires() {
        assert!(allow_active_at(true, 1_000, 999));
        assert!(!allow_active_at(true, 1_000, 1_000));
        assert!(!allow_active_at(false, 1_000, 0));
    }
}
