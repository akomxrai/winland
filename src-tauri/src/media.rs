//! Музыка: текущий трек из Windows (System Media Transport Controls) — SoundCloud в браузере или приложении,
//! а также любой другой плеер. Бар получает события `media` / `media-thumb`, всплывающий плеер — управление и настройки.

use std::{
    fs,
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WindowEvent};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::DataReader,
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
};

const LABEL: &str = "music";
const REOPEN_GUARD: Duration = Duration::from_millis(300);
/// Разница между эпохой Windows (1601) и Unix (1970) в 100-нс тиках.
const EPOCH_DIFF_TICKS: i64 = 116_444_736_000_000_000;

#[derive(Serialize, Clone, Default, PartialEq)]
pub struct MediaInfo {
    pub active: bool,
    pub app: String,
    pub soundcloud: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    /// Идентификатор трека: меняется при смене песни.
    pub key: String,
}

#[derive(Serialize, Clone, Default)]
pub struct Snapshot {
    pub info: MediaInfo,
    pub thumb: Option<String>,
}

pub struct MusicState {
    prefs: Mutex<Value>,
    file: Option<PathBuf>,
    last: Mutex<Snapshot>,
    only_soundcloud: AtomicBool,
    hidden_by_blur: Mutex<Option<Instant>>,
}

fn default_prefs() -> Value {
    // style: karaoke | list | single | subs; size — множитель размера текста.
    json!({ "style": "karaoke", "size": 1.0, "bar_line": false, "only_soundcloud": false, "fx": "sweep" })
}

impl MusicState {
    pub fn load(dir: Option<PathBuf>) -> Self {
        let file = dir.map(|d| d.join("music.json"));
        let mut prefs = default_prefs();
        if let Some(saved) = file.as_ref().and_then(|f| fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            if let (Some(base), Some(over)) = (prefs.as_object_mut(), saved.as_object()) {
                for (k, v) in over {
                    base.insert(k.clone(), v.clone());
                }
            }
        }
        let only = prefs.get("only_soundcloud").and_then(Value::as_bool).unwrap_or(false);
        MusicState {
            prefs: Mutex::new(prefs),
            file,
            last: Mutex::new(Snapshot::default()),
            only_soundcloud: AtomicBool::new(only),
            hidden_by_blur: Mutex::new(None),
        }
    }
}

// ---------- чтение сессий SMTC ----------

enum Cmd {
    PlayPause,
    Next,
    Prev,
    Seek(i64),
}
static TX: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).map(|st| st == Status::Playing).unwrap_or(false)
}

fn app_id(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}

/// Браузеры: музыка SoundCloud в них идёт под идентификатором самого браузера.
fn is_browser(id: &str) -> bool {
    ["chrome", "msedge", "firefox", "opera", "brave", "yandex", "vivaldi"].iter().any(|b| id.contains(b))
}

/// Мессенджеры: их голосовые и видео не должны вытеснять музыку, пока они не играют.
fn is_chatty(id: &str) -> bool {
    ["telegram", "whatsapp", "discord", "viber", "signal"].iter().any(|b| id.contains(b))
}

/// Выбор сессии: играющая важнее всего; без игры — SoundCloud, затем браузер; мессенджеры только если играют.
fn pick(manager: &SessionManager, only_sc: bool) -> Option<Session> {
    let mut best: Option<(i32, Session)> = None;
    if let Ok(sessions) = manager.GetSessions() {
        for i in 0..sessions.Size().unwrap_or(0) {
            let Ok(s) = sessions.GetAt(i) else { continue };
            let id = app_id(&s).to_lowercase();
            let sc = id.contains("soundcloud");
            if only_sc && !sc {
                continue;
            }
            let playing = is_playing(&s);
            if is_chatty(&id) && !playing {
                continue;
            }
            let score = (playing as i32) * 10 + (sc as i32) * 3 + (is_browser(&id) as i32) * 2;
            if best.as_ref().is_none_or(|(b, _)| score > *b) {
                best = Some((score, s));
            }
        }
    }
    best.map(|(_, s)| s)
}

/// Диагностика: все сессии, которые видит Windows.
fn dump_sessions(manager: &SessionManager) -> String {
    let mut out = Vec::new();
    if let Ok(sessions) = manager.GetSessions() {
        for i in 0..sessions.Size().unwrap_or(0) {
            let Ok(s) = sessions.GetAt(i) else { continue };
            let (title, artist) = s
                .TryGetMediaPropertiesAsync()
                .and_then(|a| a.join())
                .map(|p| (p.Title().map(|h| h.to_string()).unwrap_or_default(), p.Artist().map(|h| h.to_string()).unwrap_or_default()))
                .unwrap_or_default();
            out.push(format!("[{} | {} — {} | играет: {}]", app_id(&s), artist, title, is_playing(&s)));
        }
    }
    if out.is_empty() { "нет ни одной сессии".to_string() } else { out.join(" ") }
}

fn read(s: &Session) -> windows::core::Result<MediaInfo> {
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let title = props.Title()?.to_string();
    let artist = props.Artist()?.to_string();
    let album = props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
    let app = app_id(s);
    let playing = is_playing(s);

    let (mut position, mut duration) = (0i64, 0i64);
    if let Ok(tl) = s.GetTimelineProperties() {
        let start = tl.StartTime().map(|t| t.Duration / 10_000).unwrap_or(0);
        let end = tl.EndTime().map(|t| t.Duration / 10_000).unwrap_or(0);
        position = tl.Position().map(|t| t.Duration / 10_000).unwrap_or(0);
        if playing {
            // Позиция обновляется редко — добавляем время с последнего обновления.
            let updated = tl.LastUpdatedTime().map(|t| t.UniversalTime).unwrap_or(0);
            let now = (SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0)) as i64 + EPOCH_DIFF_TICKS;
            if updated > 0 && now > updated {
                position += ((now - updated) / 10_000).clamp(0, 6 * 3_600_000);
            }
        }
        duration = (end - start).max(0);
        position = (position - start).max(0);
        if duration > 0 {
            position = position.min(duration);
        }
    }

    Ok(MediaInfo {
        active: true,
        soundcloud: app.to_lowercase().contains("soundcloud"),
        key: format!("{app}|{title}|{artist}"),
        app,
        title,
        artist,
        album,
        playing,
        position_ms: position,
        duration_ms: duration,
    })
}

/// Обложка трека (data-URL). Читаем только при смене трека.
fn read_thumb(s: &Session) -> Option<String> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let reference = props.Thumbnail().ok()?;
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8_000_000 {
        return None;
    }
    let mime = stream.ContentType().map(|h| h.to_string()).unwrap_or_default();
    let mime = if mime.starts_with("image/") { mime } else { "image/jpeg".to_string() };
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(buf)))
}

fn run_cmd(manager: &SessionManager, only_sc: bool, cmd: Cmd) {
    let Some(s) = pick(manager, only_sc) else { return };
    let _ = match cmd {
        Cmd::PlayPause => s.TryTogglePlayPauseAsync().and_then(|a| a.join()),
        Cmd::Next => s.TrySkipNextAsync().and_then(|a| a.join()),
        Cmd::Prev => s.TrySkipPreviousAsync().and_then(|a| a.join()),
        Cmd::Seek(ms) => s.TryChangePlaybackPositionAsync(ms * 10_000).and_then(|a| a.join()),
    };
}

/// Опрос раз в секунду; команды плееру выполняются сразу.
pub fn spawn(app: AppHandle) {
    let (tx, rx) = mpsc::channel::<Cmd>();
    let _ = TX.set(Mutex::new(tx));
    crate::guard::supervise("media", move || {
        // `IAsyncOperation::get()` допустим только в многопоточной квартире.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut manager: Option<SessionManager> = None;
        let mut last_key = String::new();
        let mut last_playing = false;
        let mut tick = 0u32;
        loop {
            let cmd = match rx.recv_timeout(Duration::from_millis(1000)) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => break,
            };
            if manager.is_none() {
                match SessionManager::RequestAsync().and_then(|a| a.join()) {
                    Ok(m) => manager = Some(m),
                    Err(e) => eprintln!("[media] не удалось получить менеджер сессий: {e}"),
                }
            }
            let Some(m) = manager.as_ref() else { continue };
            tick += 1;
            if tick % 10 == 1 {
                eprintln!("[media] сессии Windows: {}", dump_sessions(m));
            }
            let state = app.state::<MusicState>();
            let only_sc = state.only_soundcloud.load(Ordering::Relaxed);
            if let Some(c) = cmd {
                run_cmd(m, only_sc, c);
            }

            let session = pick(m, only_sc);
            let info = match session.as_ref().map(read) {
                Some(Ok(i)) => i,
                Some(Err(e)) => {
                    if tick % 10 == 1 {
                        eprintln!("[media] не удалось прочитать трек: {e}");
                    }
                    MediaInfo::default()
                }
                None => MediaInfo::default(),
            };
            let changed = info.key != last_key;
            if changed || info.playing != last_playing {
                eprintln!(
                    "[media] отдаю UI: active={} играет={} «{} — {}» ({})",
                    info.active, info.playing, info.artist, info.title, info.app
                );
                last_playing = info.playing;
            }
            // Сначала сообщаем о треке — обложка читается дольше и не должна задерживать виджет.
            state.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner).info = info.clone();
            let _ = app.emit("media", &info);
            if changed {
                last_key = info.key.clone();
                let thumb = session.as_ref().filter(|_| info.active).and_then(read_thumb);
                state.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner).thumb = thumb.clone();
                let _ = app.emit("media-thumb", thumb);
            }
        }
    });
}

// ---------- команды ----------

#[tauri::command]
pub fn media_snapshot(state: tauri::State<MusicState>) -> Snapshot {
    state.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

#[tauri::command]
pub fn media_control(action: String, ms: Option<i64>) -> Result<(), String> {
    let cmd = match action.as_str() {
        "play_pause" => Cmd::PlayPause,
        "next" => Cmd::Next,
        "prev" => Cmd::Prev,
        "seek" => Cmd::Seek(ms.unwrap_or(0).max(0)),
        other => return Err(format!("неизвестное действие плеера: {other}")),
    };
    let tx = TX.get().ok_or("музыкальный модуль ещё не запущен")?;
    tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(cmd).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn media_prefs_get(state: tauri::State<MusicState>) -> Value {
    state.prefs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Принимает частичный объект настроек, дописывает его в сохранённые, пишет на диск и рассылает `media-prefs`.
#[tauri::command]
pub fn media_prefs_set(app: AppHandle, state: tauri::State<MusicState>, patch: Value) -> Value {
    let snapshot = {
        let mut prefs = state.prefs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let (Some(base), Some(p)) = (prefs.as_object_mut(), patch.as_object()) {
            for (k, v) in p {
                if matches!(k.as_str(), "style" | "size" | "bar_line" | "only_soundcloud" | "fx") {
                    base.insert(k.clone(), v.clone());
                }
            }
        }
        prefs.clone()
    };
    state
        .only_soundcloud
        .store(snapshot.get("only_soundcloud").and_then(Value::as_bool).unwrap_or(false), Ordering::Relaxed);
    if let Some(file) = &state.file {
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(&snapshot) {
            let _ = fs::write(file, json);
        }
    }
    let _ = app.emit("media-prefs", &snapshot);
    snapshot
}

// ---------- всплывающий плеер ----------

pub fn init(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let handle = app.clone();
    let w = win.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            if w.is_visible().unwrap_or(false) {
                let _ = w.hide();
                *handle.state::<MusicState>().hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
        }
    });
}

/// `left_x` — левый край виджета в баре, физические px.
#[tauri::command]
pub async fn toggle_music(app: AppHandle, left_x: i32) -> Result<(), String> {
    let win = crate::popup::ensure(&app, LABEL)?;
    if win.is_visible().map_err(|e| e.to_string())? {
        return win.hide().map_err(|e| e.to_string());
    }
    let just_hidden = app
        .state::<MusicState>()
        .hidden_by_blur
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if just_hidden {
        return Ok(());
    }

    let monitor = app.primary_monitor().map_err(|e| e.to_string())?.ok_or("основной монитор не найден")?;
    let scale = monitor.scale_factor();
    let size = win.outer_size().map_err(|e| e.to_string())?;
    let left = monitor.position().x;
    let right = left + monitor.size().width as i32;
    let x = (left_x - (8.0 * scale).round() as i32).clamp(left, (right - size.width as i32).max(left));
    let bar_bottom = match app.get_webview_window("bar") {
        Some(bar) => {
            let p = bar.outer_position().map_err(|e| e.to_string())?;
            let s = bar.outer_size().map_err(|e| e.to_string())?;
            p.y + s.height as i32
        }
        None => monitor.position().y + (crate::BAR_HEIGHT * scale).round() as i32,
    };
    let y = bar_bottom - (8.0 * scale).round() as i32;

    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    win.show().map_err(|e| e.to_string())?;
    win.set_always_on_top(true).map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn hide_music(app: AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}
