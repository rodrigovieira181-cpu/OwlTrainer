// Total XInput block while the menu is open (OwlTrainer 0.1.2, hardened
// in 0.1.3 after the game froze with the extra pin/freeze layers stacked
// on top; this mask is now the only Freeze Character in Menu layer).
//
// Rodrigo's requirement: with the menu open, NO controller button may reach
// the game - jump, attack, enter vehicle, phone, weapon wheel, Start. The
// GameInput filter alone did not achieve that on Tequila native: the game
// (or the runner) also reads the Xbox pad through XInput. So every loaded
// module's import slots for XInputGetState / XInputGetStateEx (ordinal 100)
// are pointed at our hook, which calls the original and then, while the
// block is engaged, zeroes the whole gamepad state (buttons, triggers,
// sticks). The trainer's own pad reading is unaffected: hotkey.rs resolves
// XInputGetState directly with GetProcAddress (not through any IAT) and the
// menu navigation reads HID. Other mods reading through their IAT see an
// idle pad while the menu is open, which is the point; closing the menu
// disengages instantly and unload restores every slot.
//
// Import-table patching approach follows Riptide/Kerosene's pads.cpp
// (Dev-gu/Riptide, MIT; ACDevkit/Kerosene) - credited in the notices.

use crate::log;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect, VirtualQuery, MEMORY_BASIC_INFORMATION};
use windows_sys::Win32::System::ProcessStatus::EnumProcessModules;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

type GetState = unsafe extern "system" fn(u32, *mut u8) -> u32;

static BLOCK: AtomicBool = AtomicBool::new(false);
static ORIG: AtomicU64 = AtomicU64::new(0);
/// Patched slots: (slot address, original value).
static SLOTS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static LAST_SCAN: AtomicU64 = AtomicU64::new(0);
static LOGGED_ENGAGE: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn hook_get_state(slot: u32, state: *mut u8) -> u32 {
    // While blocked, do not call into the XInput library at all: Tequila
    // serialises every XInput call behind its own mutex (xinput.rs
    // LIBRARY) and the library itself can stall for tens of ms on empty
    // slots. Answering with an idle pad directly keeps this hook to one
    // atomic load and a 12-byte zero - no locks, no logging, no alloc.
    if BLOCK.load(Ordering::Relaxed) && !state.is_null() {
        // XINPUT_STATE: u32 packet (left untouched - an unchanged packet
        // with an idle gamepad is ordinary XInput behaviour), then the
        // 12-byte gamepad (buttons, triggers, sticks) zeroed.
        unsafe { std::ptr::write_bytes(state.add(4), 0, 12) };
        return 0;
    }
    let orig = ORIG.load(Ordering::Relaxed);
    if orig == 0 {
        return 1167; // ERROR_DEVICE_NOT_CONNECTED
    }
    let f: GetState = unsafe { std::mem::transmute(orig) };
    unsafe { f(slot, state) }
}

fn own_base() -> u64 {
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let addr = hook_get_state as *const c_void;
    if unsafe { VirtualQuery(addr, &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
        return 0;
    }
    mbi.AllocationBase as u64
}

fn module_name(base: u64) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetModuleFileNameW(base as *mut c_void, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 {
        return String::new();
    }
    let path = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
    path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase()
}

fn read_cstr_ci(addr: u64, expected_lower: &str) -> bool {
    let Some(bytes) = crate::mem::read_bytes(addr, expected_lower.len() + 1) else {
        return false;
    };
    bytes[expected_lower.len()] == 0
        && bytes[..expected_lower.len()]
            .iter()
            .zip(expected_lower.bytes())
            .all(|(&a, b)| a.to_ascii_lowercase() == b)
}

fn cstr_starts_ci(addr: u64, prefix_lower: &str) -> bool {
    let Some(bytes) = crate::mem::read_bytes(addr, prefix_lower.len()) else {
        return false;
    };
    bytes
        .iter()
        .zip(prefix_lower.bytes())
        .all(|(&a, b)| a.to_ascii_lowercase() == b)
}

fn write_slot(slot: u64, value: u64) -> bool {
    let mut old = 0u32;
    if unsafe { VirtualProtect(slot as *mut c_void, 8, PAGE_READWRITE, &mut old) } == 0 {
        return false;
    }
    unsafe { std::ptr::write_volatile(slot as *mut u64, value) };
    let mut tmp = 0u32;
    unsafe { VirtualProtect(slot as *mut c_void, 8, old, &mut tmp) };
    true
}

/// Patch one module's xinput imports. Returns how many slots were patched.
fn patch_module(base: u64, hook: u64, slots: &mut Vec<(u64, u64)>) -> usize {
    let Some(mz) = crate::mem::read::<u16>(base) else { return 0 };
    if mz != 0x5A4D {
        return 0;
    }
    let Some(lfanew) = crate::mem::read::<u32>(base + 0x3C).map(u64::from) else { return 0 };
    if crate::mem::read::<u32>(base + lfanew) != Some(0x0000_4550) {
        return 0;
    }
    let Some(image_size) = crate::mem::read::<u32>(base + lfanew + 80).map(u64::from) else { return 0 };
    let Some(num_dirs) = crate::mem::read::<u32>(base + lfanew + 132) else { return 0 };
    if num_dirs <= 1 {
        return 0;
    }
    let Some(import_rva) = crate::mem::read::<u32>(base + lfanew + 144).map(u64::from) else { return 0 };
    if import_rva == 0 || import_rva >= image_size {
        return 0;
    }
    let mut patched = 0;
    for idx in 0..1024u64 {
        let desc = base + import_rva + idx * 20;
        let Some(orig_ft) = crate::mem::read::<u32>(desc).map(u64::from) else { break };
        let Some(name_rva) = crate::mem::read::<u32>(desc + 12).map(u64::from) else { break };
        let Some(first_thunk) = crate::mem::read::<u32>(desc + 16).map(u64::from) else { break };
        if name_rva == 0 {
            break;
        }
        if name_rva >= image_size || first_thunk == 0 || first_thunk >= image_size {
            continue;
        }
        if !cstr_starts_ci(base + name_rva, "xinput") {
            continue;
        }
        for i in 0..256u64 {
            let slot = base + first_thunk + i * 8;
            let Some(fn_addr) = crate::mem::read::<u64>(slot) else { break };
            if fn_addr == 0 {
                break;
            }
            if fn_addr == hook || slots.iter().any(|&(s, _)| s == slot) {
                continue;
            }
            let matched = if orig_ft == 0 || orig_ft >= image_size {
                false
            } else {
                let Some(thunk) = crate::mem::read::<u64>(base + orig_ft + i * 8) else { break };
                if thunk == 0 {
                    break;
                }
                if thunk & (1u64 << 63) != 0 {
                    (thunk & 0xFFFF) == 100 // XInputGetStateEx ordinal
                } else {
                    thunk < image_size
                        && (read_cstr_ci(base + thunk + 2, "xinputgetstate")
                            || read_cstr_ci(base + thunk + 2, "xinputgetstateex"))
                }
            };
            if matched {
                if ORIG.load(Ordering::Relaxed) == 0 {
                    ORIG.store(fn_addr, Ordering::Relaxed);
                }
                if write_slot(slot, hook) {
                    slots.push((slot, fn_addr));
                    patched += 1;
                }
            }
        }
    }
    patched
}

fn scan_and_patch() {
    let now = unsafe { GetTickCount64() };
    let last = LAST_SCAN.load(Ordering::Relaxed);
    if last != 0 && now.saturating_sub(last) < 2000 {
        return;
    }
    LAST_SCAN.store(now, Ordering::Relaxed);
    let mut mods = [std::ptr::null_mut(); 2048];
    let mut need = 0u32;
    let proc = unsafe { GetCurrentProcess() };
    if unsafe { EnumProcessModules(proc, mods.as_mut_ptr(), size_of_val(&mods) as u32, &mut need) } == 0 {
        return;
    }
    let count = (need as usize / size_of::<usize>()).min(mods.len());
    let own = own_base();
    let hook = hook_get_state as usize as u64;
    let mut found = Vec::new();
    {
        let mut slots = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
        for &m in &mods[..count] {
            let base = m as u64;
            if base == 0 || base == own {
                continue;
            }
            let name = module_name(base);
            if name.starts_with("xinput") {
                continue;
            }
            let patched = patch_module(base, hook, &mut slots);
            if patched > 0 {
                found.push((patched, name));
            }
        }
    }
    for (patched, name) in found {
        log!("freeze: xinput block hooked {patched} XInputGetState slot(s) in {name}");
    }
}

/// Engage the total pad block (menu open + Freeze on). The module scan
/// runs only on the engage transition (throttled inside), never
/// periodically on the script tick: enumerating modules and patching
/// IATs every 2 s while the menu sat open was needless work on the
/// game's script thread. A module loaded while the menu is already
/// open gets hooked on the next open instead.
pub(crate) fn engage() {
    if BLOCK.load(Ordering::Relaxed) {
        return;
    }
    scan_and_patch();
    install_sdl();
    if !BLOCK.swap(true, Ordering::Relaxed) && !LOGGED_ENGAGE.swap(true, Ordering::Relaxed) {
        let n = SLOTS.lock().unwrap_or_else(|p| p.into_inner()).len();
        let sdl = SDL_PATCHES.lock().unwrap_or_else(|p| p.into_inner()).len();
        log!("freeze: total controller block engaged ({n} xinput slot(s), {sdl} SDL export(s) masked)");
    }
}

pub(crate) fn disengage() {
    if BLOCK.swap(false, Ordering::Relaxed) {
        LOGGED_ENGAGE.store(false, Ordering::Relaxed);
        log!("freeze: total controller block released");
    }
}

/// Unload: disengage and restore every patched slot.
pub(crate) fn shutdown() {
    BLOCK.store(false, Ordering::Relaxed);
    let slots = std::mem::take(&mut *SLOTS.lock().unwrap_or_else(|p| p.into_inner()));
    for (slot, orig) in slots {
        write_slot(slot, orig);
    }
    // Restore the SDL exports; replay trampolines stay allocated (a
    // thread may still be returning through one).
    let patches = std::mem::take(&mut *SDL_PATCHES.lock().unwrap_or_else(|p| p.into_inner()));
    for patch in patches {
        patch.restore();
    }
    SDL_ORIG_BUTTON.store(0, Ordering::Relaxed);
    SDL_ORIG_AXIS.store(0, Ordering::Relaxed);
}

// --- SDL3 block (OwlTrainer 0.1.4, thunk follow in 0.1.5) ---
// Tequila native reads every pad through SDL3 when SDL3.dll is present
// (tequila-input pads.rs/sdl.rs): its own thread polls
// SDL_GetGamepadButton/SDL_GetGamepadAxis, resolved with GetProcAddress,
// so there is no import slot to patch and the XInput mask never sees the
// Xbox pad. Those two exports are the only pad-state reads in Tequila's
// SDL Api. While blocked the hook answers button=false / axis=0 without
// calling SDL at all (one atomic load, no locks/logging/alloc);
// otherwise it calls the original. On Rodrigo's install both exports
// turned out to be import thunks - `jmp qword ptr [rip+disp32]`
// (48 ff 25 ..) - so the 0.1.4 inline detour refused them and the pad
// kept leaking. For a thunk we follow the jump and swap the pointer in
// its slot for our hook instead: an aligned 8-byte atomic swap is safe
// against Tequila's polling thread executing the jump concurrently, the
// real target is kept for the unblocked path, and unload swaps it back
// (only if the slot still holds our hook). That is safer than an inline
// detour on the real target, whose prologue we know nothing about. A
// non-thunk export still gets the 0.1.4 inline detour with a replay
// trampoline; an unrecognised prologue is left alone and logged.

type SdlButton = unsafe extern "C" fn(*mut c_void, i32) -> bool;
type SdlAxis = unsafe extern "C" fn(*mut c_void, i32) -> i16;

static SDL_ORIG_BUTTON: AtomicU64 = AtomicU64::new(0);
static SDL_ORIG_AXIS: AtomicU64 = AtomicU64::new(0);
/// One installed SDL hook, and how to undo it.
enum SdlPatch {
    /// Inline detour on the export itself (0.1.4 path).
    Inline(crate::vmhook::Patch),
    /// Export was a `jmp [rip+disp32]` thunk: its pointer slot now
    /// holds our hook; `orig` is the real target to put back.
    ThunkSlot { slot: u64, orig: u64, hook: u64 },
}

impl SdlPatch {
    fn restore(self) {
        match self {
            SdlPatch::Inline(patch) => {
                patch.restore();
            }
            SdlPatch::ThunkSlot { slot, orig, hook } => {
                // Only put the original back if the slot still holds
                // our hook; never clobber someone else's later patch.
                swap_slot(slot, hook, orig);
            }
        }
    }
}

static SDL_PATCHES: Mutex<Vec<SdlPatch>> = Mutex::new(Vec::new());

unsafe extern "C" fn hook_sdl_button(pad: *mut c_void, button: i32) -> bool {
    if BLOCK.load(Ordering::Relaxed) {
        return false;
    }
    let orig = SDL_ORIG_BUTTON.load(Ordering::Relaxed);
    if orig == 0 {
        return false;
    }
    let f: SdlButton = unsafe { std::mem::transmute(orig) };
    unsafe { f(pad, button) }
}

unsafe extern "C" fn hook_sdl_axis(pad: *mut c_void, axis: i32) -> i16 {
    if BLOCK.load(Ordering::Relaxed) {
        return 0;
    }
    let orig = SDL_ORIG_AXIS.load(Ordering::Relaxed);
    if orig == 0 {
        return 0;
    }
    let f: SdlAxis = unsafe { std::mem::transmute(orig) };
    unsafe { f(pad, axis) }
}

/// Length of one ModRM/SIB operand starting at `i` (the ModRM byte), or
/// None for RIP-relative addressing, which a replay trampoline elsewhere
/// would break.
fn modrm_len(b: &[u8], i: usize) -> Option<usize> {
    let m = *b.get(i)?;
    let (md, rm) = (m >> 6, m & 7);
    if md == 0 && rm == 5 {
        return None; // RIP + disp32
    }
    let mut n = 1;
    if rm == 4 && md != 3 {
        let sib = *b.get(i + 1)?;
        n += 1;
        if md == 0 && sib & 7 == 5 {
            n += 4; // disp32, no base
        }
    }
    n += match md {
        1 => 1,
        2 => 4,
        _ => 0,
    };
    Some(n)
}

/// Length of the instruction at `b[0..]`, for the ordinary prologue
/// instructions an SDL export can start with. Branches, calls and
/// anything unrecognised return None: that export is not hooked.
fn insn_len(b: &[u8]) -> Option<usize> {
    let mut i = 0;
    let mut rex_w = false;
    loop {
        match *b.get(i)? {
            0xf3 | 0xf2 | 0x66 | 0x67 | 0x2e | 0x36 | 0x3e | 0x26 | 0x64 | 0x65 => i += 1,
            r @ 0x40..=0x4f => {
                rex_w = r & 8 != 0;
                i += 1;
            }
            _ => break,
        }
        if i > 4 {
            return None;
        }
    }
    let op = *b.get(i)?;
    let imm = |n: usize| Some(i + 1 + n);
    let modrm = |extra: usize| modrm_len(b, i + 1).map(|n| i + 1 + n + extra);
    match op {
        // push/pop reg, pushf/popf, nop, leave, cld/std, int3-free singles
        0x50..=0x5f | 0x9c | 0x9d | 0x90 | 0xc9 | 0xfc | 0xfd => imm(0),
        0x6a => imm(1),                    // push imm8
        0x68 => imm(4),                    // push imm32
        0xb0..=0xb7 => imm(1),             // mov r8, imm8
        0xb8..=0xbf => imm(if rex_w { 8 } else { 4 }),
        0x83 => modrm(1),                  // group1 r/m, imm8
        0x81 | 0xc7 => modrm(4),           // group1/mov r/m, imm32
        0xc6 => modrm(1),                  // mov r/m8, imm8
        0x80 => modrm(1),
        0x69 => modrm(4),                  // imul imm32
        0x6b => modrm(1),                  // imul imm8
        // ALU/mov/test/cmp with ModRM, no immediate
        0x00..=0x03 | 0x08..=0x0b | 0x10..=0x13 | 0x18..=0x1b | 0x20..=0x23
        | 0x28..=0x2b | 0x30..=0x33 | 0x38..=0x3b | 0x63 | 0x84 | 0x85
        | 0x88..=0x8b | 0x8d | 0xd0..=0xd3 | 0xf6 | 0xf7 | 0xfe | 0xff => {
            // ff /2,/4 are call/jmp through r/m: position-dependent enough
            // to refuse; f6/f7 with /0,/1 carry an immediate.
            let m = *b.get(i + 1)?;
            let reg = (m >> 3) & 7;
            if op == 0xff && matches!(reg, 2 | 4) {
                return None;
            }
            let extra = match (op, reg) {
                (0xf6, 0 | 1) => 1,
                (0xf7, 0 | 1) => 4,
                _ => 0,
            };
            modrm(extra)
        }
        0x0f => match *b.get(i + 1)? {
            0x1f | 0x28 | 0x29 | 0x10 | 0x11 | 0x2a | 0x2c | 0x2d | 0xef
            | 0x6f | 0x7f | 0xb6 | 0xb7 | 0xbe | 0xbf | 0xaf | 0xc8..=0xcf => {
                if matches!(*b.get(i + 1)?, 0xc8..=0xcf) {
                    Some(i + 2) // bswap
                } else {
                    modrm_len(b, i + 2).map(|n| i + 2 + n)
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// Bytes to steal from an export entry: whole instructions totalling
/// 5..=8 bytes (patch_tracked writes a 5-byte jump plus up to 3 nops).
fn stolen_len(entry: &[u8; 16]) -> Option<usize> {
    let mut n = 0;
    while n < 5 {
        n += insn_len(&entry[n..])?;
        if n > 8 {
            return None;
        }
    }
    Some(n)
}

/// Executable page replaying the stolen bytes, then jumping back into
/// the export. Leaked on purpose: a thread may be inside it at unload,
/// and two pages are cheaper than a use-after-free.
fn replay_trampoline(stolen: &[u8], back: u64) -> Option<u64> {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
    };
    let page = unsafe {
        VirtualAlloc(std::ptr::null(), 4096, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE)
    } as u64;
    if page == 0 {
        return None;
    }
    let mut code = stolen.to_vec();
    code.extend([0xff, 0x25, 0, 0, 0, 0]);
    code.extend(back.to_le_bytes());
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len());
        FlushInstructionCache(GetCurrentProcess(), page as *const c_void, code.len());
    }
    Some(page)
}


/// Name of the loaded module containing `addr`, or None if `addr` is not
/// inside a module image (heap, our own trampolines, ...). Used to
/// validate a thunk's real target before trusting it.
fn module_containing(addr: u64) -> Option<String> {
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { VirtualQuery(addr as *const c_void, &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
        return None;
    }
    let base = mbi.AllocationBase as u64;
    if base == 0 || base == own_base() {
        return None;
    }
    // AllocationBase of a module is its image base; confirm the address
    // is inside the image, not merely in a reservation behind it.
    if crate::mem::read::<u16>(base) != Some(0x5A4D) {
        return None;
    }
    let lfanew = crate::mem::read::<u32>(base + 0x3C).map(u64::from)?;
    if crate::mem::read::<u32>(base + lfanew) != Some(0x0000_4550) {
        return None;
    }
    let image_size = crate::mem::read::<u32>(base + lfanew + 80).map(u64::from)?;
    if addr < base || addr >= base + image_size {
        return None;
    }
    let name = module_name(base);
    (!name.is_empty()).then_some(name)
}

/// Atomically swap an aligned pointer slot from `expect` to `value`,
/// making it writable first and restoring its protection after. An
/// aligned 8-byte atomic store is safe against another thread executing
/// `jmp [slot]` at the same moment: it reads either the old or the new
/// pointer, never a torn one.
fn swap_slot(slot: u64, expect: u64, value: u64) -> bool {
    if slot % 8 != 0 {
        return false;
    }
    let mut old = 0u32;
    if unsafe { VirtualProtect(slot as *mut c_void, 8, PAGE_READWRITE, &mut old) } == 0 {
        return false;
    }
    let cell = unsafe { AtomicU64::from_ptr(slot as *mut u64) };
    let done = cell
        .compare_exchange(expect, value, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok();
    let mut tmp = 0u32;
    unsafe { VirtualProtect(slot as *mut c_void, 8, old, &mut tmp) };
    done
}

/// Hook an export that is an import thunk, `jmp qword ptr [rip+disp32]`
/// (48 ff 25 disp32): swap the pointer in the thunk's slot for our hook.
/// Returns None if the entry is not such a thunk (caller falls through
/// to the inline detour), Some(bool) for hooked / refused.
fn hook_sdl_thunk(site: u64, entry: &[u8; 16], hook: u64, orig_slot: &AtomicU64, name: &str) -> Option<bool> {
    if entry[..3] != [0x48, 0xff, 0x25] {
        return None;
    }
    let disp = i64::from(i32::from_le_bytes(entry[3..7].try_into().unwrap()));
    let slot = (site as i64 + 7 + disp) as u64;
    let refuse = |why: &str| {
        log!("freeze: SDL {name} thunk refused ({why}, bytes {:02x?}), not hooked", &entry[..8]);
        Some(false)
    };
    if slot % 8 != 0 {
        return refuse("unaligned slot");
    }
    let Some(target) = crate::mem::read::<u64>(slot) else {
        return refuse("unreadable slot");
    };
    if target == 0 || target == hook {
        return refuse("empty or self target");
    }
    let Some(target_module) = module_containing(target) else {
        return refuse("target outside any loaded module");
    };
    // Publish the original before the hook can be reached: install runs
    // on the engage transition before BLOCK flips, and Tequila's SDL
    // thread polls constantly, so an unblocked call can land in the
    // hook the instant the slot swaps.
    orig_slot.store(target, Ordering::Relaxed);
    if !swap_slot(slot, target, hook) {
        orig_slot.store(0, Ordering::Relaxed);
        return refuse("slot swap failed");
    }
    SDL_PATCHES
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(SdlPatch::ThunkSlot { slot, orig: target, hook });
    log!("freeze: SDL {name} hooked via thunk slot (real target in {target_module})");
    Some(true)
}

fn hook_sdl_export(site: u64, hook: u64, orig_slot: &AtomicU64, name: &str) -> bool {
    let Some(entry) = crate::mem::read::<[u8; 16]>(site) else {
        log!("freeze: SDL {name} unreadable, not hooked");
        return false;
    };
    if let Some(done) = hook_sdl_thunk(site, &entry, hook, orig_slot, name) {
        return done;
    }
    let Some(stolen) = stolen_len(&entry) else {
        log!("freeze: SDL {name} prologue not recognised ({:02x?}), not hooked", &entry[..8]);
        return false;
    };
    let Some(replay) = replay_trampoline(&entry[..stolen], site + stolen as u64) else {
        log!("freeze: SDL {name} trampoline allocation failed, not hooked");
        return false;
    };
    let expect = u64::from_le_bytes(entry[..8].try_into().unwrap());
    let code = move |_: u64, _: u64| {
        let mut c = vec![0xff, 0x25, 0, 0, 0, 0];
        c.extend(hook.to_le_bytes());
        c
    };
    match crate::vmhook::patch_tracked(site, expect, code, stolen - 5) {
        Some(patch) => {
            orig_slot.store(replay, Ordering::Relaxed);
            SDL_PATCHES
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(SdlPatch::Inline(patch));
            log!("freeze: SDL {name} hooked ({stolen} stolen bytes)");
            true
        }
        None => {
            log!("freeze: SDL {name} patch refused, not hooked");
            false
        }
    }
}

/// Install the SDL detours once, when SDL3.dll is in the process. Called
/// on the engage transition only; if SDL is not loaded yet the next menu
/// open retries.
fn install_sdl() {
    if !SDL_PATCHES.lock().unwrap_or_else(|p| p.into_inner()).is_empty() {
        return;
    }
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let name: Vec<u16> = "SDL3.dll\0".encode_utf16().collect();
    let module = unsafe { GetModuleHandleW(name.as_ptr()) };
    if module.is_null() {
        log!("freeze: SDL3.dll not loaded, SDL block not installed (XInput mask only)");
        return;
    }
    for (export, hook, slot) in [
        ("SDL_GetGamepadButton", hook_sdl_button as usize as u64, &SDL_ORIG_BUTTON),
        ("SDL_GetGamepadAxis", hook_sdl_axis as usize as u64, &SDL_ORIG_AXIS),
    ] {
        let cname = std::ffi::CString::new(export).unwrap();
        let proc = unsafe { GetProcAddress(module, cname.as_ptr().cast()) };
        match proc {
            Some(f) => {
                hook_sdl_export(f as usize as u64, hook, slot, export);
            }
            None => log!("freeze: SDL3.dll has no {export}, not hooked"),
        }
    }
}

#[cfg(test)]
mod sdl_tests {
    use super::{insn_len, stolen_len};

    #[test]
    fn prologue_lengths() {
        // endbr64; push rbp; mov rbp, rsp
        assert_eq!(stolen_len(&[0xf3, 0x0f, 0x1e, 0xfa, 0x55, 0x48, 0x89, 0xe5, 0, 0, 0, 0, 0, 0, 0, 0]), Some(5));
        // mov [rsp+8], rbx (5) alone
        assert_eq!(stolen_len(&[0x48, 0x89, 0x5c, 0x24, 0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), Some(5));
        // push rbx; sub rsp, 0x20
        assert_eq!(stolen_len(&[0x53, 0x48, 0x83, 0xec, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), Some(5));
        // test rcx, rcx; je +8 -> branch refused
        assert_eq!(insn_len(&[0x48, 0x85, 0xc9]), Some(3));
        assert_eq!(stolen_len(&[0x48, 0x85, 0xc9, 0x74, 0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
        // mov rax, [rip+0] -> RIP-relative refused
        assert_eq!(insn_len(&[0x48, 0x8b, 0x05, 0, 0, 0, 0]), None);
        // jmp [rip+disp32] thunk (Rodrigo's SDL3 exports): inline path
        // must refuse it; hook_sdl_thunk follows the slot instead.
        assert_eq!(stolen_len(&[0x48, 0xff, 0x25, 0x41, 0xed, 0x22, 0x00, 0xcc, 0, 0, 0, 0, 0, 0, 0, 0]), None);
    }
}
