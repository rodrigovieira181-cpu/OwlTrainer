//! Clean Recording (ported from Kerosene, MIT — adapted).
//!
//! Clean Recording: hide trainer drawings (menu/ESP/prompts) for OBS display capture.
//! Distinct from Streamer Mode (exclude-from-capture affinity).
//!
//! OwlTrainer 0.2.1 removed the observer mode that used to live here: it
//! forced the scripted-camera toggle on, and creating that camera faults
//! on Tequila (read 0x0 inside the camera-create native). The camera toggle itself
//! was removed for the same proven crash; see toggles.rs.

use crate::lang::tr;
use std::sync::atomic::{AtomicBool, Ordering};

static CLEAN: AtomicBool = AtomicBool::new(false);

pub fn clean_on() -> bool {
    CLEAN.load(Ordering::Relaxed)
}

pub fn set_clean(on: bool) -> String {
    CLEAN.store(on, Ordering::Relaxed);
    if on {
        // Close so display capture goes dark; F11 still opens the menu to turn this off.
        crate::menu::force_close();
    }
    format!("{}: {}", tr("Clean Recording Mode"), if on { tr("on") } else { tr("off") })
}

pub fn toggle_clean() -> String {
    set_clean(!clean_on())
}

/// Call from unload / Turn Everything Off.
pub fn shutdown() {
    CLEAN.store(false, Ordering::Relaxed);
}

pub fn label_clean() -> String {
    format!("{}: {}", tr("Clean Recording Mode"), if clean_on() { tr("on") } else { tr("off") })
}
