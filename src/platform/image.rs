//! Platform-neutral PNG codec used by native providers.
//!
//! Provider modules must not depend on the Linux Cairo editor surface. This
//! small codec keeps file interchange available on Windows and macOS while
//! preserving the shared RGBA contract.

use super::core::{PixelBuffer, PlatformError};
use std::path::Path;

/// Convert Cairo's little-endian BGRA bytes to the platform contract's RGBA
/// order before handing pixels to a provider or PNG encoder.
pub fn bgra_to_rgba(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
}

pub fn load_png(path: &Path) -> Result<PixelBuffer, PlatformError> {
    // Clipboard and portal hand-offs use temporary files without a suffix.
    // Decode the contract's PNG format explicitly instead of asking the image
    // crate to infer it from the path.
    let bytes =
        std::fs::read(path).map_err(|error| PlatformError::Unavailable(error.to_string()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|error| PlatformError::Unavailable(error.to_string()))?
        .into_rgba8();
    PixelBuffer::new(image.width(), image.height(), image.into_raw())
}

pub fn save_png(image: &PixelBuffer, path: &Path) -> Result<(), PlatformError> {
    let buffer = image::RgbaImage::from_raw(image.width, image.height, image.rgba.clone())
        .ok_or(PlatformError::InvalidData("invalid RGBA image dimensions"))?;
    buffer
        // Providers often use an unnamed temporary file for clipboard
        // hand-off.  `save` infers the encoder from the path extension and
        // therefore fails for those files even though the contract is PNG.
        // Select the format explicitly so every output path behaves the same.
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|error| PlatformError::Unavailable(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_png_without_requiring_a_file_extension() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("clipboard");
        let pixels = PixelBuffer::new(1, 1, vec![1, 2, 3, 255]).unwrap();

        save_png(&pixels, &path).unwrap();
        let decoded = load_png(&path).unwrap();
        assert_eq!(decoded, pixels);
    }

    #[test]
    fn converts_cairo_bgra_to_contract_rgba() {
        let mut pixels = vec![3, 2, 1, 255, 6, 5, 4, 255];
        bgra_to_rgba(&mut pixels);
        assert_eq!(pixels, [1, 2, 3, 255, 4, 5, 6, 255]);
    }
}
