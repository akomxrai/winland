//! Цветовая схема «Serpantinum» для Windows Terminal.
//!
//! `settings.json` у Windows Terminal — JSON с комментариями и висящими запятыми, поэтому
//! парсить и переписывать его целиком нельзя (потеряются комментарии и форматирование).
//! Вместо этого точечно правим текст: заменяем объект схемы с именем «Serpantinum»
//! или вставляем его в массив `"schemes"` (при необходимости создаём сам массив).
//! Остальной файл остаётся байт-в-байт прежним. Файл не создаётся, если его нет.
//! Профили не трогаем: чтобы схема применилась, укажите в профиле `"colorScheme": "Serpantinum"`.

use std::{collections::BTreeMap, fs, io, path::PathBuf};

pub const SCHEME_NAME: &str = "Serpantinum";

/// Порядок ключей схемы Windows Terminal.
const KEYS: [&str; 20] = [
    "background",
    "foreground",
    "cursorColor",
    "selectionBackground",
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "purple",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightPurple",
    "brightCyan",
    "brightWhite",
];

/// Пути к `settings.json`: Store-версия, Preview и «распакованная» установка.
fn settings_paths() -> Vec<PathBuf> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    vec![
        local.join(r"Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState\settings.json"),
        local.join(r"Packages\Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe\LocalState\settings.json"),
        local.join(r"Microsoft\Windows Terminal\settings.json"),
    ]
}

/// Обновляет схему во всех найденных `settings.json`. Возвращает, сколько файлов изменено.
pub fn sync(colors: &BTreeMap<String, String>) -> usize {
    let object = scheme_object(SCHEME_NAME, colors);
    let mut changed = 0;
    for path in settings_paths().into_iter().filter(|p| p.is_file()) {
        match update_file(&path, &object) {
            Ok(true) => changed += 1,
            Ok(false) => {}
            Err(e) => eprintln!("[terminal] {}: {e}", path.display()),
        }
    }
    changed
}

fn update_file(path: &PathBuf, object: &str) -> io::Result<bool> {
    let original = fs::read_to_string(path)?;
    let updated = upsert_scheme(&original, SCHEME_NAME, object)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if updated == original {
        return Ok(false);
    }

    // Один раз сохраняем копию исходного файла.
    let backup = path.with_file_name("settings.json.serpantinum.bak");
    if !backup.exists() {
        fs::write(&backup, &original)?;
    }

    // Запись через временный файл: при сбое не останется обрезанный settings.json.
    let tmp = path.with_file_name("settings.json.serpantinum.tmp");
    fs::write(&tmp, &updated)?;
    fs::rename(&tmp, path)?;
    Ok(true)
}

/// JSON-объект схемы одной строкой. Все значения — цвета `#rrggbb`, экранирование не нужно.
pub fn scheme_object(name: &str, colors: &BTreeMap<String, String>) -> String {
    let mut s = format!("{{\"name\": \"{name}\"");
    for key in KEYS {
        if let Some(v) = colors.get(key) {
            s.push_str(&format!(", \"{key}\": \"{v}\""));
        }
    }
    s.push('}');
    s
}

// ---------- точечная правка JSONC ----------

/// Пропуск пробелов и комментариев (`//…`, `/*…*/`).
fn skip_trivia(b: &[u8], mut i: usize) -> usize {
    loop {
        match b.get(i) {
            Some(c) if c.is_ascii_whitespace() => i += 1,
            Some(b'/') if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            Some(b'/') if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(b.len());
            }
            _ => return i,
        }
    }
}

/// `i` указывает на открывающую кавычку; возвращает индекс после закрывающей.
fn skip_string(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// `open` указывает на `{` или `[`; возвращает индекс парной закрывающей скобки.
fn matching_close(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i = skip_string(b, i);
                continue;
            }
            b'/' if matches!(b.get(i + 1), Some(b'/') | Some(b'*')) => {
                i = skip_trivia(b, i);
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Пропуск одного значения (строка, объект/массив или скаляр), возвращает индекс после него.
fn skip_value(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => Some(skip_string(b, i)),
        b'{' | b'[' => matching_close(b, i).map(|c| c + 1),
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') && !b[j].is_ascii_whitespace() {
                if b[j] == b'/' && matches!(b.get(j + 1), Some(b'/') | Some(b'*')) {
                    break;
                }
                j += 1;
            }
            Some(j)
        }
    }
}

/// Индекс начала значения ключа `key` на верхнем уровне объекта `text`.
fn find_root_key_value(text: &str, key: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = skip_trivia(b, 0);
    if b.get(i) != Some(&b'{') {
        return None;
    }
    i += 1;
    loop {
        i = skip_trivia(b, i);
        match b.get(i)? {
            b'}' => return None,
            b',' => i += 1,
            b'"' => {
                let end = skip_string(b, i);
                let name = &text[i + 1..end.saturating_sub(1)];
                i = skip_trivia(b, end);
                if b.get(i) != Some(&b':') {
                    return None;
                }
                i = skip_trivia(b, i + 1);
                if name == key {
                    return Some(i);
                }
                i = skip_value(b, i)?;
            }
            _ => return None,
        }
    }
}

fn object_has_name(object_text: &str, name: &str) -> bool {
    let Some(v) = find_root_key_value(object_text, "name") else { return false };
    let b = object_text.as_bytes();
    if b.get(v) != Some(&b'"') {
        return false;
    }
    let end = skip_string(b, v);
    &object_text[v + 1..end.saturating_sub(1)] == name
}

/// Вставляет или заменяет схему `name` в тексте `settings.json`.
pub fn upsert_scheme(text: &str, name: &str, object: &str) -> Result<String, String> {
    // UTF-8 BOM не мешает разбору и сохраняется.
    if let Some(rest) = text.strip_prefix('\u{feff}') {
        return upsert_scheme(rest, name, object).map(|s| format!("\u{feff}{s}"));
    }
    let b = text.as_bytes();

    match find_root_key_value(text, "schemes") {
        Some(v) if b.get(v) == Some(&b'[') => {
            let close = matching_close(b, v).ok_or("не закрыт массив schemes")?;

            // Уже есть схема с таким именем — заменяем её объект.
            let mut i = v + 1;
            loop {
                i = skip_trivia(b, i);
                if i >= close {
                    break;
                }
                match b[i] {
                    b',' => i += 1,
                    b'{' => {
                        let end = matching_close(b, i).ok_or("не закрыт объект схемы")?;
                        if object_has_name(&text[i..=end], name) {
                            return Ok(format!("{}{}{}", &text[..i], object, &text[end + 1..]));
                        }
                        i = end + 1;
                    }
                    _ => i = skip_value(b, i).ok_or("странное значение в schemes")?,
                }
            }

            // Нет — вставляем первым элементом (запятая после него безопасна и для пустого массива
            // с висящей запятой, и для массива с элементами).
            let empty = skip_trivia(b, v + 1) >= close;
            let sep = if empty { "" } else { "," };
            let tail = if empty { "\n  " } else { "" };
            Ok(format!(
                "{}\n    {}{}{}{}",
                &text[..=v],
                object,
                sep,
                tail,
                &text[v + 1..]
            ))
        }
        Some(_) => Err("ключ schemes не является массивом".into()),
        None => {
            // Нет массива schemes — создаём в корне.
            let root = skip_trivia(b, 0);
            if b.get(root) != Some(&b'{') {
                return Err("settings.json: ожидался объект в корне".into());
            }
            let empty = b.get(skip_trivia(b, root + 1)) == Some(&b'}');
            let comma = if empty { "" } else { "," };
            Ok(format!(
                "{}\n    \"schemes\": [\n        {}\n    ]{}{}",
                &text[..=root],
                object,
                comma,
                &text[root + 1..]
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBJ: &str = "{\"name\": \"Serpantinum\", \"background\": \"#111111\"}";
    const OBJ2: &str = "{\"name\": \"Serpantinum\", \"background\": \"#222222\"}";

    /// Результат должен остаться корректным JSON после вычищения комментариев и висящих запятых.
    fn assert_wellformed(s: &str) {
        let b = s.as_bytes();
        // скобки сбалансированы, корень — объект
        let root = skip_trivia(b, 0);
        assert_eq!(b[root], b'{', "{s}");
        let close = matching_close(b, root).unwrap_or_else(|| panic!("не сбалансировано:\n{s}"));
        assert_eq!(skip_trivia(b, close + 1), b.len(), "мусор после корня:\n{s}");
    }

    #[test]
    fn inserts_into_existing_array_keeps_everything_else() {
        let src = "{\n    // комментарий\n    \"defaultProfile\": \"{abc}\",\n    \"schemes\": [\n        { \"name\": \"Other\", \"background\": \"#000000\" }\n    ],\n    \"actions\": []\n}\n";
        let out = upsert_scheme(src, SCHEME_NAME, OBJ).unwrap();
        assert_wellformed(&out);
        assert!(out.contains("// комментарий"));
        assert!(out.contains("\"Other\""));
        assert!(out.contains(OBJ));
        assert!(out.contains("\"actions\": []"));
        // исходные части сохранены дословно
        assert!(out.contains("{ \"name\": \"Other\", \"background\": \"#000000\" }"));
    }

    #[test]
    fn replaces_existing_scheme_only() {
        let src = format!("{{\n  \"schemes\": [\n    {{ \"name\": \"Mine\" }},\n    {OBJ},\n    {{ \"name\": \"Z\" }}\n  ]\n}}");
        let out = upsert_scheme(&src, SCHEME_NAME, OBJ2).unwrap();
        assert_wellformed(&out);
        assert!(out.contains(OBJ2));
        assert!(!out.contains("#111111"));
        assert!(out.contains("\"Mine\"") && out.contains("\"Z\""));
        assert_eq!(out.matches("Serpantinum").count(), 1);
    }

    #[test]
    fn idempotent() {
        let src = "{\n  \"schemes\": []\n}";
        let once = upsert_scheme(src, SCHEME_NAME, OBJ).unwrap();
        let twice = upsert_scheme(&once, SCHEME_NAME, OBJ).unwrap();
        assert_eq!(once, twice);
        assert_wellformed(&once);
    }

    #[test]
    fn empty_array_and_trailing_comma() {
        let out = upsert_scheme("{ \"schemes\": [ ], }", SCHEME_NAME, OBJ).unwrap();
        assert_wellformed(&out);
        assert!(out.contains(OBJ));
    }

    #[test]
    fn creates_schemes_when_missing() {
        let src = "// заголовок\n{\n    \"theme\": \"dark\",\n    \"profiles\": { \"list\": [] }\n}";
        let out = upsert_scheme(src, SCHEME_NAME, OBJ).unwrap();
        assert_wellformed(&out);
        assert!(out.contains("\"schemes\""));
        assert!(out.contains("// заголовок"));
        assert!(out.contains("\"profiles\": { \"list\": [] }"));
        assert!(find_root_key_value(&out, "schemes").is_some());
    }

    #[test]
    fn empty_root_object() {
        let out = upsert_scheme("{}", SCHEME_NAME, OBJ).unwrap();
        assert_wellformed(&out);
        assert!(!out.contains(",\n}") && !out.contains("],}"));
    }

    #[test]
    fn ignores_schemes_word_in_comments_strings_and_nested() {
        let src = "{\n  // \"schemes\": [ вымышленный ]\n  \"profiles\": { \"schemes\": 1, \"note\": \"\\\"schemes\\\": [\" },\n  \"schemes\": [ { \"name\": \"Keep\" } ] // хвост\n}";
        let out = upsert_scheme(src, SCHEME_NAME, OBJ).unwrap();
        assert_wellformed(&out);
        assert!(out.contains("\"Keep\"") && out.contains(OBJ));
        assert!(out.contains("// \"schemes\": [ вымышленный ]"));
        assert!(out.contains("// хвост"));
        assert_eq!(out.matches(OBJ).count(), 1);
    }

    #[test]
    fn keeps_bom() {
        let out = upsert_scheme("\u{feff}{ \"schemes\": [] }", SCHEME_NAME, OBJ).unwrap();
        assert!(out.starts_with('\u{feff}'));
        assert!(out.contains(OBJ));
    }

    #[test]
    fn rejects_non_object_root() {
        assert!(upsert_scheme("[1,2]", SCHEME_NAME, OBJ).is_err());
        assert!(upsert_scheme("{ \"schemes\": 5 }", SCHEME_NAME, OBJ).is_err());
    }

    #[test]
    fn builds_object_in_key_order() {
        let mut m = BTreeMap::new();
        m.insert("foreground".to_string(), "#eeeeee".to_string());
        m.insert("background".to_string(), "#111111".to_string());
        assert_eq!(
            scheme_object("S", &m),
            "{\"name\": \"S\", \"background\": \"#111111\", \"foreground\": \"#eeeeee\"}"
        );
    }
}
