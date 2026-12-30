//! The log that testers send in: what the app did, and what went wrong. It never leaves the computer
//! by itself, and holds no chat, no names of characters and no name of the Windows user.
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
};

/// One older file of this size is kept as well.
const MAX: u64 = 4 * 1024 * 1024;

static LOG: Mutex<Option<Log>> = Mutex::new(None);

struct Log {
    path: PathBuf,
    file: File,
    size: u64,
    max: u64,
    /// Contains the name of the Windows user.
    home: String,
}

impl Log {
    fn open(path: PathBuf, max: u64, home: String) -> std::io::Result<Self> {
        let file = File::options().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self { path, file, size, max, home })
    }

    fn write(&mut self, time: &str, text: &str) -> std::io::Result<()> {
        if self.size >= self.max {
            std::fs::rename(&self.path, self.path.with_extension("old.log"))?;
            *self = Self::open(self.path.clone(), self.max, std::mem::take(&mut self.home))?;
        }
        let line = format!("{time} {}\n", clean(text, &self.home));
        self.size += line.len() as u64;
        self.file.write_all(line.as_bytes())
    }
}

/// Takes out the name of the Windows user, and marks further lines as part of the same entry.
fn clean(text: &str, home: &str) -> String {
    let text = text.trim_end().replace("\r\n", "\n").replace('\n', "\n    ");
    if home.is_empty() {
        return text;
    }
    // Also as written by `{:?}` and in JSON.
    text.replace(&home.replace('\\', "\\\\"), "%USERPROFILE%").replace(home, "%USERPROFILE%")
}

/// Where the log files are, created if missing.
pub fn dir() -> Option<PathBuf> {
    let dir = crate::data_dir()?.join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn start(dir: &Path) {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    // Without a log the app still works.
    let log = Log::open(dir.join("poe2-lens.log"), MAX, home).ok();
    *LOG.lock().unwrap_or_else(PoisonError::into_inner) = log;
    std::panic::set_hook(Box::new(|panic| write(&format!("CRASH: {panic}"))));
    // SAFETY: the filter is a static fn.
    unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
}

/// Crashes outside of Rust, such as in a graphics driver.
unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes valid pointers.
    let (code, address) = unsafe {
        let record = &*(*info).ExceptionRecord;
        (record.ExceptionCode, record.ExceptionAddress)
    };
    write(&format!(
        "CRASH: exception {code:#x} at {address:?} in {}",
        crate::overlay::module(address)
    ));
    // Goes on to Windows' own crash handling.
    0
}

pub fn write(text: &str) {
    // Never waits: a crash may happen while this thread is writing.
    let mut log = LOG.try_lock();
    for _ in 0..50 {
        if log.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        log = LOG.try_lock();
    }
    if let Ok(mut log) = log
        && let Some(log) = log.as_mut()
    {
        // Nowhere left to report a failure to.
        let _ = log.write(&crate::overlay::clock(), text);
    }
}

/// Like `println!`, into the log.
#[macro_export]
macro_rules! log {
    ($($part:tt)*) => { $crate::log::write(&format!($($part)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_the_user_and_starts_a_new_file_when_full() {
        let home = r"C:\Users\Some One";
        assert_eq!(
            clean("in C:\\Users\\Some One\\x\r\nnext\n", home),
            "in %USERPROFILE%\\x\n    next"
        );
        assert_eq!(clean(r#"{"C:\\Users\\Some One\\x"}"#, home), r#"{"%USERPROFILE%\\x"}"#);

        let dir = std::env::temp_dir().join(format!("poe2-lens-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut log = Log::open(dir.join("a.log"), 10, String::new()).unwrap();
        for text in ["first entry", "second entry", "third entry"] {
            log.write("0", text).unwrap();
        }
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!(
            (read("a.old.log").as_str(), read("a.log").as_str()),
            ("0 second entry\n", "0 third entry\n")
        );
        drop(log);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
