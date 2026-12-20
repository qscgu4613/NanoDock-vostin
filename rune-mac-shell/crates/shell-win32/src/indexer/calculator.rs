// ---------------------------------------------------------------------------
// Safe Recursive-Descent Calculator (`evaluate_calculator`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize_calc(input: &str) -> Option<Vec<Token>> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            b'^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut seen_dot = false;
                let mut seen_digit = false;
                while i < bytes.len() {
                    match bytes[i] {
                        b'0'..=b'9' => {
                            seen_digit = true;
                            i += 1;
                        }
                        b'.' if !seen_dot => {
                            seen_dot = true;
                            i += 1;
                        }
                        _ => break,
                    }
                }
                if !seen_digit {
                    return None;
                }
                let num: f64 = input[start..i].parse().ok()?;
                if !num.is_finite() {
                    return None;
                }
                tokens.push(Token::Number(num));
            }
            _ => return None,
        }
    }

    (!tokens.is_empty()).then_some(tokens)
}

struct CalcParser<'a> {
    tokens: &'a [Token],
    pos: usize,
    depth: usize,
    has_binary_op: bool,
}

impl<'a> CalcParser<'a> {
    const MAX_DEPTH: usize = 64;

    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Plus => {
                    self.pos += 1;
                    self.has_binary_op = true;
                    lhs += self.parse_term()?;
                }
                Token::Minus => {
                    self.pos += 1;
                    self.has_binary_op = true;
                    lhs -= self.parse_term()?;
                }
                _ => break,
            }
            if !lhs.is_finite() {
                return None;
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_unary()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Star => {
                    self.pos += 1;
                    self.has_binary_op = true;
                    lhs *= self.parse_unary()?;
                }
                Token::Slash => {
                    self.pos += 1;
                    self.has_binary_op = true;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Token::Percent => {
                    self.pos += 1;
                    self.has_binary_op = true;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
            if !lhs.is_finite() {
                return None;
            }
        }
        Some(lhs)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        if self.depth >= Self::MAX_DEPTH {
            return None;
        }
        match self.peek() {
            Some(Token::Plus) => {
                self.pos += 1;
                self.depth += 1;
                let v = self.parse_unary()?;
                self.depth -= 1;
                Some(v)
            }
            Some(Token::Minus) => {
                self.pos += 1;
                self.depth += 1;
                let v = self.parse_unary()?;
                self.depth -= 1;
                Some(-v)
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_primary()?;
        if self.peek() == Some(Token::Caret) {
            self.pos += 1;
            self.has_binary_op = true;
            if self.depth >= Self::MAX_DEPTH {
                return None;
            }
            self.depth += 1;
            let exp = self.parse_unary()?;
            self.depth -= 1;
            let res = base.powf(exp);
            if !res.is_finite() {
                return None;
            }
            Some(res)
        } else {
            Some(base)
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()? {
            Token::Number(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::LParen => {
                if self.depth >= Self::MAX_DEPTH {
                    return None;
                }
                self.pos += 1;
                self.depth += 1;
                let val = self.parse_expr()?;
                self.depth -= 1;
                if self.peek() != Some(Token::RParen) {
                    return None;
                }
                self.pos += 1;
                Some(val)
            }
            _ => None,
        }
    }
}

fn format_clean_number(mut value: f64) -> String {
    if value.abs() < 1e-12 {
        value = 0.0;
    }
    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 && rounded.abs() < 9e15 {
        format!("{}", rounded as i64)
    } else {
        let formatted = format!("{value:.6}");
        formatted
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

fn parse_numeric_or_radix(raw: &str) -> Option<(f64, Option<i64>)> {
    let s = raw.trim().replace('_', "");
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
        && !hex.is_empty()
        && let Ok(v) = i64::from_str_radix(hex, 16)
    {
        return Some((v as f64, Some(v)));
    }
    if let Some(bin) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B"))
        && !bin.is_empty()
        && let Ok(v) = i64::from_str_radix(bin, 2)
    {
        return Some((v as f64, Some(v)));
    }
    let f: f64 = s.parse().ok()?;
    if !f.is_finite() {
        return None;
    }
    let int_opt = if (f - f.round()).abs() < 1e-9 && f.abs() < 9e15 {
        Some(f.round() as i64)
    } else {
        None
    };
    Some((f, int_opt))
}

fn split_number_and_unit(raw: &str) -> Option<(f64, &str)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut split_idx = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() || ch == '.' || (idx == 0 && (ch == '-' || ch == '+')) {
            split_idx = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if split_idx == 0 {
        return None;
    }
    let num: f64 = trimmed[..split_idx].parse().ok()?;
    if !num.is_finite() {
        return None;
    }
    let unit = trimmed[split_idx..].trim();
    (!unit.is_empty()).then_some((num, unit))
}

fn convert_data_unit(val: f64, from: &str, to: &str) -> Option<String> {
    let factor = |u: &str| -> Option<(f64, &'static str)> {
        match u {
            "b" | "byte" | "bytes" => Some((1.0, "B")),
            "kb" | "kib" => Some((1024.0, "KB")),
            "mb" | "mib" => Some((1024.0_f64.powi(2), "MB")),
            "gb" | "gib" => Some((1024.0_f64.powi(3), "GB")),
            "tb" | "tib" => Some((1024.0_f64.powi(4), "TB")),
            _ => None,
        }
    };
    let (f_from, _) = factor(from)?;
    let (f_to, label) = factor(to)?;
    Some(format!("{} {label}", format_clean_number(val * f_from / f_to)))
}

fn convert_length_unit(val: f64, from: &str, to: &str) -> Option<String> {
    let factor = |u: &str| -> Option<(f64, &'static str)> {
        match u {
            "mm" => Some((0.001, "mm")),
            "cm" => Some((0.01, "cm")),
            "m" => Some((1.0, "m")),
            "km" => Some((1000.0, "km")),
            "in" | "inch" | "inches" => Some((0.0254, "in")),
            "ft" | "foot" | "feet" => Some((0.3048, "ft")),
            "mi" | "mile" | "miles" => Some((1609.344, "mi")),
            _ => None,
        }
    };
    let (f_from, _) = factor(from)?;
    let (f_to, label) = factor(to)?;
    Some(format!("{} {label}", format_clean_number(val * f_from / f_to)))
}

fn convert_weight_unit(val: f64, from: &str, to: &str) -> Option<String> {
    let factor = |u: &str| -> Option<(f64, &'static str)> {
        match u {
            "g" => Some((1.0, "g")),
            "kg" => Some((1000.0, "kg")),
            "oz" => Some((28.349523125, "oz")),
            "lb" | "lbs" => Some((453.59237, "lb")),
            _ => None,
        }
    };
    let (f_from, _) = factor(from)?;
    let (f_to, label) = factor(to)?;
    Some(format!("{} {label}", format_clean_number(val * f_from / f_to)))
}

fn convert_temp_unit(val: f64, from: &str, to: &str) -> Option<String> {
    let c = match from {
        "c" | "°c" | "celsius" => val,
        "f" | "°f" | "fahrenheit" => (val - 32.0) * 5.0 / 9.0,
        "k" | "kelvin" => val - 273.15,
        _ => return None,
    };
    let (out, label) = match to {
        "c" | "°c" | "celsius" => (c, "°C"),
        "f" | "°f" | "fahrenheit" => (c * 9.0 / 5.0 + 32.0, "°F"),
        "k" | "kelvin" => (c + 273.15, "K"),
        _ => return None,
    };
    Some(format!("{} {label}", format_clean_number(out)))
}

fn evaluate_quick_conversion(trimmed: &str) -> Option<String> {
    let lower = trimmed.to_ascii_lowercase();
    // Standalone hex (`0xff`) or binary (`0b1010`) literal -> decimal.
    if (lower.starts_with("0x") || lower.starts_with("0b"))
        && !lower.contains(' ')
        && let Some((_, Some(iv))) = parse_numeric_or_radix(&lower)
    {
        return Some(iv.to_string());
    }
    let (lhs, rhs) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))
        .or_else(|| lower.split_once("->"))?;
    let lhs = lhs.trim();
    let rhs = rhs.trim();
    if lhs.is_empty() || rhs.is_empty() {
        return None;
    }
    // Base conversions (`255 to hex`, `0xff to bin`, `0b1010 to dec`).
    if matches!(rhs, "hex" | "bin" | "oct" | "dec")
        && let Some((_, Some(iv))) = parse_numeric_or_radix(lhs)
    {
        return Some(match rhs {
            "hex" => format!("0x{iv:X}"),
            "bin" => format!("0b{iv:b}"),
            "oct" => format!("0o{iv:o}"),
            _ => iv.to_string(),
        });
    }
    let (val, from_unit) = split_number_and_unit(lhs)?;
    convert_data_unit(val, from_unit, rhs)
        .or_else(|| convert_length_unit(val, from_unit, rhs))
        .or_else(|| convert_weight_unit(val, from_unit, rhs))
        .or_else(|| convert_temp_unit(val, from_unit, rhs))
}

/// Evaluates a safe arithmetic expression (`+ - * / % ^`, unary `-`, parentheses, decimals)
/// or unit/base conversion (`16gb to mb`, `0xff`, `255 to hex`, `100c to f`) and formats the
/// result cleanly (e.g. `"128 * 4.5"` -> `Some("576")`).
///
/// Requires at least one binary operator (or explicit conversion) so plain numbers like `"2026"`
/// don't trigger noise.
pub fn evaluate_calculator(expr: &str) -> Option<String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(conv) = evaluate_quick_conversion(trimmed) {
        return Some(conv);
    }
    let tokens = tokenize_calc(trimmed)?;
    let mut parser = CalcParser {
        tokens: &tokens,
        pos: 0,
        depth: 0,
        has_binary_op: false,
    };
    let mut value = parser.parse_expr()?;
    if parser.pos != tokens.len() || !parser.has_binary_op || !value.is_finite() {
        return None;
    }

    if value.abs() < 1e-12 {
        value = 0.0;
    }

    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 && rounded.abs() < 9e15 {
        Some(format!("{}", rounded as i64))
    } else {
        let formatted = format!("{value:.8}");
        let trimmed_zeros = formatted.trim_end_matches('0').trim_end_matches('.');
        Some(trimmed_zeros.to_string())
    }
}
