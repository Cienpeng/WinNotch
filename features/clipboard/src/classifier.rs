use crate::ContentKind;

/// Result of lightweight local semantic classification on clipboard text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    pub kind: ContentKind,
    pub color_rgba: Option<[u8; 4]>,
}

/// Classifies trimmed text into `Color`, `Link`, `Code`, or `Text`.
pub fn classify_text(raw: &str) -> Classification {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Classification {
            kind: ContentKind::Text,
            color_rgba: None,
        };
    }

    if let Some(rgba) = parse_color_rgba(trimmed) {
        return Classification {
            kind: ContentKind::Color,
            color_rgba: Some(rgba),
        };
    }

    if is_single_line_link(trimmed) {
        return Classification {
            kind: ContentKind::Link,
            color_rgba: None,
        };
    }

    if looks_like_code(trimmed) {
        return Classification {
            kind: ContentKind::Code,
            color_rgba: None,
        };
    }

    Classification {
        kind: ContentKind::Text,
        color_rgba: None,
    }
}

/// Parses CSS hex (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`) or `rgb(...)` / `rgba(...)` strings.
pub fn parse_color_rgba(input: &str) -> Option<[u8; 4]> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    parse_functional_rgb(trimmed)
}

fn parse_hex_color(hex: &str) -> Option<[u8; 4]> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let r = parse_nibble(hex.as_bytes()[0])? * 17;
            let g = parse_nibble(hex.as_bytes()[1])? * 17;
            let b = parse_nibble(hex.as_bytes()[2])? * 17;
            Some([r, g, b, u8::MAX])
        }
        4 => {
            let r = parse_nibble(hex.as_bytes()[0])? * 17;
            let g = parse_nibble(hex.as_bytes()[1])? * 17;
            let b = parse_nibble(hex.as_bytes()[2])? * 17;
            let a = parse_nibble(hex.as_bytes()[3])? * 17;
            Some([r, g, b, a])
        }
        6 => Some([
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::MAX,
        ]),
        8 => Some([
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
        ]),
        _ => None,
    }
}

fn parse_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn parse_functional_rgb(trimmed: &str) -> Option<[u8; 4]> {
    if trimmed.len() > 64 {
        return None;
    }
    let (rest, allow_alpha) = if let Some(after) = strip_prefix_ignore_ascii_case(trimmed, "rgba(")
    {
        (after, true)
    } else {
        let after = strip_prefix_ignore_ascii_case(trimmed, "rgb(")?;
        (after, true)
    };
    let inner = rest.strip_suffix(')')?;

    let (rgb_part, slash_alpha) = match inner.split_once('/') {
        Some((left, right)) => (left.trim(), Some(right.trim())),
        None => (inner.trim(), None),
    };

    let parts: Vec<&str> = if rgb_part.contains(',') {
        rgb_part.split(',').map(str::trim).collect()
    } else {
        rgb_part.split_whitespace().collect()
    };

    match (parts.len(), slash_alpha, allow_alpha) {
        (3, None, _) => Some([
            parse_rgb_channel(parts[0])?,
            parse_rgb_channel(parts[1])?,
            parse_rgb_channel(parts[2])?,
            u8::MAX,
        ]),
        (3, Some(alpha_str), true) => Some([
            parse_rgb_channel(parts[0])?,
            parse_rgb_channel(parts[1])?,
            parse_rgb_channel(parts[2])?,
            parse_alpha_channel(alpha_str)?,
        ]),
        (4, None, true) if rgb_part.contains(',') => Some([
            parse_rgb_channel(parts[0])?,
            parse_rgb_channel(parts[1])?,
            parse_rgb_channel(parts[2])?,
            parse_alpha_channel(parts[3])?,
        ]),
        _ => None,
    }
}

fn parse_rgb_channel(token: &str) -> Option<u8> {
    if let Some(pct_str) = token.strip_suffix('%') {
        let pct: f32 = pct_str.trim().parse().ok()?;
        if !(0.0..=100.0).contains(&pct) || !pct.is_finite() {
            return None;
        }
        return Some(((pct / 100.0) * 255.0).round() as u8);
    }
    token.parse::<u8>().ok()
}

fn parse_alpha_channel(token: &str) -> Option<u8> {
    if let Some(pct_str) = token.strip_suffix('%') {
        let pct: f32 = pct_str.trim().parse().ok()?;
        if !(0.0..=100.0).contains(&pct) || !pct.is_finite() {
            return None;
        }
        return Some(((pct / 100.0) * 255.0).round() as u8);
    }
    let alpha: f32 = token.parse().ok()?;
    if !(0.0..=1.0).contains(&alpha) || !alpha.is_finite() {
        return None;
    }
    Some((alpha * 255.0).round() as u8)
}

fn is_single_line_link(trimmed: &str) -> bool {
    if trimmed.len() > 4096 || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let rest = if let Some(after) = strip_prefix_ignore_ascii_case(trimmed, "https://") {
        after
    } else if let Some(after) = strip_prefix_ignore_ascii_case(trimmed, "http://") {
        after
    } else {
        return false;
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return false;
    }
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.starts_with('[') {
        return host_port.contains(']');
    }
    let host = match host_port.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        _ => host_port,
    };
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    host.eq_ignore_ascii_case("localhost") || host.contains('.')
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

fn looks_like_code(trimmed: &str) -> bool {
    if looks_like_json_block(trimmed) {
        return true;
    }
    if has_strong_code_starter(trimmed) {
        return true;
    }

    let mut line_count = 0usize;
    let mut has_indent = false;
    let mut has_semicolon = false;
    for line in trimmed.lines() {
        line_count += 1;
        if !has_indent && (line.starts_with("  ") || line.starts_with('\t')) {
            has_indent = true;
        }
        if !has_semicolon && line.trim_end().ends_with(';') {
            has_semicolon = true;
        }
        if line_count >= 2 && has_indent && has_semicolon {
            break;
        }
    }
    if line_count < 2 {
        return false;
    }

    let mut score = 0u8;
    if has_indent {
        score += 2;
    }
    if trimmed.contains('{') && trimmed.contains('}') {
        score += 1;
    }
    if has_semicolon {
        score += 1;
    }
    if ["=>", "->", "::", "===", "!==", "!=", "&&", "||", "//", "/*"]
        .iter()
        .any(|op| trimmed.contains(op))
    {
        score += 1;
    }
    if trimmed.contains('<') && trimmed.contains("</") {
        score += 1;
    }

    score >= 3
}

fn looks_like_json_block(trimmed: &str) -> bool {
    let is_obj = trimmed.starts_with('{') && trimmed.ends_with('}');
    let is_arr = trimmed.starts_with('[') && trimmed.ends_with(']');
    if !is_obj && !is_arr {
        return false;
    }
    if is_obj {
        trimmed.contains('"') && trimmed.contains(':')
    } else {
        trimmed.contains('{') && trimmed.contains('"') && trimmed.contains(':')
    }
}

fn has_strong_code_starter(trimmed: &str) -> bool {
    let first = trimmed.lines().next().unwrap_or_default().trim_start();
    const UNCONDITIONAL: &[&str] = &[
        "fn ",
        "pub fn ",
        "async fn ",
        "pub async fn ",
        "pub struct ",
        "struct ",
        "enum ",
        "impl ",
        "trait ",
        "function ",
        "export ",
        "class ",
        "interface ",
        "def ",
        "async def ",
        "package ",
        "#include ",
        "<!doctype",
        "#!/",
        "INSERT INTO ",
        "CREATE TABLE ",
    ];
    if UNCONDITIONAL.iter().any(|kw| {
        first
            .get(..kw.len())
            .is_some_and(|h| h.eq_ignore_ascii_case(kw))
    }) {
        return true;
    }

    // Inspect only a bounded prefix so multi-hundred-KB clipboard text never allocates uppercase copies.
    let prefix_end = trimmed.floor_char_boundary(256.min(trimmed.len()));
    let prefix = &trimmed[..prefix_end];
    let upper = prefix.to_ascii_uppercase();
    if (upper.starts_with("SELECT ") || upper.starts_with("DELETE "))
        && ([
            " WHERE ",
            " JOIN ",
            " ORDER BY ",
            " GROUP BY ",
            " LIMIT ",
            ";",
        ]
        .iter()
        .any(|tok| upper.contains(tok))
            || (upper.contains(" FROM ")
                && ((prefix.contains("SELECT ") && prefix.contains(" FROM "))
                    || (prefix.contains("DELETE ") && prefix.contains(" FROM "))
                    || prefix.contains('*')
                    || prefix.contains(',')
                    || prefix.contains('('))))
    {
        return true;
    }
    if upper.starts_with("UPDATE ")
        && (upper.contains(" SET ") && (upper.contains(" WHERE ") || upper.contains(';')))
    {
        return true;
    }

    if ["const ", "let ", "var ", "type "]
        .iter()
        .any(|kw| first.starts_with(kw))
        && (first.contains('=') || first.contains(':'))
    {
        return true;
    }

    if first.starts_with("use ") && ["::", ";", "{", "*"].iter().any(|tok| first.contains(tok)) {
        return true;
    }

    if first.starts_with("import ")
        && ([" from ", ";", "{", "*"]
            .iter()
            .any(|tok| first.contains(tok))
            || first
                .split_whitespace()
                .nth(1)
                .is_some_and(|w| w.contains('.') && !w.ends_with('.')))
    {
        return true;
    }

    false
}

#[cfg(test)]
#[path = "../../../tests/clipboard/classifier_tests.rs"]
mod tests;
