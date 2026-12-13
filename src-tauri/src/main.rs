// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Страховки (panic-хук, Ctrl+C) ставим до всего остального: если оболочка упадёт,
    // системная панель задач должна вернуться на место.
    winland_lib::install_safety_hooks();
    winland_lib::run()
}
