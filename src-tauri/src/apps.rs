//! Индекс приложений из меню «Пуск» (`.lnk`, `.exe`, `.url`), нечёткий поиск и частота запусков.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::fuzzy;

const MAX_RESULTS: usize = 12;
/// Пустой запрос показывает всю библиотеку приложений (до этого числа).
const MAX_LIBRARY: usize = 400;
const MAX_DEPTH: u32 = 8;
/// Как часто переиндексировать меню «Пуск» (при открытии лаунчера).
const RESCAN_AFTER: Duration = Duration::from_secs(300);

#[derive(Clone, Serialize)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
}

struct Inner {
    entries: Mutex<Vec<AppEntry>>,
    /// путь -> сколько раз запускали
    usage: Mutex<HashMap<String, u32>>,
    usage_file: Option<PathBuf>,
    scanning: AtomicBool,
    last_scan: Mutex<Option<Instant>>,
}

#[derive(Clone)]
pub struct AppIndex(Arc<Inner>);

impl AppIndex {
    pub fn new(config_dir: Option<PathBuf>) -> Self {
        let usage_file = config_dir.map(|d| d.join("launcher_usage.json"));
        let usage = usage_file
            .as_ref()
            .and_then(|f| fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        Self(Arc::new(Inner {
            entries: Mutex::new(Vec::new()),
            usage: Mutex::new(usage),
            usage_file,
            scanning: AtomicBool::new(false),
            last_scan: Mutex::new(None),
        }))
    }

    pub fn rescan_async(&self) {
        let me = self.clone();
        thread::spawn(move || me.scan());
    }

    pub fn rescan_if_stale(&self) {
        let stale = self
            .0
            .last_scan
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none_or(|t| t.elapsed() > RESCAN_AFTER);
        if stale {
            self.rescan_async();
        }
    }

    fn scan(&self) {
        if self.0.scanning.swap(true, Ordering::SeqCst) {
            return; // уже идёт
        }

        // Сначала пользовательские ярлыки: при совпадении имён они выигрывают у общих.
        let mut found: HashMap<String, AppEntry> = HashMap::new();
        for root in roots() {
            walk(&root, 0, &mut found);
        }
        let mut list: Vec<AppEntry> = found.into_values().collect();
        list.sort_by_key(|e| e.name.to_lowercase());

        *self.0.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = list;
        *self.0.last_scan.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
        self.0.scanning.store(false, Ordering::SeqCst);
    }

    /// Пустой запрос -> самые часто запускаемые (или первые по алфавиту).
    pub fn query(&self, query: &str) -> Vec<AppEntry> {
        let q: Vec<char> = query.trim().to_lowercase().chars().collect();
        let entries = self.0.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let usage = self.0.usage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut scored: Vec<(i32, &AppEntry)> = entries
            .iter()
            .filter_map(|e| {
                let base = fuzzy::score(&q, &e.name)?;
                let used = usage.get(&e.path).copied().unwrap_or(0).min(10) as i32;
                Some((base + used * 3, e))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        scored
            .into_iter()
            .take(if q.is_empty() { MAX_LIBRARY } else { MAX_RESULTS })
            .map(|(_, e)| e.clone())
            .collect()
    }

    /// Запускает только то, что есть в индексе (а не произвольный путь от фронтенда).
    pub fn launch(&self, path: &str) -> Result<(), String> {
        let known = self.0.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|e| e.path == path);
        if !known {
            return Err("приложение не найдено в индексе".into());
        }

        // explorer.exe открывает .lnk / .exe / .url как двойной клик, без консоли и разбора кавычек
        Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;

        let mut usage = self.0.usage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *usage.entry(path.to_string()).or_insert(0) += 1;
        if let Some(file) = &self.0.usage_file {
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            if let Ok(json) = serde_json::to_string(&*usage) {
                let _ = fs::write(file, json);
            }
        }
        Ok(())
    }
}

fn roots() -> Vec<PathBuf> {
    ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(|var| std::env::var_os(var))
        .map(|base| PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"))
        .collect()
}

fn walk(dir: &Path, depth: u32, out: &mut HashMap<String, AppEntry>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else { return };

    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, depth + 1, out);
            continue;
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("lnk" | "exe" | "url")) {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { continue };

        let lower = name.to_lowercase();
        if lower.contains("uninstall") || lower.contains("удалить") || lower.contains("удаление") {
            continue;
        }

        out.entry(lower).or_insert_with(|| AppEntry {
            name: name.to_string(),
            path: path.to_string_lossy().into_owned(),
        });
    }
}
