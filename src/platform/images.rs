use std::io::Cursor;

use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};

use crate::domain::errors::{err_detail, AppError, AppResult};

pub const MAX_INPUT_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_STORED_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub struct ProcessedImage {
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Decode, validate, resize and re-encode an uploaded image as JPEG.
pub fn process(bytes: &[u8]) -> AppResult<ProcessedImage> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(AppError::new("error.image_too_large"));
    }
    let format = image::guess_format(bytes).map_err(|_| AppError::new("error.image_invalid"))?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err(AppError::new("error.image_invalid"));
    }
    let decoded = image::load_from_memory_with_format(bytes, format)
        .map_err(|e| err_detail("error.image_invalid", e.to_string()))?;

    let (w, h) = decoded.dimensions();
    let scaled = if w > 512 || h > 512 {
        decoded.resize(512, 512, FilterType::Lanczos3)
    } else {
        decoded
    };
    let rgb = scaled.to_rgb8();
    let (out_w, out_h) = (rgb.width(), rgb.height());

    let mut quality = 82u8;
    loop {
        let mut out = Vec::new();
        let mut cursor = Cursor::new(&mut out);
        let encoder = JpegEncoder::new_with_quality(&mut cursor, quality);
        rgb.clone()
            .write_with_encoder(encoder)
            .map_err(|e| err_detail("error.image_invalid", e.to_string()))?;
        if out.len() <= MAX_STORED_BYTES || quality <= 40 {
            return Ok(ProcessedImage {
                mime_type: "image/jpeg".to_string(),
                bytes: out,
                width: out_w,
                height: out_h,
            });
        }
        quality = quality.saturating_sub(10);
    }
}

pub fn read_file(path: &std::path::Path) -> AppResult<Vec<u8>> {
    std::fs::read(path)
        .map_err(|e| err_detail("error.image_read", format!("{}: {e}", path.display())))
}

pub fn data_url(mime: &str, bytes: &[u8]) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{encoded}")
}

/// A small decoded thumbnail used by tests and previews.
#[allow(dead_code)]
pub fn decode_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image::load_from_memory(bytes)
        .ok()
        .map(|img| img.dimensions())
}

#[allow(dead_code)]
pub fn to_dynamic(bytes: &[u8]) -> Option<DynamicImage> {
    image::load_from_memory(bytes).ok()
}
