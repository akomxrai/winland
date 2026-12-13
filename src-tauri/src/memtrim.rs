//! Раз в минуту сбрасывает рабочий набор процесса оболочки и всех её дочерних процессов (WebView2):
//! неиспользуемые страницы уходят из оперативной памяти в файл подкачки/кэш и возвращаются сами при обращении.
//! В диспетчере задач цифры падают в разы, а память освобождается для других программ.

use std::{collections::HashSet, thread, time::Duration};

use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
        ProcessStatus::K32EmptyWorkingSet,
        Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA},
    },
};

pub fn spawn() {
    let _ = thread::Builder::new().name("memtrim".into()).spawn(|| {
        thread::sleep(Duration::from_secs(20));
        loop {
            trim();
            thread::sleep(Duration::from_secs(60));
        }
    });
}

fn trim() {
    let me = unsafe { GetCurrentProcessId() };
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return };
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    if unsafe { Process32FirstW(snap, &mut entry) }.is_ok() {
        loop {
            pairs.push((entry.th32ProcessID, entry.th32ParentProcessID));
            if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
                break;
            }
        }
    }
    unsafe {
        let _ = CloseHandle(snap);
    }

    // Мы и все потомки (процессы msedgewebview2.exe).
    let mut family: HashSet<u32> = HashSet::from([me]);
    loop {
        let before = family.len();
        for &(pid, parent) in &pairs {
            if family.contains(&parent) {
                family.insert(pid);
            }
        }
        if family.len() == before {
            break;
        }
    }

    for pid in family {
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, false, pid) }) else { continue };
        unsafe {
            let _ = K32EmptyWorkingSet(handle);
            let _ = CloseHandle(handle);
        }
    }
}
