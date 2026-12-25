use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

/// Asset path for the largest (256x256 PNG) brand icon extracted from `asserts/WinNotch.ico`.
pub(crate) const WINNOTCH_BRAND_ICON_PATH: &str = "icons/winnotch-brand.png";

const WINNOTCH_BRAND_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/winnotch-brand.png"));

icon_assets!(
    ExtraIcons,
    [
        Trash,
        Pin,
        PinOff,
        Plus,
        Minus,
        Check,
        ChevronUp,
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        StickyNote,
        FileLock,
        LockOpen,
        OctagonX,
        Images,
        ClipboardPaste,
        Keyboard,
        Shield,
        Monitor,
        Scaling,
        LogOut,
        Bug,
        PanelRightClose,
        Tag,
        Eye
    ]
);

/// Asset source exposing GPUI Kit's default bundle plus extra Lucide icons used by WinNotch.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == WINNOTCH_BRAND_ICON_PATH {
            return Ok(Some(Cow::Borrowed(WINNOTCH_BRAND_PNG)));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut list = Assets.list(path)?;
        for extra in ExtraIcons.list(path)? {
            if !list.contains(&extra) {
                list.push(extra);
            }
        }
        let brand = SharedString::from(WINNOTCH_BRAND_ICON_PATH);
        if path.is_empty() && !list.contains(&brand) {
            list.push(brand);
        }
        Ok(list)
    }
}
