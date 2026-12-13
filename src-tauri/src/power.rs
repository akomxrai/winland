//! Питание: блокировка, сон, перезагрузка, выключение. Подтверждение (два клика) делает интерфейс;
//! здесь принимаются только известные действия.

use std::{process::Command, thread};

use windows::Win32::System::Power::SetSuspendState;

#[tauri::command]
pub fn power_action(action: String) -> Result<(), String> {
    match action.as_str() {
        "sleep" => {
            // Вызов блокируется до пробуждения — выносим в отдельный поток, чтобы не вешать интерфейс.
            // hibernate = false, force = false, wakeup-события включены.
            thread::spawn(|| unsafe {
                let _ = SetSuspendState(false.into(), false.into(), false.into());
            });
            Ok(())
        }
        "lock" => run("rundll32.exe", &["user32.dll,LockWorkStation"]),
        "restart" => run("shutdown.exe", &["/r", "/t", "0"]),
        "shutdown" => run("shutdown.exe", &["/s", "/t", "0"]),
        other => Err(format!("неизвестное действие: {other}")),
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
