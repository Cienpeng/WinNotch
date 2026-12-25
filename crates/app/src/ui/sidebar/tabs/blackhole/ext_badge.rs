use std::path::Path;

use gpui_kit::component::{ActiveTheme as _, Icon, IconName};
use gpui_kit::{
    App, FontWeight, Hsla, IntoElement, ParentElement as _, Styled as _, div, px, rgba,
};

/// Semantic file type palette buckets for File Blackhole extension badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BadgeTone {
    Folder,
    Image,
    Archive,
    Pdf,
    Doc,
    Sheet,
    Code,
    Media,
    Executable,
    Other,
}

/// Resolved badge specification derived purely from `is_dir` and path extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExtBadgeSpec {
    pub(super) is_dir: bool,
    pub(super) label: String,
    pub(super) tone: BadgeTone,
}

/// Pure parser mapping `(is_dir, path)` into an adaptive uppercase suffix label and semantic tone.
pub(super) fn resolve_ext_badge(is_dir: bool, path: &Path) -> ExtBadgeSpec {
    if is_dir {
        return ExtBadgeSpec {
            is_dir: true,
            label: String::new(),
            tone: BadgeTone::Folder,
        };
    }

    let raw_ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let Some(ext) = raw_ext else {
        return ExtBadgeSpec {
            is_dir: false,
            label: "FILE".to_owned(),
            tone: BadgeTone::Other,
        };
    };

    let tone = classify_tone(&ext);
    let label = format_ext_label(&ext);
    ExtBadgeSpec {
        is_dir: false,
        label,
        tone,
    }
}

fn classify_tone(ext: &str) -> BadgeTone {
    match ext {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" => BadgeTone::Image,
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" => BadgeTone::Archive,
        "pdf" => BadgeTone::Pdf,
        "doc" | "docx" | "md" | "markdown" | "txt" | "rtf" | "ppt" | "pptx" | "epub" => {
            BadgeTone::Doc
        }
        "xls" | "xlsx" | "csv" => BadgeTone::Sheet,
        "rs" | "ts" | "tsx" | "js" | "jsx" | "go" | "py" | "json" | "toml" | "yml" | "yaml"
        | "html" | "css" | "c" | "cpp" | "h" | "hpp" | "java" | "cs" | "sql" | "xml" | "sh" => {
            BadgeTone::Code
        }
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" => {
            BadgeTone::Media
        }
        "exe" | "msi" | "bat" | "cmd" | "ps1" => BadgeTone::Executable,
        _ => BadgeTone::Other,
    }
}

fn format_ext_label(ext: &str) -> String {
    match ext {
        "jpeg" => "JPG".to_owned(),
        "markdown" => "MD".to_owned(),
        "yaml" => "YML".to_owned(),
        "docx" => "DOCX".to_owned(),
        "xlsx" => "XLSX".to_owned(),
        "pptx" => "PPTX".to_owned(),
        "typescript" => "TS".to_owned(),
        "javascript" => "JS".to_owned(),
        "python" => "PY".to_owned(),
        other => other
            .chars()
            .take(4)
            .collect::<String>()
            .to_ascii_uppercase(),
    }
}

/// Returns `(background, foreground, border)` colors tuned for high readability in light & dark mode.
fn badge_colors(tone: BadgeTone, is_dark: bool) -> (Hsla, Hsla, Hsla) {
    let (bg, fg, border): (u32, u32, u32) = if is_dark {
        match tone {
            BadgeTone::Folder => (0xF59E_0B33, 0xFCD3_4DFF, 0xF59E_0B4D),
            BadgeTone::Image => (0x3B82_F633, 0x93C5_FDFF, 0x3B82_F64D),
            BadgeTone::Archive => (0xF973_1633, 0xFDBA_74FF, 0xF973_164D),
            BadgeTone::Pdf => (0xEF44_4433, 0xFCA5_A5FF, 0xEF44_444D),
            BadgeTone::Doc => (0x6366_F133, 0xA5B4_FCFF, 0x6366_F14D),
            BadgeTone::Sheet => (0x22C5_5E33, 0x86EF_ACFF, 0x22C5_5E4D),
            BadgeTone::Code => (0xA855_F733, 0xD8B4_FEFF, 0xA855_F74D),
            BadgeTone::Media => (0xF43F_5E33, 0xFDA4_AFFF, 0xF43F_5E4D),
            BadgeTone::Executable => (0x94A3_B833, 0xCBD5_E1FF, 0x94A3_B84D),
            BadgeTone::Other => (0xA1A1_AA2B, 0xD4D4_D8FF, 0xA1A1_AA40),
        }
    } else {
        match tone {
            BadgeTone::Folder => (0xFEF3_C7FF, 0xB453_09FF, 0xFDE6_8AFF),
            BadgeTone::Image => (0xDBEA_FEFF, 0x1D4E_D8FF, 0xBFDB_FEFF),
            BadgeTone::Archive => (0xFFED_D5FF, 0xC241_0CFF, 0xFED7_AAFF),
            BadgeTone::Pdf => (0xFEE2_E2FF, 0xB91C_1CFF, 0xFECA_CAFF),
            BadgeTone::Doc => (0xE0E7_FFFF, 0x4338_CAFF, 0xC7D2_FEFF),
            BadgeTone::Sheet => (0xDCFC_E7FF, 0x1580_3DFF, 0xBBF7_D0FF),
            BadgeTone::Code => (0xF3E8_FFFF, 0x7E22_CEFF, 0xE9D5_FFFF),
            BadgeTone::Media => (0xFFE4_E6FF, 0xBE12_3CFF, 0xFECD_D3FF),
            BadgeTone::Executable => (0xE2E8_F0FF, 0x3341_55FF, 0xCBD5_E1FF),
            BadgeTone::Other => (0xF4F4_F5FF, 0x5252_5BFF, 0xE4E4_E7FF),
        }
    };
    (rgba(bg).into(), rgba(fg).into(), rgba(border).into())
}

/// Renders the compact `32px × 32px` adaptive file extension or folder badge.
pub(super) fn render_ext_badge(
    is_dir: bool,
    path: &Path,
    exists: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let spec = resolve_ext_badge(is_dir, path);
    let (bg, fg, border) = badge_colors(spec.tone, cx.theme().is_dark());
    let text_px = if spec.label.chars().count() >= 4 {
        px(8.5)
    } else {
        px(10.0)
    };

    let mut badge = div()
        .w(px(32.0))
        .h(px(32.0))
        .flex_shrink_0()
        .rounded(px(8.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center();

    if !exists {
        badge = badge.opacity(0.6);
    }

    if spec.is_dir {
        badge.child(Icon::new(IconName::Folder).size(px(16.0)).text_color(fg))
    } else {
        badge.child(
            div()
                .text_size(text_px)
                .line_height(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(fg)
                .child(spec.label),
        )
    }
}

#[cfg(test)]
#[path = "../../../../../../../tests/app/ext_badge_tests.rs"]
mod tests;
