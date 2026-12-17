mod appbar;
mod apps;
mod audio;
mod calendar;
mod calc;
mod clipboard;
mod control_center;
mod dashboard;
mod dock;
mod dock_autohide;
mod dock_model;
mod fuzzy;
mod gamemode;
mod gamma;
mod guard;
mod icons;
mod launcher;
mod lnk;
mod media;
mod memtrim;
mod popup;
mod power;
mod settings;
mod taskbar;
mod terminal;
mod theme;
mod tray;
mod tray_icons;
mod tray_popup;
mod weather;
mod widgets;
mod screentime;
mod backup;
mod update;
mod settings_window;
mod desktops;
mod hotkeys;
mod dockpreview;
mod tiling;
mod winfx;
mod tools;

use tauri::Manager;
use tauri_plugin_global_shortcut::ShortcutState;

/// Высота островка бара, логические px (в `styles.css`: высота `.bar` = окно − 2 × отступ).
pub const BAR_ISLAND_HEIGHT: f64 = 40.0;
/// Вертикальный отступ островка от верхнего и нижнего края окна бара.
pub const BAR_MARGIN_Y: f64 = 4.0;
/// Полная высота окна бара, логические px: остров + по 4px сверху и снизу.
pub const BAR_HEIGHT: f64 = BAR_ISLAND_HEIGHT + 2.0 * BAR_MARGIN_Y;

/// Высота пилюли нижнего дока, логические px.
pub const DOCK_ISLAND_HEIGHT: f64 = 44.0;
/// Вертикальный отступ пилюли от верхнего и нижнего края окна дока.
pub const DOCK_MARGIN_Y: f64 = 6.0;
/// Полная высота окна дока, логические px (в `dock.css` пилюля 44px, окно по центру).
pub const DOCK_HEIGHT: f64 = DOCK_ISLAND_HEIGHT + 2.0 * DOCK_MARGIN_Y;

/// Высота свёрнутого дока (линия у нижнего края), логические px.
pub const DOCK_COLLAPSED_HEIGHT: f64 = 6.0;
/// Ширина свёрнутого дока (окно-«линия» по центру), логические px.
pub const DOCK_COLLAPSED_WIDTH: f64 = 160.0;

/// Ставит страховки возврата панели задач (panic-хук, Ctrl+C). Вызывается из `main`.
pub fn install_safety_hooks() {
    taskbar::install_safety_hooks();
}

/// Диагностика: страницы шлют сюда ошибки и события, чтобы они были видны в консоли `tauri dev`.
#[tauri::command]
fn log_js(source: String, message: String) {
    eprintln!("[js:{source}] {message}");
}

/// Копирует настройки из папок прежнего названия (закрепы дока), если новых ещё нет. Старые папки остаются как резервная копия.
fn migrate_old_data() {
    fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
        if std::fs::create_dir_all(to).is_err() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(from) else { return };
        for entry in entries.flatten() {
            let (src, dst) = (entry.path(), to.join(entry.file_name()));
            if src.is_dir() {
                copy_dir(&src, &dst);
            } else {
                let _ = std::fs::copy(&src, &dst);
            }
        }
    }
    let Some(appdata) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) else { return };
    for (old, new) in [("serpantinum-win", "winland")] {
        let (old, new) = (appdata.join(old), appdata.join(new));
        if old.is_dir() && !new.exists() {
            eprintln!("[migrate] {} -> {}", old.display(), new.display());
            copy_dir(&old, &new);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // `winland.exe --restore-taskbar`: вернуть системную панель задач и выйти (ярлык установщика, деинсталлятор).
    if std::env::args().any(|a| a == "--restore-taskbar") {
        taskbar::restore_all();
        return;
    }
    // Только один экземпляр: второй (например, `tauri dev` при работающей установленной версии)
    // завершается сразу, до того как успеет скрыть панель задач или занять горячие клавиши.
    {
        use windows::{
            Win32::{
                Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
                System::Threading::CreateMutexW,
            },
            core::w,
        };
        match unsafe { CreateMutexW(None, true, w!("Local\\WinlandShell")) } {
            Ok(handle) => {
                if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                    eprintln!("[single] Winland уже запущен — второй экземпляр закрывается");
                    std::process::exit(0);
                }
                std::mem::forget(handle); // держим мьютекс до конца процесса
            }
            Err(e) => eprintln!("[single] не удалось создать мьютекс: {e}"),
        }
    }

    migrate_old_data();
    guard::mark_start();

    // Каждое окно WebView2 по умолчанию тянет свой процесс рендера. Лимит заставляет окна делить процессы.
    // Переменная задаётся до создания первого окна (набор аргументов у всех окон должен совпадать).
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        unsafe {
            std::env::set_var(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --renderer-process-limit=2 --disable-background-networking",
            );
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        // Alt+F4 и любое другое «закрыть окно» не завершают оболочку: выйти можно только кнопкой в настройках.
        .on_window_event(|_window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            log_js,
            theme::get_theme,
            theme::accent_get,
            theme::accent_set,
            control_center::toggle_control_center,
            control_center::hide_control_center,
            audio::mixer_get,
            audio::mixer_set_master,
            audio::mixer_set_app_volume,
            audio::mixer_set_app_mute,
            audio::mixer_icon,
            gamma::set_night_light,
            taskbar::system_taskbar_hidden,
            taskbar::system_taskbar_set_hidden,
            launcher::launcher_query,
            launcher::launcher_launch,
            launcher::hide_launcher,
            launcher::toggle_launcher,
            widgets::widgets_snapshot,
            widgets::switch_layout,
            power::power_action,
            dock::dock_items,
            dock::dock_icon,
            dock::dock_activate,
            dock::dock_toggle_pin,
            dock_autohide::dock_report_bounds,
            calendar::toggle_calendar,
            calendar::hide_calendar,
            tray::tray_status,
            tray_icons::tray_icons,
            tray_icons::tray_icon_click,
            tray_popup::toggle_tray_popup,
            tray_popup::tray_popup_resize,
            tray_popup::hide_tray_popup,
            weather::weather_state,
            weather::weather_select,
            weather::toggle_weather,
            weather::hide_weather,
            settings::settings_get,
            clipboard::clipboard_list,
            clipboard::clipboard_copy,
            clipboard::clipboard_delete,
            clipboard::clipboard_pin,
            clipboard::clipboard_clear,
            clipboard::clipboard_set_paused,
            clipboard::toggle_clipboard,
            clipboard::hide_clipboard,
            settings::settings_set,
            dashboard::dashboard_get,
            dashboard::dashboard_set,
            dashboard::dashboard_edit,
            backup::backup_export,
            backup::backup_import,
            update::update_check,
            update::open_repo_url,
            update::update_install,
            update::github_profile,
            tools::open_data_dir,
            tools::open_crash_log,
            tools::launch_tool,
            settings_window::open_settings,
            settings_window::close_settings,
            desktops::desktops_get,
            desktops::desktop_switch,
            hotkeys::hotkeys_get,
            hotkeys::hotkey_set,
            dockpreview::preview_show,
            dockpreview::preview_items,
            dockpreview::preview_layout,
            dockpreview::preview_hide_soon,
            dockpreview::preview_keep,
            dockpreview::preview_hide,
            dockpreview::preview_activate,
            dockpreview::preview_close_window,
            winfx::winfx_get,
            winfx::winfx_set,
            dashboard::osu_profile,
            screentime::screentime_get,
            settings::launcher_hotkey_set,
            settings::launcher_hotkey_capture,
            settings::open_system_settings,
            settings::quit_app,
            media::media_snapshot,
            media::media_control,
            media::media_prefs_get,
            media::media_prefs_set,
            media::toggle_music,
            media::hide_music,
        ])
        .setup(|app| {
            // Состояние дока — до создания страниц: их скрипты вызывают `dock_items` сразу при загрузке.
            // Настройки читаем до запуска потоков дока и игрового режима.
            settings::load(app.path().app_config_dir().ok());
            dashboard::load(app.path().app_config_dir().ok());
            hotkeys::load(app.path().app_config_dir().ok());
            app.manage(dock::Dock::load());
            // Страницы окон грузятся параллельно с setup и сразу зовут команды — состояние должно существовать до них.
            app.manage(tray_popup::PopupState::default());
            app.manage(clipboard::ClipState::new(app.path().app_cache_dir().ok()));
            app.manage(media::MusicState::load(app.path().app_config_dir().ok()));
            app.manage(weather::WeatherState::load(app.path().app_config_dir().ok()));

            let bar = app
                .get_webview_window("bar")
                .expect("окно `bar` не найдено в tauri.conf.json");

            // Порядок важен:
            // 1) резервируем полосу и ставим окно бара в (0, 0) поверх всех — панель задач ещё на месте;
            // 2) показываем окно;
            // 3) только после этого прячем системную панель и повторно подтверждаем «поверх всех»,
            //    чтобы перестройка Explorer не оставила бар под чем-либо.
            // Сторож при выходе вернёт панель и снимет резервирование.
            appbar::register(&bar, BAR_HEIGHT)?;
            app.manage(appbar::AppBarGuard);
            bar.show()?;
            appbar::debug_report("после show");

            // Нижний док: линия у нижнего края, раскрывается в пилюлю. Поверх приложений, без резервирования.
            let dock_win = app
                .get_webview_window("dock")
                .expect("окно `dock` не найдено в tauri.conf.json");
            appbar::register_dock(&dock_win)?;
            dock_win.show()?;

            taskbar::hide_all();
            appbar::keep_on_top();
            taskbar::spawn_watchdog();
            appbar::debug_report("после hide_all");

            // Control Center, микшер и мини-календарь. Окна Control Center, календаря, трея, погоды
            // и музыки создаются при первом открытии (`popup::ensure`) и закрываются после простоя.
            app.manage(control_center::CcState::default());
            app.manage(audio::AudioWorker::spawn());
            app.manage(calendar::CalState::default());

            // Музыка: опрос SMTC (всплывающий плеер создаётся по требованию).
            media::spawn(app.handle().clone());

            // Лаунчер: индекс «Пуска» + глобальный хоткей (по умолчанию Alt+Space / Ctrl+Space).
            let index = apps::AppIndex::new(app.path().app_config_dir().ok());
            index.rescan_async();
            app.manage(index);
            app.manage(launcher::LauncherState::default());
            launcher::init(app.handle());

            // В плагине зарегистрированы только хоткеи лаунчера (см. `launcher::register_hotkeys`).
            app.handle().plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(|app, shortcut, event| {
                        if event.state() != ShortcutState::Pressed {
                            return;
                        }
                        if let Some(action) = hotkeys::action_for(shortcut) {
                            hotkeys::run(app, action);
                            return;
                        }
                        if *shortcut == clipboard::hotkey() {
                            // Окно истории может создаваться на лету — не в потоке событий.
                            let app = app.clone();
                            std::thread::spawn(move || {
                                if let Err(e) = clipboard::toggle(&app) {
                                    eprintln!("[clipboard] {e}");
                                }
                            });
                        } else if let Err(e) = launcher::toggle(app) {
                            eprintln!("[launcher] {e}");
                        }
                    })
                    .build(),
            )?;
            if let Err(e) = launcher::register_hotkeys(app.handle()) {
                eprintln!("[launcher] {e}");
            }

            // Док задач: закреплённые + открытые окна.
            dock::spawn_poller(app.handle().clone());
            gamemode::spawn(app.handle().clone());
            dock_autohide::spawn(app.handle().clone());
            popup::prewarm(app.handle().clone());
            clipboard::spawn(app.handle().clone());
            memtrim::spawn();
            screentime::spawn(app.path().app_config_dir().ok());
            dashboard::spawn(app.handle().clone());
            desktops::spawn(app.handle().clone());

            let handle = app.handle();
            theme::spawn_watcher(handle.clone());
            widgets::spawn_active_window(handle.clone());
            widgets::spawn_stats(handle.clone());
            guard::spawn_watchdog(handle.clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| match event {
            // Неявный выход (закрылось последнее окно) блокируем; явный `app.exit(..)` из настроек проходит.
            tauri::RunEvent::ExitRequested { code, api, .. } if code.is_none() => api.prevent_exit(),
            tauri::RunEvent::Exit => {
                guard::mark_clean_exit();
                gamma::reset();
                taskbar::restore_all();
            }
            _ => {}
        });
}
