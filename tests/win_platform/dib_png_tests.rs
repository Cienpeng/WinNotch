use super::*;

#[test]
fn round_trips_32bit_zero_alpha_dib_to_opaque_png_and_back() {
    // 2x1 32-bit bottom-up DIB with alpha=0 (typical GDI screenshot output)
    let mut dib = Vec::new();
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&2i32.to_le_bytes());
    dib.extend_from_slice(&1i32.to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&BI_RGB.to_le_bytes());
    dib.extend_from_slice(&8u32.to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]);
    // BGR0 for pixel 0 (red) and pixel 1 (blue)
    dib.extend_from_slice(&[0x00, 0x00, 0xFF, 0x00]);
    dib.extend_from_slice(&[0xFF, 0x00, 0x00, 0x00]);

    let (png, w, h) = dib_to_png(&dib).expect("dib_to_png succeeds");
    assert_eq!((w, h), (2, 1));
    assert_eq!(png_dimensions(&png), Some((2, 1)));

    let decoded = image::load_from_memory_with_format(&png, ImageFormat::Png)
        .expect("valid PNG")
        .to_rgba8();
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 255]);

    let rebuilt_dib = png_to_dib(&png).expect("png_to_dib succeeds");
    assert_eq!(rebuilt_dib.len(), 40 + 8);
    assert_eq!(&rebuilt_dib[40..44], &[0x00, 0x00, 0xFF, 0xFF]);
    assert_eq!(&rebuilt_dib[44..48], &[0xFF, 0x00, 0x00, 0xFF]);
}

#[test]
fn decodes_24bit_padded_dib_to_png() {
    // 1x2 top-down 24-bit DIB (stride 4 bytes per row)
    let mut dib = Vec::new();
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&1i32.to_le_bytes());
    dib.extend_from_slice(&(-2i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&24u16.to_le_bytes());
    dib.extend_from_slice(&BI_RGB.to_le_bytes());
    dib.extend_from_slice(&8u32.to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]);
    dib.extend_from_slice(&[0x10, 0x20, 0x30, 0x00]); // row 0 BGR + pad
    dib.extend_from_slice(&[0x40, 0x50, 0x60, 0x00]); // row 1 BGR + pad

    let (png, w, h) = dib_to_png(&dib).expect("24-bit dib_to_png");
    assert_eq!((w, h), (1, 2));
    let decoded = image::load_from_memory_with_format(&png, ImageFormat::Png)
        .expect("valid PNG")
        .to_rgba8();
    assert_eq!(decoded.get_pixel(0, 0).0, [0x30, 0x20, 0x10, 0xFF]);
    assert_eq!(decoded.get_pixel(0, 1).0, [0x60, 0x50, 0x40, 0xFF]);
}

#[test]
fn bitfields_40_and_52_byte_32bit_dib_treats_alpha_as_opaque() {
    // 40-byte BITMAPINFOHEADER + 12-byte BI_BITFIELDS RGB masks (no alpha mask exists).
    let mut dib40 = Vec::new();
    dib40.extend_from_slice(&40u32.to_le_bytes());
    dib40.extend_from_slice(&2i32.to_le_bytes());
    dib40.extend_from_slice(&1i32.to_le_bytes());
    dib40.extend_from_slice(&1u16.to_le_bytes());
    dib40.extend_from_slice(&32u16.to_le_bytes());
    dib40.extend_from_slice(&BI_BITFIELDS.to_le_bytes());
    dib40.extend_from_slice(&8u32.to_le_bytes());
    dib40.extend_from_slice(&[0u8; 16]);
    // R, G, B masks
    dib40.extend_from_slice(&0x00FF_0000_u32.to_le_bytes());
    dib40.extend_from_slice(&0x0000_FF00_u32.to_le_bytes());
    dib40.extend_from_slice(&0x0000_00FF_u32.to_le_bytes());
    // Pixel 0 has garbage byte 0x10 in top byte; Pixel 1 has 0x00. Both must decode opaque.
    dib40.extend_from_slice(&[0x00, 0x00, 0xFF, 0x10]);
    dib40.extend_from_slice(&[0xFF, 0x00, 0x00, 0x00]);

    let (png, w, h) = dib_to_png(&dib40).expect("40-byte BI_BITFIELDS dib_to_png");
    assert_eq!((w, h), (2, 1));
    let decoded = image::load_from_memory_with_format(&png, ImageFormat::Png)
        .expect("valid PNG")
        .to_rgba8();
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 255]);
}

#[test]
fn png_to_dib_rejects_oversized_png_before_decoding() {
    // Minimal fake PNG header claiming 16384x16384 (~1 GiB raw > MAX_RAW_PIXEL_BYTES).
    let mut fake_png = Vec::new();
    fake_png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    fake_png.extend_from_slice(&13u32.to_be_bytes());
    fake_png.extend_from_slice(b"IHDR");
    fake_png.extend_from_slice(&16_384u32.to_be_bytes());
    fake_png.extend_from_slice(&16_384u32.to_be_bytes());
    fake_png.extend_from_slice(&[8, 6, 0, 0, 0]);

    let err = png_to_dib(&fake_png).expect_err("oversized PNG must be rejected before decode");
    assert!(err.to_string().contains("safety limit"));
}
