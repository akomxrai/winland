//! Погода: выбранный город (+ недавние) хранится в `weather.json`, всплывающее окно открывается кликом по виджету в баре.
//! Сами данные запрашивает страница (Open-Meteo, без ключа) — Rust отвечает только за город и окно.

use std::{
    fs,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent};

const LABEL: &str = "weather";
const REOPEN_GUARD: Duration = Duration::from_millis(300);
const MAX_RECENT: usize = 6;

#[derive(Serialize, Deserialize, Clone)]
pub struct City {
    pub name: String,
    #[serde(default)]
    pub admin: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Persist {
    pub city: City,
    #[serde(default)]
    pub recent: Vec<City>,
}

impl Persist {
    fn default_city() -> Self {
        Persist {
            // Город по умолчанию не выбран: пользователь находит свой в окне погоды.
            city: City { name: String::new(), admin: None, country: None, lat: 0.0, lon: 0.0 },
            recent: Vec::new(),
        }
    }
}

pub struct WeatherState {
    data: Mutex<Persist>,
    file: Option<PathBuf>,
    hidden_by_blur: Mutex<Option<Instant>>,
    anchor_x: Mutex<i32>,
}

impl WeatherState {
    pub fn load(dir: Option<PathBuf>) -> Self {
        let file = dir.map(|d| d.join("weather.json"));
        let data = file
            .as_ref()
            .and_then(|f| fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str::<Persist>(&s).ok())
            .unwrap_or_else(Persist::default_city);
        WeatherState { data: Mutex::new(data), file, hidden_by_blur: Mutex::new(None), anchor_x: Mutex::new(0) }
    }

    fn save(&self, data: &Persist) {
        let Some(file) = &self.file else { return };
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(data) {
            if let Err(e) = fs::write(file, json) {
                eprintln!("[weather] не удалось сохранить город: {e}");
            }
        }
    }
}

pub fn init(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let handle = app.clone();
    let w = win.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            if w.is_visible().unwrap_or(false) {
                let _ = w.hide();
                *handle.state::<WeatherState>().hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
        }
    });
}

#[tauri::command]
pub fn weather_state(state: State<WeatherState>) -> Persist {
    state.data.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

#[tauri::command]
pub fn weather_select(app: AppHandle, state: State<WeatherState>, city: City) -> Persist {
    let snapshot = {
        let mut data = state.data.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let same = |a: &City, b: &City| a.name == b.name && (a.lat - b.lat).abs() < 0.05 && (a.lon - b.lon).abs() < 0.05;
        data.recent.retain(|c| !same(c, &city));
        data.recent.insert(0, city.clone());
        data.recent.truncate(MAX_RECENT);
        data.city = city;
        data.clone()
    };
    state.save(&snapshot);
    let _ = app.emit("weather-city", &snapshot);
    snapshot
}

#[tauri::command]
pub async fn toggle_weather(app: AppHandle, anchor_x: i32) -> Result<(), String> {
    let win = crate::popup::ensure(&app, LABEL)?;
    if win.is_visible().map_err(|e| e.to_string())? {
        return win.hide().map_err(|e| e.to_string());
    }
    let state = app.state::<WeatherState>();
    let just_hidden = state.hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if just_hidden {
        return Ok(());
    }
    *state.anchor_x.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = anchor_x;

    let monitor = app.primary_monitor().map_err(|e| e.to_string())?.ok_or("основной монитор не найден")?;
    let scale = monitor.scale_factor();
    let size = win.outer_size().map_err(|e| e.to_string())?;
    let left = monitor.position().x;
    let right = left + monitor.size().width as i32;
    let x = (anchor_x - size.width as i32 / 2).clamp(left, (right - size.width as i32).max(left));
    let bar_bottom = match app.get_webview_window("bar") {
        Some(bar) => {
            let p = bar.outer_position().map_err(|e| e.to_string())?;
            let s = bar.outer_size().map_err(|e| e.to_string())?;
            p.y + s.height as i32
        }
        None => monitor.position().y + (crate::BAR_HEIGHT * scale).round() as i32,
    };
    // У окна свой внешний отступ 8px — вычитаем.
    let y = bar_bottom - (8.0 * scale).round() as i32;

    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    win.show().map_err(|e| e.to_string())?;
    win.set_always_on_top(true).map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn hide_weather(app: AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}
