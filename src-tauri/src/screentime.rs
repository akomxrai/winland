//! Время за компьютером: считает секунды, пока пользователь что-то нажимает или двигает мышь
//! (простой дольше 5 минут не считается). Данные по дням лежат в `screentime.json`.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Mutex, OnceLock, PoisonError},
    thread,
    time::Duration,
};

use serde::Serialize;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};

/// Шаг опроса, секунды.
const STEP: u64 = 5;
/// Ввод не позже стольких секунд назад — пользователь «за компьютером».
const ACTIVE_WITHIN: u32 = 300;
/// Сколько дней хранить.
const KEEP_DAYS: usize = 30;

static DAYS: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Сегодняшняя дата по местному времени: `2026-12-15`.
fn today() -> String {
    // SAFETY: `GetLocalTime` не принимает указателей и всегда успешна.
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

fn save() {
    let Some(file) = FILE.get() else { return };
    let json = {
        let days = DAYS.lock().unwrap_or_else(PoisonError::into_inner);
        serde_json::to_string(&*days)
    };
    if let Ok(json) = json {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, json);
    }
}

/// Загружает историю и запускает счётчик.
pub fn spawn(dir: Option<PathBuf>) {
    if let Some(dir) = dir {
        let file = dir.join("screentime.json");
        if let Some(map) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<BTreeMap<String, u64>>(&t).ok()) {
            *DAYS.lock().unwrap_or_else(PoisonError::into_inner) = map;
        }
        let _ = FILE.set(file);
    }
    crate::guard::supervise("screentime", || {
        let mut ticks = 0u32;
        loop {
            thread::sleep(Duration::from_secs(STEP));
            if crate::widgets::idle_seconds() < ACTIVE_WITHIN {
                let mut days = DAYS.lock().unwrap_or_else(PoisonError::into_inner);
                *days.entry(today()).or_insert(0) += STEP;
                while days.len() > KEEP_DAYS {
                    let Some(oldest) = days.keys().next().cloned() else { break };
                    days.remove(&oldest);
                }
            }
            ticks += 1;
            if ticks % 12 == 0 {
                save(); // раз в минуту
            }
        }
    });
}

#[derive(Serialize)]
pub struct DayTime {
    date: String,
    secs: u64,
}

#[derive(Serialize)]
pub struct ScreenTime {
    /// Активное время сегодня, секунды.
    today: u64,
    /// Сколько Windows работает с последней загрузки, секунды.
    uptime: u64,
    /// История по дням (формат даты `2026-12-15`).
    days: Vec<DayTime>,
}

#[tauri::command]
pub fn screentime_get() -> ScreenTime {
    let days = DAYS.lock().unwrap_or_else(PoisonError::into_inner);
    ScreenTime {
        today: days.get(&today()).copied().unwrap_or(0),
        // SAFETY: `GetTickCount64` не принимает аргументов.
        uptime: unsafe { GetTickCount64() } / 1000,
        days: days.iter().map(|(date, secs)| DayTime { date: date.clone(), secs: *secs }).collect(),
    }
}
