//! Safe, zero-dependency arithmetic expression evaluator for the `///` Launcher.
//! Supports `+`, `-`, `*`, `/`, `%`, `^`, unary `-`, and parentheses.

/// Evaluate `input` if it looks like a math expression (contains at least one
/// operator or parentheses and only arithmetic characters). Returns a cleanly
/// formatted numeric string on success.
pub fn evaluate(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.len() < 2 || trimmed.len() > 96 {
        return None;
    }
    let has_op = trimmed
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^' | '×' | '÷'));
    let has_digit = trimmed.chars().any(|c| c.is_ascii_digit());
    if !has_op || !has_digit {
        return None;
    }
    let normalized = trimmed.replace('×', "*").replace('÷', "/");
    let mut parser = Parser::new(&normalized);
    let value = parser.parse_expr()?;
    parser.skip_ws();
    if !parser.is_eof() || !value.is_finite() {
        return None;
    }
    Some(format_number(value))
}

fn format_number(v: f64) -> String {
    let rounded = v.round();
    if (v - rounded).abs() < 1e-9 && rounded.abs() < 1e15 {
        format!("{}", rounded as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                self.pos += 1;
                let rhs = self.parse_term()?;
                lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
            } else {
                break;
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(op) = self.peek() {
            if matches!(op, b'*' | b'/' | b'%') {
                self.pos += 1;
                let rhs = self.parse_power()?;
                lhs = match op {
                    b'*' => lhs * rhs,
                    b'/' => {
                        if rhs.abs() < 1e-15 {
                            return None;
                        }
                        lhs / rhs
                    }
                    b'%' => {
                        if rhs.abs() < 1e-15 {
                            return None;
                        }
                        lhs % rhs
                    }
                    _ => unreachable!(),
                };
            } else {
                break;
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'-' => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            b'+' => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.peek()? == b'(' {
            self.pos += 1;
            let val = self.parse_expr()?;
            if self.peek() != Some(b')') {
                return None;
            }
            self.pos += 1;
            return Some(val);
        }
        let start = self.pos;
        let mut seen_dot = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f64>()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_arithmetic_and_ignores_plain_words() {
        assert_eq!(evaluate("1920 / 2").as_deref(), Some("960"));
        assert_eq!(evaluate("(100 + 25) * 1.08").as_deref(), Some("135"));
        assert_eq!(evaluate("2^10").as_deref(), Some("1024"));
        assert_eq!(evaluate("10 / 3").as_deref(), Some("3.333333"));
        assert_eq!(evaluate("chrome"), None);
        assert_eq!(evaluate("42"), None);
        assert_eq!(evaluate("1 / 0"), None);
    }
}
