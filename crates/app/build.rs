use std::path::PathBuf;

const APP_ICON_PATH: &str = "../../asserts/WinNotch.ico";
const BRAND_PNG_FILENAME: &str = "winnotch-brand.png";

fn main() {
    println!("cargo:rerun-if-changed={APP_ICON_PATH}");
    extract_brand_png();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon(APP_ICON_PATH);
    res.set("ProductName", "WinNotch");
    res.set("FileDescription", "WinNotch");
    if let Err(err) = res.compile() {
        eprintln!("failed to compile Windows icon resource ({APP_ICON_PATH}): {err}");
        std::process::exit(1);
    }
}

fn extract_brand_png() {
    let ico_bytes = match std::fs::read(APP_ICON_PATH) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("failed to read icon ({APP_ICON_PATH}): {err}");
            std::process::exit(1);
        }
    };
    let Some(png_bytes) = largest_ico_png(&ico_bytes) else {
        eprintln!("no embedded PNG frame found in {APP_ICON_PATH}");
        std::process::exit(1);
    };
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR must be set"));
    let out_path = out_dir.join(BRAND_PNG_FILENAME);
    if let Err(err) = std::fs::write(&out_path, png_bytes) {
        eprintln!("failed to write brand PNG ({}): {err}", out_path.display());
        std::process::exit(1);
    }
}

fn largest_ico_png(ico: &[u8]) -> Option<&[u8]> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > ico.len() {
            break;
        }
        let width = match ico[off] {
            0 => 256u32,
            v => u32::from(v),
        };
        let height = match ico[off + 1] {
            0 => 256u32,
            v => u32::from(v),
        };
        let size = u32::from_le_bytes(ico[off + 8..off + 12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(ico[off + 12..off + 16].try_into().ok()?) as usize;
        let end = offset.checked_add(size)?;
        let slice = ico.get(offset..end)?;
        if !slice.starts_with(b"\x89PNG\r\n\x1a\n") {
            continue;
        }
        let area = width.saturating_mul(height);
        if best.is_none_or(|(best_area, _)| area > best_area) {
            best = Some((area, slice));
        }
    }
    best.map(|(_, slice)| slice)
}
