use blackhole::FileCategory;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName};
use gpui_kit::{
    AnyElement, App, IntoElement, ObjectFit, ParentElement as _, Styled as _, StyledImage as _,
    div, img, px, rgba,
};
use launcher::{ResultKind, SearchResult, SystemCommand};

use super::icon_cache::AppIconCache;

const BADGE_SIZE: f32 = 30.0;
const REAL_ICON_SIZE: f32 = 24.0;

#[derive(Clone, Copy)]
struct BadgeStyle {
    bg: u32,
    border: u32,
    fg: u32,
}

impl BadgeStyle {
    const fn new(bg: u32, border: u32, fg: u32) -> Self {
        Self { bg, border, fg }
    }
}

const APP_FALLBACK: BadgeStyle = BadgeStyle::new(0x2563_EB1A, 0x2563_EB33, 0x2563_EBFF);
const FILE_FOLDER: BadgeStyle = BadgeStyle::new(0xD977_061A, 0xD977_0633, 0xD977_06FF);
const FILE_IMAGE: BadgeStyle = BadgeStyle::new(0xDB27_771A, 0xDB27_7733, 0xDB27_77FF);
const FILE_CODE: BadgeStyle = BadgeStyle::new(0x0596_691A, 0x0596_6933, 0x0596_69FF);
const FILE_ARCHIVE: BadgeStyle = BadgeStyle::new(0xEA58_0C1A, 0xEA58_0C33, 0xEA58_0CFF);
const FILE_DOC: BadgeStyle = BadgeStyle::new(0x0284_C71A, 0x0284_C733, 0x0284_C7FF);
const FILE_OTHER: BadgeStyle = BadgeStyle::new(0x4755_6918, 0x4755_6930, 0x4755_69FF);

const CLIP_COLOR_FALLBACK: BadgeStyle = BadgeStyle::new(0x7C3A_ED1A, 0x7C3A_ED33, 0x7C3A_EDFF);
const CLIP_LINK: BadgeStyle = BadgeStyle::new(0x0891_B21A, 0x0891_B233, 0x0891_B2FF);
const CLIP_CODE: BadgeStyle = BadgeStyle::new(0x0D94_881A, 0x0D94_8833, 0x0D94_88FF);
const CLIP_IMAGE: BadgeStyle = BadgeStyle::new(0x4F46_E51A, 0x4F46_E533, 0x4F46_E5FF);
const CLIP_TEXT: BadgeStyle = BadgeStyle::new(0x16A3_4A1A, 0x16A3_4A33, 0x16A3_4AFF);

const SYS_LOCK: BadgeStyle = BadgeStyle::new(0xE11D_481A, 0xE11D_4833, 0xE11D_48FF);
const SYS_SLEEP: BadgeStyle = BadgeStyle::new(0x4F46_E51A, 0x4F46_E533, 0x4F46_E5FF);
const SYS_SETTINGS: BadgeStyle = BadgeStyle::new(0x0284_C71A, 0x0284_C733, 0x0284_C7FF);
const SYS_TASK_MGR: BadgeStyle = BadgeStyle::new(0x0596_691A, 0x0596_6933, 0x0596_69FF);
const SYS_TERMINAL: BadgeStyle = BadgeStyle::new(0x7C3A_ED1A, 0x7C3A_ED33, 0x7C3A_EDFF);
const SYS_RECYCLE: BadgeStyle = BadgeStyle::new(0xEA58_0C1A, 0xEA58_0C33, 0xEA58_0CFF);
const SYS_REFRESH: BadgeStyle = BadgeStyle::new(0x0891_B21A, 0x0891_B233, 0x0891_B2FF);
const SYS_UNPIN: BadgeStyle = BadgeStyle::new(0x0284_C71A, 0x0284_C733, 0x0284_C7FF);
const SYS_DEFAULT: BadgeStyle = BadgeStyle::new(0x4755_6918, 0x4755_6930, 0x4755_69FF);

/// Renders a real extracted app icon (when cached) or a tinted category badge with distinct palette.
pub(super) fn render_leading_badge(
    item: &SearchResult,
    icon_cache: &mut AppIconCache,
    cx: &App,
) -> AnyElement {
    let radius = cx.theme().radius;

    if item.kind == ResultKind::App
        && let Some(image) = item.path.as_deref().and_then(|path| icon_cache.get(path))
    {
        return div()
            .w(px(BADGE_SIZE))
            .h(px(BADGE_SIZE))
            .flex_shrink_0()
            .rounded(radius)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(image.to_source())
                    .w(px(REAL_ICON_SIZE))
                    .h(px(REAL_ICON_SIZE))
                    .object_fit(ObjectFit::Contain)
                    .with_fallback(move || {
                        tinted_badge(IconName::LayoutDashboard, APP_FALLBACK, radius)
                    }),
            )
            .into_any_element();
    }

    if item.kind == ResultKind::Clipboard
        && let Some([r, g, b, a]) = item.meta.color_rgba
    {
        let color_u32 = u32::from_be_bytes([r, g, b, a]);
        return div()
            .w(px(BADGE_SIZE))
            .h(px(BADGE_SIZE))
            .flex_shrink_0()
            .rounded(radius)
            .border_1()
            .border_color(rgba(0x0F17_2A26))
            .bg(rgba(color_u32))
            .into_any_element();
    }

    let (icon, style) = match item.kind {
        ResultKind::App => (IconName::LayoutDashboard, APP_FALLBACK),
        ResultKind::File => file_badge(item),
        ResultKind::Clipboard => clipboard_badge(item.meta.clipboard_kind.as_deref()),
        ResultKind::System => system_badge(item.meta.system_cmd),
    };

    tinted_badge(icon, style, radius)
}

fn file_badge(item: &SearchResult) -> (IconName, BadgeStyle) {
    let ext = item
        .path
        .as_deref()
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str());
    match FileCategory::from_metadata(item.meta.is_dir, ext) {
        FileCategory::Folder => (IconName::Folder, FILE_FOLDER),
        FileCategory::Image => (IconName::Frame, FILE_IMAGE),
        FileCategory::Code => (IconName::SquareTerminal, FILE_CODE),
        FileCategory::Archive => (IconName::Inbox, FILE_ARCHIVE),
        FileCategory::Document => (IconName::FileText, FILE_DOC),
        FileCategory::Other => (IconName::File, FILE_OTHER),
    }
}

fn clipboard_badge(kind: Option<&str>) -> (IconName, BadgeStyle) {
    match kind {
        Some("color") => (IconName::Palette, CLIP_COLOR_FALLBACK),
        Some("link") => (IconName::Globe, CLIP_LINK),
        Some("code") => (IconName::SquareTerminal, CLIP_CODE),
        Some("image") => (IconName::Frame, CLIP_IMAGE),
        _ => (IconName::Copy, CLIP_TEXT),
    }
}

fn system_badge(cmd: Option<SystemCommand>) -> (IconName, BadgeStyle) {
    match cmd {
        Some(SystemCommand::LockScreen) => (IconName::Ban, SYS_LOCK),
        Some(SystemCommand::Sleep) => (IconName::Moon, SYS_SLEEP),
        Some(SystemCommand::OpenSettings) => (IconName::Settings, SYS_SETTINGS),
        Some(SystemCommand::OpenTaskManager) => (IconName::Cpu, SYS_TASK_MGR),
        Some(SystemCommand::OpenTerminal) => (IconName::SquareTerminal, SYS_TERMINAL),
        Some(SystemCommand::EmptyRecycleBin) => (IconName::Delete, SYS_RECYCLE),
        Some(SystemCommand::RefreshAppIndex) => (IconName::RefreshCw, SYS_REFRESH),
        Some(SystemCommand::UnpinAllWindows) => (IconName::WindowRestore, SYS_UNPIN),
        Some(SystemCommand::OpenWinNotchSettings) => (IconName::Settings2, SYS_SETTINGS),
        None => (IconName::Info, SYS_DEFAULT),
    }
}

fn tinted_badge(icon: IconName, style: BadgeStyle, radius: gpui_kit::Pixels) -> AnyElement {
    div()
        .w(px(BADGE_SIZE))
        .h(px(BADGE_SIZE))
        .flex_shrink_0()
        .rounded(radius)
        .bg(rgba(style.bg))
        .border_1()
        .border_color(rgba(style.border))
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::new(icon).size_4().text_color(rgba(style.fg)))
        .into_any_element()
}
