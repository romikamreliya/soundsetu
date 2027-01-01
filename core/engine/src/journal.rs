//! `soundsetu.log` next to the settings: what went wrong since the last start, and what happened
//! to the connection. No sound, no codes, no keys.

use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::{Mutex, Once},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use log::{Level, LevelFilter, Log, Metadata, Record};

/// Enough for weeks of connecting, and too small to matter.
const MAX: u64 = 1024 * 1024;

struct Journal {
    file: Mutex<(File, u64)>,
    start: Instant,
}

impl Log for Journal {
    fn enabled(&self, about: &Metadata) -> bool {
        about.level() <= Level::Info && about.target().starts_with("soundsetu")
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let at = self.start.elapsed().as_secs_f32();
        let line = format!("{at:9.1} {:5} {}\n", record.level(), record.args());
        if let Ok(mut file) = self.file.lock() {
            if file.1 < MAX {
                file.1 += line.len() as u64;
                let _ = file.0.write_all(line.as_bytes());
            }
        }
    }

    fn flush(&self) {}
}

/// Start a new file, and keep the one before it. Only the first call in a process does something.
pub fn open(dir: &Path) {
    static OPEN: Once = Once::new();
    OPEN.call_once(|| start(dir));
}

fn start(dir: &Path) {
    let path = dir.join("soundsetu.log");
    let _ = fs::create_dir_all(dir);
    let _ = fs::rename(&path, dir.join("soundsetu.before.log"));
    let Ok(file) = File::create(&path) else {
        return;
    };
    let journal = Journal {
        file: Mutex::new((file, 0)),
        start: Instant::now(),
    };
    if log::set_boxed_logger(Box::new(journal)).is_err() {
        return;
    }
    log::set_max_level(LevelFilter::Info);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    log::info!(
        "SoundSetu {} at {} s since 1970",
        crate::version(),
        now.map_or(0, |n| n.as_secs())
    );
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log::error!("{panic}");
        usual(panic);
    }));
}
