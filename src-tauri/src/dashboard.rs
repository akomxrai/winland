//! Обои-дашборд: прозрачное окно со статистикой (время за ПК, погода, GitHub, osu!) у правого края
//! рабочего стола. Окно лежит под всеми программами и не перехватывает мышь, так что рабочий стол
//! (иконки, живые обои) остаётся рабочим. Страница окна — `dashboard.html`.

use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock, PoisonError,
    },
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindowBuilder};

const LABEL: &str = "dashboard";
/// Идёт расстановка карточек: окно ловит мышь и лежит поверх остальных.
static EDITING: AtomicBool = AtomicBool::new(false);
const MARGIN_TOP: f64 = crate::BAR_HEIGHT;
const MARGIN_BOTTOM: f64 = crate::DOCK_HEIGHT + 8.0;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

// ---------- настройки ----------

#[derive(Clone, Serialize, Deserialize)]
pub struct DashSettings {
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Ник на GitHub (пусто — карточка просит указать).
    #[serde(default)]
    pub github: String,
    /// Ник в osu!.
    #[serde(default)]
    pub osu: String,
    /// Какие карточки показывать (`time`, `weather`, `github`, `osu`); нет записи — показывать.
    #[serde(default)]
    pub cards: BTreeMap<String, bool>,
    /// Ключ OAuth-приложения osu! (по желанию): с ним ранг берётся из официального API.
    #[serde(default)]
    pub osu_client_id: String,
    #[serde(default)]
    pub osu_client_secret: String,
}

fn yes() -> bool {
    true
}

impl Default for DashSettings {
    fn default() -> Self {
        Self { enabled: true, github: String::new(), osu: String::new(), cards: BTreeMap::new(), osu_client_id: String::new(), osu_client_secret: String::new() }
    }
}

static CFG: Mutex<Option<DashSettings>> = Mutex::new(None);
static FILE: OnceLock<PathBuf> = OnceLock::new();

fn cfg() -> DashSettings {
    CFG.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default()
}

/// Читает `dashboard.json`. Вызывать в начале `setup`.
pub fn load(dir: Option<PathBuf>) {
    let Some(dir) = dir else { return };
    let file = dir.join("dashboard.json");
    if let Some(s) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<DashSettings>(&t).ok()) {
        *CFG.lock().unwrap_or_else(PoisonError::into_inner) = Some(s);
    }
    let _ = FILE.set(file);
}

fn save(settings: &DashSettings) {
    let Some(file) = FILE.get() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        if let Err(e) = std::fs::write(file, json) {
            eprintln!("[dashboard] не удалось сохранить настройки: {e}");
        }
    }
}

/// Оставляет только буквы, цифры и разрешённые символы: ник попадает в адрес запроса.
fn clean(value: &str, max: usize, extra: &str) -> String {
    let kept: String = value.trim().chars().filter(|c| c.is_ascii_alphanumeric() || extra.contains(*c)).take(max).collect();
    kept.trim().to_string()
}

#[tauri::command]
pub fn dashboard_get() -> DashSettings {
    cfg()
}

/// Меняет переданные поля; страница дашборда узнаёт о смене по событию `dashboard-settings`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn dashboard_set(
    app: AppHandle,
    enabled: Option<bool>,
    github: Option<String>,
    osu: Option<String>,
    card: Option<String>,
    on: Option<bool>,
    osu_client_id: Option<String>,
    osu_client_secret: Option<String>,
) -> DashSettings {
    let snapshot = {
        let mut guard = CFG.lock().unwrap_or_else(PoisonError::into_inner);
        let mut s = guard.clone().unwrap_or_default();
        if let Some(v) = enabled {
            s.enabled = v;
        }
        if let Some(v) = github {
            s.github = clean(&v, 39, "-");
        }
        if let Some(v) = osu {
            s.osu = clean(&v, 15, " _-[]");
        }
        if let (Some(card), Some(on)) = (card, on) {
            if ["time", "weather", "github", "osu"].contains(&card.as_str()) {
                s.cards.insert(card, on);
            }
        }
        if let Some(v) = osu_client_id {
            s.osu_client_id = clean(&v, 12, "");
        }
        if let Some(v) = osu_client_secret {
            s.osu_client_secret = clean(&v, 64, "_-");
        }
        *guard = Some(s.clone());
        s
    };
    save(&snapshot);
    let _ = app.emit("dashboard-settings", &snapshot);
    snapshot
}

/// Включает и выключает режим расстановки: окно ловит мышь, карточки можно двигать.
#[tauri::command]
pub fn dashboard_edit(app: AppHandle, on: bool) {
    EDITING.store(on, Ordering::Relaxed);
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.set_ignore_cursor_events(!on);
        let _ = win.set_always_on_top(on);
        let _ = win.set_always_on_bottom(!on);
    }
    let _ = app.emit("dashboard-edit", on);
}

// ---------- окно ----------

/// Фоновый сторож: создаёт окно, когда дашборд включён, убирает, когда выключен,
/// и возвращает его на рабочий стол, если «Свернуть все окна» (Win+D) его свернуло.
pub fn spawn(app: AppHandle) {
    crate::guard::supervise("dashboard", move || {
        thread::sleep(Duration::from_secs(3)); // даём основным окнам подняться
        loop {
            manage(&app);
            thread::sleep(Duration::from_secs(2));
        }
    });
}

fn manage(app: &AppHandle) {
    let wanted = cfg().enabled;
    match (wanted, app.get_webview_window(LABEL)) {
        (true, None) => {
            if let Err(e) = create(app) {
                eprintln!("[dashboard] {e}");
            }
        }
        (false, Some(win)) => {
            let _ = win.destroy();
        }
        (true, Some(win)) => {
            if EDITING.load(Ordering::Relaxed) {
                return;
            }
            if win.is_minimized().unwrap_or(false) {
                let _ = win.unminimize();
                let _ = win.set_always_on_bottom(true);
            }
        }
        (false, None) => {}
    }
}

fn create(app: &AppHandle) -> Result<(), String> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == LABEL)
        .cloned()
        .ok_or_else(|| format!("окно {LABEL} не найдено в tauri.conf.json"))?;
    let win = WebviewWindowBuilder::from_config(app, &config)
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?;
    place(app, &win);
    EDITING.store(false, Ordering::Relaxed);
    let _ = win.set_ignore_cursor_events(true); // клики проходят на рабочий стол
    let _ = win.set_always_on_bottom(true);
    win.show().map_err(|e| e.to_string())
}

/// Вся область главного монитора между баром и доком: карточки двигаются внутри неё.
fn place(app: &AppHandle, win: &tauri::WebviewWindow) {
    let Ok(Some(monitor)) = app.primary_monitor() else { return };
    let scale = monitor.scale_factor();
    let (pos, size) = (*monitor.position(), *monitor.size());
    let w = size.width;
    let h = (size.height as f64 - (MARGIN_TOP + MARGIN_BOTTOM) * scale).max(300.0).round() as u32;
    let x = pos.x;
    let y = pos.y + (MARGIN_TOP * scale).round() as i32;
    let _ = win.set_size(PhysicalSize::new(w, h));
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

// ---------- osu! ----------

#[derive(Serialize, Default)]
pub struct OsuProfile {
    username: String,
    global_rank: Option<u64>,
    country_rank: Option<u64>,
    pp: Option<f64>,
    accuracy: Option<f64>,
}

/// Публичная страница профиля osu! (без ключей API). Читаем её через `curl.exe`, он есть в Windows 10/11.
#[tauri::command]
pub async fn osu_profile(username: String) -> Result<OsuProfile, String> {
    let name = clean(&username, 15, " _-[]");
    if name.is_empty() {
        return Err("не указан ник osu!".into());
    }
    let s = cfg();
    tauri::async_runtime::spawn_blocking(move || {
        if !s.osu_client_id.is_empty() && !s.osu_client_secret.is_empty() {
            // Официальный API: надёжнее страницы профиля.
            fetch_osu_api(&name, &s.osu_client_id, &s.osu_client_secret)
        } else {
            fetch_osu(&name).map_err(|e| {
                format!("{e}. Надёжнее ключ API: osu! → Настройки → OAuth → «Новое приложение», вставьте Client ID и Secret в шестерёнке")
            })
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn fetch_osu_api(name: &str, id: &str, secret: &str) -> Result<OsuProfile, String> {
    let body = format!("client_id={id}&client_secret={secret}&grant_type=client_credentials&scope=public");
    let token_json = curl_post("https://osu.ppy.sh/oauth/token", &body)?;
    let token: serde_json::Value = serde_json::from_str(&token_json).map_err(|_| "osu!: непонятный ответ на ключ API".to_string())?;
    let access = token
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "osu!: ключ API не подошёл, проверьте Client ID и Secret".to_string())?;
    let json = curl_auth(&format!("https://osu.ppy.sh/api/v2/users/{}/osu?key=username", percent(name)), access)?;
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|_| "osu!: ответ API не разобран".to_string())?;
    let stats = v.get("statistics").ok_or_else(|| "osu!: игрок не найден".to_string())?;
    Ok(OsuProfile {
        username: v.get("username").and_then(|x| x.as_str()).unwrap_or(name).to_string(),
        global_rank: stats.get("global_rank").and_then(|x| x.as_u64()),
        country_rank: stats.get("country_rank").and_then(|x| x.as_u64()),
        pp: stats.get("pp").and_then(|x| x.as_f64()),
        accuracy: stats.get("hit_accuracy").and_then(|x| x.as_f64()),
    })
}

fn fetch_osu(name: &str) -> Result<OsuProfile, String> {
    let html = curl(&format!("https://osu.ppy.sh/users/{}/osu", percent(name)))?;
    let mut profile = OsuProfile { username: name.to_string(), ..Default::default() };

    // 1) JSON, встроенный в страницу профиля (есть не всегда).
    if let Some(json) = initial_data(&html) {
        if let Some(stats) = json.pointer("/user/statistics").or_else(|| json.pointer("/statistics")) {
            profile.global_rank = stats.get("global_rank").and_then(|v| v.as_u64());
            profile.country_rank = stats.get("country_rank").and_then(|v| v.as_u64());
            profile.pp = stats.get("pp").and_then(|v| v.as_f64());
            profile.accuracy = stats.get("hit_accuracy").and_then(|v| v.as_f64());
        }
    }
    // 2) Запасной вариант: описание страницы вида «Rank (osu): Global #123 | Country #45».
    if profile.global_rank.is_none() {
        profile.global_rank = number_after(&html, "Global #")
            .or_else(|| number_after(&html, "&quot;global_rank&quot;:"))
            .or_else(|| number_after(&html, "\"global_rank\":"));
    }
    if profile.country_rank.is_none() {
        profile.country_rank = number_after(&html, "Country #")
            .or_else(|| number_after(&html, "&quot;country_rank&quot;:"))
            .or_else(|| number_after(&html, "\"country_rank\":"));
    }
    if profile.global_rank.is_none() && profile.country_rank.is_none() && profile.pp.is_none() {
        return Err("osu! не отдал ранг со страницы профиля (защита сайта или у игрока нет ранга)".into());
    }
    Ok(profile)
}

fn initial_data(html: &str) -> Option<serde_json::Value> {
    const MARK: &str = "data-initial-data=\"";
    let start = html.find(MARK)? + MARK.len();
    let end = start + html[start..].find('"')?;
    let text = html[start..end]
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    serde_json::from_str(&text).ok()
}

fn number_after(html: &str, marker: &str) -> Option<u64> {
    let start = html.find(marker)? + marker.len();
    let digits: String = html[start..].chars().take_while(|c| c.is_ascii_digit() || *c == ',' || *c == ' ').collect();
    digits.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

fn percent(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn run_curl(args: &[&str], stdin: Option<&str>) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = std::process::Command::new("curl.exe")
        .args(args)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("не удалось запустить curl.exe: {e}"))?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// POST с телом через stdin (секрет не попадает в список процессов).
fn curl_post(url: &str, body: &str) -> Result<String, String> {
    run_curl(&["-sS", "--max-time", "20", "-X", "POST", "-H", "Accept: application/json", "-H", "Content-Type: application/x-www-form-urlencoded", "--data", "@-", url], Some(body))
}

fn curl_auth(url: &str, token: &str) -> Result<String, String> {
    let header = format!("Authorization: Bearer {token}");
    run_curl(&["-sS", "--max-time", "20", "-H", "Accept: application/json", "-H", &header, url], None)
}

pub(crate) fn curl(url: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("curl.exe")
        .args(["-sSL", "--max-time", "20", "-A", USER_AGENT, url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("не удалось запустить curl.exe: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
