//! Диагностика падений и устойчивость фоновых потоков.
//!
//! * Паники и необработанные системные исключения пишутся в `%APPDATA%\winland\crash.log`.
//! * Паника в рабочем потоке не возвращает системную панель задач (приложение продолжает работу);
//!   панель возвращается только при падении главного потока или нативном исключении.
//! * `supervise` перезапускает фоновый поток после паники вместо того, чтобы потерять функцию до перезапуска.

use std::{
    backtrace::Backtrace,
    fs::{self, OpenOptions},
    io::Write,
    panic::{self, AssertUnwindSafe},
    path::PathBuf,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};

/// Когда журнал разрастается сверх этого размера, он начинается заново.
const MAX_LOG_BYTES: u64 = 256 * 1024;

fn log_path() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join("winland");
    fs::create_dir_all(&dir).ok()?;
    Some(dir.join("crash.log"))
}

/// Дописывает строку в `crash.log` (время — секунды Unix).
pub fn log_line(text: &str) {
    let Some(path) = log_path() else { return };
    if fs::metadata(&path).map(|m| m.len() > MAX_LOG_BYTES).unwrap_or(false) {
        let _ = fs::remove_file(&path);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(file, "[v{} unix {secs}] {text}", env!("CARGO_PKG_VERSION"));
    }
}

/// Нативное необработанное исключение (access violation и т.п.): пишем в журнал и возвращаем панель задач.
unsafe extern "system" fn native_filter(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: система передаёт валидный указатель на время вызова фильтра; null проверяется через `as_ref`.
    let (code, addr) = unsafe {
        match info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
            Some(r) => (r.ExceptionCode.0 as u32, r.ExceptionAddress as usize),
            None => (0, 0),
        }
    };
    log_line(&format!("нативное исключение 0x{code:08X} по адресу 0x{addr:X}"));
    crate::taskbar::restore_all();
    0 // EXCEPTION_CONTINUE_SEARCH: дальше обработает система
}

/// Ставит panic-хук и фильтр нативных исключений. Вызывать как можно раньше из `main`.
pub fn install() {
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let current = thread::current();
        let name = current.name().unwrap_or("<без имени>");
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<не строка>".to_string());
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        log_line(&format!("паника в потоке `{name}` ({place}): {message}\n{}", Backtrace::force_capture()));
        // Рабочие потоки приложение переживает; панель возвращаем только если падает главный поток.
        if name == "main" {
            crate::taskbar::restore_all();
        }
        default_hook(info);
    }));

    // SAFETY: фильтр — обычная `extern "system"` функция со статическим временем жизни.
    unsafe {
        let _ = SetUnhandledExceptionFilter(Some(native_filter));
    }
}

/// Запускает фоновый поток и перезапускает его тело после паники (через 2 с).
/// Нормальный выход из тела (`return` / `break` наружу) поток завершает.
pub fn supervise<F>(name: &'static str, mut body: F)
where
    F: FnMut() + Send + 'static,
{
    let _ = thread::Builder::new().name(name.into()).spawn(move || {
        loop {
            match panic::catch_unwind(AssertUnwindSafe(&mut body)) {
                Ok(()) => break,
                Err(_) => {
                    log_line(&format!("поток `{name}` упал, перезапуск через 2 с"));
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
    });
}
