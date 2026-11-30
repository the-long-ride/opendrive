//! Shared decoder with caller-specific dimension and allocation limits.

pub(crate) fn decode_bounded(
    bytes: &[u8],
    max_side: u32,
    max_mib: u64,
) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(max_mib * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}
