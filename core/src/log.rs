use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static DIR: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

pub fn init(dir: PathBuf) {
    let _ = DIR.set(dir);
}

pub fn beside(name: &str) -> Option<PathBuf> {
    Some(DIR.get()?.join(name))
}

pub fn write(args: std::fmt::Arguments<'_>) {
    let Some(path) = beside("mktrainervi.log") else { return };
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{args}");
        let _ = f.sync_all();
    }
}

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { $crate::log::write(format_args!($($t)*)) };
}
