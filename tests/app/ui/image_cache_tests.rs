use super::*;

#[test]
fn detects_common_image_formats_from_magic_bytes() {
    assert_eq!(
        detect_image_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00]),
        Some(ImageFormat::Png)
    );
    assert_eq!(
        detect_image_format(&[0xFF, 0xD8, 0xFF, 0xE0]),
        Some(ImageFormat::Jpeg)
    );
    assert_eq!(
        detect_image_format(b"RIFF\x00\x00\x00\x00WEBP"),
        Some(ImageFormat::Webp)
    );
    assert_eq!(detect_image_format(b"GIF89a..."), Some(ImageFormat::Gif));
    assert_eq!(detect_image_format(b"BM\x00\x00"), Some(ImageFormat::Bmp));
    assert_eq!(detect_image_format(b"unknown"), None);
}

#[test]
fn downsamples_oversized_png_within_max_side() {
    let img = image::RgbaImage::from_pixel(400, 200, image::Rgba([20, 120, 240, 255]));
    let mut raw = Vec::new();
    PngEncoder::new(&mut raw)
        .write_image(img.as_raw(), 400, 200, ColorType::Rgba8.into())
        .expect("encode test png");

    let (fmt, out) = downsample_if_needed(ImageFormat::Png, raw, 100);
    assert_eq!(fmt, ImageFormat::Png);
    let decoded = image::load_from_memory(&out).expect("decode resized png");
    assert!(decoded.width() <= 100 && decoded.height() <= 100);
    assert_eq!(decoded.width(), 100);
    assert_eq!(decoded.height(), 50);
}
