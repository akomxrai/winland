//! Модель дока задач: закреплённые + открытые приложения в одной ленте.
//! Чистая логика без Win32 — собирает элементы из списка закреплённых и списка окон.

use serde::{Deserialize, Serialize};

/// Закреплённое приложение (хранится в `pinned.json`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pin {
    pub name: String,
    /// Чем запускать: `.exe`, `.lnk` из меню «Пуск» или имя из PATH (`wt.exe`).
    pub path: String,
    /// Имя процесса, по которому ищем запущенные окна (например `WindowsTerminal.exe` для `wt.exe`).
    /// Если неизвестно — сопоставляем по имени приложения.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DockItem {
    /// Ключ элемента (для кликов): имя процесса в нижнем регистре либо `pin:<имя>`.
    pub id: String,
    pub name: String,
    /// Чем запускать / что (от)крепить.
    pub path: String,
    /// Откуда брать иконку.
    pub icon_path: String,
    pub pinned: bool,
    pub running: bool,
    pub active: bool,
    pub windows: usize,
    pub title: String,
}

/// Видимое окно верхнего уровня, прошедшее фильтры.
#[derive(Clone, Debug)]
pub struct WinInfo {
    pub hwnd: isize,
    /// Полный путь к exe процесса.
    pub exe: String,
    pub title: String,
}

pub fn default_pins() -> Vec<Pin> {
    vec![
        Pin { name: "Проводник".into(), path: "explorer.exe".into(), exe: Some("explorer.exe".into()) },
        Pin { name: "Терминал".into(), path: "wt.exe".into(), exe: Some("WindowsTerminal.exe".into()) },
    ]
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

pub fn file_name_lower(path: &str) -> String {
    file_name(path).to_lowercase()
}

fn strip_ext(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn pin_key(p: &Pin) -> String {
    match &p.exe {
        Some(e) => file_name_lower(e),
        None => format!("pin:{}", p.name.to_lowercase()),
    }
}

fn display_name(exe: &str) -> String {
    let stem = strip_ext(file_name(exe));
    let mut chars = stem.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => stem.to_string(),
    }
}

/// Собирает ленту. Возвращает элементы вместе с HWND их окон (в порядке Z, верхнее первым).
///
/// * закреплённые идут первыми — в порядке `pins`;
/// * затем запущенные незакреплённые — в порядке первого появления (`order` хранит его между
///   вызовами, чтобы иконки не прыгали при смене фокуса и Z-порядка);
/// * `active_hwnd` — активное несвёрнутое окно (0, если нет).
pub fn build_items(
    pins: &[Pin],
    wins: &[WinInfo],
    active_hwnd: isize,
    order: &mut Vec<String>,
) -> Vec<(DockItem, Vec<isize>)> {
    // группы окон по имени процесса
    let mut groups: Vec<(String, Vec<&WinInfo>)> = Vec::new();
    for w in wins {
        let key = file_name_lower(&w.exe);
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(w),
            None => groups.push((key, vec![w])),
        }
    }

    order.retain(|k| groups.iter().any(|g| &g.0 == k));
    for g in &groups {
        if !order.contains(&g.0) {
            order.push(g.0.clone());
        }
    }

    let mut used = vec![false; groups.len()];
    let mut out = Vec::new();

    for pin in pins {
        let pk = pin_key(pin);
        let found = groups.iter().enumerate().position(|(i, g)| {
            !used[i]
                && (g.0 == pk
                    || (pin.exe.is_none() && strip_ext(&g.0) == pin.name.to_lowercase()))
        });

        match found {
            Some(i) => {
                used[i] = true;
                let g = &groups[i];
                let hwnds: Vec<isize> = g.1.iter().map(|w| w.hwnd).collect();
                out.push((
                    DockItem {
                        id: pk,
                        name: pin.name.clone(),
                        path: pin.path.clone(),
                        icon_path: g.1[0].exe.clone(),
                        pinned: true,
                        running: true,
                        active: active_hwnd != 0 && hwnds.contains(&active_hwnd),
                        windows: hwnds.len(),
                        title: g.1[0].title.clone(),
                    },
                    hwnds,
                ));
            }
            None => out.push((
                DockItem {
                    id: pk,
                    name: pin.name.clone(),
                    path: pin.path.clone(),
                    icon_path: pin.path.clone(),
                    pinned: true,
                    running: false,
                    active: false,
                    windows: 0,
                    title: String::new(),
                },
                Vec::new(),
            )),
        }
    }

    let mut rest: Vec<usize> = (0..groups.len()).filter(|i| !used[*i]).collect();
    rest.sort_by_key(|i| order.iter().position(|k| *k == groups[*i].0));
    for i in rest {
        let g = &groups[i];
        let hwnds: Vec<isize> = g.1.iter().map(|w| w.hwnd).collect();
        out.push((
            DockItem {
                id: g.0.clone(),
                name: display_name(&g.1[0].exe),
                path: g.1[0].exe.clone(),
                icon_path: g.1[0].exe.clone(),
                pinned: false,
                running: true,
                active: active_hwnd != 0 && hwnds.contains(&active_hwnd),
                windows: hwnds.len(),
                title: g.1[0].title.clone(),
            },
            hwnds,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: isize, exe: &str, title: &str) -> WinInfo {
        WinInfo { hwnd, exe: exe.into(), title: title.into() }
    }

    fn ids(items: &[(DockItem, Vec<isize>)]) -> Vec<&str> {
        items.iter().map(|(i, _)| i.id.as_str()).collect()
    }

    #[test]
    fn pinned_not_running() {
        let mut order = vec![];
        let items = build_items(&default_pins(), &[], 0, &mut order);
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|(i, _)| i.pinned && !i.running && !i.active && i.windows == 0));
        assert_eq!(items[0].0.icon_path, "explorer.exe");
    }

    #[test]
    fn pinned_matches_running_via_exe_alias() {
        // закреплён `wt.exe` (алиас), а окно принадлежит WindowsTerminal.exe из WindowsApps
        let wins = [win(10, r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1\WindowsTerminal.exe", "PowerShell")];
        let mut order = vec![];
        let items = build_items(&default_pins(), &wins, 10, &mut order);
        let (term, hwnds) = &items[1];
        assert!(term.pinned && term.running && term.active);
        assert_eq!(term.name, "Терминал");
        assert_eq!(term.path, "wt.exe");
        assert!(term.icon_path.ends_with("WindowsTerminal.exe")); // иконка — у реального exe
        assert_eq!(hwnds, &vec![10]);
        assert_eq!(items.len(), 2); // не дублируется как незакреплённый
    }

    #[test]
    fn running_unpinned_follow_pinned_in_first_seen_order() {
        let mut order = vec![];
        let wins = [win(1, r"C:\a\chrome.exe", "Google"), win(2, r"C:\b\code.exe", "VS Code")];
        let items = build_items(&default_pins(), &wins, 0, &mut order);
        assert_eq!(ids(&items), ["explorer.exe", "windowsterminal.exe", "chrome.exe", "code.exe"]);
        assert_eq!(items[2].0.name, "Chrome");
        assert!(!items[2].0.pinned && items[2].0.running);

        // Z-порядок поменялся (code вышел наверх) — порядок в доке не меняется
        let wins = [win(2, r"C:\b\code.exe", "VS Code"), win(1, r"C:\a\chrome.exe", "Google")];
        let items = build_items(&default_pins(), &wins, 2, &mut order);
        assert_eq!(ids(&items), ["explorer.exe", "windowsterminal.exe", "chrome.exe", "code.exe"]);
        assert!(items[3].0.active && !items[2].0.active);
    }

    #[test]
    fn new_app_goes_last_and_closed_app_leaves_order() {
        let mut order = vec![];
        let a = win(1, r"C:\a.exe", "A");
        let b = win(2, r"C:\b.exe", "B");
        build_items(&[], &[a.clone(), b.clone()], 0, &mut order);
        let c = win(3, r"C:\c.exe", "C");
        let items = build_items(&[], &[c.clone(), b.clone(), a.clone()], 0, &mut order);
        assert_eq!(ids(&items), ["a.exe", "b.exe", "c.exe"]);
        // закрыли b и снова открыли — теперь он последний
        let items = build_items(&[], &[a.clone(), c.clone()], 0, &mut order);
        assert_eq!(ids(&items), ["a.exe", "c.exe"]);
        let items = build_items(&[], &[win(9, r"C:\b.exe", "B"), a, c], 0, &mut order);
        assert_eq!(ids(&items), ["a.exe", "c.exe", "b.exe"]);
    }

    #[test]
    fn multiple_windows_counted_and_grouped() {
        let wins = [win(1, r"C:\x\notepad.exe", "n1"), win(2, r"C:\y\app.exe", "a"), win(3, r"C:\x\notepad.exe", "n2")];
        let mut order = vec![];
        let items = build_items(&[], &wins, 3, &mut order);
        assert_eq!(items.len(), 2);
        let (np, hw) = &items[0];
        assert_eq!(np.windows, 2);
        assert_eq!(hw, &vec![1, 3]);
        assert!(np.active);
        assert_eq!(np.title, "n1"); // заголовок верхнего окна группы
    }

    #[test]
    fn pin_without_exe_matches_by_name_stem() {
        let pins = vec![Pin { name: "Spotify".into(), path: r"C:\Users\u\Start Menu\Spotify.lnk".into(), exe: None }];
        let wins = [win(5, r"C:\Users\u\AppData\Roaming\Spotify\Spotify.exe", "Song")];
        let mut order = vec![];
        let items = build_items(&pins, &wins, 0, &mut order);
        assert_eq!(items.len(), 1);
        assert!(items[0].0.running && items[0].0.pinned);
        assert_eq!(items[0].0.id, "pin:spotify");
    }

    #[test]
    fn active_zero_means_nobody_active() {
        let wins = [win(0, r"C:\a.exe", "A")];
        let mut order = vec![];
        let items = build_items(&[], &wins, 0, &mut order);
        assert!(!items[0].0.active);
    }

    #[test]
    fn helpers() {
        assert_eq!(file_name(r"C:\a\b\C.EXE"), "C.EXE");
        assert_eq!(file_name("x/y/z.exe"), "z.exe");
        assert_eq!(file_name("wt.exe"), "wt.exe");
        assert_eq!(file_name_lower(r"C:\A\B.Exe"), "b.exe");
    }
}
