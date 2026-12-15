//! Проверка обновлений: сравнивает версию приложения с последним релизом на GitHub.
//! Если в релизе есть установщик (`*-setup.exe`), приложение скачивает его и ставит поверх себя (`update_install`).

use std::{
    fs,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

/// Скачивать установщик разрешено только из релизов этого репозитория.
const DOWNLOAD_PREFIX: &str = "https://github.com/akomxrai/winland/releases/download/";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

const REPO_URL: &str = "https://github.com/akomxrai/winland";
const OWNER_URL: &str = "https://github.com/akomxrai";
const API_URL: &str = "https://api.github.com/repos/akomxrai/winland/releases/latest";

#[derive(Serialize)]
pub struct UpdateInfo {
    current: String,
    latest: Option<String>,
    newer: bool,
    url: String,
    notes: String,
    /// В релизе есть установщик, который можно поставить прямо из приложения.
    can_install: bool,
}

/// Установщик из релиза: (имя файла, ссылка, размер в байтах).
fn find_asset(release: &Value) -> Option<(String, String, u64)> {
    release.get("assets")?.as_array()?.iter().find_map(|a| {
        let name = a.get("name")?.as_str()?;
        let url = a.get("browser_download_url")?.as_str()?;
        let safe = name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        if safe && name.ends_with("-setup.exe") && url.starts_with(DOWNLOAD_PREFIX) {
            Some((name.to_string(), url.to_string(), a.get("size").and_then(|s| s.as_u64()).unwrap_or(0)))
        } else {
            None
        }
    })
}

fn parts(version: &str) -> Vec<u64> {
    version.trim_start_matches(['v', 'V']).split(['.', '-', '+']).map_while(|p| p.parse().ok()).collect()
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let body = crate::dashboard::curl(API_URL)?;
        let v: Value = serde_json::from_str(&body).map_err(|_| "GitHub вернул непонятный ответ".to_string())?;
        let Some(tag) = v.get("tag_name").and_then(|x| x.as_str()) else {
            return Ok(UpdateInfo { current, latest: None, newer: false, url: REPO_URL.into(), notes: "Релизов на GitHub пока нет".into(), can_install: false });
        };
        let notes: String = v.get("body").and_then(|x| x.as_str()).unwrap_or("").chars().take(400).collect();
        let url = v.get("html_url").and_then(|x| x.as_str()).filter(|u| u.starts_with(REPO_URL)).unwrap_or(REPO_URL).to_string();
        let newer = parts(tag) > parts(&current);
        Ok(UpdateInfo { current, latest: Some(tag.to_string()), newer, url, notes, can_install: find_asset(&v).is_some() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Скачивает установщик последнего релиза, закрывает Winland и запускает установку (тихо, без вопросов).
/// После установки приложение запускается снова. Ход скачивания приходит событием `update-progress` (0–100).
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let release = get_json(API_URL)?;
        let tag = release.get("tag_name").and_then(|t| t.as_str()).ok_or("релиз не найден")?;
        if parts(tag) <= parts(&handle.package_info().version.to_string()) {
            return Err("Установлена последняя версия".into());
        }
        let (name, url, size) = find_asset(&release).ok_or("в релизе нет установщика (*-setup.exe)")?;

        let dir = std::env::temp_dir().join("winland-update");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(&name);

        let mut child = Command::new("curl.exe")
            .args(["-sSL", "--fail", "--max-time", "1200", "-A", "Winland-updater", "-o"])
            .arg(&file)
            .arg(&url)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("не удалось запустить curl.exe: {e}"))?;
        let status = loop {
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break s;
            }
            let got = fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            let pct = if size > 0 { (got * 100 / size).min(99) } else { 0 };
            let _ = handle.emit("update-progress", pct);
            thread::sleep(Duration::from_millis(300));
        };
        let got = fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        if !status.success() || got < 1_000_000 || (size > 0 && got != size) {
            let _ = fs::remove_dir_all(&dir);
            return Err("не удалось скачать обновление целиком, попробуйте позже".into());
        }
        let _ = handle.emit("update-progress", 100u64);

        // Установщик ждёт, пока Winland закроется (ping — пауза ~3 с), ставится тихо и запускает приложение заново.
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let installed = std::env::var_os("LOCALAPPDATA").map(|l| std::path::PathBuf::from(l).join("Winland").join("winland.exe"));
        let installed = installed.map(|p| p.display().to_string()).unwrap_or_default();
        let cmd = format!(
            "/C \"ping -n 4 127.0.0.1 >nul & \"{setup}\" /S /UPDATE & if exist \"{installed}\" (start \"\" \"{installed}\") else (start \"\" \"{exe}\")\"",
            setup = file.display(),
            exe = exe.display(),
        );
        Command::new("cmd.exe")
            .raw_arg(cmd)
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("не удалось запустить установщик: {e}"))?;
        thread::sleep(Duration::from_millis(800));
        handle.exit(0);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn get_json(url: &str) -> Result<Value, String> {
    let body = crate::dashboard::curl(url)?;
    serde_json::from_str(&body).map_err(|_| "GitHub вернул непонятный ответ".to_string())
}

fn pick(v: &Value, key: &str) -> Value {
    v.get(key).cloned().unwrap_or(Value::Null)
}

/// Публичные данные профиля автора и репозитория Winland для страницы «Профиль».
#[tauri::command]
pub async fn github_profile() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let user = get_json("https://api.github.com/users/akomxrai")?;
        if user.get("login").is_none() {
            let msg = user.get("message").and_then(|m| m.as_str()).unwrap_or("профиль не найден");
            return Err(format!("GitHub: {msg}"));
        }
        let repo = get_json("https://api.github.com/repos/akomxrai/winland").unwrap_or(Value::Null);
        let list = get_json("https://api.github.com/users/akomxrai/repos?sort=pushed&per_page=12").unwrap_or(Value::Null);
        // Последние коммиты Winland: что поменялось в проекте.
        let commits: Vec<Value> = get_json("https://api.github.com/repos/akomxrai/winland/commits?per_page=6")
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|c| {
                let msg = c.pointer("/commit/message").and_then(|m| m.as_str()).unwrap_or("").lines().next().unwrap_or("");
                serde_json::json!({
                    "message": msg,
                    "date": c.pointer("/commit/author/date").cloned().unwrap_or(Value::Null),
                    "sha": c.get("sha").and_then(|s| s.as_str()).map(|s| s.chars().take(7).collect::<String>()),
                })
            })
            .collect();
        let repos: Vec<Value> = list
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|r| r.get("fork").and_then(|f| f.as_bool()) != Some(true))
                    .take(5)
                    .map(|r| {
                        serde_json::json!({
                            "name": pick(r, "name"),
                            "description": pick(r, "description"),
                            "language": pick(r, "language"),
                            "stars": pick(r, "stargazers_count"),
                            "pushed_at": pick(r, "pushed_at"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let avatar = user
            .get("avatar_url")
            .and_then(|a| a.as_str())
            .filter(|a| a.starts_with("https://avatars.githubusercontent.com/"))
            .map(|a| Value::String(a.to_string()))
            .unwrap_or(Value::Null);
        Ok(serde_json::json!({
            "login": pick(&user, "login"),
            "name": pick(&user, "name"),
            "bio": pick(&user, "bio"),
            "avatar": avatar,
            "location": pick(&user, "location"),
            "company": pick(&user, "company"),
            "blog": pick(&user, "blog"),
            "public_repos": pick(&user, "public_repos"),
            "followers": pick(&user, "followers"),
            "following": pick(&user, "following"),
            "created_at": pick(&user, "created_at"),
            "repo": {
                "stars": pick(&repo, "stargazers_count"),
                "forks": pick(&repo, "forks_count"),
                "issues": pick(&repo, "open_issues_count"),
                "pushed_at": pick(&repo, "pushed_at"),
                "license": repo.get("license").and_then(|l| l.get("spdx_id")).cloned().unwrap_or(Value::Null),
            },
            "repos": repos,
            "commits": commits,
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Открывает в браузере только страницы репозитория Winland.
#[tauri::command]
pub fn open_repo_url(url: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if url != OWNER_URL && !url.starts_with("https://github.com/akomxrai/") {
        return Err("можно открывать только страницы автора Winland на GitHub".into());
    }
    std::process::Command::new("explorer.exe").arg(&url).creation_flags(CREATE_NO_WINDOW).spawn().map_err(|e| e.to_string())?;
    Ok(())
}
