use super::TrayIconImage;

/// Catches dropping the length check in `TrayIconImage::from_rgba`: a backend then walks
/// `width * height` pixels over a shorter buffer and either panics on the slice or hands the
/// shell a picture made of whatever bytes follow it.
#[test]
fn a_buffer_shorter_than_the_size_is_refused() {
    // 2x2 needs 16 bytes; 12 is one pixel short.
    assert!(TrayIconImage::from_rgba(2, 2, vec![0u8; 12]).is_err());
    assert!(TrayIconImage::from_rgba(2, 2, vec![0u8; 16]).is_ok());
}

/// Catches accepting a zero-sized image: Windows then builds a 0x0 bitmap, `CreateIconIndirect`
/// fails, and the icon silently falls back to the default picture the caller did not ask for.
#[test]
fn a_zero_sized_image_is_refused() {
    assert!(TrayIconImage::from_rgba(0, 4, Vec::<u8>::new()).is_err());
}

/// Catches `from_bytes` decoding into the wrong channel order or size: one red, opaque PNG pixel
/// must come out as exactly `[255, 0, 0, 255]`.
#[test]
fn a_png_decodes_to_straight_rgba() {
    // A 1x1 PNG of opaque pure red, encoded outside this crate (Python's zlib and crc32) so the
    // oracle does not go through the decoder under test.
    const RED_PIXEL_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let image = TrayIconImage::from_bytes(RED_PIXEL_PNG).expect("valid png");
    assert_eq!((image.width(), image.height()), (1, 1));
    assert_eq!(image.rgba(), &[255, 0, 0, 255]);
}
