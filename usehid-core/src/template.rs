//! Normalized grayscale template matching for PNG screenshots.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Cursor;

pub const MAX_TEMPLATE_PIXELS: u64 = 16_000_000;
pub const MAX_SOURCE_PIXELS: u64 = 64_000_000;
pub const MAX_CANDIDATES: usize = 100_000;
pub const MAX_TEMPLATE_PIXEL_VISITS: u64 = 500_000_000;

/// An 8-bit grayscale image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrayImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl GrayImage {
    pub fn from_grayscale(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidAction(
                "Image width and height must be greater than zero".into(),
            ));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| Error::ScreenshotFailed("Image dimensions are too large".into()))?;
        if pixels.len() != expected {
            return Err(Error::InvalidAction(format!(
                "Grayscale buffer has {} bytes; expected {expected}",
                pixels.len()
            )));
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn from_png(bytes: &[u8]) -> Result<Self> {
        Self::from_png_with_limit(bytes, MAX_SOURCE_PIXELS)
    }

    pub fn from_png_with_limit(bytes: &[u8], max_pixels: u64) -> Result<Self> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let decode_bytes = usize::try_from(max_pixels)
            .ok()
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| Error::ScreenshotFailed("PNG decoder limit is too large".into()))?;
        decoder.set_limits(png::Limits {
            bytes: decode_bytes,
        });
        let mut reader = decoder
            .read_info()
            .map_err(|error| Error::ScreenshotFailed(format!("PNG decode failed: {error}")))?;
        let (width, height) = {
            let info = reader.info();
            (info.width, info.height)
        };
        if u64::from(width) * u64::from(height) > max_pixels {
            return Err(Error::InvalidAction(format!(
                "PNG has more than {max_pixels} pixels"
            )));
        }
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(reader.output_buffer_size())
            .map_err(|error| Error::ScreenshotFailed(format!("PNG allocation failed: {error}")))?;
        buffer.resize(reader.output_buffer_size(), 0);
        let info = reader
            .next_frame(&mut buffer)
            .map_err(|error| Error::ScreenshotFailed(format!("PNG decode failed: {error}")))?;
        if info.bit_depth != png::BitDepth::Eight {
            return Err(Error::ScreenshotFailed(format!(
                "Unsupported PNG bit depth: {:?}",
                info.bit_depth
            )));
        }
        let bytes = &buffer[..info.buffer_size()];
        let channels = match info.color_type {
            png::ColorType::Grayscale => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            png::ColorType::Indexed => {
                return Err(Error::ScreenshotFailed(
                    "Indexed PNG was not expanded by the decoder".into(),
                ))
            }
        };
        let pixel_count = (info.width as usize)
            .checked_mul(info.height as usize)
            .ok_or_else(|| Error::ScreenshotFailed("Image dimensions are too large".into()))?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(pixel_count).map_err(|error| {
            Error::ScreenshotFailed(format!("Image allocation failed: {error}"))
        })?;

        for pixel in bytes.chunks_exact(channels) {
            let gray = match info.color_type {
                png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha => pixel[0],
                png::ColorType::Rgb | png::ColorType::Rgba => {
                    ((77 * u32::from(pixel[0])
                        + 150 * u32::from(pixel[1])
                        + 29 * u32::from(pixel[2])
                        + 128)
                        >> 8) as u8
                }
                png::ColorType::Indexed => unreachable!(),
            };
            pixels.push(gray);
        }
        Self::from_grayscale(info.width, info.height, pixels)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    fn row(&self, y: u32) -> &[u8] {
        let start = y as usize * self.width as usize;
        &self.pixels[start..start + self.width as usize]
    }

    fn pixel_count(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    fn resized(&self, width: u32, height: u32) -> Result<Self> {
        if width == self.width && height == self.height {
            return Ok(self.clone());
        }
        let pixel_count = usize::try_from(u64::from(width) * u64::from(height))
            .map_err(|_| Error::InvalidAction("Scaled image is too large".into()))?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(pixel_count).map_err(|error| {
            Error::InvalidAction(format!("Scaled image allocation failed: {error}"))
        })?;
        for y in 0..height {
            let source_y = ((f64::from(y) + 0.5) * f64::from(self.height) / f64::from(height)
                - 0.5)
                .clamp(0.0, f64::from(self.height - 1));
            let y0 = source_y.floor() as u32;
            let y1 = (y0 + 1).min(self.height - 1);
            let fy = source_y - f64::from(y0);
            for x in 0..width {
                let source_x = ((f64::from(x) + 0.5) * f64::from(self.width) / f64::from(width)
                    - 0.5)
                    .clamp(0.0, f64::from(self.width - 1));
                let x0 = source_x.floor() as u32;
                let x1 = (x0 + 1).min(self.width - 1);
                let fx = source_x - f64::from(x0);
                let top = f64::from(self.pixels[(y0 * self.width + x0) as usize]) * (1.0 - fx)
                    + f64::from(self.pixels[(y0 * self.width + x1) as usize]) * fx;
                let bottom = f64::from(self.pixels[(y1 * self.width + x0) as usize]) * (1.0 - fx)
                    + f64::from(self.pixels[(y1 * self.width + x1) as usize]) * fx;
                pixels.push((top * (1.0 - fy) + bottom * fy).round() as u8);
            }
        }
        Self::from_grayscale(width, height, pixels)
    }
}

/// Best template location in source-image pixel coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateMatch {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub score: f64,
}

/// Find the best normalized cross-correlation match at or above `threshold`.
///
/// Matching is single-scale and exhaustive. Ties keep the topmost, then leftmost location.
pub fn find_template(
    image: &GrayImage,
    template: &GrayImage,
    threshold: f64,
) -> Result<Option<TemplateMatch>> {
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return Err(Error::InvalidAction(
            "Template threshold must be a finite number between 0 and 1".into(),
        ));
    }
    if template.width > image.width || template.height > image.height {
        return Ok(None);
    }

    let count = (template.width as usize * template.height as usize) as f64;
    let template_sum: f64 = template.pixels.iter().map(|pixel| f64::from(*pixel)).sum();
    let template_square_sum: f64 = template
        .pixels
        .iter()
        .map(|pixel| f64::from(*pixel) * f64::from(*pixel))
        .sum();
    let template_variance = template_square_sum - template_sum * template_sum / count;
    let mut best: Option<TemplateMatch> = None;

    for y in 0..=image.height - template.height {
        for x in 0..=image.width - template.width {
            let mut image_sum = 0.0;
            let mut image_square_sum = 0.0;
            let mut cross_sum = 0.0;
            let mut exact = true;
            for template_y in 0..template.height {
                let image_row = image.row(y + template_y);
                let template_row = template.row(template_y);
                for template_x in 0..template.width {
                    let image_pixel = image_row[x as usize + template_x as usize];
                    let template_pixel = template_row[template_x as usize];
                    let image_value = f64::from(image_pixel);
                    let template_value = f64::from(template_pixel);
                    image_sum += image_value;
                    image_square_sum += image_value * image_value;
                    cross_sum += image_value * template_value;
                    exact &= image_pixel == template_pixel;
                }
            }
            let image_variance = image_square_sum - image_sum * image_sum / count;
            let score = if exact {
                1.0
            } else if template_variance.abs() <= f64::EPSILON
                || image_variance.abs() <= f64::EPSILON
            {
                0.0
            } else {
                ((cross_sum - image_sum * template_sum / count)
                    / (image_variance * template_variance).sqrt())
                .clamp(-1.0, 1.0)
            };

            if best.as_ref().is_none_or(|current| score > current.score) {
                best = Some(TemplateMatch {
                    x,
                    y,
                    width: template.width,
                    height: template.height,
                    score,
                });
            }
        }
    }

    Ok(best.filter(|result| result.score >= threshold))
}

/// Options for multi-scale, masked, multi-result template matching.
#[derive(Debug, Clone)]
pub struct MatchOptions {
    pub threshold: f64,
    pub scales: Vec<f64>,
    pub mask: Option<GrayImage>,
    pub max_matches: usize,
    pub nms_threshold: f64,
}

impl Default for MatchOptions {
    fn default() -> Self {
        Self {
            threshold: 0.8,
            scales: vec![1.0],
            mask: None,
            max_matches: 1,
            nms_threshold: 0.3,
        }
    }
}

/// Counts from the matching work actually performed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchDiagnostics {
    pub scales_attempted: u32,
    pub candidates_evaluated: u64,
}

/// A threshold-passing match in source pixels, including its original input scale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaledTemplateMatch {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub score: f64,
    pub scale: f64,
}

#[derive(Debug, Clone, Default)]
pub struct MatchOutcome {
    pub matches: Vec<ScaledTemplateMatch>,
    pub diagnostics: MatchDiagnostics,
}

#[derive(Debug, Clone, Copy)]
struct ScaleDescriptor {
    width: u32,
    height: u32,
    scale: f64,
    input_index: usize,
}

#[derive(Debug, Clone, Copy)]
struct TemplateStatistics {
    count: f64,
    sum: f64,
    variance: f64,
}

pub fn validate_match_options(template: &GrayImage, options: &MatchOptions) -> Result<()> {
    if !options.threshold.is_finite() || !(0.0..=1.0).contains(&options.threshold) {
        return Err(Error::InvalidAction(
            "Template threshold must be a finite number between 0 and 1".into(),
        ));
    }
    if options.scales.is_empty() || options.scales.len() > 16 {
        return Err(Error::InvalidAction(
            "Template scales must contain between 1 and 16 values".into(),
        ));
    }
    if options
        .scales
        .iter()
        .any(|scale| !scale.is_finite() || !(0.1..=8.0).contains(scale))
    {
        return Err(Error::InvalidAction(
            "Template scales must be finite numbers between 0.1 and 8.0".into(),
        ));
    }
    if options.max_matches == 0 || options.max_matches > 100 {
        return Err(Error::InvalidAction(
            "max_matches must be between 1 and 100".into(),
        ));
    }
    if !options.nms_threshold.is_finite() || !(0.0..=1.0).contains(&options.nms_threshold) {
        return Err(Error::InvalidAction(
            "nms_threshold must be a finite number between 0 and 1".into(),
        ));
    }
    if template.pixel_count() > MAX_TEMPLATE_PIXELS {
        return Err(Error::InvalidAction(format!(
            "Template exceeds the {MAX_TEMPLATE_PIXELS}-pixel limit"
        )));
    }
    if let Some(mask) = &options.mask {
        if mask.width != template.width || mask.height != template.height {
            return Err(Error::InvalidAction(
                "Mask dimensions must equal template dimensions".into(),
            ));
        }
        if mask.pixel_count() > MAX_TEMPLATE_PIXELS {
            return Err(Error::InvalidAction(format!(
                "Mask exceeds the {MAX_TEMPLATE_PIXELS}-pixel limit"
            )));
        }
        if mask.pixels.iter().all(|pixel| *pixel == 0) {
            return Err(Error::InvalidAction(
                "Mask must include at least one nonzero pixel".into(),
            ));
        }
    }
    for scale in options.scales.iter().copied() {
        let width = scaled_dimension(template.width, scale)?;
        let height = scaled_dimension(template.height, scale)?;
        if u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS {
            return Err(Error::InvalidAction(format!(
                "Scaled template exceeds the {MAX_SOURCE_PIXELS}-pixel limit"
            )));
        }
    }
    Ok(())
}

fn scaled_dimension(dimension: u32, scale: f64) -> Result<u32> {
    let scaled = (f64::from(dimension) * scale).round();
    if !scaled.is_finite() || scaled > f64::from(u32::MAX) {
        return Err(Error::InvalidAction(
            "Scaled template dimensions exceed the supported range".into(),
        ));
    }
    Ok((scaled as u32).max(1))
}

fn candidate_positions(image: &GrayImage, width: u32, height: u32) -> u64 {
    if width > image.width || height > image.height {
        return 0;
    }
    (u64::from(image.width - width) + 1) * (u64::from(image.height - height) + 1)
}

fn prepare_scales(
    image: &GrayImage,
    template: &GrayImage,
    options: &MatchOptions,
) -> Result<Vec<ScaleDescriptor>> {
    let legacy = options.mask.is_none()
        && options.scales.len() == 1
        && options.scales[0] == 1.0
        && options.max_matches == 1;
    let mut descriptors = Vec::new();
    let mut raster_sizes = HashMap::new();
    let mut visits = 0_u64;
    for (input_index, scale) in options.scales.iter().copied().enumerate() {
        let width = scaled_dimension(template.width, scale)?;
        let height = scaled_dimension(template.height, scale)?;
        if raster_sizes.insert((width, height), ()).is_some() {
            continue;
        }
        let pixels = u64::from(width) * u64::from(height);
        if pixels > MAX_SOURCE_PIXELS {
            return Err(Error::InvalidAction(format!(
                "Scaled template exceeds the {MAX_SOURCE_PIXELS}-pixel limit"
            )));
        }
        if !legacy {
            let scale_visits = candidate_positions(image, width, height)
                .checked_mul(pixels)
                .ok_or_else(|| Error::InvalidAction("Template work estimate overflow".into()))?;
            visits = visits
                .checked_add(scale_visits)
                .ok_or_else(|| Error::InvalidAction("Template work estimate overflow".into()))?;
            if visits > MAX_TEMPLATE_PIXEL_VISITS {
                return Err(Error::InvalidAction(format!(
                    "Template matching exceeds the {MAX_TEMPLATE_PIXEL_VISITS}-visit work limit"
                )));
            }
        }
        descriptors.push(ScaleDescriptor {
            width,
            height,
            scale,
            input_index,
        });
    }
    Ok(descriptors)
}

fn template_statistics(template: &GrayImage, mask: Option<&GrayImage>) -> TemplateStatistics {
    let mut count = 0_u64;
    let mut sum = 0.0;
    let mut square_sum = 0.0;
    for (index, pixel) in template.pixels.iter().copied().enumerate() {
        if mask.is_some_and(|mask| mask.pixels[index] == 0) {
            continue;
        }
        let value = f64::from(pixel);
        count += 1;
        sum += value;
        square_sum += value * value;
    }
    let count_f64 = count as f64;
    TemplateStatistics {
        count: count_f64,
        sum,
        variance: square_sum - sum * sum / count_f64,
    }
}

fn candidate_score(
    image: &GrayImage,
    template: &GrayImage,
    mask: Option<&GrayImage>,
    statistics: TemplateStatistics,
    x: u32,
    y: u32,
) -> f64 {
    let mut image_sum = 0.0;
    let mut image_square_sum = 0.0;
    let mut cross_sum = 0.0;
    let mut exact = true;
    for template_y in 0..template.height {
        let image_row = image.row(y + template_y);
        let template_row = template.row(template_y);
        for template_x in 0..template.width {
            let index = (template_y * template.width + template_x) as usize;
            if mask.is_some_and(|mask| mask.pixels[index] == 0) {
                continue;
            }
            let image_pixel = image_row[(x + template_x) as usize];
            let template_pixel = template_row[template_x as usize];
            let image_value = f64::from(image_pixel);
            let template_value = f64::from(template_pixel);
            image_sum += image_value;
            image_square_sum += image_value * image_value;
            cross_sum += image_value * template_value;
            exact &= image_pixel == template_pixel;
        }
    }
    let image_variance = image_square_sum - image_sum * image_sum / statistics.count;
    if exact {
        1.0
    } else if statistics.variance.abs() <= f64::EPSILON || image_variance.abs() <= f64::EPSILON {
        0.0
    } else {
        let score = ((cross_sum - image_sum * statistics.sum / statistics.count)
            / (image_variance * statistics.variance).sqrt())
        .clamp(-1.0, 1.0);
        if score.is_finite() {
            // Normalize negative zero so score ordering keeps the documented ties.
            score + 0.0
        } else {
            0.0
        }
    }
}

fn intersection_over_union(left: &ScaledTemplateMatch, right: &ScaledTemplateMatch) -> f64 {
    let left_edge = left.x.max(right.x);
    let top_edge = left.y.max(right.y);
    let right_edge = (left.x + left.width).min(right.x + right.width);
    let bottom_edge = (left.y + left.height).min(right.y + right.height);
    let intersection = u64::from(right_edge.saturating_sub(left_edge))
        * u64::from(bottom_edge.saturating_sub(top_edge));
    if intersection == 0 {
        return 0.0;
    }
    let left_area = u64::from(left.width) * u64::from(left.height);
    let right_area = u64::from(right.width) * u64::from(right.height);
    intersection as f64 / (left_area + right_area - intersection) as f64
}

/// Find matches using explicit scale, mask, NMS, result, and resource options.
pub fn find_template_with_options(
    image: &GrayImage,
    template: &GrayImage,
    options: &MatchOptions,
) -> Result<MatchOutcome> {
    validate_match_options(template, options)?;
    if image.pixel_count() > MAX_SOURCE_PIXELS {
        return Err(Error::InvalidAction(format!(
            "Source image exceeds the {MAX_SOURCE_PIXELS}-pixel limit"
        )));
    }
    let legacy = options.mask.is_none()
        && options.scales.len() == 1
        && options.scales[0] == 1.0
        && options.max_matches == 1;
    if legacy {
        let result = find_template(image, template, options.threshold)?;
        return Ok(MatchOutcome {
            matches: result
                .map(|result| ScaledTemplateMatch {
                    x: result.x,
                    y: result.y,
                    width: result.width,
                    height: result.height,
                    score: result.score,
                    scale: 1.0,
                })
                .into_iter()
                .collect(),
            diagnostics: MatchDiagnostics {
                scales_attempted: 1,
                candidates_evaluated: candidate_positions(image, template.width, template.height),
            },
        });
    }

    let descriptors = prepare_scales(image, template, options)?;
    let mut candidates: Vec<(ScaledTemplateMatch, usize)> = Vec::new();
    let mut diagnostics = MatchDiagnostics::default();
    for descriptor in descriptors {
        let scaled_template = if descriptor.scale == 1.0 {
            template.clone()
        } else {
            template.resized(descriptor.width, descriptor.height)?
        };
        let scaled_mask = match &options.mask {
            Some(mask) if descriptor.scale == 1.0 => Some(mask.clone()),
            Some(mask) => Some(mask.resized(descriptor.width, descriptor.height)?),
            None => None,
        };
        if scaled_mask
            .as_ref()
            .is_some_and(|mask| mask.pixels.iter().all(|pixel| *pixel == 0))
        {
            return Err(Error::InvalidAction(
                "Scaled mask must include at least one nonzero pixel".into(),
            ));
        }
        diagnostics.scales_attempted += 1;
        if descriptor.width > image.width || descriptor.height > image.height {
            continue;
        }
        let statistics = template_statistics(&scaled_template, scaled_mask.as_ref());
        for y in 0..=image.height - descriptor.height {
            for x in 0..=image.width - descriptor.width {
                diagnostics.candidates_evaluated += 1;
                let score = candidate_score(
                    image,
                    &scaled_template,
                    scaled_mask.as_ref(),
                    statistics,
                    x,
                    y,
                );
                if score < options.threshold {
                    continue;
                }
                if candidates.len() == MAX_CANDIDATES {
                    return Err(Error::InvalidAction(format!(
                        "Template matching exceeds the {MAX_CANDIDATES}-candidate limit"
                    )));
                }
                candidates.push((
                    ScaledTemplateMatch {
                        x,
                        y,
                        width: descriptor.width,
                        height: descriptor.height,
                        score,
                        scale: descriptor.scale,
                    },
                    descriptor.input_index,
                ));
            }
        }
    }
    candidates.sort_by(|(left, left_index), (right, right_index)| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.y.cmp(&right.y))
            .then_with(|| left.x.cmp(&right.x))
            .then_with(|| left_index.cmp(right_index))
    });
    let mut retained: Vec<ScaledTemplateMatch> = Vec::new();
    for (candidate, _) in candidates {
        if retained
            .iter()
            .all(|existing| intersection_over_union(&candidate, existing) <= options.nms_threshold)
        {
            retained.push(candidate);
            if retained.len() == options.max_matches {
                break;
            }
        }
    }
    Ok(MatchOutcome {
        matches: retained,
        diagnostics,
    })
}

/// A match converted from physical screenshot pixels to logical screen coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogicalTemplateMatch {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub score: f64,
}

impl TemplateMatch {
    pub fn to_logical(
        &self,
        image: &GrayImage,
        origin_x: i32,
        origin_y: i32,
        logical_width: u32,
        logical_height: u32,
    ) -> Result<LogicalTemplateMatch> {
        if logical_width == 0 || logical_height == 0 {
            return Err(Error::ScreenshotFailed(
                "Cannot map pixels to an empty logical region".into(),
            ));
        }
        let scale_x = f64::from(logical_width) / f64::from(image.width);
        let scale_y = f64::from(logical_height) / f64::from(image.height);

        let offset = |pixel: u32, scale: f64, origin: i32| -> Result<i32> {
            let value = f64::from(origin) + f64::from(pixel) * scale;
            if value < f64::from(i32::MIN) || value > f64::from(i32::MAX) {
                return Err(Error::ScreenshotFailed(
                    "Logical match coordinate is outside the supported range".into(),
                ));
            }
            Ok(value.round() as i32)
        };
        let dimension =
            |pixels: u32, scale: f64| (f64::from(pixels) * scale).round().max(1.0) as u32;

        Ok(LogicalTemplateMatch {
            x: offset(self.x, scale_x, origin_x)?,
            y: offset(self.y, scale_y, origin_y)?,
            width: dimension(self.width, scale_x),
            height: dimension(self.height, scale_y),
            score: self.score,
        })
    }
}

/// A scaled match converted to logical desktop coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogicalScaledTemplateMatch {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub score: f64,
    pub scale: f64,
}

impl ScaledTemplateMatch {
    pub fn to_logical(
        &self,
        image: &GrayImage,
        origin_x: i32,
        origin_y: i32,
        logical_width: u32,
        logical_height: u32,
    ) -> Result<LogicalScaledTemplateMatch> {
        let result = TemplateMatch {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            score: self.score,
        }
        .to_logical(image, origin_x, origin_y, logical_width, logical_height)?;
        Ok(LogicalScaledTemplateMatch {
            x: result.x,
            y: result.y,
            width: result.width,
            height: result.height,
            score: result.score,
            scale: self.scale,
        })
    }
}

pub fn find_template_png(
    image_png: &[u8],
    template_png: &[u8],
    threshold: f64,
) -> Result<Option<(GrayImage, TemplateMatch)>> {
    let image = GrayImage::from_png(image_png)?;
    let template = GrayImage::from_png(template_png)?;
    let result = find_template(&image, &template, threshold)?;
    Ok(result.map(|result| (image, result)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_image() -> GrayImage {
        GrayImage::from_grayscale(
            8,
            6,
            (0..48)
                .map(|index| ((index * 73 + index * index * 19 + index / 8 * 31) % 256) as u8)
                .collect(),
        )
        .unwrap()
    }

    fn crop(image: &GrayImage, x: u32, y: u32, width: u32, height: u32) -> GrayImage {
        let mut pixels = Vec::new();
        for row in y..y + height {
            pixels.extend_from_slice(&image.row(row)[x as usize..(x + width) as usize]);
        }
        GrayImage::from_grayscale(width, height, pixels).unwrap()
    }

    #[test]
    fn finds_exact_match_with_region_offset() {
        let image = synthetic_image();
        let template = crop(&image, 4, 2, 3, 2);
        let result = find_template(&image, &template, 0.99).unwrap().unwrap();
        assert_eq!((result.x, result.y), (4, 2));
        assert!((result.score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn threshold_and_oversized_template_can_return_no_match() {
        let image = synthetic_image();
        let template = GrayImage::from_grayscale(2, 2, vec![0, 255, 255, 0]).unwrap();
        assert!(find_template(&image, &template, 1.0).unwrap().is_none());
        let oversized = GrayImage::from_grayscale(9, 1, vec![0; 9]).unwrap();
        assert!(find_template(&image, &oversized, 0.0).unwrap().is_none());
    }

    #[test]
    fn constant_images_require_exact_equality() {
        let image = GrayImage::from_grayscale(3, 1, vec![7, 7, 8]).unwrap();
        let template = GrayImage::from_grayscale(2, 1, vec![7, 7]).unwrap();
        let result = find_template(&image, &template, 1.0).unwrap().unwrap();
        assert_eq!(result.x, 0);
        assert_eq!(result.score, 1.0);

        let different = GrayImage::from_grayscale(2, 1, vec![6, 6]).unwrap();
        assert!(find_template(&image, &different, 0.5).unwrap().is_none());
    }

    #[test]
    fn rejects_invalid_thresholds_and_buffers() {
        let image = synthetic_image();
        let template = crop(&image, 0, 0, 2, 2);
        assert!(find_template(&image, &template, f64::NAN).is_err());
        assert!(find_template(&image, &template, -0.1).is_err());
        assert!(find_template(&image, &template, 1.1).is_err());
        assert!(GrayImage::from_grayscale(2, 2, vec![0; 3]).is_err());
    }

    #[test]
    fn maps_retina_pixels_to_logical_coordinates_with_region_origin() {
        let image = synthetic_image();
        let matched = TemplateMatch {
            x: 4,
            y: 2,
            width: 2,
            height: 2,
            score: 0.95,
        };
        let logical = matched.to_logical(&image, -100, 50, 4, 3).unwrap();
        assert_eq!((logical.x, logical.y), (-98, 51));
        assert_eq!((logical.width, logical.height), (1, 1));

        let independent = matched.to_logical(&image, -100, 50, 16, 3).unwrap();
        assert_eq!((independent.x, independent.y), (-92, 51));
        assert_eq!((independent.width, independent.height), (4, 1));

        assert!(matched.to_logical(&image, 0, 0, 0, 3).is_err());
    }

    #[test]
    fn extended_default_preserves_legacy_match_and_tie_break() {
        let image = synthetic_image();
        let template = crop(&image, 4, 2, 3, 2);
        let legacy = find_template(&image, &template, 0.8).unwrap();
        let extended = find_template_with_options(
            &image,
            &template,
            &MatchOptions {
                threshold: 0.8,
                ..MatchOptions::default()
            },
        )
        .unwrap();
        assert_eq!(extended.matches.len(), 1);
        let matched = &extended.matches[0];
        let legacy = legacy.unwrap();
        assert_eq!((matched.x, matched.y), (legacy.x, legacy.y));
        assert_eq!(matched.score, legacy.score);
        assert_eq!(matched.scale, 1.0);
        assert_eq!(extended.diagnostics.scales_attempted, 1);
        assert_eq!(extended.diagnostics.candidates_evaluated, 30);
    }

    #[test]
    fn binary_mask_excludes_changed_template_pixels() {
        let image = synthetic_image();
        let mut template = crop(&image, 0, 0, 3, 2);
        template.pixels[0] ^= 0xff;
        let mut mask_pixels = vec![255; 6];
        mask_pixels[0] = 0;
        let mask = GrayImage::from_grayscale(3, 2, mask_pixels).unwrap();
        let outcome = find_template_with_options(
            &image,
            &template,
            &MatchOptions {
                threshold: 1.0,
                mask: Some(mask),
                ..MatchOptions::default()
            },
        )
        .unwrap();
        assert_eq!(outcome.matches.len(), 1);
        assert_eq!((outcome.matches[0].x, outcome.matches[0].y), (0, 0));
        assert_eq!(outcome.matches[0].score, 1.0);
    }

    #[test]
    fn rejects_empty_or_mismatched_masks() {
        let image = synthetic_image();
        let template = crop(&image, 0, 0, 3, 2);
        let empty = GrayImage::from_grayscale(3, 2, vec![0; 6]).unwrap();
        let wrong = GrayImage::from_grayscale(2, 2, vec![255; 4]).unwrap();
        for mask in [empty, wrong] {
            assert!(find_template_with_options(
                &image,
                &template,
                &MatchOptions {
                    mask: Some(mask),
                    ..MatchOptions::default()
                },
            )
            .is_err());
        }
    }

    #[test]
    fn rejects_a_mask_that_resamples_to_zero() {
        let image = synthetic_image();
        let template = crop(&image, 0, 0, 2, 2);
        let mask = GrayImage::from_grayscale(2, 2, vec![1, 0, 0, 0]).unwrap();
        assert!(find_template_with_options(
            &image,
            &template,
            &MatchOptions {
                scales: vec![0.5],
                mask: Some(mask),
                ..MatchOptions::default()
            },
        )
        .is_err());
    }

    #[test]
    fn finds_a_bilinearly_scaled_template() {
        let template = GrayImage::from_grayscale(2, 2, vec![0, 64, 128, 255]).unwrap();
        let scaled = template.resized(4, 4).unwrap();
        assert_eq!(scaled.pixels.len(), 16);
        assert_eq!(scaled.pixels[0], 0);
        assert_eq!(scaled.pixels[15], 255);
        let mut source = GrayImage::from_grayscale(8, 6, vec![17; 48]).unwrap();
        for y in 0..4 {
            let start = ((y + 1) * 8 + 3) as usize;
            source.pixels[start..start + 4].copy_from_slice(scaled.row(y));
        }
        let outcome = find_template_with_options(
            &source,
            &template,
            &MatchOptions {
                threshold: 1.0,
                scales: vec![2.0],
                ..MatchOptions::default()
            },
        )
        .unwrap();
        assert_eq!(outcome.matches.len(), 1);
        assert_eq!((outcome.matches[0].x, outcome.matches[0].y), (3, 1));
        assert_eq!(outcome.matches[0].scale, 2.0);
        assert_eq!(outcome.matches[0].score, 1.0);
    }

    #[test]
    fn deduplicates_scales_with_the_same_raster_size() {
        let image = synthetic_image();
        let template = crop(&image, 0, 0, 2, 2);
        let outcome = find_template_with_options(
            &image,
            &template,
            &MatchOptions {
                scales: vec![1.0, 1.1],
                ..MatchOptions::default()
            },
        )
        .unwrap();
        assert_eq!(outcome.diagnostics.scales_attempted, 1);
        assert_eq!(outcome.matches[0].scale, 1.0);
    }

    #[test]
    fn nms_suppresses_only_above_the_threshold() {
        let image = GrayImage::from_grayscale(4, 1, vec![7; 4]).unwrap();
        let template = GrayImage::from_grayscale(3, 1, vec![7; 3]).unwrap();
        let options = MatchOptions {
            threshold: 1.0,
            max_matches: 2,
            nms_threshold: 0.5,
            ..MatchOptions::default()
        };
        let kept = find_template_with_options(&image, &template, &options).unwrap();
        assert_eq!(kept.matches.len(), 2);
        let suppressed = find_template_with_options(
            &image,
            &template,
            &MatchOptions {
                nms_threshold: 0.49,
                ..options
            },
        )
        .unwrap();
        assert_eq!(suppressed.matches.len(), 1);
    }

    #[test]
    fn enforces_candidate_and_work_budgets() {
        let image = GrayImage::from_grayscale(400, 300, vec![7; 120_000]).unwrap();
        let template = GrayImage::from_grayscale(1, 1, vec![7]).unwrap();
        assert!(find_template_with_options(
            &image,
            &template,
            &MatchOptions {
                threshold: 1.0,
                max_matches: 100,
                ..MatchOptions::default()
            },
        )
        .is_err());

        let image = GrayImage::from_grayscale(1000, 1000, vec![0; 1_000_000]).unwrap();
        let template = GrayImage::from_grayscale(500, 500, vec![0; 250_000]).unwrap();
        assert!(find_template_with_options(
            &image,
            &template,
            &MatchOptions {
                max_matches: 2,
                ..MatchOptions::default()
            },
        )
        .is_err());
    }

    #[test]
    fn rejects_source_and_template_pixel_limits_before_scanning() {
        let image = synthetic_image();
        let template = crop(&image, 0, 0, 2, 2);
        let oversized_template = GrayImage {
            width: 4001,
            height: 4000,
            pixels: Vec::new(),
        };
        assert!(
            find_template_with_options(&image, &oversized_template, &MatchOptions::default(),)
                .is_err()
        );

        let oversized_source = GrayImage {
            width: 8001,
            height: 8000,
            pixels: Vec::new(),
        };
        assert!(
            find_template_with_options(&oversized_source, &template, &MatchOptions::default(),)
                .is_err()
        );
    }

    #[test]
    fn rejects_invalid_extended_options_before_matching() {
        let image = synthetic_image();
        let template = crop(&image, 0, 0, 2, 2);
        let cases = [
            MatchOptions {
                scales: vec![],
                ..MatchOptions::default()
            },
            MatchOptions {
                scales: vec![0.09],
                ..MatchOptions::default()
            },
            MatchOptions {
                max_matches: 0,
                ..MatchOptions::default()
            },
            MatchOptions {
                nms_threshold: f64::NAN,
                ..MatchOptions::default()
            },
        ];
        for options in cases {
            assert!(find_template_with_options(&image, &template, &options).is_err());
        }
    }

    #[test]
    fn decodes_rgb_png() {
        let image = synthetic_image();
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, image.width, image.height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let rgb: Vec<u8> = image
                .pixels
                .iter()
                .flat_map(|pixel| [*pixel, *pixel, *pixel])
                .collect();
            writer.write_image_data(&rgb).unwrap();
        }
        let decoded = GrayImage::from_png(&png_bytes).unwrap();
        assert_eq!(decoded, image);
    }
}
