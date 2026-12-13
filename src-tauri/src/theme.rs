//! Динамическая тема из обоев Windows (аналог Matugen).
//!
//! Путь к обоям -> реестр `HKCU\Control Panel\Desktop` (`WallPaper`),
//! цвет-источник -> квантование картинки, палитра -> Material You (`material-colors`),
//! результат -> CSS-переменные `--md-sys-color-*` (команда `get_theme` + событие `theme-changed`).

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    thread,
    time::{Duration, SystemTime},
};

use image::{ImageReader, imageops::FilterType};
use material_colors::{
    color::Rgb,
    dynamic_color::variant::Variant,
    image::extract_color,
    scheme::Scheme,
    theme::ThemeBuilder,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Фиолетовый M3, если обои не прочитались.
fn fallback_source() -> Rgb {
    Rgb::new(0x67, 0x50, 0xA4)
}

#[derive(Serialize, Clone, Debug)]
pub struct ThemePayload {
    /// Цвет-источник, извлечённый из обоев (`#rrggbb`).
    pub source: String,
    /// Путь к файлу обоев (пусто, если использован запасной цвет).
    pub wallpaper: String,
    /// Тёмная ли тема приложений Windows.
    pub dark: bool,
    /// `--md-sys-color-*` -> `#rrggbb`.
    pub vars: BTreeMap<String, String>,
    /// Готовый `:root { ... }` для `theme.css`.
    pub css: String,
    /// Цвета схемы Windows Terminal (ключи как в settings.json); во фронтенд не отдаётся.
    #[serde(skip)]
    pub terminal: BTreeMap<String, String>,
}

// ---------- реестр ----------

pub(crate) fn wallpaper_path() -> Option<PathBuf> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    if let Ok(desktop) = hkcu.open_subkey(r"Control Panel\Desktop") {
        let raw: String = desktop.get_value("WallPaper").unwrap_or_default();
        let path = PathBuf::from(raw.trim());
        if !raw.trim().is_empty() && path.is_file() {
            return Some(path);
        }
    }

    // Слайд-шоу / «Windows: интересное»: в реестре пусто, актуальная картинка лежит здесь.
    let transcoded = PathBuf::from(std::env::var_os("APPDATA")?)
        .join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    transcoded.is_file().then_some(transcoded)
}

fn apps_use_dark() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(true)
}

// ---------- палитра ----------

fn source_color(path: &PathBuf) -> Result<Rgb, String> {
    let img = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format() // TranscodedWallpaper без расширения
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;

    // Квантование растёт с числом пикселей — сжимаем до 128x128.
    let pixels: Vec<Rgb> = img
        .resize(128, 128, FilterType::Lanczos3)
        .into_rgb8()
        .pixels()
        .map(|p| Rgb::new(p[0], p[1], p[2]))
        .collect();

    Ok(extract_color(&pixels))
}

/// Оттенки ANSI-цветов терминала: для каждого строим палитру Material от фиксированного
/// «источника» и берём из неё роль нужной яркости — цвета остаются узнаваемыми (красный, зелёный…),
/// но в тональности и контрасте текущей темы.
const ANSI_HUES: [(&str, u32); 6] = [
    ("red", 0xE53935),
    ("green", 0x43A047),
    ("yellow", 0xFDD835),
    ("blue", 0x1E88E5),
    ("purple", 0x8E24AA),
    ("cyan", 0x00ACC1),
];

fn terminal_colors(scheme: &Scheme, dark: bool) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut put = |k: &str, c: Rgb| {
        m.insert(k.to_string(), hex(c));
    };

    put("background", scheme.surface);
    put("foreground", scheme.on_surface);
    put("cursorColor", scheme.primary);
    put("selectionBackground", scheme.primary_container);
    put("black", if dark { scheme.surface_container_highest } else { scheme.on_surface });
    put("white", if dark { scheme.on_surface_variant } else { scheme.surface_container_highest });
    put("brightBlack", scheme.outline);
    put("brightWhite", if dark { scheme.on_surface } else { scheme.surface });

    for (name, hue) in ANSI_HUES {
        let t = ThemeBuilder::with_source(Rgb::from_u32(hue))
            .variant(Variant::Vibrant)
            .build();
        let s = if dark { &t.schemes.dark } else { &t.schemes.light };
        put(name, s.primary);
        let bright = if dark { s.primary_fixed } else { s.primary_fixed_dim };
        put(&format!("bright{}{}", &name[..1].to_uppercase(), &name[1..]), bright);
    }
    m
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue)
}

macro_rules! collect_roles {
    ($map:ident, $scheme:ident, $($role:ident),+ $(,)?) => {
        $(
            $map.insert(
                format!("--md-sys-color-{}", stringify!($role).replace('_', "-")),
                hex($scheme.$role),
            );
        )+
    };
}

fn scheme_to_vars(s: &Scheme) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    collect_roles!(
        m, s,
        primary, on_primary, primary_container, on_primary_container, inverse_primary,
        secondary, on_secondary, secondary_container, on_secondary_container,
        tertiary, on_tertiary, tertiary_container, on_tertiary_container,
        error, on_error, error_container, on_error_container,
        background, on_background,
        surface, surface_dim, surface_bright, surface_tint, surface_variant,
        surface_container_lowest, surface_container_low, surface_container,
        surface_container_high, surface_container_highest,
        on_surface, on_surface_variant,
        outline, outline_variant, inverse_surface, inverse_on_surface,
        shadow, scrim,
    );
    m
}

pub fn build_theme() -> ThemePayload {
    let dark = apps_use_dark();
    let wallpaper = wallpaper_path();

    let source = wallpaper
        .as_ref()
        .and_then(|p| match source_color(p) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("[theme] не удалось прочитать обои {p:?}: {e}");
                None
            }
        })
        .unwrap_or_else(fallback_source);

    let theme = ThemeBuilder::with_source(source)
        .variant(Variant::TonalSpot)
        .build();
    let scheme = if dark { &theme.schemes.dark } else { &theme.schemes.light };
    let vars = scheme_to_vars(scheme);
    let terminal = terminal_colors(scheme, dark);

    let mut css = String::from(":root {\n");
    for (k, v) in &vars {
        css.push_str(&format!("  {k}: {v};\n"));
    }
    css.push_str("}\n");

    ThemePayload {
        source: format!("#{:02x}{:02x}{:02x}", source.red, source.green, source.blue),
        wallpaper: wallpaper.map(|p| p.display().to_string()).unwrap_or_default(),
        dark,
        vars,
        css,
        terminal,
    }
}

/// Экспорт `theme.css` в каталог конфигурации приложения (для внешних потребителей).
fn export_css(app: &AppHandle, payload: &ThemePayload) {
    if let Ok(dir) = app.path().app_config_dir() {
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("theme.css"), &payload.css);
    }
}

// ---------- tauri ----------

#[tauri::command]
pub fn get_theme(app: AppHandle) -> ThemePayload {
    let payload = build_theme();
    export_css(&app, &payload);
    payload
}

/// Фоновый опрос: смена файла обоев, его mtime или режима light/dark -> пересчёт и событие.
pub fn spawn_watcher(app: AppHandle) {
    thread::spawn(move || {
        let key = || -> (Option<PathBuf>, Option<SystemTime>, bool) {
            let path = wallpaper_path();
            let mtime = path
                .as_ref()
                .and_then(|p| fs::metadata(p).ok())
                .and_then(|m| m.modified().ok());
            (path, mtime, apps_use_dark())
        };

        // При старте приводим схему Windows Terminal в соответствие с текущими обоями.
        crate::terminal::sync(&build_theme().terminal);

        let mut last = key();
        loop {
            thread::sleep(POLL_INTERVAL);
            let now = key();
            if now != last {
                last = now;
                let payload = build_theme();
                export_css(&app, &payload);
                crate::terminal::sync(&payload.terminal);
                let _ = app.emit("theme-changed", &payload);
            }
        }
    });
}
