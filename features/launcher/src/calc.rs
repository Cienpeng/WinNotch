use crate::model::CalcResult;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number { value: f64, is_hex: bool },
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn is_valid_calc_start(ch: char) -> bool {
    matches!(ch, '0'..='9' | '.' | '+' | '-' | '−' | '(' | '（')
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    // Reject non-math queries before allocating the token Vec.
    let first = input.chars().next()?;
    if !is_valid_calc_start(first) {
        return None;
    }

    let mut tokens = Vec::new();
    let mut i = 0;
    let bytes = input.as_bytes();

    while i < bytes.len() {
        let rest = &input[i..];
        let Some(ch) = rest.chars().next() else {
            break;
        };
        let ch_len = ch.len_utf8();
        if ch.is_whitespace() || ch == '_' || ch == ',' {
            i += ch_len;
            continue;
        }
        match ch {
            '+' => {
                tokens.push(Token::Plus);
                i += ch_len;
            }
            '-' | '−' => {
                tokens.push(Token::Minus);
                i += ch_len;
            }
            '*' | '×' => {
                tokens.push(Token::Star);
                i += ch_len;
            }
            '/' | '÷' => {
                tokens.push(Token::Slash);
                i += ch_len;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += ch_len;
            }
            '^' => {
                tokens.push(Token::Caret);
                i += ch_len;
            }
            '(' | '（' => {
                tokens.push(Token::LParen);
                i += ch_len;
            }
            ')' | '）' => {
                tokens.push(Token::RParen);
                i += ch_len;
            }
            '0' if matches!(bytes.get(i + 1), Some(b'x' | b'X')) => {
                i += 2;
                let start = i;
                while let Some(&b) = bytes.get(i)
                    && b.is_ascii_hexdigit()
                {
                    i += 1;
                }
                if i == start {
                    return None;
                }
                let parsed = u128::from_str_radix(&input[start..i], 16).ok()?;
                let value = parsed as f64;
                if !value.is_finite() {
                    return None;
                }
                tokens.push(Token::Number {
                    value,
                    is_hex: true,
                });
            }
            '0'..='9' | '.' => {
                let start = i;
                let mut seen_dot = false;
                while let Some(&b) = bytes.get(i) {
                    if b.is_ascii_digit() {
                        i += 1;
                    } else if b == b'.' && !seen_dot {
                        seen_dot = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
                let num_str = &input[start..i];
                if num_str == "." {
                    return None;
                }
                let value = num_str.parse::<f64>().ok()?;
                if !value.is_finite() {
                    return None;
                }
                tokens.push(Token::Number {
                    value,
                    is_hex: false,
                });
            }
            _ => return None,
        }
    }

    if tokens.is_empty() {
        return None;
    }
    Some(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    has_operator: bool,
    has_hex_prefix: bool,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self {
            tokens,
            pos: 0,
            has_operator: false,
            has_hex_prefix: false,
        }
    }

    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn peek_offset(&self, offset: usize) -> Option<Token> {
        self.tokens.get(self.pos + offset).copied()
    }

    fn advance(&mut self) -> Option<Token> {
        let tok = self.peek()?;
        self.pos += 1;
        Some(tok)
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Plus => {
                    self.advance();
                    self.has_operator = true;
                    lhs += self.parse_term()?;
                }
                Token::Minus => {
                    self.advance();
                    self.has_operator = true;
                    lhs -= self.parse_term()?;
                }
                _ => break,
            }
        }
        if lhs.is_finite() { Some(lhs) } else { None }
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_unary()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Star => {
                    self.advance();
                    self.has_operator = true;
                    lhs *= self.parse_unary()?;
                }
                Token::Slash => {
                    self.advance();
                    self.has_operator = true;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Token::Percent => {
                    self.advance();
                    self.has_operator = true;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        if lhs.is_finite() { Some(lhs) } else { None }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek()? {
            Token::Plus => {
                self.advance();
                self.parse_unary()
            }
            Token::Minus => {
                self.advance();
                Some(-self.parse_unary()?)
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Option<f64> {
        let lhs = self.parse_postfix()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.advance();
            self.has_operator = true;
            let rhs = self.parse_unary()?;
            let result = lhs.powf(rhs);
            return if result.is_finite() {
                Some(result)
            } else {
                None
            };
        }
        Some(lhs)
    }

    fn parse_postfix(&mut self) -> Option<f64> {
        let mut val = self.parse_primary()?;
        while matches!(self.peek(), Some(Token::Percent)) {
            let is_postfix = matches!(
                self.peek_offset(1),
                None | Some(
                    Token::RParen
                        | Token::Plus
                        | Token::Minus
                        | Token::Star
                        | Token::Slash
                        | Token::Caret
                        | Token::Percent
                )
            );
            if !is_postfix {
                break;
            }
            self.advance();
            self.has_operator = true;
            val /= 100.0;
        }
        Some(val)
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.advance()? {
            Token::Number { value, is_hex } => {
                if is_hex {
                    self.has_hex_prefix = true;
                }
                Some(value)
            }
            Token::LParen => {
                let value = self.parse_expr()?;
                match self.advance() {
                    Some(Token::RParen) => Some(value),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// Evaluates a math expression when it contains an explicit operator or `0x` hex prefix.
pub fn evaluate_expression(raw: &str) -> Option<CalcResult> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens = tokenize(trimmed)?;
    let mut parser = Parser::new(&tokens);
    let value = parser.parse_expr()?;
    if parser.pos != tokens.len() || !(parser.has_operator || parser.has_hex_prefix) {
        return None;
    }
    let normalized = if value == 0.0 { 0.0 } else { value };
    let formatted = format_calc_value(normalized);
    Some(CalcResult::new(trimmed.to_owned(), formatted, normalized))
}

/// Formats a finite `f64` cleanly without floating-point glitches or trailing zeros.
pub fn format_calc_value(value: f64) -> String {
    let v = if value == 0.0 { 0.0 } else { value };
    let abs = v.abs();
    if abs >= 1e15 || (v != 0.0 && abs < 1e-10) {
        let sci = format!("{v:.8e}");
        if let Some((mantissa, exp)) = sci.split_once('e') {
            let trimmed = trim_decimal_zeros(mantissa);
            return format!("{trimmed}e{exp}");
        }
        return sci;
    }
    let precision = if abs < 1e12 { 10 } else { 4 };
    let fixed = format!("{v:.precision$}");
    let trimmed = trim_decimal_zeros(&fixed);
    if trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed
    }
}

fn trim_decimal_zeros(s: &str) -> String {
    if !s.contains('.') {
        return s.to_owned();
    }
    let mut out = s.trim_end_matches('0').to_owned();
    if out.ends_with('.') {
        out.pop();
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/launcher/calc_tests.rs"]
mod tests;
