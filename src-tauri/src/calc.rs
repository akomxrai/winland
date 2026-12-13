//! Мини-калькулятор для строки лаунчера: `+ - * / % ^`, скобки, унарный минус,
//! десятичная точка или запятая, `×` и `÷`. Выражение должно содержать оператор,
//! иначе это не вычисление (чтобы «7zip» или просто «125» не считались калькулятором).

pub fn evaluate(input: &str) -> Option<String> {
    let src: Vec<char> = input
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '×' => '*',
            '÷' => '/',
            ',' => '.',
            other => other,
        })
        .collect();

    if src.is_empty() || !src.iter().any(|c| c.is_ascii_digit()) {
        return None;
    }
    // Хотя бы один бинарный оператор (унарный минус в начале не считается).
    let has_operator = src
        .iter()
        .enumerate()
        .any(|(i, c)| matches!(c, '+' | '*' | '/' | '%' | '^') || (*c == '-' && i > 0));
    if !has_operator {
        return None;
    }

    let mut p = Parser { s: &src, i: 0 };
    let value = p.expr()?;
    if p.i != src.len() || !value.is_finite() {
        return None;
    }
    Some(format_number(value))
}

fn format_number(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    // до 10 значащих знаков, без хвостовых нулей
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" || s == "-0" { "0".into() } else { s.to_string() }
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let r = self.term()?;
            if op == '+' { v += r } else { v -= r }
        }
        Some(v)
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(op @ ('*' | '/' | '%')) = self.peek() {
            self.i += 1;
            let r = self.power()?;
            match op {
                '*' => v *= r,
                '/' => {
                    if r == 0.0 {
                        return None;
                    }
                    v /= r
                }
                _ => {
                    if r == 0.0 {
                        return None;
                    }
                    v %= r
                }
            }
        }
        Some(v)
    }

    // правоассоциативная степень: 2^3^2 = 2^(3^2)
    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            let exp = self.power()?;
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            '+' => {
                self.i += 1;
                self.unary()
            }
            _ => self.atom(),
        }
    }

    fn atom(&mut self) -> Option<f64> {
        if self.peek()? == '(' {
            self.i += 1;
            let v = self.expr()?;
            if self.peek()? != ')' {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        let start = self.i;
        let mut dot = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == '.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        if self.i == start {
            return None;
        }
        self.s[start..self.i].iter().collect::<String>().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn basics() {
        assert_eq!(evaluate("125 * 4").as_deref(), Some("500"));
        assert_eq!(evaluate("2+2*2").as_deref(), Some("6"));
        assert_eq!(evaluate("(2+2)*2").as_deref(), Some("8"));
        assert_eq!(evaluate("10/4").as_deref(), Some("2.5"));
        assert_eq!(evaluate("12,5*2").as_deref(), Some("25"));
        assert_eq!(evaluate("2^3^2").as_deref(), Some("512"));
        assert_eq!(evaluate("-3+5").as_deref(), Some("2"));
        assert_eq!(evaluate("7 % 3").as_deref(), Some("1"));
        assert_eq!(evaluate("6×7").as_deref(), Some("42"));
        assert_eq!(evaluate("1/3").as_deref(), Some("0.3333333333"));
        assert_eq!(evaluate("0.1+0.2").as_deref(), Some("0.3"));
    }

    #[test]
    fn not_a_calculation() {
        assert_eq!(evaluate("125"), None);
        assert_eq!(evaluate("-5"), None);
        assert_eq!(evaluate("7zip"), None);
        assert_eq!(evaluate("chrome"), None);
        assert_eq!(evaluate("1/0"), None);
        assert_eq!(evaluate("(1+2"), None);
        assert_eq!(evaluate("2+"), None);
        assert_eq!(evaluate("3-"), None);
        assert_eq!(evaluate(""), None);
    }
}
