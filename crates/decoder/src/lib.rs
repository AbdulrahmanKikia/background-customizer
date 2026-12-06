//! Image decode for still wallpapers.
//!
//! Video decode arrives in a later milestone.

use std::path::Path;

use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageError, ImageFormat, Rgba};

/// How a still image is placed into a monitor-sized canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFit {
    /// Cover the canvas; crop overflow (default).
    Fill,
    /// Contain inside the canvas; letterbox.
    Fit,
    /// Distort to the exact canvas size.
    Stretch,
    /// Repeat the native-resolution image across the canvas.
    Tile,
    /// Place the native-resolution image in the center; letterbox or crop.
    Center,
}

/// RGBA8 pixels ready for a GPU texture upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn from_rgba8(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, String> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|count| count.checked_mul(4))
            .ok_or_else(|| "image dimensions overflow".to_string())?;
        if pixels.len() != expected {
            return Err(format!(
                "expected {expected} RGBA bytes, got {}",
                pixels.len()
            ));
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Scale with a cover fit so the image fills `target_width` x `target_height`.
    pub fn resized_to_cover(&self, target_width: u32, target_height: u32) -> Result<Self, String> {
        self.fitted_for(ImageFit::Fill, target_width, target_height)
    }

    /// Build a monitor-sized RGBA canvas using the requested fit mode.
    pub fn fitted_for(
        &self,
        fit: ImageFit,
        target_width: u32,
        target_height: u32,
    ) -> Result<Self, String> {
        if target_width == 0 || target_height == 0 {
            return Err("target size must be non-zero".to_string());
        }
        if self.width == 0 || self.height == 0 {
            return Err("source image size must be non-zero".to_string());
        }
        match fit {
            ImageFit::Fill => self.cover(target_width, target_height),
            ImageFit::Fit => self.contain(target_width, target_height),
            ImageFit::Stretch => self.stretch(target_width, target_height),
            ImageFit::Tile => self.tile(target_width, target_height),
            ImageFit::Center => self.center(target_width, target_height),
        }
    }

    fn as_dynamic(&self) -> Result<DynamicImage, String> {
        Ok(DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(self.width, self.height, self.pixels.clone())
                .ok_or_else(|| "RGBA buffer does not match the image size".to_string())?,
        ))
    }

    fn cover(&self, target_width: u32, target_height: u32) -> Result<Self, String> {
        if self.width == target_width && self.height == target_height {
            return Ok(self.clone());
        }
        let filled = self
            .as_dynamic()?
            .resize_to_fill(target_width, target_height, FilterType::Triangle);
        let rgba = filled.to_rgba8();
        Self::from_rgba8(rgba.width(), rgba.height(), rgba.into_raw())
    }

    fn stretch(&self, target_width: u32, target_height: u32) -> Result<Self, String> {
        if self.width == target_width && self.height == target_height {
            return Ok(self.clone());
        }
        let stretched = self
            .as_dynamic()?
            .resize_exact(target_width, target_height, FilterType::Triangle);
        let rgba = stretched.to_rgba8();
        Self::from_rgba8(rgba.width(), rgba.height(), rgba.into_raw())
    }

    fn contain(&self, target_width: u32, target_height: u32) -> Result<Self, String> {
        let source = self.as_dynamic()?;
        let fitted = source.resize(target_width, target_height, FilterType::Triangle);
        let mut canvas = image::RgbaImage::from_pixel(target_width, target_height, Rgba([0, 0, 0, 255]));
        let offset_x = (target_width.saturating_sub(fitted.width())) / 2;
        let offset_y = (target_height.saturating_sub(fitted.height())) / 2;
        imageops::overlay(&mut canvas, &fitted, i64::from(offset_x), i64::from(offset_y));
        Self::from_rgba8(canvas.width(), canvas.height(), canvas.into_raw())
    }

    fn center(&self, target_width: u32, target_height: u32) -> Result<Self, String> {
        let source = self.as_dynamic()?.to_rgba8();
        let mut canvas = image::RgbaImage::from_pixel(target_width, target_height, Rgba([0, 0, 0, 255]));
        let offset_x = (i64::from(target_width) - i64::from(self.width)) / 2;
        let offset_y = (i64::from(target_height) - i64::from(self.height)) / 2;
        imageops::overlay(&mut canvas, &source, offset_x, offset_y);
        Self::from_rgba8(canvas.width(), canvas.height(), canvas.into_raw())
    }

    fn tile(&self, target_width: u32, target_height: u32) -> Result<Self, String> {
        let source = self.as_dynamic()?.to_rgba8();
        let mut canvas = image::RgbaImage::new(target_width, target_height);
        let tile_w = self.width.max(1);
        let tile_h = self.height.max(1);
        let mut y = 0u32;
        while y < target_height {
            let mut x = 0u32;
            while x < target_width {
                imageops::overlay(&mut canvas, &source, i64::from(x), i64::from(y));
                x = x.saturating_add(tile_w);
                if x == 0 {
                    break;
                }
            }
            y = y.saturating_add(tile_h);
            if y == 0 {
                break;
            }
        }
        Self::from_rgba8(canvas.width(), canvas.height(), canvas.into_raw())
    }
}

/// Decode an image file into RGBA8.
pub fn decode_path(path: &Path) -> Result<RgbaImage, String> {
    let decoded = image::open(path).map_err(format_image_error)?;
    let rgba = decoded.to_rgba8();
    RgbaImage::from_rgba8(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Decode image bytes into RGBA8.
pub fn decode_bytes(bytes: &[u8]) -> Result<RgbaImage, String> {
    let decoded = image::load_from_memory(bytes).map_err(format_image_error)?;
    let rgba = decoded.to_rgba8();
    RgbaImage::from_rgba8(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Build a small PNG data URL suitable for the settings library grid.
pub fn thumbnail_data_url_from_bytes(bytes: &[u8], max_edge: u32) -> Result<String, String> {
    let image = decode_bytes(bytes)?;
    thumbnail_data_url(&image, max_edge)
}

/// Build a small PNG data URL from an image file.
pub fn thumbnail_data_url_from_path(path: &Path, max_edge: u32) -> Result<String, String> {
    let image = decode_path(path)?;
    thumbnail_data_url(&image, max_edge)
}

fn thumbnail_data_url(image: &RgbaImage, max_edge: u32) -> Result<String, String> {
    if max_edge == 0 {
        return Err("thumbnail size must be non-zero".to_string());
    }
    let longest = image.width.max(image.height).max(1);
    let scale = (max_edge as f32 / longest as f32).min(1.0);
    let width = ((image.width as f32) * scale).round().max(1.0) as u32;
    let height = ((image.height as f32) * scale).round().max(1.0) as u32;
    let source = DynamicImage::ImageRgba8(
        image::RgbaImage::from_raw(image.width, image.height, image.pixels.clone())
            .ok_or_else(|| "RGBA buffer does not match the image size".to_string())?,
    );
    let resized = source.resize_exact(width, height, FilterType::Triangle);
    let mut png = Vec::new();
    resized
        .write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|error| format!("failed to encode thumbnail: {error}"))?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png)
    ))
}

fn format_image_error(error: ImageError) -> String {
    format!("failed to decode image: {error}")
}

#[cfg(test)]
mod tests {
    use super::{decode_bytes, ImageFit, RgbaImage};
    use image::{ImageBuffer, ImageFormat, Rgb};

    fn solid(width: u32, height: u32, rgba: [u8; 4]) -> RgbaImage {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&rgba);
        }
        RgbaImage::from_rgba8(width, height, pixels).expect("solid")
    }

    fn pixel_at(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
        let index = ((y * image.width + x) * 4) as usize;
        [
            image.pixels[index],
            image.pixels[index + 1],
            image.pixels[index + 2],
            image.pixels[index + 3],
        ]
    }

    #[test]
    fn cover_resize_fills_the_target() {
        let image = solid(100, 50, [1, 2, 3, 255]);
        let fitted = image.resized_to_cover(40, 40).expect("resize");
        assert_eq!((fitted.width, fitted.height), (40, 40));
        assert_eq!(fitted.pixels.len(), 40 * 40 * 4);
    }

    #[test]
    fn fit_modes_produce_monitor_sized_canvases() {
        let image = solid(10, 6, [10, 20, 30, 255]);
        for fit in [
            ImageFit::Fill,
            ImageFit::Fit,
            ImageFit::Stretch,
            ImageFit::Tile,
            ImageFit::Center,
        ] {
            let canvas = image.fitted_for(fit, 20, 20).expect("fit");
            assert_eq!((canvas.width, canvas.height), (20, 20), "{fit:?}");
        }
        let contained = image.fitted_for(ImageFit::Fit, 20, 20).expect("contain");
        assert_eq!(pixel_at(&contained, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel_at(&contained, 10, 10), [10, 20, 30, 255]);
        let centered = image.fitted_for(ImageFit::Center, 20, 20).expect("center");
        assert_eq!(pixel_at(&centered, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel_at(&centered, 10, 10), [10, 20, 30, 255]);
        let tiled = image.fitted_for(ImageFit::Tile, 20, 12).expect("tile");
        assert_eq!(pixel_at(&tiled, 0, 0), [10, 20, 30, 255]);
        assert_eq!(pixel_at(&tiled, 10, 0), [10, 20, 30, 255]);
        assert_eq!(pixel_at(&tiled, 0, 6), [10, 20, 30, 255]);
    }

    #[test]
    fn decode_bytes_reads_a_png() {
        let rgb: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_pixel(2, 2, Rgb([255, 0, 0]));
        let mut bytes = Vec::new();
        rgb.write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png)
            .expect("encode");
        let image = decode_bytes(&bytes).expect("png");
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(&image.pixels[..4], &[255, 0, 0, 255]);
    }
}
