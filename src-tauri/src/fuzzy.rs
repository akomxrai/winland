//! Нечёткий поиск по подпоследовательности с бонусами за начало слова и подряд идущие символы.

/// `query` — уже в нижнем регистре. `None`, если символы запроса не встречаются в имени по порядку.
pub fn score(query: &[char], name: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let n: Vec<char> = name.chars().flat_map(|c| c.to_lowercase()).collect();

    let mut score = 0i32;
    let mut qi = 0usize;
    let mut prev: Option<usize> = None;

    for (i, &c) in n.iter().enumerate() {
        if qi < query.len() && c == query[qi] {
            score += 10;
            if i == 0 {
                score += 15;
            } else if matches!(n[i - 1], ' ' | '-' | '_' | '.' | '(') {
                score += 10;
            }
            if prev.is_some_and(|p| p + 1 == i) {
                score += 8;
            }
            prev = Some(i);
            qi += 1;
        }
    }
    if qi < query.len() {
        return None;
    }

    let lowered: String = n.iter().collect();
    let q: String = query.iter().collect();
    if lowered.starts_with(&q) {
        score += 30;
    } else if lowered.contains(&q) {
        score += 15;
    }
    // короткие имена при прочих равных выше
    score -= (n.len() as i32) / 4;
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::score;

    fn q(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn matches_subsequence() {
        assert!(score(&q("chr"), "Google Chrome").is_some());
        assert!(score(&q("gc"), "Google Chrome").is_some());
        assert!(score(&q("zzz"), "Google Chrome").is_none());
    }

    #[test]
    fn prefix_beats_scattered() {
        let a = score(&q("code"), "Code").unwrap();
        let b = score(&q("code"), "Cool Old Dev Editor").unwrap();
        assert!(a > b);
    }

    #[test]
    fn word_start_beats_middle() {
        let a = score(&q("chrome"), "Google Chrome").unwrap();
        let b = score(&q("chrome"), "Archromet").unwrap();
        assert!(a > b);
    }

    #[test]
    fn cyrillic_case_insensitive() {
        assert!(score(&q("прово"), "Проводник").is_some());
        assert!(score(&q("блок"), "Блокнот").is_some());
    }
}
