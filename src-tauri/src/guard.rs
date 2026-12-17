//! Диагностика падений и устойчивость фоновых потоков.
//!
//! * Паники и необработанные системные исключения пишутся в `%APPDATA%\winland\crash.log`.
//! * `running.flag` отмечает запуск; если при следующем старте он остался, прошлый сеанс закончился аварийно
//!   (переполнение стека, сбой системы или зависание, которое пришлось снять вручную) — это пишется в журнал.
//! * Сторож проверяет, отвечает ли главный поток; зависание и его длительность пишутся в журнал вместе
//!   с последними действиями (`trace`).
//! * Паника в рабочем потоке не возвращает системную панель задач (приложение продолжает работу);
//!   панель возвращается только при падении главного потока или нативном исключении.
//! * `supervise` перезапускает фоновый поток после паники вместо того, чтобы потерять функцию до перезапуска.

use std::{
    backtrace::Backtrace,
    fs::{self, OpenOptions},
    io::Write,
    panic::{self, AssertUnwindSafe},
    path::PathBuf,
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tauri::{AppHandle, Manager};
use windows::Win32::{
    Foundation::{HMODULE, HWND, LPARAM, WPARAM},
    System::{
        Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS, SetUnhandledExceptionFilter},
        LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW},
    },
    UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW, WM_NULL},
};
use windows::core::PCWSTR;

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

/// Последние действия приложения: попадают в журнал при падении или зависании.
static BREADCRUMBS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Запоминает «что сейчас делается» (хранятся последние 24 записи).
pub fn trace(what: &str) {
    if let Ok(mut list) = BREADCRUMBS.try_lock() {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        list.push(format!("{secs} {what}"));
        if list.len() > 24 {
            list.remove(0);
        }
    }
}

fn recent_actions() -> String {
    BREADCRUMBS.try_lock().map(|l| l.join(" | ")).unwrap_or_default()
}

fn flag_path() -> Option<PathBuf> {
    Some(log_path()?.with_file_name("running.flag"))
}

/// Вызывается при старте: если прошлый сеанс не закрылся штатно, это попадает в журнал.
pub fn mark_start() {
    let Some(flag) = flag_path() else { return };
    if flag.exists() {
        log_line("прошлый сеанс закончился без штатного выхода (сбой, переполнение стека, снятие зависшей задачи или выключение питания)");
    }
    let _ = fs::write(flag, "1");
}

/// Вызывается при штатном выходе.
pub fn mark_clean_exit() {
    if let Some(flag) = flag_path() {
        let _ = fs::remove_file(flag);
    }
}

/// «модуль+смещение» для адреса: по нему видно, где упало (winland.exe, WebView2, драйвер и т. п.).
fn module_of(addr: usize) -> String {
    let mut module = HMODULE::default();
    // SAFETY: адрес — число; флаг FROM_ADDRESS не требует, чтобы он был валидным указателем.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(addr as *const u16),
            &mut module,
        )
    };
    if found.is_err() {
        return "неизвестный модуль".into();
    }
    let mut buf = [0u16; 260];
    // SAFETY: буфер своего размера; `module` получен выше.
    let len = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
    let path = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
    let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
    format!("{name}+0x{:X}", addr.wrapping_sub(module.0 as usize))
}

/// Первым видит все исключения: переполнение стека иначе убивает процесс без единой записи.
unsafe extern "system" fn stack_overflow_probe(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: система передаёт валидный указатель на время вызова.
    let code = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()).map(|r| r.ExceptionCode.0 as u32) };
    if code == Some(0xC000_00FD) {
        let name = thread::current().name().map(str::to_string).unwrap_or_else(|| "<без имени>".into());
        log_line(&format!("ПЕРЕПОЛНЕНИЕ СТЕКА в потоке `{name}`. Последние действия: {}", recent_actions()));
    }
    0 // EXCEPTION_CONTINUE_SEARCH
}

/// Сторож: раз в несколько секунд проверяет, отвечает ли главный поток, и пишет в журнал начало и конец зависания.
pub fn spawn_watchdog(app: AppHandle) {
    let _ = thread::Builder::new().name("watchdog".into()).spawn(move || {
        thread::sleep(Duration::from_secs(20));
        let mut hung_since: Option<Instant> = None;
        loop {
            thread::sleep(Duration::from_secs(4));
            let Some(raw) = app.get_webview_window("bar").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize) else { continue };
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            // SAFETY: SendMessageTimeoutW сам завершается по таймауту; для зависшего окна возвращает 0.
            let answered = unsafe { SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 3000, None) }.0 != 0;
            match (answered, hung_since) {
                (false, None) => {
                    hung_since = Some(Instant::now());
                    log_line(&format!("главный поток не отвечает более 3 с. Последние действия: {}", recent_actions()));
                }
                (true, Some(since)) => {
                    log_line(&format!("главный поток снова отвечает, зависание длилось около {} с", since.elapsed().as_secs()));
                    hung_since = None;
                }
                _ => {}
            }
        }
    });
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
    let name = thread::current().name().map(str::to_string).unwrap_or_else(|| "<без имени>".into());
    log_line(&format!(
        "нативное исключение 0x{code:08X} по адресу 0x{addr:X} ({}), поток `{name}`. Последние действия: {}",
        module_of(addr),
        recent_actions()
    ));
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
        log_line(&format!("паника в потоке `{name}` ({place}): {message}\nПоследние действия: {}\n{}", recent_actions(), Backtrace::force_capture()));
        // Рабочие потоки приложение переживает; панель возвращаем только если падает главный поток.
        if name == "main" {
            crate::taskbar::restore_all();
        }
        default_hook(info);
    }));

    // SAFETY: фильтр — обычная `extern "system"` функция со статическим временем жизни.
    unsafe {
        let _ = SetUnhandledExceptionFilter(Some(native_filter));
        AddVectoredExceptionHandler(1, Some(stack_overflow_probe));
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
