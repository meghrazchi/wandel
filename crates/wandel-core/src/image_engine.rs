use crate::error::{Result, WandelError};
use crate::formats::ImageFormat;
use crate::settings::{
    compute_target_dimensions, AspectCrop, ContactSheetOptions, FrameGradient, ImageFilterPreset,
    ImageSettings, ResizeMode, TextWatermarkSettings, WatermarkPosition, WatermarkSettings,
};
use base64::Engine as _;
use fast_image_resize::images::Image as FirImage;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::metadata::Orientation;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageReader};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePreview {
    pub original_data_url: String,
    pub converted_data_url: String,
    pub original_bytes: u64,
    pub estimated_bytes: u64,
    pub original_width: u32,
    pub original_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    /// 64-bin normalized luminance histogram (0..=100) of the converted preview
    pub luma_histogram: Vec<u8>,
    /// 64-bin normalized per-channel [R, G, B] histograms (0..=100) of the converted preview
    pub rgb_histogram: [Vec<u8>; 3],
}

/// Fast inspection of an image file: returns `(width, height, optional_thumbnail_data_url)`.
pub fn inspect_image(
    path: &Path,
    ffmpeg_path: Option<&Path>,
) -> (Option<u32>, Option<u32>, Option<String>) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let fmt = ImageFormat::from_extension(ext);

    // Try fast decode for thumbnail + exact dimensions
    if let Ok(img) = decode_image(path, &ResizeMode::Original, true, ffmpeg_path) {
        let (w, h) = img.dimensions();
        let thumb = make_thumbnail_data_url(&img);
        return (Some(w), Some(h), thumb);
    }

    // Fallback to header-only dimensions if full decode failed
    if matches!(fmt, Some(ImageFormat::Svg)) {
        if let Ok(data) = std::fs::read(path) {
            if let Ok(tree) = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default())
            {
                let size = tree.size().to_int_size();
                return (Some(size.width()), Some(size.height()), None);
            }
        }
    }

    if let Ok((w, h)) = image::image_dimensions(path) {
        return (Some(w), Some(h), None);
    }

    (None, None, None)
}

pub(crate) fn make_thumbnail_data_url(img: &DynamicImage) -> Option<String> {
    let thumb = resize_image(
        img.clone(),
        &ResizeMode::MaxDimensions {
            width: Some(96),
            height: Some(96),
        },
        true,
    )
    .unwrap_or_else(|_| img.thumbnail(96, 96));

    let rgba = thumb.to_rgba8();
    let encoder = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height());
    let mem = encoder.encode(70.0);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&*mem);
    Some(format!("data:image/webp;base64,{}", b64))
}

/// Decodes any supported image format into a `DynamicImage`.
pub fn decode_image(
    path: &Path,
    resize_hint: &ResizeMode,
    never_upscale: bool,
    ffmpeg_path: Option<&Path>,
) -> Result<DynamicImage> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let fmt = ImageFormat::from_extension(ext);

    match fmt {
        Some(ImageFormat::Svg) => decode_svg(path, resize_hint, never_upscale),
        Some(ImageFormat::Jxl) => decode_jxl(path, ffmpeg_path),
        Some(ImageFormat::Heic) | Some(ImageFormat::Avif) => decode_via_ffmpeg(path, ffmpeg_path),
        _ => {
            let reader = ImageReader::open(path)
                .map_err(|e| WandelError::ImageDecode(format!("{}: {}", path.display(), e)))?
                .with_guessed_format()
                .map_err(|e| WandelError::ImageDecode(format!("{}: {}", path.display(), e)))?;
            let decoded = reader.into_decoder().and_then(|mut decoder| {
                let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
                let mut img = DynamicImage::from_decoder(decoder)?;
                if orientation != Orientation::NoTransforms {
                    img.apply_orientation(orientation);
                }
                Ok(img)
            });
            match decoded {
                Ok(img) => Ok(img),
                Err(primary_err) => {
                    // Fallback to FFmpeg if available (e.g., unusual pixel format or misnamed file)
                    if ffmpeg_path.is_some() {
                        decode_via_ffmpeg(path, ffmpeg_path)
                            .map_err(|_| WandelError::ImageDecode(primary_err.to_string()))
                    } else {
                        Err(WandelError::ImageDecode(primary_err.to_string()))
                    }
                }
            }
        }
    }
}

fn decode_svg(path: &Path, resize_hint: &ResizeMode, never_upscale: bool) -> Result<DynamicImage> {
    let data = std::fs::read(path)?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&data, &opt)
        .map_err(|e| WandelError::ImageDecode(format!("SVG parse error: {}", e)))?;

    let orig_size = tree.size().to_int_size();
    let (target_w, target_h) = compute_target_dimensions(
        orig_size.width(),
        orig_size.height(),
        resize_hint,
        // SVGs are vector, so allow upscaling cleanly unless user explicitly locked original
        matches!(resize_hint, ResizeMode::Original) && never_upscale,
    )
    .unwrap_or((orig_size.width().max(1), orig_size.height().max(1)));

    let mut pixmap = resvg::tiny_skia::Pixmap::new(target_w, target_h)
        .ok_or_else(|| WandelError::ImageDecode("Failed to allocate SVG pixmap".into()))?;

    let sx = target_w as f32 / tree.size().width().max(1.0);
    let sy = target_h as f32 / tree.size().height().max(1.0);
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);

    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA to straight RGBA for DynamicImage
    let mut rgba = pixmap.take();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = a as f32 / 255.0;
            px[0] = ((px[0] as f32 / af).min(255.0)) as u8;
            px[1] = ((px[1] as f32 / af).min(255.0)) as u8;
            px[2] = ((px[2] as f32 / af).min(255.0)) as u8;
        }
    }

    let buf = image::RgbaImage::from_raw(target_w, target_h, rgba)
        .ok_or_else(|| WandelError::ImageDecode("Invalid SVG RGBA buffer".into()))?;
    Ok(DynamicImage::ImageRgba8(buf))
}

fn decode_jxl(path: &Path, ffmpeg_path: Option<&Path>) -> Result<DynamicImage> {
    let jxl_result = (|| -> Result<DynamicImage> {
        let image = jxl_oxide::JxlImage::builder()
            .open(path)
            .map_err(|e| WandelError::ImageDecode(format!("JXL open error: {}", e)))?;
        let render = image
            .render_frame(0)
            .map_err(|e| WandelError::ImageDecode(format!("JXL render error: {}", e)))?;
        let fb = render.image_all_channels();
        let width = fb.width() as u32;
        let height = fb.height() as u32;
        let channels = fb.channels();
        let buf = fb.buf();

        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);

        match channels {
            1 => {
                for &g in buf {
                    let v = to_u8(g);
                    rgba.extend_from_slice(&[v, v, v, 255]);
                }
            }
            2 => {
                for chunk in buf.as_chunks::<2>().0 {
                    let v = to_u8(chunk[0]);
                    let a = to_u8(chunk[1]);
                    rgba.extend_from_slice(&[v, v, v, a]);
                }
            }
            3 => {
                for chunk in buf.as_chunks::<3>().0 {
                    rgba.extend_from_slice(&[
                        to_u8(chunk[0]),
                        to_u8(chunk[1]),
                        to_u8(chunk[2]),
                        255,
                    ]);
                }
            }
            _ => {
                for chunk in buf.chunks_exact(channels) {
                    rgba.extend_from_slice(&[
                        to_u8(chunk[0]),
                        to_u8(chunk[1]),
                        to_u8(chunk[2]),
                        to_u8(chunk[3]),
                    ]);
                }
            }
        }

        let img = image::RgbaImage::from_raw(width, height, rgba)
            .ok_or_else(|| WandelError::ImageDecode("JXL buffer size mismatch".into()))?;
        Ok(DynamicImage::ImageRgba8(img))
    })();

    if jxl_result.is_ok() {
        jxl_result
    } else if ffmpeg_path.is_some() {
        decode_via_ffmpeg(path, ffmpeg_path)
    } else {
        jxl_result
    }
}

fn decode_via_ffmpeg(path: &Path, ffmpeg_path: Option<&Path>) -> Result<DynamicImage> {
    let ffmpeg = ffmpeg_path.ok_or_else(|| {
        WandelError::FfmpegNotFound("FFmpeg is required to decode HEIC/AVIF/JXL images".into())
    })?;

    let output = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "pipe:1",
        ])
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WandelError::ImageDecode(format!(
            "FFmpeg decode failed: {}",
            stderr.trim()
        )));
    }

    image::load_from_memory(&output.stdout)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse FFmpeg PNG pipe: {}", e)))
}

/// SIMD-accelerated high-quality Lanczos3 image resizing via `fast_image_resize`.
pub fn resize_image(
    img: DynamicImage,
    mode: &ResizeMode,
    never_upscale: bool,
) -> Result<DynamicImage> {
    let (src_w, src_h) = img.dimensions();
    let Some((dst_w, dst_h)) = compute_target_dimensions(src_w, src_h, mode, never_upscale) else {
        return Ok(img);
    };

    let rgba = img.to_rgba8();
    let src_image = FirImage::from_vec_u8(src_w, src_h, rgba.into_raw(), PixelType::U8x4)
        .map_err(|e| WandelError::Resize(e.to_string()))?;

    let mut dst_image = FirImage::new(dst_w, dst_h, src_image.pixel_type());
    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));

    resizer
        .resize(&src_image, &mut dst_image, Some(&options))
        .map_err(|e| WandelError::Resize(e.to_string()))?;

    let out_buf = image::RgbaImage::from_raw(dst_w, dst_h, dst_image.into_vec())
        .ok_or_else(|| WandelError::Resize("Failed to construct resized RGBA image".into()))?;
    Ok(DynamicImage::ImageRgba8(out_buf))
}

/// Applies rotation, horizontal/vertical flips, and center aspect-ratio cropping.
pub fn apply_image_transforms(mut img: DynamicImage, settings: &ImageSettings) -> DynamicImage {
    match settings.rotate % 360 {
        90 => img = img.rotate90(),
        180 => img = img.rotate180(),
        270 => img = img.rotate270(),
        _ => {}
    }
    if settings.flip_horizontal {
        img = img.fliph();
    }
    if settings.flip_vertical {
        img = img.flipv();
    }
    if let Some(crop) = settings.crop_aspect {
        img = center_crop_aspect(img, crop);
    }
    if let Some(cc) = settings.custom_crop {
        let (w, h) = img.dimensions();
        if w > 1 && h > 1 {
            let cx = ((cc.x.clamp(0.0, 0.99)) * w as f32).round() as u32;
            let cy = ((cc.y.clamp(0.0, 0.99)) * h as f32).round() as u32;
            let cw = ((cc.width.clamp(0.01, 1.0)) * w as f32).round().max(1.0) as u32;
            let ch = ((cc.height.clamp(0.01, 1.0)) * h as f32).round().max(1.0) as u32;
            let clamped_w = cw.min(w.saturating_sub(cx)).max(1);
            let clamped_h = ch.min(h.saturating_sub(cy)).max(1);
            img = img.crop_imm(cx, cy, clamped_w, clamped_h);
        }
    }
    if settings.auto_trim_border {
        img = auto_trim_image(img, settings.auto_trim_tolerance);
    }
    if let Some(pad) = settings.pad_aspect {
        img = pad_to_aspect(
            img,
            pad,
            settings.background_hex.as_deref(),
            settings.pad_blur,
        );
    }
    img
}

/// Automatically trims uniform transparent or solid-color outer borders from `img`.
pub fn auto_trim_image(img: DynamicImage, tolerance: u8) -> DynamicImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w <= 2 || h <= 2 {
        return img;
    }

    let tol = i16::from(tolerance.min(64));
    let corners = [
        *rgba.get_pixel(0, 0),
        *rgba.get_pixel(w - 1, 0),
        *rgba.get_pixel(0, h - 1),
        *rgba.get_pixel(w - 1, h - 1),
    ];

    let trim_transparent = corners.iter().all(|p| i16::from(p[3]) <= tol);
    let bg = corners[0];

    let is_border = |px: &image::Rgba<u8>| -> bool {
        if trim_transparent {
            i16::from(px[3]) <= tol
        } else {
            (i16::from(px[0]) - i16::from(bg[0])).abs() <= tol
                && (i16::from(px[1]) - i16::from(bg[1])).abs() <= tol
                && (i16::from(px[2]) - i16::from(bg[2])).abs() <= tol
                && (i16::from(px[3]) - i16::from(bg[3])).abs() <= tol
        }
    };

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;

    for (x, y, px) in rgba.enumerate_pixels() {
        if !is_border(px) {
            found = true;
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if x > max_x {
                max_x = x;
            }
            if y > max_y {
                max_y = y;
            }
        }
    }

    if !found {
        return img;
    }

    let crop_w = (max_x - min_x + 1).max(1);
    let crop_h = (max_y - min_y + 1).max(1);
    if crop_w == w && crop_h == h {
        return img;
    }

    img.crop_imm(min_x, min_y, crop_w, crop_h)
}

fn pad_to_aspect(
    img: DynamicImage,
    aspect: AspectCrop,
    bg_hex: Option<&str>,
    pad_blur: bool,
) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img;
    }
    let (ar_w, ar_h) = aspect.ratio();
    let target_ratio = ar_w as f64 / ar_h as f64;
    let current_ratio = w as f64 / h as f64;
    if (current_ratio - target_ratio).abs() < 0.005 {
        return img;
    }

    let (canvas_w, canvas_h) = if current_ratio > target_ratio {
        // Too wide: add top/bottom padding
        let new_h = ((w as f64) / target_ratio).round().max(h as f64) as u32;
        (w, new_h)
    } else {
        // Too tall: add left/right padding
        let new_w = ((h as f64) * target_ratio).round().max(w as f64) as u32;
        (new_w, h)
    };

    let ox = (canvas_w - w) / 2;
    let oy = (canvas_h - h) / 2;
    let src = img.to_rgba8();

    if pad_blur {
        // Downscale -> blur -> upscale for ~30x speedup on 4K/8K images with identical smooth bokeh
        let max_edge = canvas_w.max(canvas_h);
        let (small_w, small_h, sigma) = if max_edge > 480 {
            let s = 480.0 / (max_edge as f32);
            (
                ((canvas_w as f32 * s).round() as u32).max(16),
                ((canvas_h as f32 * s).round() as u32).max(16),
                (18.0 * s).clamp(3.0, 12.0),
            )
        } else {
            (canvas_w, canvas_h, 18.0)
        };
        let blurred_small = img
            .resize_to_fill(small_w, small_h, image::imageops::FilterType::Triangle)
            .blur(sigma);
        let mut bg = if small_w != canvas_w || small_h != canvas_h {
            blurred_small
                .resize_exact(canvas_w, canvas_h, image::imageops::FilterType::Triangle)
                .to_rgba8()
        } else {
            blurred_small.to_rgba8()
        };
        use rayon::prelude::*;
        bg.as_mut().par_chunks_mut(4 * 256).for_each(|chunk| {
            for px in chunk.as_chunks_mut::<4>().0 {
                px[0] = ((px[0] as f32) * 0.72).round() as u8;
                px[1] = ((px[1] as f32) * 0.72).round() as u8;
                px[2] = ((px[2] as f32) * 0.72).round() as u8;
                px[3] = 255;
            }
        });
        image::imageops::overlay(&mut bg, &src, i64::from(ox), i64::from(oy));
        return DynamicImage::ImageRgba8(bg);
    }

    let [r, g, b] = parse_hex_rgb(bg_hex.unwrap_or("#ffffff"));
    let mut canvas = image::RgbaImage::from_pixel(canvas_w, canvas_h, image::Rgba([r, g, b, 255]));

    for (x, y, px) in src.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        let out_r = (px[0] as f32 * a + r as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        let out_g = (px[1] as f32 * a + g as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        let out_b = (px[2] as f32 * a + b as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        canvas.put_pixel(ox + x, oy + y, image::Rgba([out_r, out_g, out_b, 255]));
    }

    DynamicImage::ImageRgba8(canvas)
}

/// Applies smooth anti-aliased rounded corners (radius as % of min(width, height), 0..=50).
pub fn apply_rounded_corners(img: DynamicImage, radius_percent: f32) -> DynamicImage {
    let pct = radius_percent.clamp(0.0, 50.0);
    if pct <= 0.1 {
        return img;
    }
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    let r = (w.min(h) as f32) * (pct / 100.0);
    if r < 1.0 {
        return DynamicImage::ImageRgba8(rgba);
    }

    let fw = w as f32;
    let fh = h as f32;
    let r_ceil = (r.ceil() as u32 + 1).min(w).min(h);
    let stride = (w as usize) * 4;
    let raw = rgba.as_mut();
    let corner_boxes = [
        (0..r_ceil, 0..r_ceil),
        (w.saturating_sub(r_ceil)..w, 0..r_ceil),
        (0..r_ceil, h.saturating_sub(r_ceil)..h),
        (w.saturating_sub(r_ceil)..w, h.saturating_sub(r_ceil)..h),
    ];
    for (xr, yr) in corner_boxes {
        for y in yr {
            let py = y as f32 + 0.5;
            let dy = if py < r {
                r - py
            } else if py > fh - r {
                py - (fh - r)
            } else {
                continue;
            };
            let row_off = (y as usize) * stride;
            for x in xr.clone() {
                let px = x as f32 + 0.5;
                let dx = if px < r {
                    r - px
                } else if px > fw - r {
                    px - (fw - r)
                } else {
                    continue;
                };
                let dist = dx.hypot(dy);
                let a_idx = row_off + (x as usize) * 4 + 3;
                if dist > r + 0.5 {
                    raw[a_idx] = 0;
                } else if dist > r - 0.5 {
                    let coverage = (r + 0.5 - dist).clamp(0.0, 1.0);
                    raw[a_idx] = ((raw[a_idx] as f32) * coverage).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    DynamicImage::ImageRgba8(rgba)
}

fn center_crop_aspect(img: DynamicImage, aspect: AspectCrop) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img;
    }
    let (ar_w, ar_h) = aspect.ratio();
    let target_ratio = ar_w as f64 / ar_h as f64;
    let current_ratio = w as f64 / h as f64;

    if (current_ratio - target_ratio).abs() < 0.005 {
        return img;
    }

    let (crop_w, crop_h) = if current_ratio > target_ratio {
        // Image is wider than target: crop width
        let new_w = ((h as f64) * target_ratio).round().max(1.0) as u32;
        (new_w.min(w), h)
    } else {
        // Image is taller than target: crop height
        let new_h = ((w as f64) / target_ratio).round().max(1.0) as u32;
        (w, new_h.min(h))
    };

    let x = (w - crop_w) / 2;
    let y = (h - crop_h) / 2;
    img.crop_imm(x, y, crop_w, crop_h)
}

/// Composites a scaled logo watermark onto `base` at the configured corner and opacity.
pub fn apply_watermark(
    base: DynamicImage,
    wm: &WatermarkSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<DynamicImage> {
    if !wm.image_path.is_file() {
        return Err(WandelError::ImageDecode(format!(
            "Watermark file not found: {}",
            wm.image_path.display()
        )));
    }

    let mut base_rgba = base.to_rgba8();
    let (base_w, base_h) = base_rgba.dimensions();
    let target_wm_w = ((base_w as f32) * (wm.scale_percent.clamp(3.0, 80.0) / 100.0))
        .round()
        .max(8.0) as u32;

    let wm_decoded = decode_image(
        &wm.image_path,
        &ResizeMode::MaxDimensions {
            width: Some(target_wm_w),
            height: None,
        },
        false,
        ffmpeg_path,
    )?;
    let wm_resized = resize_image(
        wm_decoded,
        &ResizeMode::MaxDimensions {
            width: Some(target_wm_w),
            height: Some(base_h.max(8)),
        },
        false,
    )?
    .to_rgba8();

    let (wm_w, wm_h) = wm_resized.dimensions();
    let margin = wm.margin_px.min(base_w / 3).min(base_h / 3);

    let (offset_x, offset_y) = compute_watermark_origin(
        base_w,
        base_h,
        wm_w,
        wm_h,
        wm.position,
        margin,
        wm.custom_x,
        wm.custom_y,
    );

    let opacity = wm.opacity.clamp(0.05, 1.0);
    for y in 0..wm_h {
        let by = offset_y + y;
        if by >= base_h {
            continue;
        }
        for x in 0..wm_w {
            let bx = offset_x + x;
            if bx >= base_w {
                continue;
            }
            let src = wm_resized.get_pixel(x, y);
            let src_a = (src[3] as f32 / 255.0) * opacity;
            if src_a <= 0.001 {
                continue;
            }
            let dst = base_rgba.get_pixel_mut(bx, by);
            let dst_a = dst[3] as f32 / 255.0;
            let out_a = src_a + dst_a * (1.0 - src_a);
            if out_a > 0.0 {
                for c in 0..3 {
                    let s = src[c] as f32;
                    let d = dst[c] as f32;
                    dst[c] = ((s * src_a + d * dst_a * (1.0 - src_a)) / out_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Ok(DynamicImage::ImageRgba8(base_rgba))
}

/// Runs decode, transforms, resize, color adjustments, grayscale/sharpen, and watermarks.
pub fn process_image_pipeline(
    input: &Path,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<DynamicImage> {
    let is_svg = input
        .extension()
        .and_then(|e| e.to_str())
        .and_then(ImageFormat::from_extension)
        == Some(ImageFormat::Svg);

    let decoded = decode_image(input, &settings.resize, settings.never_upscale, ffmpeg_path)?;
    apply_post_decode_pipeline(decoded, settings, is_svg, ffmpeg_path)
}

/// Decodes and transforms `input` ONCE, then encodes the primary destination plus every extra
/// `(ImageFormat, PathBuf)` target in parallel across CPU cores via `rayon`.
pub fn convert_image_multi(
    input: &Path,
    primary_dest: &Path,
    extra_targets: &[(ImageFormat, PathBuf)],
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<(u64, Vec<(PathBuf, u64)>)> {
    use rayon::prelude::*;

    if !settings.format.can_encode() {
        return Err(WandelError::UnsupportedFormat(format!(
            "Cannot encode to {}",
            settings.format.display_name()
        )));
    }

    let processed = process_image_pipeline(input, settings, ffmpeg_path)?;

    let mut all_targets: Vec<(ImageFormat, PathBuf)> = Vec::with_capacity(1 + extra_targets.len());
    all_targets.push((settings.format, primary_dest.to_path_buf()));
    for (fmt, path) in extra_targets {
        if fmt.can_encode() {
            all_targets.push((*fmt, path.clone()));
        }
    }

    let encoded: Result<Vec<(PathBuf, u64)>> = all_targets
        .par_iter()
        .map(|(fmt, dest)| {
            let mut s = settings.clone();
            s.format = *fmt;
            let bytes = encode_image_with_target(&processed, &s, dest, ffmpeg_path)?;
            Ok((dest.clone(), bytes))
        })
        .collect();

    let mut results = encoded?;
    let primary_bytes = results.first().map(|(_, b)| *b).unwrap_or(0);
    let extras = if results.len() > 1 {
        results.split_off(1)
    } else {
        Vec::new()
    };
    Ok((primary_bytes, extras))
}

/// Shared post-decode processing pipeline (used by both single images and PDF pages).
pub fn apply_post_decode_pipeline(
    decoded: DynamicImage,
    settings: &ImageSettings,
    is_svg: bool,
    ffmpeg_path: Option<&Path>,
) -> Result<DynamicImage> {
    let mut transformed = apply_image_transforms(decoded, settings);
    if settings.fine_rotate_deg.abs() > 0.05 {
        transformed = apply_fine_rotate(transformed, settings.fine_rotate_deg.clamp(-45.0, 45.0));
    }

    // SVGs are already rasterized at target dimensions unless cropped/rotated
    let mut processed = if is_svg
        && settings.crop_aspect.is_none()
        && settings.rotate == 0
        && settings.fine_rotate_deg.abs() <= 0.05
    {
        transformed
    } else {
        resize_image(transformed, &settings.resize, settings.never_upscale)?
    };

    if settings.auto_levels {
        processed = apply_auto_levels(processed);
    }
    if settings.brightness != 0 {
        processed = processed.brighten(settings.brightness.clamp(-100, 100));
    }
    if settings.contrast.abs() > 0.1 {
        processed = processed.adjust_contrast(settings.contrast.clamp(-100.0, 100.0));
    }
    if settings.saturation.abs() > 0.1 {
        processed = adjust_saturation(processed, settings.saturation.clamp(-100.0, 100.0));
    }
    if settings.temperature.abs() > 0.1 || settings.tint.abs() > 0.1 {
        processed = apply_temperature_tint(
            processed,
            settings.temperature.clamp(-100.0, 100.0),
            settings.tint.clamp(-100.0, 100.0),
        );
    }
    if settings.exposure.abs() > 0.01
        || settings.shadows.abs() > 0.1
        || settings.highlights.abs() > 0.1
    {
        processed = apply_tone_recovery(
            processed,
            settings.exposure.clamp(-2.0, 2.0),
            settings.shadows.clamp(-100.0, 100.0),
            settings.highlights.clamp(-100.0, 100.0),
        );
    }
    if settings.clarity.abs() > 0.5 {
        processed = apply_clarity(processed, settings.clarity.clamp(-100.0, 100.0));
    }
    if settings.hue_shift.abs() > 0.5 {
        processed = apply_hue_shift(processed, settings.hue_shift.clamp(-180.0, 180.0));
    }
    if let Some((ref sh_hex, ref hi_hex, strength)) = settings.split_tone {
        if strength > 0.01 {
            processed = apply_split_tone(processed, sh_hex, hi_hex, strength.clamp(0.0, 1.0));
        }
    }
    if settings.grain_strength > 0.01 {
        processed = apply_film_grain(processed, settings.grain_strength.clamp(0.0, 1.0));
    }
    if settings.halation_strength > 0.01 {
        processed = apply_halation(processed, settings.halation_strength.clamp(0.0, 1.0));
    }
    if settings.chromatic_aberration_px > 0 {
        processed = apply_chromatic_aberration(processed, settings.chromatic_aberration_px.min(12));
    }
    if settings.dehaze > 0.5 {
        processed = apply_dehaze(processed, settings.dehaze.clamp(0.0, 100.0));
    }
    if let Some(target_hue) = settings.color_splash_hue {
        processed = apply_color_splash(
            processed,
            target_hue.rem_euclid(360.0),
            settings.color_splash_tolerance.clamp(5.0, 90.0),
        );
    }
    if settings.posterize_levels >= 2 {
        processed = apply_posterize(processed, settings.posterize_levels.clamp(2, 16));
    }
    if settings.orton_glow > 0.01 {
        processed = apply_orton_glow(processed, settings.orton_glow.clamp(0.0, 1.0));
    }
    if settings.sketch_strength > 0.01 {
        processed = apply_ink_sketch(processed, settings.sketch_strength.clamp(0.0, 1.0));
    }
    if settings.halftone_dot_px >= 4 {
        processed = apply_halftone(processed, settings.halftone_dot_px.clamp(4, 24));
    }
    if settings.radial_blur > 0.01 {
        processed = apply_radial_zoom_blur(processed, settings.radial_blur.clamp(0.0, 1.0));
    }
    if settings.solarize_threshold >= 32 {
        processed = apply_solarize(processed, settings.solarize_threshold.clamp(32, 224));
    }
    if settings.emboss_strength > 0.01 {
        processed = apply_emboss(processed, settings.emboss_strength.clamp(0.0, 1.0));
    }
    if settings.oil_paint_radius >= 1 {
        processed = apply_oil_paint(processed, settings.oil_paint_radius.clamp(1, 6));
    }
    if settings.thermal_strength > 0.01 {
        processed = apply_thermal_heatmap(processed, settings.thermal_strength.clamp(0.0, 1.0));
    }
    if settings.cyanotype_strength > 0.01 {
        processed = apply_cyanotype(processed, settings.cyanotype_strength.clamp(0.0, 1.0));
    }
    if settings.dither_levels >= 2 {
        processed = apply_floyd_steinberg_dither(processed, settings.dither_levels.clamp(2, 16));
    }
    if settings.anaglyph_px >= 2 {
        processed = apply_anaglyph_3d(processed, settings.anaglyph_px.clamp(2, 24));
    }
    if settings.neon_edges > 0.01 {
        processed = apply_neon_edges(processed, settings.neon_edges.clamp(0.0, 1.0));
    }
    if settings.kaleidoscope {
        processed = apply_kaleidoscope(processed);
    }
    if settings.stencil_threshold >= 32 {
        processed = apply_stencil_cutout(processed, settings.stencil_threshold.clamp(32, 224));
    }
    if settings.auto_white_balance {
        processed = apply_auto_white_balance(processed);
    }
    if settings.channel_swap != crate::settings::ChannelSwapMode::None {
        processed = apply_channel_swap(processed, settings.channel_swap);
    }
    if settings.light_leak > 0.01 {
        processed = apply_analog_light_leak(processed, settings.light_leak.clamp(0.0, 1.0));
    }
    if settings.lens_distortion.abs() > 0.01 {
        processed = apply_lens_distortion(processed, settings.lens_distortion.clamp(-1.0, 1.0));
    }
    if settings.bloom_strength > 0.01 {
        processed = apply_highlight_bloom(processed, settings.bloom_strength.clamp(0.0, 1.0));
    }
    if settings.mist_strength > 0.01 {
        processed = apply_pro_mist_diffusion(processed, settings.mist_strength.clamp(0.0, 1.0));
    }
    if settings.detail_enhance > 0.01 {
        processed = apply_detail_enhance(processed, settings.detail_enhance.clamp(0.0, 1.0));
    }
    if settings.perspective_tilt.abs() > 0.01 {
        processed = apply_perspective_tilt(processed, settings.perspective_tilt.clamp(-1.0, 1.0));
    }
    if settings.scanlines > 0.01 {
        processed = apply_crt_scanlines(processed, settings.scanlines.clamp(0.0, 1.0));
    }
    if settings.grayscale {
        processed = processed.grayscale();
    }
    if settings.sharpen {
        processed = processed.unsharpen(1.0, 4);
    }
    if settings.filter_preset != ImageFilterPreset::None && settings.filter_intensity > 0.01 {
        processed = apply_filter_with_intensity(
            processed,
            settings.filter_preset,
            settings.filter_intensity,
        );
    }
    if let Some(ref lut_path) = settings.lut_path {
        if !lut_path.as_os_str().is_empty() && settings.filter_intensity > 0.01 {
            processed = apply_cube_lut(processed, lut_path, settings.filter_intensity)?;
        }
    }
    if let Some((ref dark_hex, ref light_hex)) = settings.duotone {
        processed = apply_duotone(processed, dark_hex, light_hex);
    }
    if settings.pixelate_block >= 2 {
        processed = apply_pixelate(processed, settings.pixelate_block.clamp(2, 64));
    }
    if settings.blur_sigma > 0.1 {
        processed = processed.blur(settings.blur_sigma.clamp(0.1, 20.0));
    }
    if settings.tilt_shift > 0.01 {
        processed = apply_tilt_shift(processed, settings.tilt_shift.clamp(0.0, 1.0));
    }
    if !settings.blur_regions.is_empty() {
        processed = apply_blur_regions(processed, &settings.blur_regions);
    }
    let has_replace_bg = settings
        .replace_bg_image
        .as_ref()
        .map(|p| !p.as_os_str().is_empty())
        .unwrap_or(false);
    if let Some(ref bg_spec) = settings.remove_bg_color {
        if !bg_spec.trim().is_empty() {
            processed =
                apply_remove_background(processed, bg_spec.trim(), settings.remove_bg_tolerance);
        }
    } else if has_replace_bg {
        processed = apply_remove_background(processed, "auto", settings.remove_bg_tolerance);
    }
    if let Some(ref bg_img_path) = settings.replace_bg_image {
        if !bg_img_path.as_os_str().is_empty() {
            processed = apply_replace_background(processed, bg_img_path, ffmpeg_path)?;
        }
    }
    if settings.vignette_strength > 0.01 {
        processed = apply_vignette(processed, settings.vignette_strength.clamp(0.0, 1.0));
    }
    if settings.corner_radius_percent > 0.1 {
        processed = apply_rounded_corners(processed, settings.corner_radius_percent);
    }
    if settings.border_px > 0 {
        let hex = settings.border_hex.as_deref().unwrap_or("#ffffff");
        processed = apply_solid_border(processed, settings.border_px.min(400), hex);
    }
    if settings.frame_style != crate::settings::FrameStyle::Plain {
        processed = apply_frame_style(processed, settings.frame_style);
    }
    if settings.frame_padding_px > 0 {
        processed = apply_frame_and_shadow(
            processed,
            settings.frame_padding_px,
            settings.frame_gradient,
            settings.drop_shadow,
            settings.background_hex.as_deref(),
        );
    }

    if let Some(wm) = &settings.watermark {
        processed = apply_watermark(processed, wm, ffmpeg_path)?;
    }

    if let Some(twm) = &settings.text_watermark {
        if !twm.text.trim().is_empty() {
            processed = apply_text_watermark(processed, twm)?;
        }
    }

    if let Some(qro) = &settings.qr_overlay {
        if !qro.content.trim().is_empty() {
            processed = apply_qr_overlay(processed, qro)?;
        }
    }

    if settings.reflection_percent >= 5 {
        processed = apply_glossy_reflection(processed, settings.reflection_percent.clamp(5, 50));
    }

    if let Some(cap) = &settings.caption_text {
        if !cap.trim().is_empty() {
            processed = apply_caption_bar(processed, cap.trim())?;
        }
    }

    Ok(processed)
}

fn apply_frame_and_shadow(
    img: DynamicImage,
    padding_px: u32,
    gradient: FrameGradient,
    drop_shadow: bool,
    bg_hex: Option<&str>,
) -> DynamicImage {
    let pad = padding_px.clamp(4, 160);
    let fg = img.to_rgba8();
    let (fw, fh) = fg.dimensions();
    let canvas_w = fw + pad * 2;
    let canvas_h = fh + pad * 2;

    let (start_rgb, end_rgb) = match gradient {
        FrameGradient::None => {
            let c = parse_hex_rgb(bg_hex.unwrap_or("#f4f4f5"));
            (c, c)
        }
        FrameGradient::Indigo => ([79, 70, 229], [147, 51, 234]),
        FrameGradient::Sunset => ([249, 115, 22], [236, 72, 153]),
        FrameGradient::Ocean => ([6, 182, 212], [59, 130, 246]),
        FrameGradient::Emerald => ([16, 185, 129], [20, 184, 166]),
        FrameGradient::Midnight => ([15, 23, 42], [49, 46, 129]),
    };

    use rayon::prelude::*;
    let mut canvas = image::RgbaImage::new(canvas_w, canvas_h);
    let denom = ((canvas_w + canvas_h).max(1)) as f32;
    let stride = (canvas_w as usize) * 4;
    canvas
        .as_mut()
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let yf = y as f32;
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let t = ((x as f32 + yf) / denom).clamp(0.0, 1.0);
                px[0] = (start_rgb[0] as f32 * (1.0 - t) + end_rgb[0] as f32 * t).round() as u8;
                px[1] = (start_rgb[1] as f32 * (1.0 - t) + end_rgb[1] as f32 * t).round() as u8;
                px[2] = (start_rgb[2] as f32 * (1.0 - t) + end_rgb[2] as f32 * t).round() as u8;
                px[3] = 255;
            }
        });

    if drop_shadow {
        let mut shadow_mask =
            image::RgbaImage::from_pixel(canvas_w, canvas_h, image::Rgba([0, 0, 0, 0]));
        let shadow_offset_y = (pad / 4).clamp(4, 18);
        for (x, y, px) in fg.enumerate_pixels() {
            if px[3] > 0 {
                let sy = (pad + y + shadow_offset_y).min(canvas_h - 1);
                let sx = pad + x;
                let a = ((px[3] as f32) * 0.42).round() as u8;
                shadow_mask.put_pixel(sx, sy, image::Rgba([0, 0, 0, a]));
            }
        }
        let blur_sigma = (pad as f32 * 0.25).clamp(4.0, 16.0);
        let blurred = DynamicImage::ImageRgba8(shadow_mask)
            .blur(blur_sigma)
            .to_rgba8();
        image::imageops::overlay(&mut canvas, &blurred, 0, 0);
    }

    image::imageops::overlay(&mut canvas, &fg, i64::from(pad), i64::from(pad));
    DynamicImage::ImageRgba8(canvas)
}

fn cached_fontdb() -> std::sync::Arc<resvg::usvg::fontdb::Database> {
    static FONTDB: std::sync::OnceLock<std::sync::Arc<resvg::usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    std::sync::Arc::clone(FONTDB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        // Ensure generic `sans-serif` resolves even on minimal Linux systems where
        // fontconfig doesn't map DejaVu Sans by default.
        let has_sans = db
            .query(&resvg::usvg::fontdb::Query {
                families: &[resvg::usvg::fontdb::Family::SansSerif],
                ..Default::default()
            })
            .is_some();
        if !has_sans {
            let fallback = db
                .faces()
                .find_map(|f| f.families.first().map(|(name, _)| name.clone()));
            if let Some(family) = fallback {
                db.set_sans_serif_family(family);
            }
        }
        std::sync::Arc::new(db)
    }))
}

fn apply_duotone(img: DynamicImage, dark_hex: &str, light_hex: &str) -> DynamicImage {
    use rayon::prelude::*;

    let d = parse_hex_rgb(dark_hex);
    let l = parse_hex_rgb(light_hex);
    let mut rgba = img.into_rgba8();

    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let lum =
            (0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2]))
                / 255.0;
        let t = lum.clamp(0.0, 1.0);
        px[0] = (f32::from(d[0]) + (f32::from(l[0]) - f32::from(d[0])) * t)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[1] = (f32::from(d[1]) + (f32::from(l[1]) - f32::from(d[1])) * t)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[2] = (f32::from(d[2]) + (f32::from(l[2]) - f32::from(d[2])) * t)
            .round()
            .clamp(0.0, 255.0) as u8;
    });

    DynamicImage::ImageRgba8(rgba)
}

fn apply_remove_background(img: DynamicImage, spec: &str, tolerance: u8) -> DynamicImage {
    use rayon::prelude::*;

    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }

    let (kr, kg, kb): (f32, f32, f32) = if spec.eq_ignore_ascii_case("auto") {
        let corners = [
            *rgba.get_pixel(0, 0),
            *rgba.get_pixel(w - 1, 0),
            *rgba.get_pixel(0, h - 1),
            *rgba.get_pixel(w - 1, h - 1),
        ];
        let r = corners.iter().map(|p| f32::from(p[0])).sum::<f32>() / 4.0;
        let g = corners.iter().map(|p| f32::from(p[1])).sum::<f32>() / 4.0;
        let b = corners.iter().map(|p| f32::from(p[2])).sum::<f32>() / 4.0;
        (r, g, b)
    } else {
        let [r, g, b] = parse_hex_rgb(spec);
        (f32::from(r), f32::from(g), f32::from(b))
    };

    let tol = f32::from(tolerance.clamp(0, 120));
    let feather = 24.0f32;
    let hard_cut = tol;
    let soft_cut = tol + feather;

    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let dr = f32::from(px[0]) - kr;
        let dg = f32::from(px[1]) - kg;
        let db = f32::from(px[2]) - kb;
        // Perceptual Euclidean RGB distance normalized to 0..255 scale
        let dist = ((dr * dr + dg * dg + db * db) / 3.0).sqrt();
        if dist <= hard_cut {
            px[3] = 0;
        } else if dist < soft_cut {
            let t = (dist - hard_cut) / feather;
            px[3] = ((f32::from(px[3])) * t).round().clamp(0.0, 255.0) as u8;
        }
    });

    DynamicImage::ImageRgba8(rgba)
}

fn apply_blur_regions(
    img: DynamicImage,
    regions: &[crate::settings::NormalizedCrop],
) -> DynamicImage {
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }

    for r in regions {
        let rx = (r.x.clamp(0.0, 1.0) * w as f32).floor() as u32;
        let ry = (r.y.clamp(0.0, 1.0) * h as f32).floor() as u32;
        let rw = (r.width.clamp(0.0, 1.0) * w as f32).ceil() as u32;
        let rh = (r.height.clamp(0.0, 1.0) * h as f32).ceil() as u32;
        if rx >= w || ry >= h {
            continue;
        }
        let cw = rw.min(w - rx);
        let ch = rh.min(h - ry);
        if cw < 2 || ch < 2 {
            continue;
        }
        let sub = image::imageops::crop_imm(&rgba, rx, ry, cw, ch).to_image();
        let sigma = ((cw.min(ch) as f32) * 0.16).clamp(6.0, 24.0);
        let blurred = DynamicImage::ImageRgba8(sub).blur(sigma).into_rgba8();
        image::imageops::replace(&mut rgba, &blurred, i64::from(rx), i64::from(ry));
    }
    DynamicImage::ImageRgba8(rgba)
}

fn apply_auto_levels(img: DynamicImage) -> DynamicImage {
    use rayon::prelude::*;

    let mut rgba = img.into_rgba8();
    let total_px = u64::from(rgba.width()) * u64::from(rgba.height());
    if total_px == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }

    let mut hist = [0u64; 256];
    for px in rgba.pixels() {
        let luma = (0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]))
            .round()
            .clamp(0.0, 255.0) as usize;
        hist[luma] += 1;
    }

    let low_thresh = total_px / 100;
    let high_thresh = total_px.saturating_sub(low_thresh);

    let mut acc = 0u64;
    let mut low = 0usize;
    for (i, &c) in hist.iter().enumerate() {
        acc += c;
        if acc >= low_thresh {
            low = i;
            break;
        }
    }

    acc = 0;
    let mut high = 255usize;
    for (i, &c) in hist.iter().enumerate() {
        acc += c;
        if acc >= high_thresh {
            high = i;
            break;
        }
    }

    if high <= low + 4 {
        return DynamicImage::ImageRgba8(rgba);
    }

    let lo_f = low as f32;
    let scale = 255.0 / (high - low) as f32;
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        px[0] = ((f32::from(px[0]) - lo_f) * scale)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[1] = ((f32::from(px[1]) - lo_f) * scale)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[2] = ((f32::from(px[2]) - lo_f) * scale)
            .round()
            .clamp(0.0, 255.0) as u8;
    });

    DynamicImage::ImageRgba8(rgba)
}

#[inline]
fn apply_sat(r: f32, g: f32, b: f32, sat: f32) -> (f32, f32, f32) {
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    (
        luma + (r - luma) * sat,
        luma + (g - luma) * sat,
        luma + (b - luma) * sat,
    )
}

#[inline]
fn apply_contrast(v: f32, c: f32) -> f32 {
    (v - 128.0) * c + 128.0
}

fn apply_smooth_retouch(img: DynamicImage) -> DynamicImage {
    use rayon::prelude::*;
    let src = img.into_rgba8();
    let (w, h) = src.dimensions();
    if w < 3 || h < 3 {
        return DynamicImage::ImageRgba8(src);
    }
    let src_raw = src.as_raw();
    let stride = (w * 4) as usize;
    let mut out = vec![0u8; src_raw.len()];

    // Parallel edge-preserving bilateral approximation + warm indoor highlight balance
    out.par_chunks_exact_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let y_i = y as i32;
            for x in 0..(w as usize) {
                let idx = x * 4;
                let ci = y * stride + idx;
                let cr = src_raw[ci] as f32;
                let cg = src_raw[ci + 1] as f32;
                let cb = src_raw[ci + 2] as f32;
                let ca = src_raw[ci + 3];

                let mut sr = cr * 2.0;
                let mut sg = cg * 2.0;
                let mut sb = cb * 2.0;
                let mut wt = 2.0f32;

                for dy in [-2i32, -1, 1, 2] {
                    let ny = (y_i + dy).clamp(0, h as i32 - 1) as usize;
                    for dx in [-2i32, -1, 1, 2] {
                        let nx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                        let ni = ny * stride + nx * 4;
                        let nr = src_raw[ni] as f32;
                        let ng = src_raw[ni + 1] as f32;
                        let nb = src_raw[ni + 2] as f32;
                        let diff = (nr - cr).abs() + (ng - cg).abs() + (nb - cb).abs();
                        if diff < 54.0 {
                            let w_pix = 1.0 - (diff / 54.0);
                            sr += nr * w_pix;
                            sg += ng * w_pix;
                            sb += nb * w_pix;
                            wt += w_pix;
                        }
                    }
                }
                let br = (sr / wt) * 1.03 + 4.0;
                let bg = (sg / wt) * 1.02 + 2.0;
                let bb = (sb / wt) * 0.99 + 1.0;
                row[idx] = br.round().clamp(0.0, 255.0) as u8;
                row[idx + 1] = bg.round().clamp(0.0, 255.0) as u8;
                row[idx + 2] = bb.round().clamp(0.0, 255.0) as u8;
                row[idx + 3] = ca;
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap_or(src))
}

fn apply_manga_cel(img: DynamicImage) -> DynamicImage {
    use rayon::prelude::*;
    let src = img.into_rgba8();
    let (w, h) = src.dimensions();
    if w < 3 || h < 3 {
        return DynamicImage::ImageRgba8(src);
    }
    let src_raw = src.as_raw();
    let stride = (w * 4) as usize;
    let mut out = vec![0u8; src_raw.len()];

    let luma_at = |x: usize, y: usize| -> f32 {
        let i = y * stride + x * 4;
        0.299 * src_raw[i] as f32 + 0.587 * src_raw[i + 1] as f32 + 0.114 * src_raw[i + 2] as f32
    };

    out.par_chunks_exact_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let ym1 = y.saturating_sub(1);
            let yp1 = (y + 1).min(h as usize - 1);
            for x in 0..(w as usize) {
                let xm1 = x.saturating_sub(1);
                let xp1 = (x + 1).min(w as usize - 1);
                let gx = -luma_at(xm1, ym1) - 2.0 * luma_at(xm1, y) - luma_at(xm1, yp1)
                    + luma_at(xp1, ym1)
                    + 2.0 * luma_at(xp1, y)
                    + luma_at(xp1, yp1);
                let gy = -luma_at(xm1, ym1) - 2.0 * luma_at(x, ym1) - luma_at(xp1, ym1)
                    + luma_at(xm1, yp1)
                    + 2.0 * luma_at(x, yp1)
                    + luma_at(xp1, yp1);
                let edge = gx.abs() + gy.abs();
                let idx = x * 4;
                let ci = y * stride + idx;
                if edge > 140.0 {
                    row[idx] = 22;
                    row[idx + 1] = 20;
                    row[idx + 2] = 28;
                    row[idx + 3] = src_raw[ci + 3];
                } else {
                    let (sr, sg, sb) = apply_sat(
                        src_raw[ci] as f32,
                        src_raw[ci + 1] as f32,
                        src_raw[ci + 2] as f32,
                        1.35,
                    );
                    // 5-band cel-shaded quantization
                    let q = |v: f32| {
                        ((v.clamp(0.0, 255.0) / 51.0).round() * 51.0).clamp(0.0, 255.0) as u8
                    };
                    row[idx] = q(sr);
                    row[idx + 1] = q(sg);
                    row[idx + 2] = q(sb);
                    row[idx + 3] = src_raw[ci + 3];
                }
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap_or(src))
}

fn apply_time_warp_scan(img: DynamicImage) -> DynamicImage {
    use rayon::prelude::*;
    let src = img.into_rgba8();
    let (w, h) = src.dimensions();
    if w < 4 || h < 4 {
        return DynamicImage::ImageRgba8(src);
    }
    let src_raw = src.as_raw();
    let stride = (w * 4) as usize;
    let scan_y = ((h as f32) * 0.55) as usize;
    let line_half = ((h as f32) * 0.008).clamp(2.0, 6.0);
    let mut out = vec![0u8; src_raw.len()];

    out.par_chunks_exact_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let dist_line = (y as f32 - scan_y as f32).abs();
            let wave_shift = if y < scan_y {
                let t = (y as f32) / (scan_y.max(1) as f32);
                ((t * std::f32::consts::TAU * 1.5).sin() * (w as f32) * 0.055) as i32
            } else {
                0
            };
            for x in 0..(w as usize) {
                let idx = x * 4;
                if dist_line <= line_half {
                    let glow = 1.0 - (dist_line / (line_half + 0.5));
                    let si = y * stride + idx;
                    row[idx] = ((src_raw[si] as f32) * (1.0 - glow) + 34.0 * glow) as u8;
                    row[idx + 1] = ((src_raw[si + 1] as f32) * (1.0 - glow) + 211.0 * glow) as u8;
                    row[idx + 2] = ((src_raw[si + 2] as f32) * (1.0 - glow) + 238.0 * glow) as u8;
                    row[idx + 3] = src_raw[si + 3];
                } else {
                    let sx = (x as i32 + wave_shift).clamp(0, w as i32 - 1) as usize;
                    let si = y * stride + sx * 4;
                    row[idx..idx + 4].copy_from_slice(&src_raw[si..si + 4]);
                }
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap_or(src))
}

fn apply_super8_film(img: DynamicImage) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let stride = (w * 4) as usize;
    let wf = w as f32;
    let hf = h as f32;

    rgba.as_mut()
        .par_chunks_exact_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let yn = y as f32 / hf;
            for x in 0..(w as usize) {
                let idx = x * 4;
                let xn = x as f32 / wf;
                let r = row[idx] as f32;
                let g = row[idx + 1] as f32;
                let b = row[idx + 2] as f32;

                // Warm Kodak Super 8 grade + lifted faded blacks
                let mut nr = apply_contrast(r * 1.08 + 14.0, 1.08);
                let mut ng = apply_contrast(g * 1.01 + 8.0, 1.05);
                let mut nb = apply_contrast(b * 0.84 + 16.0, 1.02);

                // Subtle warm amber light leak in top-left corner
                let leak_d = ((xn * 1.35).powi(2) + (yn * 1.35).powi(2)).sqrt();
                if leak_d < 0.85 {
                    let leak = (1.0 - leak_d / 0.85).powi(2) * 0.42;
                    nr += 190.0 * leak;
                    ng += 88.0 * leak;
                    nb += 18.0 * leak;
                }

                // Fast deterministic procedural film grain
                let hval = ((x as u32).wrapping_mul(374_761_393)
                    ^ (y as u32).wrapping_mul(668_265_263))
                .wrapping_mul(1_274_126_177);
                let grain = (((hval >> 24) as f32) / 255.0 - 0.5) * 24.0;

                row[idx] = (nr + grain).round().clamp(0.0, 255.0) as u8;
                row[idx + 1] = (ng + grain).round().clamp(0.0, 255.0) as u8;
                row[idx + 2] = (nb + grain).round().clamp(0.0, 255.0) as u8;
            }
        });

    apply_vignette(DynamicImage::ImageRgba8(rgba), 0.32)
}

fn apply_filter_preset(img: DynamicImage, preset: ImageFilterPreset) -> DynamicImage {
    use rayon::prelude::*;

    match preset {
        ImageFilterPreset::None => return img,
        ImageFilterPreset::SmoothRetouch => return apply_smooth_retouch(img),
        ImageFilterPreset::Manga => return apply_manga_cel(img),
        ImageFilterPreset::TimeWarp => return apply_time_warp_scan(img),
        ImageFilterPreset::Super8 => return apply_super8_film(img),
        _ => {}
    }

    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;
        let (nr, ng, nb) = match preset {
            ImageFilterPreset::None
            | ImageFilterPreset::SmoothRetouch
            | ImageFilterPreset::Manga
            | ImageFilterPreset::TimeWarp
            | ImageFilterPreset::Super8 => (r, g, b),
            ImageFilterPreset::Sepia => (
                0.393 * r + 0.769 * g + 0.189 * b,
                0.349 * r + 0.686 * g + 0.168 * b,
                0.272 * r + 0.534 * g + 0.131 * b,
            ),
            ImageFilterPreset::Warm => (r * 1.12 + 8.0, g * 1.03, b * 0.88),
            ImageFilterPreset::Cool => (r * 0.88, g * 1.02, b * 1.15 + 6.0),
            ImageFilterPreset::Vintage => (
                0.9 * r + 0.15 * g + 14.0,
                0.08 * r + 0.85 * g + 10.0,
                0.06 * r + 0.12 * g + 0.72 * b + 18.0,
            ),
            ImageFilterPreset::HighContrastBw => {
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                let contrasted = (luma - 128.0) * 1.45 + 128.0;
                (contrasted, contrasted, contrasted)
            }
            ImageFilterPreset::Invert => (255.0 - r, 255.0 - g, 255.0 - b),
            // 1. Clarendon: cool shadows, bright highlights, crisp contrast & vibrance
            ImageFilterPreset::Clarendon => {
                let (sr, sg, sb) = apply_sat(r, g, b, 1.24);
                let cool_shadow = ((128.0 - (0.3 * r + 0.59 * g + 0.11 * b)).max(0.0)) * 0.14;
                (
                    apply_contrast(sr, 1.20) - cool_shadow * 0.35,
                    apply_contrast(sg, 1.20) + cool_shadow * 0.25,
                    apply_contrast(sb, 1.20) + cool_shadow * 1.15,
                )
            }
            // 2. Juno: bright highlights + rich warm reds/oranges/yellows
            ImageFilterPreset::Juno => {
                let (sr, sg, sb) = apply_sat(r, g, b, 1.22);
                (
                    apply_contrast(sr * 1.08 + 6.0, 1.12),
                    apply_contrast(sg * 1.05 + 4.0, 1.10),
                    apply_contrast(sb * 0.94 + 2.0, 1.06),
                )
            }
            // 3. Valencia: nostalgic yellow/amber warmth + gentle exposure lift
            ImageFilterPreset::Valencia => (r * 1.08 + 16.0, g * 1.05 + 11.0, b * 0.88 + 6.0),
            // 4. Gingham: hazy vintage fade + softened colors
            ImageFilterPreset::Gingham => {
                let (sr, sg, sb) = apply_sat(r, g, b, 0.78);
                (sr * 0.88 + 26.0, sg * 0.88 + 24.0, sb * 0.92 + 30.0)
            }
            // 5. Lark: bright, cool, enhanced blues & greens for landscapes
            ImageFilterPreset::Lark => (r * 0.97 + 10.0, g * 1.09 + 10.0, b * 1.10 + 12.0),
            // 6. Ludwig: warm reds preserved, cool tones subtly muted, clean contrast
            ImageFilterPreset::Ludwig => {
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                let nr = luma + (r - luma) * 1.16;
                let ng = luma + (g - luma) * 0.88;
                let nb = luma + (b - luma) * 0.84;
                (
                    apply_contrast(nr + 4.0, 1.08),
                    apply_contrast(ng, 1.08),
                    apply_contrast(nb, 1.06),
                )
            }
            // 7. Lo-Fi: deep shadows + strong saturation & contrast punch
            ImageFilterPreset::Lofi => {
                let (sr, sg, sb) = apply_sat(r, g, b, 1.38);
                (
                    apply_contrast(sr, 1.32) - 4.0,
                    apply_contrast(sg, 1.30) - 4.0,
                    apply_contrast(sb, 1.30) - 4.0,
                )
            }
            // 8. X-Pro II: high contrast + warm golden highlights + cool shadows (+ vignette below)
            ImageFilterPreset::Xpro2 => {
                let (sr, sg, sb) = apply_sat(r, g, b, 1.25);
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                let hi = ((luma - 128.0).max(0.0)) * 0.16;
                let lo = ((128.0 - luma).max(0.0)) * 0.12;
                (
                    apply_contrast(sr, 1.28) + hi * 1.1,
                    apply_contrast(sg, 1.25) + hi * 0.65,
                    apply_contrast(sb, 1.22) + lo * 1.2 - hi * 0.4,
                )
            }
            // 9. Sierra: dreamy muted contrast + warm glow (+ subtle vignette below)
            ImageFilterPreset::Sierra => {
                let (sr, sg, sb) = apply_sat(r, g, b, 0.86);
                (
                    apply_contrast(sr, 0.88) + 14.0,
                    apply_contrast(sg, 0.88) + 12.0,
                    apply_contrast(sb, 0.90) + 16.0,
                )
            }
            // 10. Aden: pastel desaturated tones + soft pink/lavender warmth
            ImageFilterPreset::Aden => {
                let (sr, sg, sb) = apply_sat(r, g, b, 0.72);
                (sr * 0.96 + 20.0, sg * 0.92 + 16.0, sb * 0.94 + 22.0)
            }
            // 11. G6 (Brew): warm retro film with amber highlights & faded cool shadows
            ImageFilterPreset::G6Brew => {
                let (sr, sg, sb) = apply_sat(r, g, b, 0.94);
                (
                    apply_contrast(sr * 1.07 + 12.0, 1.08),
                    apply_contrast(sg * 1.02 + 8.0, 1.06),
                    apply_contrast(sb * 0.90 + 16.0, 1.02),
                )
            }
            // 13. Cozy: gentle portrait warmth & soft S-curve contrast
            ImageFilterPreset::Cozy => {
                let (sr, sg, sb) = apply_sat(r, g, b, 1.08);
                (
                    apply_contrast(sr * 1.06 + 10.0, 0.96),
                    apply_contrast(sg * 1.02 + 6.0, 0.96),
                    apply_contrast(sb * 0.93 + 6.0, 0.96),
                )
            }
            // 15. S5 / Tonal: crisp editorial high-contrast monochrome
            ImageFilterPreset::S5Tonal => {
                let luma = 0.36 * r + 0.54 * g + 0.10 * b;
                let crisp = apply_contrast(luma, 1.38) + 4.0;
                (crisp, crisp, crisp)
            }
        };
        px[0] = nr.round().clamp(0.0, 255.0) as u8;
        px[1] = ng.round().clamp(0.0, 255.0) as u8;
        px[2] = nb.round().clamp(0.0, 255.0) as u8;
    });

    let graded = DynamicImage::ImageRgba8(rgba);
    match preset {
        ImageFilterPreset::Xpro2 => apply_vignette(graded, 0.58),
        ImageFilterPreset::Sierra => apply_vignette(graded, 0.34),
        _ => graded,
    }
}

fn apply_filter_with_intensity(
    img: DynamicImage,
    preset: ImageFilterPreset,
    intensity: f32,
) -> DynamicImage {
    use rayon::prelude::*;
    let t = intensity.clamp(0.0, 1.0);
    if t <= 0.01 || preset == ImageFilterPreset::None {
        return img;
    }
    if t >= 0.995 {
        return apply_filter_preset(img, preset);
    }
    let orig = img.to_rgba8();
    let mut filt = apply_filter_preset(DynamicImage::ImageRgba8(orig.clone()), preset).into_rgba8();
    let orig_raw = orig.as_raw();
    let inv = 1.0 - t;
    filt.as_mut()
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, px)| {
            let oi = i * 4;
            for c in 0..3 {
                let blended = orig_raw[oi + c] as f32 * inv + px[c] as f32 * t;
                px[c] = blended.round().clamp(0.0, 255.0) as u8;
            }
        });
    DynamicImage::ImageRgba8(filt)
}

/// Composites a keyed/transparent subject image cleanly over a cover-scaled background photo.
fn apply_replace_background(
    subject: DynamicImage,
    bg_path: &Path,
    ffmpeg_path: Option<&Path>,
) -> Result<DynamicImage> {
    use rayon::prelude::*;
    if !bg_path.is_file() {
        return Err(WandelError::ImageDecode(format!(
            "Background image not found: {}",
            bg_path.display()
        )));
    }
    let subj = subject.into_rgba8();
    let (w, h) = subj.dimensions();
    if w == 0 || h == 0 {
        return Ok(DynamicImage::ImageRgba8(subj));
    }

    let bg_decoded = decode_image(bg_path, &ResizeMode::Original, false, ffmpeg_path)?;
    let (bw, bh) = bg_decoded.dimensions();
    // Cover-crop background to match subject aspect ratio before resizing
    let target_ar = w as f64 / h as f64;
    let bg_ar = bw.max(1) as f64 / bh.max(1) as f64;
    let bg_cropped = if (bg_ar - target_ar).abs() > 0.01 {
        if bg_ar > target_ar {
            let cw = ((bh as f64) * target_ar).round().clamp(1.0, bw as f64) as u32;
            let cx = (bw - cw) / 2;
            bg_decoded.crop_imm(cx, 0, cw, bh)
        } else {
            let ch = ((bw as f64) / target_ar).round().clamp(1.0, bh as f64) as u32;
            let cy = (bh - ch) / 2;
            bg_decoded.crop_imm(0, cy, bw, ch)
        }
    } else {
        bg_decoded
    };
    let mut bg = resize_image(
        bg_cropped,
        &ResizeMode::Exact {
            width: w,
            height: h,
            keep_aspect_ratio: false,
        },
        false,
    )?
    .into_rgba8();

    let subj_raw = subj.as_raw();
    bg.as_mut()
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, dst)| {
            let si = i * 4;
            let sa = subj_raw[si + 3] as f32 / 255.0;
            if sa > 0.004 {
                let inv = 1.0 - sa;
                for c in 0..3 {
                    let s = subj_raw[si + c] as f32;
                    let d = dst[c] as f32;
                    dst[c] = (s * sa + d * inv).round().clamp(0.0, 255.0) as u8;
                }
                dst[3] = 255;
            }
        });

    Ok(DynamicImage::ImageRgba8(bg))
}

struct CubeLut3D {
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
    data: Vec<[f32; 3]>,
}

fn parse_cube_lut(path: &Path) -> Result<CubeLut3D> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        WandelError::ImageDecode(format!(
            "Failed to read .cube LUT '{}': {}",
            path.display(),
            e
        ))
    })?;
    let mut size: usize = 0;
    let mut domain_min = [0.0f32; 3];
    let mut domain_max = [1.0f32; 3];
    let mut data: Vec<[f32; 3]> = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        if first.eq_ignore_ascii_case("TITLE") || first.eq_ignore_ascii_case("LUT_1D_SIZE") {
            continue;
        }
        if first.eq_ignore_ascii_case("LUT_3D_SIZE") {
            size = parts
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            if !(2..=129).contains(&size) {
                return Err(WandelError::ImageDecode(format!(
                    "Unsupported LUT_3D_SIZE {} (expected 2..=129)",
                    size
                )));
            }
            data.reserve(size * size * size);
            continue;
        }
        if first.eq_ignore_ascii_case("DOMAIN_MIN") {
            if let (Some(r), Some(g), Some(b)) = (
                parts.next().and_then(|v| v.parse::<f32>().ok()),
                parts.next().and_then(|v| v.parse::<f32>().ok()),
                parts.next().and_then(|v| v.parse::<f32>().ok()),
            ) {
                domain_min = [r, g, b];
            }
            continue;
        }
        if first.eq_ignore_ascii_case("DOMAIN_MAX") {
            if let (Some(r), Some(g), Some(b)) = (
                parts.next().and_then(|v| v.parse::<f32>().ok()),
                parts.next().and_then(|v| v.parse::<f32>().ok()),
                parts.next().and_then(|v| v.parse::<f32>().ok()),
            ) {
                domain_max = [r, g, b];
            }
            continue;
        }
        if let (Ok(r), Some(g), Some(b)) = (
            first.parse::<f32>(),
            parts.next().and_then(|v| v.parse::<f32>().ok()),
            parts.next().and_then(|v| v.parse::<f32>().ok()),
        ) {
            data.push([r, g, b]);
        }
    }

    let expected = size.saturating_mul(size).saturating_mul(size);
    if size < 2 || data.len() < expected {
        return Err(WandelError::ImageDecode(format!(
            "Invalid .cube 3D LUT '{}': expected {} RGB entries for size {}, found {}",
            path.display(),
            expected,
            size,
            data.len()
        )));
    }
    data.truncate(expected);

    Ok(CubeLut3D {
        size,
        domain_min,
        domain_max,
        data,
    })
}

/// Applies a standard `.cube` 3D LUT using parallel `rayon` trilinear interpolation,
/// blended with `intensity` (`0.0..=1.0`).
pub fn apply_cube_lut(img: DynamicImage, lut_path: &Path, intensity: f32) -> Result<DynamicImage> {
    use rayon::prelude::*;

    let t = intensity.clamp(0.0, 1.0);
    if t <= 0.01 {
        return Ok(img);
    }

    let lut = parse_cube_lut(lut_path)?;
    let n = lut.size;
    let max_idx = (n - 1) as f32;
    let inv_t = 1.0 - t;
    let span = [
        (lut.domain_max[0] - lut.domain_min[0]).max(1e-5),
        (lut.domain_max[1] - lut.domain_min[1]).max(1e-5),
        (lut.domain_max[2] - lut.domain_min[2]).max(1e-5),
    ];

    let sample =
        |ri: usize, gi: usize, bi: usize| -> [f32; 3] { lut.data[ri + gi * n + bi * n * n] };

    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let r_in = px[0] as f32 / 255.0;
        let g_in = px[1] as f32 / 255.0;
        let b_in = px[2] as f32 / 255.0;

        let rf = ((r_in - lut.domain_min[0]) / span[0]).clamp(0.0, 1.0) * max_idx;
        let gf = ((g_in - lut.domain_min[1]) / span[1]).clamp(0.0, 1.0) * max_idx;
        let bf = ((b_in - lut.domain_min[2]) / span[2]).clamp(0.0, 1.0) * max_idx;

        let r0 = (rf.floor() as usize).min(n - 1);
        let g0 = (gf.floor() as usize).min(n - 1);
        let b0 = (bf.floor() as usize).min(n - 1);
        let r1 = (r0 + 1).min(n - 1);
        let g1 = (g0 + 1).min(n - 1);
        let b1 = (b0 + 1).min(n - 1);

        let dr = rf - r0 as f32;
        let dg = gf - g0 as f32;
        let db = bf - b0 as f32;

        let c000 = sample(r0, g0, b0);
        let c100 = sample(r1, g0, b0);
        let c010 = sample(r0, g1, b0);
        let c110 = sample(r1, g1, b0);
        let c001 = sample(r0, g0, b1);
        let c101 = sample(r1, g0, b1);
        let c011 = sample(r0, g1, b1);
        let c111 = sample(r1, g1, b1);

        let mut out = [0.0f32; 3];
        for c in 0..3 {
            let c00 = c000[c] + (c100[c] - c000[c]) * dr;
            let c10 = c010[c] + (c110[c] - c010[c]) * dr;
            let c01 = c001[c] + (c101[c] - c001[c]) * dr;
            let c11 = c011[c] + (c111[c] - c011[c]) * dr;
            let c0 = c00 + (c10 - c00) * dg;
            let c1 = c01 + (c11 - c01) * dg;
            out[c] = (c0 + (c1 - c0) * db).clamp(0.0, 1.0) * 255.0;
        }

        px[0] = (px[0] as f32 * inv_t + out[0] * t)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[1] = (px[1] as f32 * inv_t + out[1] * t)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[2] = (px[2] as f32 * inv_t + out[2] * t)
            .round()
            .clamp(0.0, 255.0) as u8;
    });

    Ok(DynamicImage::ImageRgba8(rgba))
}

fn apply_temperature_tint(img: DynamicImage, temperature: f32, tint: f32) -> DynamicImage {
    use rayon::prelude::*;

    // Temperature: positive warms (+R, -B); negative cools (-R, +B)
    // Tint: positive shifts toward magenta (+R, -G, +B); negative shifts toward green (-R, +G, -B)
    let temp_n = temperature.clamp(-100.0, 100.0) / 100.0;
    let tint_n = tint.clamp(-100.0, 100.0) / 100.0;
    let r_delta = temp_n * 38.0 + tint_n * 18.0;
    let g_delta = temp_n * 6.0 - tint_n * 32.0;
    let b_delta = -temp_n * 38.0 + tint_n * 18.0;

    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        px[0] = (px[0] as f32 + r_delta).round().clamp(0.0, 255.0) as u8;
        px[1] = (px[1] as f32 + g_delta).round().clamp(0.0, 255.0) as u8;
        px[2] = (px[2] as f32 + b_delta).round().clamp(0.0, 255.0) as u8;
    });
    DynamicImage::ImageRgba8(rgba)
}

fn apply_tone_recovery(
    img: DynamicImage,
    exposure_ev: f32,
    shadows: f32,
    highlights: f32,
) -> DynamicImage {
    use rayon::prelude::*;

    let gain = 2.0_f32.powf(exposure_ev.clamp(-2.0, 2.0));
    let sh_n = shadows.clamp(-100.0, 100.0) / 100.0;
    let hi_n = highlights.clamp(-100.0, 100.0) / 100.0;

    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let mut r = (px[0] as f32 / 255.0) * gain;
        let mut g = (px[1] as f32 / 255.0) * gain;
        let mut b = (px[2] as f32 / 255.0) * gain;

        let luma = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
        // Smooth luminance-weighted masks: shadows affect darks, highlights affect brights
        let shadow_w = (1.0 - luma) * (1.0 - luma);
        let highlight_w = luma * luma;
        let delta = sh_n * 0.42 * shadow_w + hi_n * 0.42 * highlight_w;

        r = (r + delta).clamp(0.0, 1.0);
        g = (g + delta).clamp(0.0, 1.0);
        b = (b + delta).clamp(0.0, 1.0);

        px[0] = (r * 255.0).round() as u8;
        px[1] = (g * 255.0).round() as u8;
        px[2] = (b * 255.0).round() as u8;
    });
    DynamicImage::ImageRgba8(rgba)
}

/// Applies midtone local contrast (clarity) by blending a high-pass detail layer
/// weighted toward midtones (`4 * luma * (1 - luma)`).
fn apply_clarity(img: DynamicImage, clarity: f32) -> DynamicImage {
    use rayon::prelude::*;

    let blurred = img.blur(2.0).into_rgba8();
    let mut rgba = img.into_rgba8();
    let blur_raw = blurred.as_raw();
    let amount = (clarity.clamp(-100.0, 100.0) / 100.0) * 1.15;

    rgba.as_mut()
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, px)| {
            let off = i * 4;
            let luma = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
            let mid_weight = (4.0 * luma * (1.0 - luma)).clamp(0.15, 1.0);
            let k = amount * mid_weight;
            for c in 0..3 {
                let orig = px[c] as f32;
                let low = blur_raw[off + c] as f32;
                px[c] = (orig + (orig - low) * k).round().clamp(0.0, 255.0) as u8;
            }
        });
    DynamicImage::ImageRgba8(rgba)
}

/// Rotates pixel hues by `degrees` (`-180.0..=180.0`) in HSL space across CPU cores.
fn apply_hue_shift(img: DynamicImage, degrees: f32) -> DynamicImage {
    use rayon::prelude::*;

    let shift = degrees / 360.0;
    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        if d <= 1e-5 {
            return;
        }
        let l = (max + min) * 0.5;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let mut h = if (max - r).abs() <= 1e-6 {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if (max - g).abs() <= 1e-6 {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h = (h / 6.0 + shift).rem_euclid(1.0);

        let hue_to_rgb = |p: f32, q: f32, mut t: f32| -> f32 {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };

        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        px[0] = (hue_to_rgb(p, q, h + 1.0 / 3.0) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[1] = (hue_to_rgb(p, q, h) * 255.0).round().clamp(0.0, 255.0) as u8;
        px[2] = (hue_to_rgb(p, q, h - 1.0 / 3.0) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8;
    });
    DynamicImage::ImageRgba8(rgba)
}

/// Applies cinematic split-toning by tinting shadows toward `shadow_hex` and highlights toward
/// `highlight_hex` with overall blend `strength` (`0.0..=1.0`).
fn apply_split_tone(
    img: DynamicImage,
    shadow_hex: &str,
    highlight_hex: &str,
    strength: f32,
) -> DynamicImage {
    use rayon::prelude::*;

    let [sr, sg, sb] = parse_hex_rgb(shadow_hex);
    let [hr, hg, hb] = parse_hex_rgb(highlight_hex);
    let k = strength.clamp(0.0, 1.0) * 0.55;

    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;
        let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        let sh_w = (1.0 - luma) * (1.0 - luma) * k;
        let hi_w = luma * luma * k;
        let base_w = (1.0 - sh_w - hi_w).max(0.0);

        px[0] = (r * base_w + sr as f32 * sh_w + hr as f32 * hi_w)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[1] = (g * base_w + sg as f32 * sh_w + hg as f32 * hi_w)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[2] = (b * base_w + sb as f32 * sh_w + hb as f32 * hi_w)
            .round()
            .clamp(0.0, 255.0) as u8;
    });
    DynamicImage::ImageRgba8(rgba)
}

/// Applies deterministic fine monochrome analog film grain in parallel across pixels.
fn apply_film_grain(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;

    let mut rgba = img.into_rgba8();
    let (w, _) = rgba.dimensions();
    let amp = strength.clamp(0.0, 1.0) * 42.0;

    rgba.as_mut()
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(idx, px)| {
            let x = (idx as u32) % w.max(1);
            let y = (idx as u32) / w.max(1);
            // Fast deterministic Wang/PCG-style pixel hash in [-1.0, 1.0]
            let mut h = x
                .wrapping_mul(374_761_393)
                .wrapping_add(y.wrapping_mul(668_265_263));
            h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
            h ^= h >> 16;
            let n1 = (h & 0xffff) as f32 / 32767.5 - 1.0;
            let n2 = ((h >> 16) & 0xffff) as f32 / 32767.5 - 1.0;
            // Triangular distribution for organic film grain
            let noise = (n1 + n2) * 0.5 * amp;
            px[0] = (px[0] as f32 + noise).round().clamp(0.0, 255.0) as u8;
            px[1] = (px[1] as f32 + noise).round().clamp(0.0, 255.0) as u8;
            px[2] = (px[2] as f32 + noise).round().clamp(0.0, 255.0) as u8;
        });
    DynamicImage::ImageRgba8(rgba)
}

/// Applies 35mm film halation: isolates bright highlights (`luma > 0.72`), blurs them softly,
/// and adds a warm red-amber cinematic bloom around bright light sources.
fn apply_halation(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;

    let src = img.into_rgba8();
    let (w, h) = src.dimensions();
    let src_raw = src.as_raw();
    let mut hi_raw = vec![0u8; src_raw.len()];

    hi_raw
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, dst)| {
            let off = i * 4;
            let r = src_raw[off] as f32 / 255.0;
            let g = src_raw[off + 1] as f32 / 255.0;
            let b = src_raw[off + 2] as f32 / 255.0;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            if luma > 0.72 {
                let excess = ((luma - 0.72) / 0.28).clamp(0.0, 1.0);
                dst[0] = (excess * 255.0).round() as u8;
                dst[1] = (excess * 110.0).round() as u8;
                dst[2] = (excess * 30.0).round() as u8;
                dst[3] = 255;
            }
        });

    let hi_img = DynamicImage::ImageRgba8(
        image::RgbaImage::from_raw(w, h, hi_raw).expect("halation buffer size"),
    );
    let sigma = ((w.min(h) as f32) * 0.012).clamp(2.0, 10.0);
    let glow = hi_img.blur(sigma).into_rgba8();
    let glow_raw = glow.as_raw();

    let mut out = src;
    let k = strength.clamp(0.0, 1.0) * 0.95;
    out.as_mut()
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, px)| {
            let off = i * 4;
            px[0] = (px[0] as f32 + glow_raw[off] as f32 * k)
                .round()
                .clamp(0.0, 255.0) as u8;
            px[1] = (px[1] as f32 + glow_raw[off + 1] as f32 * k)
                .round()
                .clamp(0.0, 255.0) as u8;
            px[2] = (px[2] as f32 + glow_raw[off + 2] as f32 * k)
                .round()
                .clamp(0.0, 255.0) as u8;
        });
    DynamicImage::ImageRgba8(out)
}

/// Applies horizontal RGB chromatic aberration by shifting Red right and Blue left by `offset_px`.
fn apply_chromatic_aberration(img: DynamicImage, offset_px: u32) -> DynamicImage {
    use rayon::prelude::*;

    let src = img.into_rgba8();
    let (w, h) = src.dimensions();
    if w < 2 || h == 0 || offset_px == 0 {
        return DynamicImage::ImageRgba8(src);
    }
    let off_i = offset_px.min(12) as i64;
    let src_raw = src.as_raw();
    let mut out_raw = vec![0u8; src_raw.len()];
    let row_stride = (w as usize) * 4;

    out_raw
        .par_chunks_exact_mut(row_stride)
        .enumerate()
        .for_each(|(y, dst_row)| {
            let src_row_off = y * row_stride;
            for x in 0..w as usize {
                let rx = (x as i64 - off_i).clamp(0, w as i64 - 1) as usize;
                let bx = (x as i64 + off_i).clamp(0, w as i64 - 1) as usize;
                let di = x * 4;
                dst_row[di] = src_raw[src_row_off + rx * 4];
                dst_row[di + 1] = src_raw[src_row_off + di + 1];
                dst_row[di + 2] = src_raw[src_row_off + bx * 4 + 2];
                dst_row[di + 3] = src_raw[src_row_off + di + 3];
            }
        });

    DynamicImage::ImageRgba8(
        image::RgbaImage::from_raw(w, h, out_raw).expect("chromatic buffer size"),
    )
}

/// Pure-Rust parallel atmospheric dehaze: estimates atmospheric veil via per-pixel dark channel,
/// subtracts haze when positive (or adds dreamy mist when negative), and restores local saturation.
fn apply_dehaze(img: DynamicImage, dehaze: f32) -> DynamicImage {
    use rayon::prelude::*;

    let k = (dehaze.clamp(-100.0, 100.0) / 100.0) * 0.65;
    let sat_boost = 1.0 + k * 0.35;
    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let dark = r.min(g).min(b);
        let t = (1.0 - k * dark * 0.85).clamp(0.32, 1.8);
        let mut nr = ((r - 0.92 * (1.0 - t)) / t).clamp(0.0, 1.0);
        let mut ng = ((g - 0.92 * (1.0 - t)) / t).clamp(0.0, 1.0);
        let mut nb = ((b - 0.92 * (1.0 - t)) / t).clamp(0.0, 1.0);
        let luma = 0.299 * nr + 0.587 * ng + 0.114 * nb;
        nr = (luma + (nr - luma) * sat_boost).clamp(0.0, 1.0);
        ng = (luma + (ng - luma) * sat_boost).clamp(0.0, 1.0);
        nb = (luma + (nb - luma) * sat_boost).clamp(0.0, 1.0);
        px[0] = (nr * 255.0).round() as u8;
        px[1] = (ng * 255.0).round() as u8;
        px[2] = (nb * 255.0).round() as u8;
    });
    DynamicImage::ImageRgba8(rgba)
}

/// Adds a uniform solid gallery mat border of `border_px` around all four edges of `img`.
fn apply_solid_border(img: DynamicImage, border_px: u32, hex: &str) -> DynamicImage {
    let b = border_px.min(80);
    if b == 0 {
        return img;
    }
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    let [r, g, bl] = parse_hex_rgb(hex);
    let mut canvas =
        image::RgbaImage::from_pixel(w + b * 2, h + b * 2, image::Rgba([r, g, bl, 255]));
    image::imageops::overlay(&mut canvas, &rgba, i64::from(b), i64::from(b));
    DynamicImage::ImageRgba8(canvas)
}

/// Pure-Rust parallel arbitrary-angle horizon rotation with automatic largest-inscribed-rectangle
/// crop of the original aspect ratio so straightened photos never have black corner wedges.
fn apply_fine_rotate(img: DynamicImage, deg: f32) -> DynamicImage {
    use rayon::prelude::*;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 4 || h < 4 || deg.abs() <= 0.05 {
        return DynamicImage::ImageRgba8(rgba);
    }

    let rad = deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let abs_cos = cos_a.abs();
    let abs_sin = sin_a.abs();

    let wf = w as f32;
    let hf = h as f32;
    // Uniform scale factor s <= 1 so the inscribed same-aspect rectangle fits inside rotated bounds
    let scale_w = wf / (wf * abs_cos + hf * abs_sin);
    let scale_h = hf / (wf * abs_sin + hf * abs_cos);
    let scale = scale_w.min(scale_h).clamp(0.1, 1.0);

    let out_w = ((wf * scale).floor() as u32).max(2);
    let out_h = ((hf * scale).floor() as u32).max(2);

    let src_cx = (wf - 1.0) * 0.5;
    let src_cy = (hf - 1.0) * 0.5;
    let dst_cx = (out_w as f32 - 1.0) * 0.5;
    let dst_cy = (out_h as f32 - 1.0) * 0.5;

    let src_raw = rgba.as_raw();
    let stride = (w as usize) * 4;
    let mut out_raw = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let out_stride = (out_w as usize) * 4;

    out_raw
        .par_chunks_mut(out_stride)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = y as f32 - dst_cy;
            for x in 0..(out_w as usize) {
                let dx = x as f32 - dst_cx;
                // Inverse rotation to sample source pixel
                let sx = (dx * cos_a + dy * sin_a + src_cx).clamp(0.0, wf - 1.001);
                let sy = (-dx * sin_a + dy * cos_a + src_cy).clamp(0.0, hf - 1.001);
                let x0 = sx.floor() as usize;
                let y0 = sy.floor() as usize;
                let x1 = (x0 + 1).min(w as usize - 1);
                let y1 = (y0 + 1).min(h as usize - 1);
                let fx = sx - x0 as f32;
                let fy = sy - y0 as f32;

                let i00 = y0 * stride + x0 * 4;
                let i10 = y0 * stride + x1 * 4;
                let i01 = y1 * stride + x0 * 4;
                let i11 = y1 * stride + x1 * 4;

                let dst_i = x * 4;
                for c in 0..4 {
                    let top = src_raw[i00 + c] as f32 * (1.0 - fx) + src_raw[i10 + c] as f32 * fx;
                    let bot = src_raw[i01 + c] as f32 * (1.0 - fx) + src_raw[i11 + c] as f32 * fx;
                    row[dst_i + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                }
            }
        });

    let out_img = image::RgbaImage::from_raw(out_w, out_h, out_raw).unwrap_or(rgba);
    DynamicImage::ImageRgba8(out_img)
}

/// Pure-Rust parallel Tilt-Shift miniature blur: keeps the central horizontal band razor-sharp
/// and smoothly blends into a Gaussian-blurred top and bottom for shallow depth-of-field.
fn apply_tilt_shift(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.01 {
        return img;
    }
    let sigma = 2.0 + s * 8.0;
    let blurred = img.blur(sigma).to_rgba8();
    let mut sharp = img.to_rgba8();
    let (w, h) = sharp.dimensions();
    if h < 4 {
        return DynamicImage::ImageRgba8(sharp);
    }

    let stride = (w as usize) * 4;
    let blur_raw = blurred.as_raw();
    let hf = (h - 1) as f32;

    sharp
        .as_mut()
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let norm_y = y as f32 / hf;
            // Distance from horizontal center (0.0 at center, 0.5 at top/bottom)
            let dist = (norm_y - 0.5).abs();
            // Inner 15% half-band stays completely sharp; smoothly ramps to full blur by 0.45
            let t = ((dist - 0.15) / 0.30).clamp(0.0, 1.0);
            let mix = t * t * (3.0 - 2.0 * t); // smoothstep
            if mix <= 0.001 {
                return;
            }
            let inv = 1.0 - mix;
            let row_off = y * stride;
            for (dst, &b_val) in row.iter_mut().zip(&blur_raw[row_off..row_off + stride]) {
                *dst = (*dst as f32 * inv + b_val as f32 * mix)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        });

    DynamicImage::ImageRgba8(sharp)
}

/// Pure-Rust parallel Selective Color Splash: preserves pixels near `target_hue` (0..360 deg)
/// in full color while smoothly desaturating all other hues to crisp monochrome B&W.
fn apply_color_splash(img: DynamicImage, target_hue: f32, tolerance: f32) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.to_rgba8();
    let tol = tolerance.clamp(5.0, 90.0);
    let fade_end = tol * 1.6;
    let fade_span = (fade_end - tol).max(1.0);

    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;

        if delta < 0.05 {
            let v = (luma * 255.0).round().clamp(0.0, 255.0) as u8;
            px[0] = v;
            px[1] = v;
            px[2] = v;
            return;
        }

        let mut hue = if (max_c - r).abs() < 1e-6 {
            60.0 * (((g - b) / delta).rem_euclid(6.0))
        } else if (max_c - g).abs() < 1e-6 {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        if hue < 0.0 {
            hue += 360.0;
        }

        let raw_diff = (hue - target_hue).abs();
        let dist = raw_diff.min(360.0 - raw_diff);

        let keep = if dist <= tol {
            1.0
        } else if dist >= fade_end {
            0.0
        } else {
            let t = (dist - tol) / fade_span;
            1.0 - t * t * (3.0 - 2.0 * t)
        };

        let inv = 1.0 - keep;
        px[0] = ((r * keep + luma * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
        px[1] = ((g * keep + luma * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
        px[2] = ((b * keep + luma * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
    });

    DynamicImage::ImageRgba8(rgba)
}

/// Pure-Rust parallel Posterize bit-depth quantizer: maps each RGB channel cleanly onto
/// `levels` evenly spaced tonal steps (2..=16) for stylized graphic / risograph artwork.
fn apply_posterize(img: DynamicImage, levels: u8) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.to_rgba8();
    let lv = levels.clamp(2, 16) as f32;
    let steps = lv - 1.0;

    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        for ch in px.iter_mut().take(3) {
            let norm = *ch as f32 / 255.0;
            let q = (norm * steps).round() / steps;
            *ch = (q * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    });

    DynamicImage::ImageRgba8(rgba)
}

/// Pure-Rust parallel Orton Dreamy Glow: blends a soft Gaussian-blurred, slightly brightened
/// screen layer over the crisp original for luminous landscape and portrait glow.
fn apply_orton_glow(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.01 {
        return img;
    }
    let sigma = 4.0 + s * 8.0;
    let blurred = img.blur(sigma).to_rgba8();
    let mut out = img.to_rgba8();
    let blur_raw = blurred.as_raw();
    let blend = s * 0.65;

    out.as_mut()
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, px)| {
            let off = i * 4;
            for c in 0..3 {
                let base = px[c] as f32 / 255.0;
                let glow = (blur_raw[off + c] as f32 / 255.0 * 1.15).min(1.0);
                // Screen blend preserves crisp detail while lifting dreamy highlights
                let screened = 1.0 - (1.0 - base) * (1.0 - glow);
                let mixed = base * (1.0 - blend) + screened * blend;
                px[c] = (mixed * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        });

    DynamicImage::ImageRgba8(out)
}

/// Pure-Rust parallel Charcoal Ink Sketch: 3x3 Sobel luminance edge detection mapped to crisp
/// charcoal ink on warm paper (`#faf8f5`), blended linearly by `strength`.
fn apply_ink_sketch(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.01 {
        return img;
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 3 || h < 3 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let wu = w as usize;
    let hu = h as usize;
    let src_raw = rgba.as_raw();

    // Precompute luminance plane
    let mut luma = vec![0.0f32; wu * hu];
    for (idx, dst) in luma.iter_mut().enumerate() {
        let o = idx * 4;
        *dst = 0.299 * src_raw[o] as f32
            + 0.587 * src_raw[o + 1] as f32
            + 0.114 * src_raw[o + 2] as f32;
    }

    let stride = wu * 4;
    let mut out_raw = src_raw.to_vec();
    let paper = [250.0f32, 248.0f32, 245.0f32];
    let ink = [26.0f32, 26.0f32, 30.0f32];

    out_raw
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(hu - 1);
            for x in 0..wu {
                let xm = x.saturating_sub(1);
                let xp = (x + 1).min(wu - 1);
                let tl = luma[ym * wu + xm];
                let tc = luma[ym * wu + x];
                let tr = luma[ym * wu + xp];
                let ml = luma[y * wu + xm];
                let mr = luma[y * wu + xp];
                let bl = luma[yp * wu + xm];
                let bc = luma[yp * wu + x];
                let br = luma[yp * wu + xp];

                let gx = -tl - 2.0 * ml - bl + tr + 2.0 * mr + br;
                let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
                let mag = ((gx * gx + gy * gy).sqrt() / 220.0).clamp(0.0, 1.0);
                // Smooth contrast curve so flat areas stay clean paper and edges become bold ink
                let edge = mag.powf(0.85);

                let dst_o = x * 4;
                for c in 0..3 {
                    let sketched = paper[c] * (1.0 - edge) + ink[c] * edge;
                    let orig = row[dst_o + c] as f32;
                    row[dst_o + c] =
                        (orig * (1.0 - s) + sketched * s).round().clamp(0.0, 255.0) as u8;
                }
            }
        });

    let out_img = image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(rgba);
    DynamicImage::ImageRgba8(out_img)
}

/// Pure-Rust parallel Print/Comic Halftone Dot-Screen: divides the image into `cell_px x cell_px`
/// cells and draws anti-aliased circular dark ink dots on warm print paper (`#faf8f5`) scaled
/// inversely by each cell's average luminance.
fn apply_halftone(img: DynamicImage, cell_px: u32) -> DynamicImage {
    use rayon::prelude::*;
    let cell = cell_px.clamp(4, 24) as usize;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 4 || h < 4 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let wu = w as usize;
    let hu = h as usize;
    let src_raw = rgba.as_raw();
    let stride = wu * 4;

    let cols = wu.div_ceil(cell);
    let rows = hu.div_ceil(cell);
    let mut cell_luma = vec![1.0f32; cols * rows];
    for cy in 0..rows {
        let y0 = cy * cell;
        let y1 = (y0 + cell).min(hu);
        for cx in 0..cols {
            let x0 = cx * cell;
            let x1 = (x0 + cell).min(wu);
            let mut sum = 0.0f32;
            let mut count = 0u32;
            for y in y0..y1 {
                let row_off = y * stride;
                for x in x0..x1 {
                    let o = row_off + x * 4;
                    sum += 0.299 * src_raw[o] as f32
                        + 0.587 * src_raw[o + 1] as f32
                        + 0.114 * src_raw[o + 2] as f32;
                    count += 1;
                }
            }
            cell_luma[cy * cols + cx] = if count > 0 {
                (sum / (count as f32 * 255.0)).clamp(0.0, 1.0)
            } else {
                1.0
            };
        }
    }

    let half = cell as f32 * 0.5;
    let max_r = half * 1.15;
    let paper = [250.0f32, 248.0f32, 245.0f32];
    let ink = [22.0f32, 22.0f32, 26.0f32];
    let mut out_raw = src_raw.to_vec();

    out_raw
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let cy = y / cell;
            let ly = (y % cell) as f32 + 0.5 - half;
            for x in 0..wu {
                let cx = x / cell;
                let lx = (x % cell) as f32 + 0.5 - half;
                let luma = cell_luma[cy * cols + cx];
                let dot_r = if luma > 0.96 {
                    0.0
                } else {
                    (1.0 - luma).sqrt() * max_r
                };
                let dist = (lx * lx + ly * ly).sqrt();
                // 1px smooth anti-aliasing edge
                let coverage = if dot_r <= 0.01 {
                    0.0
                } else {
                    (dot_r - dist + 0.5).clamp(0.0, 1.0)
                };
                let o = x * 4;
                for c in 0..3 {
                    row[o + c] = (paper[c] * (1.0 - coverage) + ink[c] * coverage)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        });

    let out_img = image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(rgba);
    DynamicImage::ImageRgba8(out_img)
}

/// Pure-Rust parallel Radial Action Zoom Blur: samples along the center-to-pixel ray so the
/// central subject stays crisp while outer edges streak dynamically outward.
fn apply_radial_zoom_blur(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.01 {
        return img;
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 4 || h < 4 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let wu = w as usize;
    let hu = h as usize;
    let wf = (wu - 1) as f32;
    let hf = (hu - 1) as f32;
    let cx = wf * 0.5;
    let cy = hf * 0.5;
    let src_raw = rgba.as_raw();
    let stride = wu * 4;
    let samples = 12usize;
    let zoom_span = s * 0.16;

    let mut out_raw = vec![0u8; wu * hu * 4];
    out_raw
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = y as f32 - cy;
            for x in 0..wu {
                let dx = x as f32 - cx;
                let mut acc = [0.0f32; 4];
                for i in 0..samples {
                    let t = (i as f32 / (samples - 1) as f32) * zoom_span;
                    let sx = (cx + dx * (1.0 - t)).round().clamp(0.0, wf) as usize;
                    let sy = (cy + dy * (1.0 - t)).round().clamp(0.0, hf) as usize;
                    let so = sy * stride + sx * 4;
                    acc[0] += src_raw[so] as f32;
                    acc[1] += src_raw[so + 1] as f32;
                    acc[2] += src_raw[so + 2] as f32;
                    acc[3] += src_raw[so + 3] as f32;
                }
                let inv = 1.0 / samples as f32;
                let dst = x * 4;
                for c in 0..4 {
                    row[dst + c] = (acc[c] * inv).round().clamp(0.0, 255.0) as u8;
                }
            }
        });

    let out_img = image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(rgba);
    DynamicImage::ImageRgba8(out_img)
}

/// Pure-Rust parallel Darkroom Solarize (Sabattier effect): inverts RGB channels at or above
/// `threshold` while leaving darker tonal values untouched.
fn apply_solarize(img: DynamicImage, threshold: u8) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.to_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        for ch in px.iter_mut().take(3) {
            if *ch >= threshold {
                *ch = 255 - *ch;
            }
        }
    });
    DynamicImage::ImageRgba8(rgba)
}

/// Pure-Rust parallel 3D Sculpted Emboss Relief: applies a directional 3x3 emboss kernel
/// centered on neutral mid-gray (128), blended linearly by `strength`.
fn apply_emboss(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.01 {
        return img;
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 3 || h < 3 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let wu = w as usize;
    let hu = h as usize;
    let src_raw = rgba.as_raw();
    let stride = wu * 4;
    let mut out_raw = src_raw.to_vec();

    out_raw
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(hu - 1);
            for x in 0..wu {
                let xm = x.saturating_sub(1);
                let xp = (x + 1).min(wu - 1);
                let dst_o = x * 4;
                for c in 0..3 {
                    let tl = src_raw[ym * stride + xm * 4 + c] as f32;
                    let tc = src_raw[ym * stride + x * 4 + c] as f32;
                    let ml = src_raw[y * stride + xm * 4 + c] as f32;
                    let mc = src_raw[y * stride + x * 4 + c] as f32;
                    let mr = src_raw[y * stride + xp * 4 + c] as f32;
                    let bc = src_raw[yp * stride + x * 4 + c] as f32;
                    let br = src_raw[yp * stride + xp * 4 + c] as f32;
                    let relief =
                        (-2.0 * tl - tc - ml + mr + bc + 2.0 * br + 128.0).clamp(0.0, 255.0);
                    row[dst_o + c] = (mc * (1.0 - s) + relief * s).round().clamp(0.0, 255.0) as u8;
                }
            }
        });

    let out_img = image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(rgba);
    DynamicImage::ImageRgba8(out_img)
}

fn apply_oil_paint(img: DynamicImage, radius: u32) -> DynamicImage {
    use rayon::prelude::*;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let src = rgba.as_raw();
    let r = radius.clamp(1, 6) as i32;
    let w_usize = w as usize;
    let h_i32 = h as i32;
    let w_i32 = w as i32;
    const LEVELS: usize = 20;

    let mut out = vec![0u8; src.len()];
    out.par_chunks_mut(w_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let y_i32 = y as i32;
            for x in 0..w_usize {
                let x_i32 = x as i32;
                let mut counts = [0u32; LEVELS];
                let mut sum_r = [0u32; LEVELS];
                let mut sum_g = [0u32; LEVELS];
                let mut sum_b = [0u32; LEVELS];

                for dy in -r..=r {
                    let sy = (y_i32 + dy).clamp(0, h_i32 - 1) as usize;
                    let row_off = sy * w_usize * 4;
                    for dx in -r..=r {
                        let sx = (x_i32 + dx).clamp(0, w_i32 - 1) as usize;
                        let idx = row_off + sx * 4;
                        let pr = src[idx] as u32;
                        let pg = src[idx + 1] as u32;
                        let pb = src[idx + 2] as u32;
                        let luma = (pr * 77 + pg * 150 + pb * 29) >> 8;
                        let bin =
                            ((luma * (LEVELS as u32 - 1)) / 255).min((LEVELS - 1) as u32) as usize;
                        counts[bin] += 1;
                        sum_r[bin] += pr;
                        sum_g[bin] += pg;
                        sum_b[bin] += pb;
                    }
                }

                let mut best_bin = 0usize;
                let mut best_cnt = 0u32;
                for (b, &cnt) in counts.iter().enumerate() {
                    if cnt > best_cnt {
                        best_cnt = cnt;
                        best_bin = b;
                    }
                }
                let denom = best_cnt.max(1);
                let dst_idx = x * 4;
                let orig_a = src[(y * w_usize + x) * 4 + 3];
                row[dst_idx] = (sum_r[best_bin] / denom).min(255) as u8;
                row[dst_idx + 1] = (sum_g[best_bin] / denom).min(255) as u8;
                row[dst_idx + 2] = (sum_b[best_bin] / denom).min(255) as u8;
                row[dst_idx + 3] = orig_a;
            }
        });

    let buf = image::RgbaImage::from_raw(w, h, out).unwrap_or(rgba);
    DynamicImage::ImageRgba8(buf)
}

fn apply_thermal_heatmap(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    let s = strength.clamp(0.0, 1.0);
    // 5-stop Inferno / Ironbow false-color palette
    const STOPS: [[f32; 3]; 5] = [
        [11.0, 4.0, 28.0],     // 0.00 deep indigo-black
        [107.0, 17.0, 111.0],  // 0.25 violet-magenta
        [217.0, 56.0, 58.0],   // 0.50 crimson-red
        [249.0, 166.0, 26.0],  // 0.75 bright amber-orange
        [252.0, 253.0, 191.0], // 1.00 hot pale yellow
    ];

    rgba.as_mut()
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .for_each(|px| {
            let r = f32::from(px[0]);
            let g = f32::from(px[1]);
            let b = f32::from(px[2]);
            let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
            let scaled = (luma.clamp(0.0, 1.0)) * 4.0;
            let idx = (scaled.floor() as usize).min(3);
            let t = scaled - idx as f32;
            let c0 = STOPS[idx];
            let c1 = STOPS[idx + 1];
            let tr = c0[0] + (c1[0] - c0[0]) * t;
            let tg = c0[1] + (c1[1] - c0[1]) * t;
            let tb = c0[2] + (c1[2] - c0[2]) * t;
            px[0] = (r + (tr - r) * s).round().clamp(0.0, 255.0) as u8;
            px[1] = (g + (tg - g) * s).round().clamp(0.0, 255.0) as u8;
            px[2] = (b + (tb - b) * s).round().clamp(0.0, 255.0) as u8;
        });

    DynamicImage::ImageRgba8(rgba)
}

fn apply_cyanotype(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    let s = strength.clamp(0.0, 1.0);
    // 3-stop Prussian-blue cyanotype darkroom curve
    const SHADOW: [f32; 3] = [6.0, 24.0, 56.0];
    const MID: [f32; 3] = [22.0, 78.0, 140.0];
    const HIGH: [f32; 3] = [242.0, 247.0, 252.0];

    rgba.as_mut()
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .for_each(|px| {
            let r = f32::from(px[0]);
            let g = f32::from(px[1]);
            let b = f32::from(px[2]);
            let luma = ((0.299 * r + 0.587 * g + 0.114 * b) / 255.0).clamp(0.0, 1.0);
            let (tr, tg, tb) = if luma < 0.5 {
                let t = luma * 2.0;
                (
                    SHADOW[0] + (MID[0] - SHADOW[0]) * t,
                    SHADOW[1] + (MID[1] - SHADOW[1]) * t,
                    SHADOW[2] + (MID[2] - SHADOW[2]) * t,
                )
            } else {
                let t = (luma - 0.5) * 2.0;
                (
                    MID[0] + (HIGH[0] - MID[0]) * t,
                    MID[1] + (HIGH[1] - MID[1]) * t,
                    MID[2] + (HIGH[2] - MID[2]) * t,
                )
            };
            px[0] = (r + (tr - r) * s).round().clamp(0.0, 255.0) as u8;
            px[1] = (g + (tg - g) * s).round().clamp(0.0, 255.0) as u8;
            px[2] = (b + (tb - b) * s).round().clamp(0.0, 255.0) as u8;
        });

    DynamicImage::ImageRgba8(rgba)
}

fn apply_floyd_steinberg_dither(img: DynamicImage, levels: u8) -> DynamicImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let w_usize = w as usize;
    let h_usize = h as usize;
    let steps = f32::from(levels.clamp(2, 16) - 1);
    let mut buf: Vec<[f32; 3]> = rgba
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| [f32::from(px[0]), f32::from(px[1]), f32::from(px[2])])
        .collect();

    for y in 0..h_usize {
        for x in 0..w_usize {
            let idx = y * w_usize + x;
            let old = buf[idx];
            let mut new_px = [0.0f32; 3];
            let mut err = [0.0f32; 3];
            for c in 0..3 {
                let q = ((old[c].clamp(0.0, 255.0) / 255.0) * steps).round() / steps * 255.0;
                new_px[c] = q;
                err[c] = old[c] - q;
            }
            buf[idx] = new_px;

            let mut spread = |nx: isize, ny: isize, weight: f32| {
                if nx >= 0 && (nx as usize) < w_usize && ny >= 0 && (ny as usize) < h_usize {
                    let nidx = (ny as usize) * w_usize + (nx as usize);
                    for c in 0..3 {
                        buf[nidx][c] = (buf[nidx][c] + err[c] * weight).clamp(0.0, 255.0);
                    }
                }
            };
            let xi = x as isize;
            let yi = y as isize;
            spread(xi + 1, yi, 7.0 / 16.0);
            spread(xi - 1, yi + 1, 3.0 / 16.0);
            spread(xi, yi + 1, 5.0 / 16.0);
            spread(xi + 1, yi + 1, 1.0 / 16.0);
        }
    }

    let mut out = rgba.into_raw();
    for (dst, src) in out.as_chunks_mut::<4>().0.iter_mut().zip(buf.iter()) {
        dst[0] = src[0].round().clamp(0.0, 255.0) as u8;
        dst[1] = src[1].round().clamp(0.0, 255.0) as u8;
        dst[2] = src[2].round().clamp(0.0, 255.0) as u8;
    }
    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap())
}

fn apply_anaglyph_3d(img: DynamicImage, shift_px: u32) -> DynamicImage {
    use rayon::prelude::*;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let src = rgba.as_raw();
    let w_usize = w as usize;
    let w_i32 = w as i32;
    let shift = shift_px.clamp(2, 24) as i32;
    let mut out = vec![0u8; src.len()];

    out.par_chunks_mut(w_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let row_off = y * w_usize * 4;
            for x in 0..w_usize {
                let xi = x as i32;
                let rx = (xi - shift).clamp(0, w_i32 - 1) as usize;
                let cx = (xi + shift).clamp(0, w_i32 - 1) as usize;
                let r_idx = row_off + rx * 4;
                let c_idx = row_off + cx * 4;
                let orig_idx = row_off + x * 4;
                let dst_idx = x * 4;
                row[dst_idx] = src[r_idx];
                row[dst_idx + 1] = src[c_idx + 1];
                row[dst_idx + 2] = src[c_idx + 2];
                row[dst_idx + 3] = src[orig_idx + 3];
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap_or(rgba))
}

fn apply_neon_edges(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 3 || h < 3 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let src = rgba.as_raw();
    let w_usize = w as usize;
    let h_i32 = h as i32;
    let w_i32 = w as i32;
    let s = strength.clamp(0.0, 1.0);
    let mut out = vec![0u8; src.len()];

    let luma_at = |x: i32, y: i32| -> f32 {
        let sx = x.clamp(0, w_i32 - 1) as usize;
        let sy = y.clamp(0, h_i32 - 1) as usize;
        let i = (sy * w_usize + sx) * 4;
        0.299 * f32::from(src[i]) + 0.587 * f32::from(src[i + 1]) + 0.114 * f32::from(src[i + 2])
    };

    out.par_chunks_mut(w_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let yi = y as i32;
            for x in 0..w_usize {
                let xi = x as i32;
                let tl = luma_at(xi - 1, yi - 1);
                let tc = luma_at(xi, yi - 1);
                let tr = luma_at(xi + 1, yi - 1);
                let ml = luma_at(xi - 1, yi);
                let mr = luma_at(xi + 1, yi);
                let bl = luma_at(xi - 1, yi + 1);
                let bc = luma_at(xi, yi + 1);
                let br = luma_at(xi + 1, yi + 1);

                let gx = -tl + tr - 2.0 * ml + 2.0 * mr - bl + br;
                let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
                let mag = ((gx * gx + gy * gy).sqrt() / 320.0).clamp(0.0, 1.0);

                // Electric cyan -> magenta gradient along horizontal axis
                let t = x as f32 / (w_usize.saturating_sub(1).max(1) as f32);
                let neon_r = (24.0 + 226.0 * t) * mag;
                let neon_g = (240.0 - 180.0 * t) * mag;
                let neon_b = 255.0 * mag;

                let orig_idx = (y * w_usize + x) * 4;
                let dst_idx = x * 4;
                let base_r = f32::from(src[orig_idx]);
                let base_g = f32::from(src[orig_idx + 1]);
                let base_b = f32::from(src[orig_idx + 2]);
                // Darken base slightly as strength increases so neon outlines pop
                let target_r = (base_r * 0.12 + neon_r).clamp(0.0, 255.0);
                let target_g = (base_g * 0.12 + neon_g).clamp(0.0, 255.0);
                let target_b = (base_b * 0.16 + neon_b).clamp(0.0, 255.0);

                row[dst_idx] = (base_r + (target_r - base_r) * s).round().clamp(0.0, 255.0) as u8;
                row[dst_idx + 1] =
                    (base_g + (target_g - base_g) * s).round().clamp(0.0, 255.0) as u8;
                row[dst_idx + 2] =
                    (base_b + (target_b - base_b) * s).round().clamp(0.0, 255.0) as u8;
                row[dst_idx + 3] = src[orig_idx + 3];
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap_or(rgba))
}

fn apply_kaleidoscope(img: DynamicImage) -> DynamicImage {
    use rayon::prelude::*;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 2 || h < 2 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let src = rgba.as_raw();
    let w_usize = w as usize;
    let h_usize = h as usize;
    let mut out = vec![0u8; src.len()];

    out.par_chunks_mut(w_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let sy = y.min(h_usize - 1 - y);
            let row_off = sy * w_usize * 4;
            for x in 0..w_usize {
                let sx = x.min(w_usize - 1 - x);
                let src_idx = row_off + sx * 4;
                let dst_idx = x * 4;
                row[dst_idx..dst_idx + 4].copy_from_slice(&src[src_idx..src_idx + 4]);
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap_or(rgba))
}

fn apply_stencil_cutout(img: DynamicImage, threshold: u8) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    let thresh = f32::from(threshold.clamp(32, 224));
    rgba.as_mut()
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .for_each(|px| {
            let luma =
                0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]);
            let v = if luma >= thresh { 255u8 } else { 0u8 };
            px[0] = v;
            px[1] = v;
            px[2] = v;
        });
    DynamicImage::ImageRgba8(rgba)
}

fn apply_channel_swap(img: DynamicImage, mode: crate::settings::ChannelSwapMode) -> DynamicImage {
    use crate::settings::ChannelSwapMode;
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    rgba.as_mut()
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .for_each(|px| {
            let [r, g, b, _] = *px;
            match mode {
                ChannelSwapMode::None => {}
                ChannelSwapMode::Rbg => {
                    px[1] = b;
                    px[2] = g;
                }
                ChannelSwapMode::Grb => {
                    px[0] = g;
                    px[1] = r;
                }
                ChannelSwapMode::Bgr => {
                    px[0] = b;
                    px[2] = r;
                }
                ChannelSwapMode::Infrared => {
                    // Kodak Aerochrome false-color infrared: green foliage -> vivid crimson/magenta
                    let rf = f32::from(r);
                    let gf = f32::from(g);
                    let bf = f32::from(b);
                    px[0] = (gf * 1.15 + rf * 0.15 - bf * 0.10)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    px[1] = (rf * 0.72 + bf * 0.18).round().clamp(0.0, 255.0) as u8;
                    px[2] = (bf * 0.85 + gf * 0.20).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    DynamicImage::ImageRgba8(rgba)
}

fn apply_crt_scanlines(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let s = strength.clamp(0.0, 1.0);
    let w_usize = w as usize;
    let dark_mul = 1.0 - 0.65 * s;
    let bright_mul = 1.0 + 0.10 * s;

    rgba.as_mut()
        .par_chunks_mut(w_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let mul = if y % 2 == 1 { dark_mul } else { bright_mul };
            for px in row.as_chunks_mut::<4>().0.iter_mut() {
                px[0] = (f32::from(px[0]) * mul).round().clamp(0.0, 255.0) as u8;
                px[1] = (f32::from(px[1]) * mul).round().clamp(0.0, 255.0) as u8;
                px[2] = (f32::from(px[2]) * mul).round().clamp(0.0, 255.0) as u8;
            }
        });
    DynamicImage::ImageRgba8(rgba)
}

/// Cinematic highlight bloom: extracts bright highlights (`luma > 180`), blurs on a fast
/// downscaled buffer, and screen-blends them back onto the image in parallel.
fn apply_highlight_bloom(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let src = img.to_rgba8();
    let (w, h) = src.dimensions();
    if w < 4 || h < 4 || strength <= 0.01 {
        return DynamicImage::ImageRgba8(src);
    }

    // Extract soft highlight mask
    let mut hi_raw = vec![0u8; (w as usize) * (h as usize) * 4];
    hi_raw
        .par_chunks_mut(4 * 256)
        .zip(src.as_raw().par_chunks(4 * 256))
        .for_each(|(dst_chunk, src_chunk)| {
            for (d, s) in dst_chunk
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src_chunk.as_chunks::<4>().0)
            {
                let luma =
                    0.299 * f32::from(s[0]) + 0.587 * f32::from(s[1]) + 0.114 * f32::from(s[2]);
                let weight = ((luma - 165.0) / 90.0).clamp(0.0, 1.0);
                d[0] = (f32::from(s[0]) * weight).round() as u8;
                d[1] = (f32::from(s[1]) * weight).round() as u8;
                d[2] = (f32::from(s[2]) * weight).round() as u8;
                d[3] = 255;
            }
        });
    let hi_img = DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, hi_raw).unwrap());

    // Fast downscale -> blur -> upscale
    let max_edge = w.max(h);
    let glow = if max_edge > 480 {
        let s = 480.0 / (max_edge as f32);
        let sw = ((w as f32 * s).round() as u32).max(16);
        let sh = ((h as f32 * s).round() as u32).max(16);
        hi_img
            .resize_exact(sw, sh, image::imageops::FilterType::Triangle)
            .blur(6.0)
            .resize_exact(w, h, image::imageops::FilterType::Triangle)
            .to_rgba8()
    } else {
        hi_img.blur(8.0).to_rgba8()
    };

    let mut out = src.into_raw();
    let k = strength.clamp(0.0, 1.0) * 0.95;
    out.par_chunks_mut(4 * 256)
        .zip(glow.as_raw().par_chunks(4 * 256))
        .for_each(|(dst_chunk, g_chunk)| {
            for (d, g) in dst_chunk
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(g_chunk.as_chunks::<4>().0)
            {
                for c in 0..3 {
                    let base = f32::from(d[c]) / 255.0;
                    let bl = (f32::from(g[c]) / 255.0) * k;
                    let screened = 1.0 - (1.0 - base) * (1.0 - bl);
                    d[c] = (screened * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out).unwrap())
}

/// Horizontal 3D trapezoid perspective tilt (`tilt` in `-1.0..=1.0`) with bilinear interpolation
/// and transparent corners for SaaS/product screenshot showcases.
fn apply_perspective_tilt(img: DynamicImage, tilt: f32) -> DynamicImage {
    use rayon::prelude::*;
    let src = img.to_rgba8();
    let (w, h) = src.dimensions();
    if w < 4 || h < 4 || tilt.abs() <= 0.01 {
        return DynamicImage::ImageRgba8(src);
    }
    let src_raw = src.as_raw();
    let stride = (w as usize) * 4;
    let mut out_raw = vec![0u8; (w as usize) * (h as usize) * 4];
    let shrink = 0.28 * tilt.abs().clamp(0.0, 1.0);
    let tilt_right = tilt > 0.0;

    out_raw
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let v = (y as f32) / (h - 1) as f32;
            for x in 0..w as usize {
                let u = (x as f32) / (w - 1) as f32;
                // Side that recedes in 3D gets vertically compressed around vertical center
                let edge_t = if tilt_right { u } else { 1.0 - u };
                let half_span = 0.5 * (1.0 - shrink * edge_t);
                let sy_norm = (v - 0.5) / (half_span * 2.0) + 0.5;
                let dst = x * 4;
                if !(0.0..=1.0).contains(&sy_norm) {
                    row[dst..dst + 4].copy_from_slice(&[0, 0, 0, 0]);
                    continue;
                }
                let sx = u * (w - 1) as f32;
                let sy = sy_norm * (h - 1) as f32;
                let x0 = sx.floor() as usize;
                let y0 = sy.floor() as usize;
                let x1 = (x0 + 1).min(w as usize - 1);
                let y1 = (y0 + 1).min(h as usize - 1);
                let fx = sx - x0 as f32;
                let fy = sy - y0 as f32;
                let i00 = y0 * stride + x0 * 4;
                let i10 = y0 * stride + x1 * 4;
                let i01 = y1 * stride + x0 * 4;
                let i11 = y1 * stride + x1 * 4;
                for c in 0..4 {
                    let top = src_raw[i00 + c] as f32 * (1.0 - fx) + src_raw[i10 + c] as f32 * fx;
                    let bot = src_raw[i01 + c] as f32 * (1.0 - fx) + src_raw[i11 + c] as f32 * fx;
                    row[dst + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                }
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(src))
}

/// Radial barrel/pincushion lens distortion (`k` in `-1.0..=1.0`, negative de-fishes, positive
/// applies fisheye bulge) using parallel bilinear sampling.
fn apply_lens_distortion(img: DynamicImage, k: f32) -> DynamicImage {
    use rayon::prelude::*;
    let src = img.to_rgba8();
    let (w, h) = src.dimensions();
    if w < 4 || h < 4 || k.abs() <= 0.01 {
        return DynamicImage::ImageRgba8(src);
    }
    let src_raw = src.as_raw();
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let max_r = cx.hypot(cy).max(1.0);
    let stride = (w as usize) * 4;
    let mut out_raw = vec![0u8; (w as usize) * (h as usize) * 4];

    out_raw
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = (y as f32 - cy) / max_r;
            for x in 0..w as usize {
                let dx = (x as f32 - cx) / max_r;
                let r2 = dx * dx + dy * dy;
                // Inverse radial mapping: positive k magnifies center (fisheye bulge);
                // negative k pulls corners inward (barrel de-fish).
                let denom = (1.0 + k * r2).max(0.15);
                let sx = cx + (dx / denom) * max_r;
                let sy = cy + (dy / denom) * max_r;
                let dst = x * 4;
                if sx >= 0.0 && sy >= 0.0 && sx <= (w - 1) as f32 && sy <= (h - 1) as f32 {
                    let x0 = sx.floor() as usize;
                    let y0 = sy.floor() as usize;
                    let x1 = (x0 + 1).min(w as usize - 1);
                    let y1 = (y0 + 1).min(h as usize - 1);
                    let fx = sx - x0 as f32;
                    let fy = sy - y0 as f32;
                    let i00 = y0 * stride + x0 * 4;
                    let i10 = y0 * stride + x1 * 4;
                    let i01 = y1 * stride + x0 * 4;
                    let i11 = y1 * stride + x1 * 4;
                    for c in 0..4 {
                        let top =
                            src_raw[i00 + c] as f32 * (1.0 - fx) + src_raw[i10 + c] as f32 * fx;
                        let bot =
                            src_raw[i01 + c] as f32 * (1.0 - fx) + src_raw[i11 + c] as f32 * fx;
                        let val = top * (1.0 - fy) + bot * fy;
                        row[dst + c] = val.round().clamp(0.0, 255.0) as u8;
                    }
                } else {
                    row[dst..dst + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(src))
}

/// Appends a glossy vertically-mirrored, smoothly alpha-faded floor reflection directly below
/// the image (height = `percent`% of original height, clamped to `5..=50`).
fn apply_glossy_reflection(img: DynamicImage, percent: u8) -> DynamicImage {
    use rayon::prelude::*;
    let src = img.to_rgba8();
    let (w, h) = src.dimensions();
    let refl_h = ((h as f32 * f32::from(percent.clamp(5, 50)) / 100.0).round() as u32).max(4);
    let total_h = h.saturating_add(refl_h);
    let stride = (w as usize) * 4;
    let src_raw = src.as_raw();
    let mut out_raw = vec![0u8; (w as usize) * (total_h as usize) * 4];
    out_raw[..src_raw.len()].copy_from_slice(src_raw);

    let refl_slice = &mut out_raw[src_raw.len()..];
    refl_slice
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(ry, row)| {
            let src_y = (h as usize - 1).saturating_sub(ry);
            let t = ry as f32 / refl_h.max(1) as f32;
            // Smooth quadratic falloff starting at 52% peak gloss opacity
            let fade = 0.52 * (1.0 - t) * (1.0 - t);
            let src_row = &src_raw[src_y * stride..(src_y + 1) * stride];
            for (dst_px, src_px) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src_row.as_chunks::<4>().0)
            {
                dst_px[0] = src_px[0];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[2];
                dst_px[3] = ((src_px[3] as f32) * fade).round().clamp(0.0, 255.0) as u8;
            }
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, total_h, out_raw).unwrap_or(src))
}

fn apply_auto_white_balance(img: DynamicImage) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    let (sum_r, sum_g, sum_b, count) = rgba
        .as_raw()
        .as_chunks::<4>()
        .0
        .par_iter()
        .fold(
            || (0.0f64, 0.0f64, 0.0f64, 0u64),
            |acc, px| {
                if px[3] > 16 {
                    (
                        acc.0 + f64::from(px[0]),
                        acc.1 + f64::from(px[1]),
                        acc.2 + f64::from(px[2]),
                        acc.3 + 1,
                    )
                } else {
                    acc
                }
            },
        )
        .reduce(
            || (0.0, 0.0, 0.0, 0),
            |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3),
        );

    if count == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let avg_r = (sum_r / count as f64).max(1.0);
    let avg_g = (sum_g / count as f64).max(1.0);
    let avg_b = (sum_b / count as f64).max(1.0);
    let gray = (avg_r + avg_g + avg_b) / 3.0;
    let gain_r = (gray / avg_r).clamp(0.5, 2.0) as f32;
    let gain_g = (gray / avg_g).clamp(0.5, 2.0) as f32;
    let gain_b = (gray / avg_b).clamp(0.5, 2.0) as f32;

    rgba.as_mut()
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .for_each(|px| {
            px[0] = (f32::from(px[0]) * gain_r).round().clamp(0.0, 255.0) as u8;
            px[1] = (f32::from(px[1]) * gain_g).round().clamp(0.0, 255.0) as u8;
            px[2] = (f32::from(px[2]) * gain_b).round().clamp(0.0, 255.0) as u8;
        });

    DynamicImage::ImageRgba8(rgba)
}

fn apply_analog_light_leak(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let s = strength.clamp(0.0, 1.0);
    let wf = w as f32;
    let hf = h as f32;
    let w_usize = w as usize;

    rgba.as_mut()
        .par_chunks_mut(w_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let ny = y as f32 / hf;
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let nx = x as f32 / wf;
                // Warm amber/coral glow radiating from left edge & top-left corner
                let left_band = (1.0 - (nx / 0.48).min(1.0)).powf(2.2);
                let corner_flare = (1.0 - ((nx * nx + ny * ny).sqrt() / 0.65).min(1.0)).powf(2.0);
                let leak = ((left_band * 0.7 + corner_flare * 0.65) * s).clamp(0.0, 0.92);
                if leak <= 0.002 {
                    continue;
                }
                let lr = 255.0 * leak;
                let lg = (110.0 + 75.0 * (1.0 - ny)) * leak;
                let lb = 42.0 * leak;
                // Screen blend: 1 - (1 - a)(1 - b)
                let screen = |base: u8, add: f32| -> u8 {
                    let a = f32::from(base) / 255.0;
                    let b = (add / 255.0).clamp(0.0, 1.0);
                    ((1.0 - (1.0 - a) * (1.0 - b)) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                px[0] = screen(px[0], lr);
                px[1] = screen(px[1], lg);
                px[2] = screen(px[2], lb);
            }
        });

    DynamicImage::ImageRgba8(rgba)
}

fn apply_qr_overlay(
    img: DynamicImage,
    overlay: &crate::settings::QrOverlaySettings,
) -> Result<DynamicImage> {
    let mut base = img.into_rgba8();
    let (bw, bh) = base.dimensions();
    let opts = crate::settings::QrOptions {
        dark_hex: overlay.dark_hex.clone(),
        light_hex: overlay.light_hex.clone(),
        module_style: crate::settings::QrModuleStyle::Rounded,
        eye_style: crate::settings::QrEyeStyle::Rounded,
        margin_modules: 2,
        frame_label: overlay.frame_label.clone(),
        ..Default::default()
    };
    let svg = generate_styled_qr_svg(&overlay.content, &opts)?;
    let parse_opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &parse_opt)
        .map_err(|e| WandelError::ImageEncode(format!("QR overlay SVG error: {}", e)))?;

    let target_w = ((bw as f32) * (overlay.scale_percent.clamp(6.0, 45.0) / 100.0))
        .round()
        .clamp(48.0, (bw as f32 * 0.5).max(48.0)) as u32;
    let aspect = tree.size().height() / tree.size().width().max(1.0);
    let target_h = ((target_w as f32) * aspect).round().max(48.0) as u32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(target_w, target_h)
        .ok_or_else(|| WandelError::ImageEncode("QR overlay pixmap error".into()))?;
    let sx = target_w as f32 / tree.size().width().max(1.0);
    let sy = target_h as f32 / tree.size().height().max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );

    let mut rgba = vec![0u8; (target_w as usize) * (target_h as usize) * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.data().as_chunks::<4>().0.iter())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        let af = f32::from(a) / 255.0;
        dst[0] = (f32::from(src[0]) / af).round().clamp(0.0, 255.0) as u8;
        dst[1] = (f32::from(src[1]) / af).round().clamp(0.0, 255.0) as u8;
        dst[2] = (f32::from(src[2]) / af).round().clamp(0.0, 255.0) as u8;
        dst[3] = a;
    }
    let qr_img = image::RgbaImage::from_raw(target_w, target_h, rgba)
        .ok_or_else(|| WandelError::ImageEncode("QR overlay RGBA mismatch".into()))?;

    let m = overlay.margin_px.min(bw / 4).min(bh / 4);
    let max_x = bw.saturating_sub(target_w);
    let max_y = bh.saturating_sub(target_h);
    let (ox, oy) = match overlay.position {
        WatermarkPosition::TopLeft => (m.min(max_x), m.min(max_y)),
        WatermarkPosition::TopCenter => (max_x / 2, m.min(max_y)),
        WatermarkPosition::TopRight => (max_x.saturating_sub(m), m.min(max_y)),
        WatermarkPosition::MiddleLeft => (m.min(max_x), max_y / 2),
        WatermarkPosition::Center => (max_x / 2, max_y / 2),
        WatermarkPosition::MiddleRight => (max_x.saturating_sub(m), max_y / 2),
        WatermarkPosition::BottomLeft => (m.min(max_x), max_y.saturating_sub(m)),
        WatermarkPosition::BottomCenter => (max_x / 2, max_y.saturating_sub(m)),
        WatermarkPosition::BottomRight | WatermarkPosition::Custom => {
            (max_x.saturating_sub(m), max_y.saturating_sub(m))
        }
    };

    image::imageops::overlay(&mut base, &qr_img, i64::from(ox), i64::from(oy));
    Ok(DynamicImage::ImageRgba8(base))
}

fn compute_histograms(img: &DynamicImage) -> (Vec<u8>, [Vec<u8>; 3]) {
    let rgb = img.to_rgb8();
    let mut luma_bins = [0u64; 64];
    let mut r_bins = [0u64; 64];
    let mut g_bins = [0u64; 64];
    let mut b_bins = [0u64; 64];
    for px in rgb.pixels() {
        let r = px[0];
        let g = px[1];
        let b = px[2];
        let luma = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) as usize;
        luma_bins[(luma >> 2).min(63)] += 1;
        r_bins[((r as usize) >> 2).min(63)] += 1;
        g_bins[((g as usize) >> 2).min(63)] += 1;
        b_bins[((b as usize) >> 2).min(63)] += 1;
    }
    let norm = |bins: &[u64; 64]| -> Vec<u8> {
        let max_bin = bins.iter().copied().max().unwrap_or(1).max(1);
        bins.iter()
            .map(|&c| ((c * 100) / max_bin).min(100) as u8)
            .collect()
    };
    (
        norm(&luma_bins),
        [norm(&r_bins), norm(&g_bins), norm(&b_bins)],
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterPreviewThumb {
    pub id: String,
    pub data_url: String,
}

/// Decodes `input` once into a compact proxy thumbnail and renders every `ImageFilterPreset`
/// in parallel across all CPU cores for instant live filter gallery previews.
pub fn generate_filter_previews(
    input: &Path,
    max_edge_px: u32,
    ffmpeg_path: Option<&Path>,
) -> Result<Vec<FilterPreviewThumb>> {
    use base64::Engine as _;
    use rayon::prelude::*;

    let edge = max_edge_px.clamp(64, 320);
    let fit = ResizeMode::MaxDimensions {
        width: Some(edge),
        height: Some(edge),
    };
    let decoded = decode_image(input, &fit, true, ffmpeg_path)?;
    let proxy = resize_image(decoded, &fit, true)?;

    ImageFilterPreset::all_presets()
        .par_iter()
        .map(|&preset| {
            let filtered = apply_filter_preset(proxy.clone(), preset);
            let rgb = filtered.to_rgb8();
            let (w, h) = (rgb.width(), rgb.height());
            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 78);
            enc.set_progressive(false);
            enc.encode(
                rgb.as_raw(),
                w as u16,
                h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("Filter preview JPEG error: {}", e)))?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);
            Ok(FilterPreviewThumb {
                id: preset.as_str().to_string(),
                data_url: format!("data:image/jpeg;base64,{}", b64),
            })
        })
        .collect()
}

fn apply_pixelate(img: DynamicImage, block: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    let small_w = (w / block).max(1);
    let small_h = (h / block).max(1);
    let down = img.resize_exact(small_w, small_h, image::imageops::FilterType::Triangle);
    down.resize_exact(w, h, image::imageops::FilterType::Nearest)
}

fn apply_vignette(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;

    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgba8(rgba);
    }
    let cx = w as f32 / 2.0;
    let cy = h as f32 / 2.0;
    let max_dist_sq = (cx * cx + cy * cy).max(1.0);
    let row_bytes = (w as usize) * 4;

    rgba.as_mut()
        .par_chunks_exact_mut(row_bytes)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = y as f32 - cy;
            let dy_sq = dy * dy;
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let dx = x as f32 - cx;
                let norm_sq = (dx * dx + dy_sq) / max_dist_sq;
                let factor = (1.0 - strength * norm_sq).clamp(0.0, 1.0);
                px[0] = ((px[0] as f32) * factor).round() as u8;
                px[1] = ((px[1] as f32) * factor).round() as u8;
                px[2] = ((px[2] as f32) * factor).round() as u8;
            }
        });
    DynamicImage::ImageRgba8(rgba)
}

fn adjust_saturation(img: DynamicImage, delta_percent: f32) -> DynamicImage {
    use rayon::prelude::*;

    let factor = (1.0 + delta_percent / 100.0).max(0.0);
    let mut rgba = img.into_rgba8();
    rgba.as_mut().par_chunks_exact_mut(4).for_each(|px| {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        px[0] = (luma + (r - luma) * factor).round().clamp(0.0, 255.0) as u8;
        px[1] = (luma + (g - luma) * factor).round().clamp(0.0, 255.0) as u8;
        px[2] = (luma + (b - luma) * factor).round().clamp(0.0, 255.0) as u8;
    });
    DynamicImage::ImageRgba8(rgba)
}

fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    [255, 255, 255]
}

fn flatten_alpha_to_rgb(img: &DynamicImage, bg_hex: Option<&str>) -> image::RgbImage {
    let Some(hex) = bg_hex else {
        return img.to_rgb8();
    };
    let [bg_r, bg_g, bg_b] = parse_hex_rgb(hex);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = image::RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        let r = (px[0] as f32 * a + bg_r as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        let g = (px[1] as f32 * a + bg_g as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        let b = (px[2] as f32 * a + bg_b as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        out.put_pixel(x, y, image::Rgb([r, g, b]));
    }
    out
}

/// Appends a clean bottom caption card/footer strip with crisp anti-aliased text via `resvg`.
fn apply_caption_bar(base: DynamicImage, text: &str) -> Result<DynamicImage> {
    let base_rgba = base.into_rgba8();
    let (w, h) = base_rgba.dimensions();
    if w == 0 || h == 0 {
        return Ok(DynamicImage::ImageRgba8(base_rgba));
    }

    let bar_h = ((h as f32) * 0.12).round().clamp(36.0, 96.0) as u32;
    let font_px = ((bar_h as f32) * 0.44).round().clamp(14.0, 38.0);
    let total_h = h + bar_h;

    let mut canvas = image::RgbaImage::from_pixel(w, total_h, image::Rgba([24, 24, 27, 255]));
    image::imageops::overlay(&mut canvas, &base_rgba, 0, 0);

    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{bar_h}">
            <rect x="0" y="0" width="{w}" height="1" fill="#3f3f46"/>
            <text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" font-family="sans-serif" font-weight="600" font-size="{fs:.1}" fill="#f4f4f5">{text}</text>
        </svg>"##,
        w = w,
        bar_h = bar_h,
        cx = w as f32 / 2.0,
        cy = (bar_h as f32 + font_px * 0.72) / 2.0,
        fs = font_px,
        text = escaped,
    );

    let opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    if let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &opt) {
        if let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(w, bar_h) {
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::identity(),
                &mut pixmap.as_mut(),
            );
            let data = pixmap.data();
            for y in 0..bar_h {
                for x in 0..w {
                    let idx = ((y * w + x) * 4) as usize;
                    let sa = f32::from(data[idx + 3]) / 255.0;
                    if sa > 0.001 {
                        let dst = canvas.get_pixel_mut(x, h + y);
                        // pixmap is premultiplied RGBA
                        for c in 0..3 {
                            let s = f32::from(data[idx + c]);
                            let d = f32::from(dst[c]);
                            dst[c] = (s + d * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }

    Ok(DynamicImage::ImageRgba8(canvas))
}

#[allow(clippy::too_many_arguments)]
fn compute_watermark_origin(
    base_w: u32,
    base_h: u32,
    wm_w: u32,
    wm_h: u32,
    position: WatermarkPosition,
    margin: u32,
    custom_x: Option<f32>,
    custom_y: Option<f32>,
) -> (u32, u32) {
    let max_x = base_w.saturating_sub(wm_w);
    let max_y = base_h.saturating_sub(wm_h);
    match position {
        WatermarkPosition::TopLeft => (margin.min(max_x), margin.min(max_y)),
        WatermarkPosition::TopCenter => (max_x / 2, margin.min(max_y)),
        WatermarkPosition::TopRight => (base_w.saturating_sub(wm_w + margin), margin.min(max_y)),
        WatermarkPosition::MiddleLeft => (margin.min(max_x), max_y / 2),
        WatermarkPosition::Center => (max_x / 2, max_y / 2),
        WatermarkPosition::MiddleRight => (base_w.saturating_sub(wm_w + margin), max_y / 2),
        WatermarkPosition::BottomLeft => (margin.min(max_x), base_h.saturating_sub(wm_h + margin)),
        WatermarkPosition::BottomCenter => (max_x / 2, base_h.saturating_sub(wm_h + margin)),
        WatermarkPosition::BottomRight => (
            base_w.saturating_sub(wm_w + margin),
            base_h.saturating_sub(wm_h + margin),
        ),
        WatermarkPosition::Custom => {
            let nx = custom_x.unwrap_or(0.5).clamp(0.0, 1.0);
            let ny = custom_y.unwrap_or(0.5).clamp(0.0, 1.0);
            let cx = ((max_x as f32) * nx).round() as u32;
            let cy = ((max_y as f32) * ny).round() as u32;
            (cx.min(max_x), cy.min(max_y))
        }
    }
}

/// Renders a crisp anti-aliased text watermark via `resvg` and composites it onto `base`.
pub fn apply_text_watermark(
    base: DynamicImage,
    twm: &TextWatermarkSettings,
) -> Result<DynamicImage> {
    let mut base_rgba = base.to_rgba8();
    let (base_w, base_h) = base_rgba.dimensions();
    let font_px = ((base_w as f32) * (twm.font_size_percent.clamp(1.5, 20.0) / 100.0))
        .round()
        .max(10.0);
    let margin = twm.margin_px.min(base_w / 3).min(base_h / 3) as f32;

    let (x_str, anchor) = match twm.position {
        WatermarkPosition::TopLeft
        | WatermarkPosition::MiddleLeft
        | WatermarkPosition::BottomLeft => (format!("{:.1}", margin), "start"),
        WatermarkPosition::TopRight
        | WatermarkPosition::MiddleRight
        | WatermarkPosition::BottomRight => (format!("{:.1}", base_w as f32 - margin), "end"),
        WatermarkPosition::TopCenter
        | WatermarkPosition::Center
        | WatermarkPosition::BottomCenter => (format!("{:.1}", base_w as f32 / 2.0), "middle"),
        WatermarkPosition::Custom => {
            let nx = twm.custom_x.unwrap_or(0.5).clamp(0.0, 1.0);
            (format!("{:.1}", (base_w as f32) * nx), "middle")
        }
    };

    let y_val = match twm.position {
        WatermarkPosition::TopLeft | WatermarkPosition::TopCenter | WatermarkPosition::TopRight => {
            margin + font_px
        }
        WatermarkPosition::MiddleLeft
        | WatermarkPosition::Center
        | WatermarkPosition::MiddleRight => (base_h as f32 + font_px * 0.7) / 2.0,
        WatermarkPosition::BottomLeft
        | WatermarkPosition::BottomCenter
        | WatermarkPosition::BottomRight => (base_h as f32 - margin).max(font_px),
        WatermarkPosition::Custom => {
            let ny = twm.custom_y.unwrap_or(0.5).clamp(0.0, 1.0);
            ((base_h as f32) * ny + font_px * 0.35).clamp(font_px, base_h as f32)
        }
    };

    let escaped = twm
        .text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    let color = if twm.color.starts_with('#') {
        twm.color.as_str()
    } else {
        "#ffffff"
    };
    let opacity = twm.opacity.clamp(0.05, 1.0);

    let svg = if twm.tiled {
        let step_x = ((escaped.chars().count().max(4) as f32) * font_px * 0.78 + font_px * 2.5)
            .max(font_px * 4.5);
        let step_y = (font_px * 3.8).max(48.0);
        let diag = ((base_w as f32).hypot(base_h as f32)) * 1.25;
        let mut tiles = String::new();
        let mut y = -diag * 0.4;
        while y < diag {
            let mut x = -diag * 0.4;
            while x < diag {
                tiles.push_str(&format!(
                    r##"<text x="{x:.1}" y="{y:.1}" font-family="sans-serif" font-weight="700" font-size="{fs:.1}" fill="{color}" fill-opacity="{op:.2}">{text}</text>"##,
                    x = x,
                    y = y,
                    fs = font_px,
                    color = color,
                    op = (opacity * 0.55).clamp(0.05, 0.8),
                    text = escaped,
                ));
                x += step_x;
            }
            y += step_y;
        }
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><g transform="rotate(-30 {cx:.1} {cy:.1})">{tiles}</g></svg>"##,
            w = base_w,
            h = base_h,
            cx = base_w as f32 / 2.0,
            cy = base_h as f32 / 2.0,
            tiles = tiles,
        )
    } else {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
            <text x="{x}" y="{y_sh:.1}" text-anchor="{anchor}" font-family="sans-serif" font-weight="700" font-size="{fs:.1}" fill="#000000" fill-opacity="{sh_op:.2}">{text}</text>
            <text x="{x}" y="{y:.1}" text-anchor="{anchor}" font-family="sans-serif" font-weight="700" font-size="{fs:.1}" fill="{color}" fill-opacity="{op:.2}">{text}</text>
        </svg>"##,
            w = base_w,
            h = base_h,
            x = x_str,
            y = y_val,
            y_sh = y_val + (font_px * 0.06).max(1.0),
            anchor = anchor,
            fs = font_px,
            color = color,
            op = opacity,
            sh_op = (opacity * 0.55).min(0.6),
            text = escaped,
        )
    };

    let opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };

    let tree = resvg::usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| WandelError::ImageEncode(format!("Text watermark SVG error: {}", e)))?;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(base_w, base_h)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate watermark pixmap".into()))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let wm_data = pixmap.data();
    for (idx, dst) in base_rgba.pixels_mut().enumerate() {
        let off = idx * 4;
        let sa = wm_data[off + 3] as f32 / 255.0;
        if sa <= 0.001 {
            continue;
        }
        // pixmap is premultiplied RGBA
        let sr = wm_data[off] as f32;
        let sg = wm_data[off + 1] as f32;
        let sb = wm_data[off + 2] as f32;
        let da = dst[3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a > 0.0 {
            dst[0] = ((sr + (dst[0] as f32) * da * (1.0 - sa)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst[1] = ((sg + (dst[1] as f32) * da * (1.0 - sa)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst[2] = ((sb + (dst[2] as f32) * da * (1.0 - sa)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }

    Ok(DynamicImage::ImageRgba8(base_rgba))
}

/// Renders a positioned or diagonal-tiled text watermark onto a transparent RGBA PNG
/// of size `width x height` using pure-Rust `resvg` + cached system fonts.
/// Used by `video_engine` for 100% cross-platform video text watermarks (no `libfreetype` needed).
pub fn render_text_watermark_png(
    width: u32,
    height: u32,
    twm: &TextWatermarkSettings,
    dest_png: &Path,
) -> Result<()> {
    let w = width.clamp(160, 3840);
    let h = height.clamp(90, 2160);
    let transparent = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        w,
        h,
        image::Rgba([0, 0, 0, 0]),
    ));
    let stamped = apply_text_watermark(transparent, twm)?;
    if let Some(parent) = dest_png.parent() {
        std::fs::create_dir_all(parent)?;
    }
    stamped
        .save_with_format(dest_png, image::ImageFormat::Png)
        .map_err(|e| WandelError::ImageEncode(format!("Video text watermark PNG error: {}", e)))?;
    Ok(())
}

/// Rasterizes an `.svg` logo watermark to a high-res transparent PNG so FFmpeg `overlay`
/// can composite SVG logos on any platform without needing `librsvg`.
pub fn rasterize_svg_to_png(svg_path: &Path, max_edge_px: u32, dest_png: &Path) -> Result<()> {
    let decoded = decode_image(
        svg_path,
        &ResizeMode::MaxDimensions {
            width: Some(max_edge_px.clamp(128, 2048)),
            height: Some(max_edge_px.clamp(128, 2048)),
        },
        false,
        None,
    )?;
    if let Some(parent) = dest_png.parent() {
        std::fs::create_dir_all(parent)?;
    }
    decoded
        .save_with_format(dest_png, image::ImageFormat::Png)
        .map_err(|e| WandelError::ImageEncode(format!("SVG logo rasterize error: {}", e)))?;
    Ok(())
}

/// Renders a full-screen Intro / Outro Title Card slate PNG using pure-Rust SVG + `resvg`.
pub fn render_title_card_png(
    title: &str,
    subtitle: Option<&str>,
    bg_hex: &str,
    accent_hex: &str,
    width: u32,
    height: u32,
    dest_png: &Path,
) -> Result<()> {
    let w = width.clamp(160, 3840);
    let h = height.clamp(90, 2160);
    let clean_hex = |raw: &str, fallback: &str| -> String {
        let t = raw.trim().trim_start_matches('#');
        if t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            format!("#{t}")
        } else {
            fallback.to_string()
        }
    };
    let bg = clean_hex(bg_hex, "#0f172a");
    let accent = clean_hex(accent_hex, "#6366f1");
    let esc = |s: &str| {
        s.trim()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let title_esc = esc(title);
    let sub_esc = subtitle.map(esc).filter(|s| !s.is_empty());
    let title_px = ((h as f32) * 0.085).round().clamp(24.0, 112.0);
    let sub_px = (title_px * 0.44).round().clamp(14.0, 48.0);
    let cx = (w as f32) * 0.5;
    let cy = (h as f32) * 0.48;
    let bar_w = (w as f32 * 0.14).round().clamp(48.0, 240.0);
    let bar_x = cx - bar_w * 0.5;
    let bar_y = cy - title_px * 1.15;
    let sub_elem = if let Some(sub) = sub_esc {
        let sub_y = cy + title_px * 0.85;
        format!(
            r##"<text x="{cx:.1}" y="{sub_y:.1}" text-anchor="middle" font-family="sans-serif" font-weight="500" font-size="{sub_px:.1}" fill="#cbd5e1">{sub}</text>"##
        )
    } else {
        String::new()
    };

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
            <defs>
                <linearGradient id="bgGrad" x1="0%" y1="0%" x2="100%" y2="100%">
                    <stop offset="0%" stop-color="{bg}"/>
                    <stop offset="100%" stop-color="#020617"/>
                </linearGradient>
            </defs>
            <rect width="{w}" height="{h}" fill="url(#bgGrad)"/>
            <rect x="{bar_x:.1}" y="{bar_y:.1}" width="{bar_w:.1}" height="6" rx="3" fill="{accent}"/>
            <text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" font-family="sans-serif" font-weight="700" font-size="{title_px:.1}" fill="#f8fafc">{title_esc}</text>
            {sub_elem}
        </svg>"##
    );

    let opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| WandelError::ImageEncode(format!("Title card SVG error: {}", e)))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate title card pixmap".into()))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.data().as_chunks::<4>().0.iter())
    {
        dst.copy_from_slice(src);
        dst[3] = 255;
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| WandelError::ImageEncode("Invalid title card RGBA buffer".into()))?;
    img.save(dest_png)
        .map_err(|e| WandelError::ImageEncode(e.to_string()))?;
    Ok(())
}

/// Renders a broadcast-style lower-third speaker/topic title card onto a transparent
/// `width x height` PNG using pure-Rust `resvg` + cached system fonts.
pub fn render_lower_third_png(
    width: u32,
    height: u32,
    lt: &crate::settings::LowerThirdSettings,
    dest_png: &Path,
) -> Result<()> {
    let w = width.clamp(160, 3840);
    let h = height.clamp(90, 2160);
    let has_sub = lt.subtitle.as_deref().is_some_and(|s| !s.trim().is_empty());
    let title_px = ((h as f32) * 0.042).round().clamp(16.0, 56.0);
    let sub_px = (title_px * 0.64).round().clamp(12.0, 36.0);
    let pad_x = (title_px * 0.85).round();
    let pad_y = (title_px * 0.52).round();
    let bar_w = (title_px * 0.24).round().max(5.0);

    let title_esc = lt
        .title
        .trim()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let sub_esc = lt
        .subtitle
        .as_deref()
        .unwrap_or("")
        .trim()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    let max_chars = title_esc
        .chars()
        .count()
        .max(sub_esc.chars().count())
        .max(8);
    let card_w = ((max_chars as f32) * title_px * 0.62 + pad_x * 2.0 + bar_w)
        .clamp((w as f32) * 0.22, (w as f32) * 0.78);
    let card_h = if has_sub {
        pad_y * 2.0 + title_px * 1.15 + sub_px * 1.25
    } else {
        pad_y * 2.0 + title_px * 1.2
    };
    let card_x = ((w as f32) * 0.05).round();
    let card_y = ((h as f32) * 0.86 - card_h).max(16.0).round();
    let accent = {
        let t = lt.accent_hex.trim().trim_start_matches('#');
        if t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            format!("#{t}")
        } else {
            "#6366f1".to_string()
        }
    };
    let text_x = card_x + bar_w + pad_x * 0.85;
    let title_y = card_y + pad_y + title_px * 0.92;
    let sub_elem = if has_sub {
        let sub_y = title_y + sub_px * 1.38;
        format!(
            r##"<text x="{text_x:.1}" y="{sub_y:.1}" font-family="sans-serif" font-weight="500" font-size="{sub_px:.1}" fill="#d4d4d8">{sub_esc}</text>"##
        )
    } else {
        String::new()
    };

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
            <rect x="{card_x:.1}" y="{card_y:.1}" width="{card_w:.1}" height="{card_h:.1}" rx="10" fill="#09090b" fill-opacity="0.82"/>
            <rect x="{card_x:.1}" y="{card_y:.1}" width="{bar_w:.1}" height="{card_h:.1}" rx="3" fill="{accent}"/>
            <text x="{text_x:.1}" y="{title_y:.1}" font-family="sans-serif" font-weight="700" font-size="{title_px:.1}" fill="#ffffff">{title_esc}</text>
            {sub_elem}
        </svg>"##
    );

    let opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| WandelError::ImageEncode(format!("Lower-third SVG error: {}", e)))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate lower-third pixmap".into()))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.data().as_chunks::<4>().0.iter())
    {
        let a = src[3];
        if a == 0 {
            dst.copy_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            dst.copy_from_slice(src);
        } else {
            let af = f32::from(a) / 255.0;
            dst[0] = (f32::from(src[0]) / af).round().min(255.0) as u8;
            dst[1] = (f32::from(src[1]) / af).round().min(255.0) as u8;
            dst[2] = (f32::from(src[2]) / af).round().min(255.0) as u8;
            dst[3] = a;
        }
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| WandelError::ImageEncode("Invalid lower-third RGBA buffer".into()))?;
    img.save(dest_png)
        .map_err(|e| WandelError::ImageEncode(e.to_string()))?;
    Ok(())
}

/// Renders a styled timed title/caption overlay (`top`, `center`, `bottom`, `lower_third`)
/// onto a transparent `width x height` PNG using pure-Rust `resvg` + cached system fonts.
#[allow(clippy::too_many_arguments)]
pub fn render_styled_overlay_png(
    width: u32,
    height: u32,
    text: &str,
    position: &str,
    font_size: u32,
    color_hex: &str,
    bg_hex: &str,
    opacity: f32,
    dest_png: &Path,
) -> Result<()> {
    let w = width.clamp(160, 3840);
    let h = height.clamp(90, 2160);
    let scale = (h as f32 / 720.0).clamp(0.4, 3.0);
    let fs = (font_size.clamp(14, 96) as f32 * scale).clamp(14.0, 140.0);
    let op = opacity.clamp(0.1, 1.0);
    let escaped = text
        .trim()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    let pad_x = (fs * 0.7).round();
    let pad_y = (fs * 0.42).round();
    let est_w =
        ((escaped.chars().count().max(1) as f32) * fs * 0.58 + pad_x * 2.0).min(w as f32 * 0.9);
    let box_h = fs + pad_y * 2.0;

    let (rx, ry, tx, anchor) = match position {
        "top" => (
            (w as f32 - est_w) / 2.0,
            h as f32 * 0.08,
            w as f32 / 2.0,
            "middle",
        ),
        "center" => (
            (w as f32 - est_w) / 2.0,
            (h as f32 - box_h) / 2.0,
            w as f32 / 2.0,
            "middle",
        ),
        "lower_third" => (
            w as f32 * 0.05,
            h as f32 * 0.78,
            w as f32 * 0.05 + pad_x,
            "start",
        ),
        _ => (
            (w as f32 - est_w) / 2.0,
            h as f32 - box_h - h as f32 * 0.06,
            w as f32 / 2.0,
            "middle",
        ),
    };
    let ty = ry + (box_h + fs * 0.72) / 2.0;
    let accent_bar = if position == "lower_third" {
        format!(
            r##"<rect x="{rx:.1}" y="{ry:.1}" width="6" height="{box_h:.1}" rx="3" fill="#6366f1" fill-opacity="{op:.2}"/>"##
        )
    } else {
        String::new()
    };

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
            <rect x="{rx:.1}" y="{ry:.1}" width="{est_w:.1}" height="{box_h:.1}" rx="12" fill="{bg}" fill-opacity="{bg_op:.2}"/>
            {accent}
            <text x="{tx:.1}" y="{ty:.1}" text-anchor="{anchor}" font-family="sans-serif" font-weight="700" font-size="{fs:.1}" fill="{fg}" fill-opacity="{op:.2}">{text}</text>
        </svg>"##,
        w = w,
        h = h,
        rx = rx,
        ry = ry,
        est_w = est_w,
        box_h = box_h,
        bg = bg_hex,
        bg_op = op * 0.78,
        accent = accent_bar,
        tx = tx,
        ty = ty,
        anchor = anchor,
        fs = fs,
        fg = color_hex,
        op = op,
        text = escaped,
    );

    let opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| WandelError::ImageEncode(format!("Styled overlay SVG error: {}", e)))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate overlay pixmap".into()))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.data().as_chunks::<4>().0.iter())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        let af = f32::from(a) / 255.0;
        dst[0] = (f32::from(src[0]) / af).clamp(0.0, 255.0) as u8;
        dst[1] = (f32::from(src[1]) / af).clamp(0.0, 255.0) as u8;
        dst[2] = (f32::from(src[2]) / af).clamp(0.0, 255.0) as u8;
        dst[3] = a;
    }

    if let Some(parent) = dest_png.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| WandelError::ImageEncode("Styled overlay buffer mismatch".into()))?;
    img.save(dest_png)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save overlay PNG: {}", e)))?;
    Ok(())
}

/// Renders a crisp translucent bottom caption banner onto a transparent `width x height` PNG
/// using pure-Rust `resvg` + cached system fonts for cross-platform video caption overlays.
pub fn render_video_caption_png(
    width: u32,
    height: u32,
    text: &str,
    dest_png: &Path,
) -> Result<()> {
    let w = width.clamp(160, 3840);
    let h = height.clamp(90, 2160);
    let bar_h = ((h as f32) * 0.11).round().clamp(36.0, 108.0) as u32;
    let bar_y = h.saturating_sub(bar_h);
    let font_px = ((bar_h as f32) * 0.44).round().clamp(14.0, 44.0);
    let escaped = text
        .trim()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
            <rect x="0" y="{bar_y}" width="{w}" height="{bar_h}" fill="#09090b" fill-opacity="0.78"/>
            <rect x="0" y="{bar_y}" width="{w}" height="2" fill="#6366f1" fill-opacity="0.9"/>
            <text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" font-family="sans-serif" font-weight="600" font-size="{fs:.1}" fill="#f4f4f5">{text}</text>
        </svg>"##,
        w = w,
        h = h,
        bar_y = bar_y,
        bar_h = bar_h,
        cx = w as f32 / 2.0,
        cy = (bar_y as f32) + (bar_h as f32 + font_px * 0.72) / 2.0,
        fs = font_px,
        text = escaped,
    );

    let opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| WandelError::ImageEncode(format!("Video caption SVG error: {}", e)))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate caption pixmap".into()))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    // Un-premultiply RGBA for clean PNG output
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.data().as_chunks::<4>().0.iter())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        let af = f32::from(a) / 255.0;
        dst[0] = (f32::from(src[0]) / af).round().clamp(0.0, 255.0) as u8;
        dst[1] = (f32::from(src[1]) / af).round().clamp(0.0, 255.0) as u8;
        dst[2] = (f32::from(src[2]) / af).round().clamp(0.0, 255.0) as u8;
        dst[3] = a;
    }

    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| WandelError::ImageEncode("Caption RGBA buffer mismatch".into()))?;
    if let Some(parent) = dest_png.parent() {
        std::fs::create_dir_all(parent)?;
    }
    DynamicImage::ImageRgba8(img)
        .save_with_format(dest_png, image::ImageFormat::Png)
        .map_err(|e| WandelError::ImageEncode(format!("Video caption PNG error: {}", e)))?;
    Ok(())
}

/// A single timed subtitle cue parsed from an `.srt` or `.vtt` file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCue {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

fn format_ts_parts(secs: f64) -> (u64, u64, u64, u64) {
    let total_ms = (secs.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    (h, m, s, ms)
}

/// Formats timed subtitle cues into standard SubRip (`.srt`) text.
pub fn format_srt(cues: &[SubtitleCue]) -> String {
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        let (sh, sm, ss, sms) = format_ts_parts(cue.start_secs);
        let (eh, em, es, ems) = format_ts_parts(cue.end_secs.max(cue.start_secs + 0.05));
        out.push_str(&format!(
            "{}\n{:02}:{:02}:{:02},{:03} --> {:02}:{:02}:{:02},{:03}\n{}\n\n",
            i + 1,
            sh,
            sm,
            ss,
            sms,
            eh,
            em,
            es,
            ems,
            cue.text.trim()
        ));
    }
    out
}

/// Formats timed subtitle cues into standard WebVTT (`.vtt`) text.
pub fn format_vtt(cues: &[SubtitleCue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        let (sh, sm, ss, sms) = format_ts_parts(cue.start_secs);
        let (eh, em, es, ems) = format_ts_parts(cue.end_secs.max(cue.start_secs + 0.05));
        out.push_str(&format!(
            "{:02}:{:02}:{:02}.{:03} --> {:02}:{:02}:{:02}.{:03}\n{}\n\n",
            sh,
            sm,
            ss,
            sms,
            eh,
            em,
            es,
            ems,
            cue.text.trim()
        ));
    }
    out
}

/// Saves timed subtitle cues to `.srt` or `.vtt` (auto-detected from file extension).
/// Returns the number of cues written.
pub fn save_subtitle_file(cues: &[SubtitleCue], dest: &Path) -> Result<usize> {
    let is_vtt = dest
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("vtt"));
    let content = if is_vtt {
        format_vtt(cues)
    } else {
        format_srt(cues)
    };
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(dest, content)?;
    Ok(cues.len())
}

fn wrap_text_lines(text: &str, max_chars: usize) -> String {
    let limit = max_chars.clamp(12, 80);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= limit {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(current);
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines.join("\n")
}

/// Wraps every cue's text cleanly for portrait mobile screens (e.g. 32 chars/line).
pub fn wrap_subtitle_cues(cues: &[SubtitleCue], max_chars_per_line: usize) -> Vec<SubtitleCue> {
    cues.iter()
        .map(|c| SubtitleCue {
            start_secs: c.start_secs,
            end_secs: c.end_secs,
            text: wrap_text_lines(&c.text, max_chars_per_line),
        })
        .collect()
}

/// Generates evenly word-weighted timed subtitle cues from a plain-text voiceover script.
/// Splits into mobile-friendly 1-2 line chunks (up to `2 * max_chars_per_line` characters per cue).
pub fn generate_srt_from_text(
    script: &str,
    total_duration_secs: f64,
    max_chars_per_line: usize,
) -> Vec<SubtitleCue> {
    let line_limit = max_chars_per_line.clamp(14, 60);
    let cue_char_budget = line_limit * 2;
    let total_dur = total_duration_secs.max(1.0);

    let words: Vec<&str> = script.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in words {
        let ends_sentence = w.ends_with('.') || w.ends_with('!') || w.ends_with('?');
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > cue_char_budget {
            chunks.push(cur);
            cur = w.to_string();
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
        }
        if ends_sentence && cur.chars().count() >= line_limit / 2 {
            chunks.push(cur);
            cur = String::new();
        }
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }

    let total_words: usize = chunks
        .iter()
        .map(|c| c.split_whitespace().count().max(1))
        .sum();
    let mut cursor = 0.0f64;
    let mut cues = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let wc = chunk.split_whitespace().count().max(1);
        let dur = (total_dur * (wc as f64 / total_words as f64)).max(0.4);
        let start = (cursor * 100.0).round() / 100.0;
        let end = ((cursor + dur).min(total_dur) * 100.0).round() / 100.0;
        cues.push(SubtitleCue {
            start_secs: start,
            end_secs: end.max(start + 0.2),
            text: wrap_text_lines(&chunk, line_limit),
        });
        cursor += dur;
    }
    cues
}

fn parse_sub_timestamp(raw: &str) -> Option<f64> {
    let clean = raw.split_whitespace().next()?.replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.len() {
        3 => {
            let h: f64 = parts[0].parse().ok()?;
            let m: f64 = parts[1].parse().ok()?;
            let s: f64 = parts[2].parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + s)
        }
        2 => {
            let m: f64 = parts[0].parse().ok()?;
            let s: f64 = parts[1].parse().ok()?;
            Some(m * 60.0 + s)
        }
        _ => None,
    }
}

fn strip_simple_sub_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Pure-Rust `.srt` and `.vtt` subtitle parser (handles UTF-8 BOM, CRLF/LF, multi-line cues,
/// simple HTML styling tags, and optional timing offset in seconds).
pub fn parse_subtitle_file(path: &Path, offset_secs: f64) -> Result<Vec<SubtitleCue>> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        WandelError::ImageDecode(format!(
            "Failed to read subtitle file '{}': {}",
            path.display(),
            e
        ))
    })?;
    let text = raw.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut cues = Vec::new();

    for block in text.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let ts_line = lines[ts_idx];
        let Some((lhs, rhs)) = ts_line.split_once("-->") else {
            continue;
        };
        let (Some(mut start), Some(mut end)) = (parse_sub_timestamp(lhs), parse_sub_timestamp(rhs))
        else {
            continue;
        };
        start += offset_secs;
        end += offset_secs;
        if end <= 0.01 || end <= start {
            continue;
        }
        start = start.max(0.0);

        let body_lines: Vec<String> = lines[ts_idx + 1..]
            .iter()
            .map(|l| strip_simple_sub_tags(l).trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if body_lines.is_empty() {
            continue;
        }
        cues.push(SubtitleCue {
            start_secs: start,
            end_secs: end,
            text: body_lines.join("\n"),
        });
    }

    cues.sort_by(|a, b| {
        a.start_secs
            .partial_cmp(&b.start_secs)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(cues)
}

fn wrap_subtitle_lines(text: &str, max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else if cur.chars().count() + 1 + word.chars().count() <= max_chars {
                cur.push(' ');
                cur.push_str(word);
            } else {
                out.push(cur);
                cur = word.to_string();
                if out.len() >= 3 {
                    return out;
                }
            }
        }
        if !cur.is_empty() {
            out.push(cur);
            if out.len() >= 3 {
                return out;
            }
        }
    }
    out
}

/// Renders a single styled subtitle cue onto a transparent `width x height` RGBA PNG via pure-Rust
/// `resvg` + cached system fonts (zero `libass` / `libfreetype` FFmpeg dependency).
pub fn render_subtitle_cue_png(
    width: u32,
    height: u32,
    text: &str,
    style: crate::settings::SubtitleStyle,
    position: crate::settings::SubtitlePosition,
    size_percent: f32,
    dest_png: &Path,
) -> Result<()> {
    render_subtitle_cue_png_karaoke(
        width,
        height,
        text,
        style,
        position,
        size_percent,
        None,
        "#facc15",
        dest_png,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_subtitle_cue_png_karaoke(
    width: u32,
    height: u32,
    text: &str,
    style: crate::settings::SubtitleStyle,
    position: crate::settings::SubtitlePosition,
    size_percent: f32,
    highlight_word: Option<usize>,
    accent_hex: &str,
    dest_png: &Path,
) -> Result<()> {
    use crate::settings::{SubtitlePosition, SubtitleStyle};

    let w = width.clamp(160, 3840);
    let h = height.clamp(90, 2160);
    let wf = w as f32;
    let hf = h as f32;

    let pct = size_percent.clamp(2.0, 10.0) / 100.0;
    let font_px = (hf * pct).round().clamp(16.0, 96.0);
    let max_chars = if w < h { 26 } else { 44 };
    let lines = wrap_subtitle_lines(text, max_chars);
    if lines.is_empty() {
        let blank = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 0]));
        blank
            .save_with_format(dest_png, image::ImageFormat::Png)
            .map_err(|e| WandelError::ImageEncode(format!("Failed to save blank PNG: {}", e)))?;
        return Ok(());
    }

    let line_h = font_px * 1.28;
    let block_h = line_h * (lines.len() as f32);
    let center_y = match position {
        SubtitlePosition::SocialSafe => hf * 0.70,
        SubtitlePosition::Bottom => hf * 0.87,
        SubtitlePosition::Center => hf * 0.50,
        SubtitlePosition::Top => hf * 0.14,
    };
    let start_y = (center_y - block_h * 0.5).clamp(font_px, (hf - block_h - 12.0).max(font_px));

    let longest_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f32;
    let pad_x = font_px * 0.65;
    let pad_y = font_px * 0.35;
    let est_w = (longest_chars * font_px * 0.56 + pad_x * 2.0).min(wf * 0.90);
    let box_x = (wf - est_w) * 0.5;
    let box_y = (start_y - pad_y).max(4.0);
    let box_h = (block_h + pad_y * 2.0).min(hf - box_y - 4.0);
    let radius = (font_px * 0.35).round();

    let (fill, stroke, stroke_w, bg_rect) = match style {
        SubtitleStyle::ViralPill => (
            "#ffffff",
            "none",
            0.0f32,
            format!(
                r##"<rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="{bh:.1}" rx="{r:.1}" ry="{r:.1}" fill="#09090b" fill-opacity="0.80"/>"##,
                bx = box_x,
                by = box_y,
                bw = est_w,
                bh = box_h,
                r = radius,
            ),
        ),
        SubtitleStyle::BoldYellow => (
            "#facc15",
            "#09090b",
            (font_px * 0.14).clamp(2.5, 9.0),
            String::new(),
        ),
        SubtitleStyle::CleanOutline => (
            "#ffffff",
            "#09090b",
            (font_px * 0.13).clamp(2.5, 8.0),
            String::new(),
        ),
        SubtitleStyle::Minimal => (
            "#f4f4f5",
            "#09090b",
            (font_px * 0.06).clamp(1.0, 3.5),
            String::new(),
        ),
    };

    let clean_accent = if accent_hex.starts_with('#') && accent_hex.len() == 7 {
        accent_hex
    } else {
        "#facc15"
    };
    let mut text_els = String::new();
    let mut word_cursor = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        let escaped_inner = if let Some(target_w) = highlight_word {
            let mut spans = String::new();
            for (wi, word) in line.split_whitespace().enumerate() {
                if wi > 0 {
                    spans.push(' ');
                }
                let esc = word
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('"', "&quot;");
                if word_cursor == target_w {
                    spans.push_str(&format!(
                        r##"<tspan fill="{acc}">{w}</tspan>"##,
                        acc = clean_accent,
                        w = esc
                    ));
                } else {
                    spans.push_str(&esc);
                }
                word_cursor += 1;
            }
            spans
        } else {
            line.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        };
        let ty = start_y + (idx as f32) * line_h + font_px * 0.88;
        if stroke_w > 0.0 {
            text_els.push_str(&format!(
                r##"<text x="{cx:.1}" y="{ty:.1}" text-anchor="middle" font-family="sans-serif" font-weight="800" font-size="{fs:.1}" fill="{fill}" stroke="{stroke}" stroke-width="{sw:.1}" paint-order="stroke" stroke-linejoin="round">{txt}</text>"##,
                cx = wf * 0.5,
                ty = ty,
                fs = font_px,
                fill = fill,
                stroke = stroke,
                sw = stroke_w,
                txt = escaped_inner,
            ));
        } else {
            text_els.push_str(&format!(
                r##"<text x="{cx:.1}" y="{ty:.1}" text-anchor="middle" font-family="sans-serif" font-weight="800" font-size="{fs:.1}" fill="{fill}">{txt}</text>"##,
                cx = wf * 0.5,
                ty = ty,
                fs = font_px,
                fill = fill,
                txt = escaped_inner,
            ));
        }
    }

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">{bg}{els}</svg>"##,
        w = w,
        h = h,
        bg = bg_rect,
        els = text_els,
    );

    let opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| WandelError::ImageEncode(format!("Subtitle SVG error: {}", e)))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate subtitle pixmap".into()))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.data().as_chunks::<4>().0.iter())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        let af = f32::from(a) / 255.0;
        dst[0] = (f32::from(src[0]) / af).round().clamp(0.0, 255.0) as u8;
        dst[1] = (f32::from(src[1]) / af).round().clamp(0.0, 255.0) as u8;
        dst[2] = (f32::from(src[2]) / af).round().clamp(0.0, 255.0) as u8;
        dst[3] = a;
    }

    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| WandelError::ImageEncode("Subtitle RGBA buffer mismatch".into()))?;
    img.save_with_format(dest_png, image::ImageFormat::Png)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save subtitle PNG: {}", e)))?;
    Ok(())
}

/// Renders all timed `.srt`/`.vtt` cues to temp RGBA PNGs in parallel and writes a single FFmpeg
/// `ffconcat` manifest so any number of cues can be composited cleanly with one FFmpeg input.
#[allow(clippy::too_many_arguments)]
pub fn build_subtitle_ffconcat(
    sub_path: &Path,
    width: u32,
    height: u32,
    style: crate::settings::SubtitleStyle,
    position: crate::settings::SubtitlePosition,
    size_percent: f32,
    offset_secs: f64,
    trim_start_secs: f64,
    karaoke: bool,
    accent_hex: &str,
    unique_id: u128,
) -> Result<Option<(PathBuf, Vec<PathBuf>)>> {
    use rayon::prelude::*;

    let cues = parse_subtitle_file(sub_path, offset_secs - trim_start_secs)?;
    if cues.is_empty() {
        return Ok(None);
    }

    let tmp_dir = std::env::temp_dir();
    let pid = std::process::id();
    let blank_path = tmp_dir.join(format!("wandel_sub_blank_{}_{}.png", pid, unique_id));
    let blank_img = image::RgbaImage::from_pixel(
        width.clamp(160, 3840),
        height.clamp(90, 2160),
        image::Rgba([0, 0, 0, 0]),
    );
    blank_img
        .save_with_format(&blank_path, image::ImageFormat::Png)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save blank sub PNG: {}", e)))?;

    // Build timed frame list (either 1 frame per cue, or 1 frame per highlighted word in karaoke mode)
    struct SubFrame {
        start: f64,
        end: f64,
        text: String,
        highlight_word: Option<usize>,
    }
    let mut frames: Vec<SubFrame> = Vec::new();
    for cue in &cues {
        if karaoke {
            let words: Vec<&str> = cue.text.split_whitespace().collect();
            if words.len() > 1 {
                let total_chars: usize = words.iter().map(|w| w.chars().count().max(1)).sum();
                let cue_dur = (cue.end_secs - cue.start_secs).max(0.1);
                let mut cur_t = cue.start_secs;
                for (wi, w) in words.iter().enumerate() {
                    let frac = w.chars().count().max(1) as f64 / total_chars as f64;
                    let step_dur = (cue_dur * frac).max(0.05);
                    let next_t = if wi + 1 == words.len() {
                        cue.end_secs
                    } else {
                        (cur_t + step_dur).min(cue.end_secs)
                    };
                    frames.push(SubFrame {
                        start: cur_t,
                        end: next_t.max(cur_t + 0.04),
                        text: cue.text.clone(),
                        highlight_word: Some(wi),
                    });
                    cur_t = next_t;
                }
                continue;
            }
        }
        frames.push(SubFrame {
            start: cue.start_secs,
            end: cue.end_secs,
            text: cue.text.clone(),
            highlight_word: if karaoke { Some(0) } else { None },
        });
    }

    let cue_paths: Vec<PathBuf> = (0..frames.len())
        .map(|i| tmp_dir.join(format!("wandel_sub_cue_{}_{}_{}.png", pid, unique_id, i)))
        .collect();

    frames
        .par_iter()
        .zip(cue_paths.par_iter())
        .try_for_each(|(fr, dest)| {
            render_subtitle_cue_png_karaoke(
                width,
                height,
                &fr.text,
                style,
                position,
                size_percent,
                fr.highlight_word,
                accent_hex,
                dest,
            )
        })?;

    let escape_concat = |p: &Path| -> String {
        p.to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "'\\''")
    };
    let blank_escaped = escape_concat(&blank_path);

    let mut manifest = String::from("ffconcat version 1.0\n");
    let mut cursor = 0.0f64;
    for (fr, cue_path) in frames.iter().zip(cue_paths.iter()) {
        if fr.start > cursor + 0.01 {
            let gap = fr.start - cursor;
            manifest.push_str(&format!("file '{}'\nduration {:.3}\n", blank_escaped, gap));
            cursor = fr.start;
        }
        let dur = (fr.end - cursor).max(0.04);
        manifest.push_str(&format!(
            "file '{}'\nduration {:.3}\n",
            escape_concat(cue_path),
            dur
        ));
        cursor += dur;
    }
    // Trailing blank frame so the last cue clears cleanly at its end timestamp
    manifest.push_str(&format!("file '{}'\nduration 0.100\n", blank_escaped));
    manifest.push_str(&format!("file '{}'\n", blank_escaped));

    let concat_path = tmp_dir.join(format!("wandel_sub_list_{}_{}.ffconcat", pid, unique_id));
    std::fs::write(&concat_path, manifest)?;

    let mut all_temps = Vec::with_capacity(cue_paths.len() + 2);
    all_temps.push(concat_path.clone());
    all_temps.push(blank_path);
    all_temps.extend(cue_paths);
    Ok(Some((concat_path, all_temps)))
}

/// Converts and writes a single image from `input` to `output` according to `settings`.
pub fn convert_image(
    input: &Path,
    output: &Path,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<u64> {
    if !settings.format.can_encode() {
        return Err(WandelError::UnsupportedFormat(format!(
            "Cannot encode to {}",
            settings.format.display_name()
        )));
    }

    let processed = process_image_pipeline(input, settings, ffmpeg_path)?;
    encode_image_with_target(&processed, settings, output, ffmpeg_path)
}

/// Encodes an already-processed `DynamicImage` to `output`, applying target-size binary search if set.
pub fn encode_image_with_target(
    processed: &DynamicImage,
    settings: &ImageSettings,
    output: &Path,
    ffmpeg_path: Option<&Path>,
) -> Result<u64> {
    if let Some(target_kb) = settings.target_size_kb {
        if target_kb > 0 && settings.format.supports_quality() && !settings.lossless {
            encode_image_to_target_size(
                processed,
                settings,
                output,
                u64::from(target_kb) * 1024,
                ffmpeg_path,
            )?;
            let size = std::fs::metadata(output)?.len();
            return Ok(size);
        }
    }

    encode_image(processed, settings, output, ffmpeg_path)?;

    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Binary searches quality (10..=95) to find the highest visual quality whose encoded
/// output fits within `target_bytes`.
fn encode_image_to_target_size(
    img: &DynamicImage,
    base_settings: &ImageSettings,
    dest: &Path,
    target_bytes: u64,
    ffmpeg_path: Option<&Path>,
) -> Result<()> {
    let mut low: u8 = 10;
    let mut high: u8 = 95;
    let mut best_quality: u8 = low;
    let mut found_under = false;

    for _ in 0..6 {
        if low > high {
            break;
        }
        let mid = low + (high - low) / 2;
        let mut trial = base_settings.clone();
        trial.quality = mid;
        encode_image(img, &trial, dest, ffmpeg_path)?;
        let size = std::fs::metadata(dest)?.len();

        if size <= target_bytes {
            best_quality = mid;
            found_under = true;
            low = mid.saturating_add(1);
        } else {
            if mid <= 10 {
                break;
            }
            high = mid.saturating_sub(1);
        }
    }

    let final_q = if found_under { best_quality } else { 10 };
    let mut final_settings = base_settings.clone();
    final_settings.quality = final_q;
    encode_image(img, &final_settings, dest, ffmpeg_path)
}

pub fn encode_image(
    img: &DynamicImage,
    settings: &ImageSettings,
    dest: &Path,
    ffmpeg_path: Option<&Path>,
) -> Result<()> {
    let quality = settings.quality.clamp(1, 100);

    match settings.format {
        ImageFormat::Jpg => {
            let rgb = flatten_alpha_to_rgb(img, settings.background_hex.as_deref());
            let mut buf = Vec::new();
            let mut encoder = jpeg_encoder::Encoder::new(&mut buf, quality);
            encoder.set_progressive(true);
            encoder
                .encode(
                    rgb.as_raw(),
                    rgb.width() as u16,
                    rgb.height() as u16,
                    jpeg_encoder::ColorType::Rgb,
                )
                .map_err(|e| WandelError::ImageEncode(format!("JPEG encode error: {}", e)))?;
            std::fs::write(dest, buf)?;
            Ok(())
        }
        ImageFormat::Png => {
            let mut raw_png = Vec::new();
            img.write_to(&mut Cursor::new(&mut raw_png), image::ImageFormat::Png)
                .map_err(|e| WandelError::ImageEncode(format!("PNG encode error: {}", e)))?;

            // Fast lossless PNG optimization with oxipng
            let preset = if quality >= 90 { 2 } else { 3 };
            let mut opts = oxipng::Options::from_preset(preset);
            if settings.strip_metadata {
                opts.strip = oxipng::StripChunks::Safe;
            }
            let optimized = oxipng::optimize_from_memory(&raw_png, &opts).unwrap_or(raw_png);
            std::fs::write(dest, optimized)?;
            Ok(())
        }
        ImageFormat::Webp => {
            let rgba = img.to_rgba8();
            let encoder = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height());
            let mem = if settings.lossless {
                encoder.encode_lossless()
            } else {
                encoder.encode(quality as f32)
            };
            std::fs::write(dest, &*mem)?;
            Ok(())
        }
        ImageFormat::Avif => {
            let rgba = img.to_rgba8();
            let pixels: Vec<rgb::RGBA8> = rgba
                .pixels()
                .map(|p| rgb::RGBA8::new(p[0], p[1], p[2], p[3]))
                .collect();
            let img_ref = ravif::Img::new(
                pixels.as_slice(),
                rgba.width() as usize,
                rgba.height() as usize,
            );
            let encoded = ravif::Encoder::new()
                .with_quality(quality as f32)
                .with_speed(6)
                .encode_rgba(img_ref)
                .map_err(|e| WandelError::ImageEncode(format!("AVIF encode error: {}", e)))?;
            std::fs::write(dest, encoded.avif_file)?;
            Ok(())
        }
        ImageFormat::Gif => {
            img.save_with_format(dest, image::ImageFormat::Gif)
                .map_err(|e| WandelError::ImageEncode(format!("GIF encode error: {}", e)))?;
            Ok(())
        }
        ImageFormat::Bmp => {
            flatten_alpha_to_rgb(img, settings.background_hex.as_deref())
                .save_with_format(dest, image::ImageFormat::Bmp)
                .map_err(|e| WandelError::ImageEncode(format!("BMP encode error: {}", e)))?;
            Ok(())
        }
        ImageFormat::Tiff => {
            img.save_with_format(dest, image::ImageFormat::Tiff)
                .map_err(|e| WandelError::ImageEncode(format!("TIFF encode error: {}", e)))?;
            Ok(())
        }
        ImageFormat::Ico => {
            // ICO format requires dimensions <= 256x256
            let ico_img = if img.width() > 256 || img.height() > 256 {
                resize_image(
                    img.clone(),
                    &ResizeMode::MaxDimensions {
                        width: Some(256),
                        height: Some(256),
                    },
                    true,
                )?
            } else {
                img.clone()
            };
            ico_img
                .save_with_format(dest, image::ImageFormat::Ico)
                .map_err(|e| WandelError::ImageEncode(format!("ICO encode error: {}", e)))?;
            Ok(())
        }
        ImageFormat::Jxl => {
            encode_via_ffmpeg(img, dest, "libjxl", quality, settings.lossless, ffmpeg_path)
        }
        ImageFormat::Heic => encode_via_ffmpeg(
            img,
            dest,
            "libx265",
            quality,
            settings.lossless,
            ffmpeg_path,
        ),
        ImageFormat::Svg => Err(WandelError::UnsupportedFormat(
            "Encoding to SVG is not supported".into(),
        )),
    }
}

fn encode_via_ffmpeg(
    img: &DynamicImage,
    dest: &Path,
    codec: &str,
    quality: u8,
    lossless: bool,
    ffmpeg_path: Option<&Path>,
) -> Result<()> {
    let ffmpeg = ffmpeg_path.ok_or_else(|| {
        WandelError::FfmpegNotFound(format!("FFmpeg is required to encode with {}", codec))
    })?;

    let mut raw_png = Vec::new();
    img.write_to(&mut Cursor::new(&mut raw_png), image::ImageFormat::Png)
        .map_err(|e| WandelError::ImageEncode(e.to_string()))?;

    let mut cmd = Command::new(ffmpeg);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "image2pipe",
        "-vcodec",
        "png",
        "-i",
        "pipe:0",
    ]);

    if codec == "libjxl" {
        cmd.args(["-c:v", "libjxl"]);
        if lossless {
            cmd.args(["-distance", "0"]);
        } else {
            // Map 1..100 quality to JXL distance ~15.0..0.1
            let dist = ((100.0 - quality as f32) / 100.0 * 12.0).clamp(0.1, 15.0);
            cmd.args(["-distance", &format!("{:.2}", dist)]);
        }
    } else {
        // HEIC/HEVC single frame
        let crf = ((100 - quality) as f32 * 0.45).round() as u32;
        cmd.args([
            "-c:v",
            "libx265",
            "-crf",
            &crf.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-frames:v",
            "1",
        ]);
    }

    cmd.arg(dest);
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());

    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin.write_all(&raw_png)?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WandelError::ImageEncode(format!(
            "FFmpeg {} encode failed: {}",
            codec,
            stderr.trim()
        )));
    }
    Ok(())
}

/// Generates a real-time Before/After visual preview and exact estimated output size
/// by running the configured conversion pipeline in a temporary file.
pub fn generate_image_preview(
    input: &Path,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<ImagePreview> {
    let original_bytes = std::fs::metadata(input)?.len();
    let original_img = decode_image(input, &ResizeMode::Original, true, ffmpeg_path)?;
    let (original_width, original_height) = original_img.dimensions();

    // Encode to a unique temp file using the exact real conversion pipeline
    let ext = settings.format.extension();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_path = std::env::temp_dir().join(format!(
        "wandel_preview_{}_{}.{}",
        std::process::id(),
        unique,
        ext
    ));

    let convert_res = convert_image(input, &temp_path, settings, ffmpeg_path);
    let estimated_bytes = match convert_res {
        Ok(bytes) => bytes,
        Err(e) => {
            let _ = std::fs::remove_file(&temp_path);
            return Err(e);
        }
    };

    let converted_img = decode_image(&temp_path, &ResizeMode::Original, true, ffmpeg_path);
    let _ = std::fs::remove_file(&temp_path);
    let converted_img = converted_img?;
    let (output_width, output_height) = converted_img.dimensions();

    // Clamp display data URLs to 1200px max for smooth 60fps slider rendering in the webview
    let preview_resize = ResizeMode::MaxDimensions {
        width: Some(1200),
        height: Some(1200),
    };
    let orig_display = resize_image(original_img, &preview_resize, true)?;
    let conv_display = resize_image(converted_img, &preview_resize, true)?;

    let to_webp_data_url = |img: &DynamicImage| -> String {
        let rgba = img.to_rgba8();
        let enc = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height());
        let mem = enc.encode_lossless();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&*mem);
        format!("data:image/webp;base64,{}", b64)
    };

    let (luma_histogram, rgb_histogram) = compute_histograms(&conv_display);

    Ok(ImagePreview {
        original_data_url: to_webp_data_url(&orig_display),
        converted_data_url: to_webp_data_url(&conv_display),
        original_bytes,
        estimated_bytes,
        original_width,
        original_height,
        output_width,
        output_height,
        luma_histogram,
        rgb_histogram,
    })
}

/// Generates a complete Web & App Favicon / PWA Icon Pack into `output_dir`:
/// `favicon.ico`, `favicon-16x16.png`, `favicon-32x32.png`, `apple-touch-icon.png` (180x180),
/// `icon-192.png`, `icon-512.png`, and `site.webmanifest`.
pub fn generate_icon_pack(
    input: &Path,
    output_dir: &Path,
    ffmpeg_path: Option<&Path>,
) -> Result<Vec<String>> {
    std::fs::create_dir_all(output_dir)?;

    let base = decode_image(
        input,
        &ResizeMode::Exact {
            width: 512,
            height: 512,
            keep_aspect_ratio: true,
        },
        false,
        ffmpeg_path,
    )?;
    // Pad to 1:1 square transparently if non-square
    let (w, h) = base.dimensions();
    let square = if w != h {
        let side = w.max(h);
        let mut canvas = image::RgbaImage::from_pixel(side, side, image::Rgba([0, 0, 0, 0]));
        let ox = (side - w) / 2;
        let oy = (side - h) / 2;
        image::imageops::overlay(&mut canvas, &base.to_rgba8(), i64::from(ox), i64::from(oy));
        DynamicImage::ImageRgba8(canvas)
    } else {
        base
    };

    let targets: &[(&str, u32)] = &[
        ("favicon-16x16.png", 16),
        ("favicon-32x32.png", 32),
        ("apple-touch-icon.png", 180),
        ("icon-192.png", 192),
        ("icon-512.png", 512),
    ];

    let mut created = Vec::with_capacity(targets.len() + 2);
    for &(fname, size) in targets {
        let resized = resize_image(
            square.clone(),
            &ResizeMode::Exact {
                width: size,
                height: size,
                keep_aspect_ratio: false,
            },
            false,
        )?;
        let dest = output_dir.join(fname);
        resized
            .save_with_format(&dest, image::ImageFormat::Png)
            .map_err(|e| WandelError::ImageEncode(format!("Icon {} error: {}", fname, e)))?;
        created.push(dest.to_string_lossy().into_owned());
    }

    // 48x48 favicon.ico
    let ico_img = resize_image(
        square,
        &ResizeMode::Exact {
            width: 48,
            height: 48,
            keep_aspect_ratio: false,
        },
        false,
    )?;
    let ico_path = output_dir.join("favicon.ico");
    ico_img
        .save_with_format(&ico_path, image::ImageFormat::Ico)
        .map_err(|e| WandelError::ImageEncode(format!("favicon.ico error: {}", e)))?;
    created.push(ico_path.to_string_lossy().into_owned());

    // Ready-to-use site.webmanifest
    let manifest_path = output_dir.join("site.webmanifest");
    let manifest = r##"{
  "name": "My App",
  "short_name": "App",
  "icons": [
    { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png" },
    { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png" }
  ],
  "theme_color": "#4f46e5",
  "background_color": "#ffffff",
  "display": "standalone"
}
"##;
    std::fs::write(&manifest_path, manifest)?;
    created.push(manifest_path.to_string_lossy().into_owned());

    Ok(created)
}

/// Stitches an ordered list of images into an N-column Contact Sheet / Grid collage
/// in parallel across all CPU cores.
pub fn create_contact_sheet(
    inputs: &[PathBuf],
    output: &Path,
    opts: &ContactSheetOptions,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<u64> {
    use rayon::prelude::*;

    if inputs.is_empty() {
        return Err(WandelError::InvalidSettings(
            "No images provided for contact sheet".into(),
        ));
    }

    let cell = opts.cell_size.clamp(64, 2000);
    let gap = opts.gap_px.min(200);
    let count = inputs.len() as u32;
    let cols = if opts.columns > 0 {
        opts.columns.min(count)
    } else {
        (count as f64).sqrt().ceil() as u32
    }
    .max(1);
    let rows = count.div_ceil(cols);

    let fit_mode = ResizeMode::MaxDimensions {
        width: Some(cell),
        height: Some(cell),
    };

    // Decode and resize all tiles in parallel
    let tiles: Result<Vec<image::RgbaImage>> = inputs
        .par_iter()
        .map(|p| {
            let decoded = decode_image(p, &fit_mode, false, ffmpeg_path)?;
            let resized = resize_image(decoded, &fit_mode, false)?;
            Ok(resized.to_rgba8())
        })
        .collect();
    let tiles = tiles?;

    let label_h: u32 = if opts.show_labels { 28 } else { 0 };
    let row_h = cell + label_h;
    let canvas_w = cols * cell + (cols + 1) * gap;
    let canvas_h = rows * row_h + (rows + 1) * gap;
    let [r, g, b] = parse_hex_rgb(&opts.background_hex);
    let mut canvas = image::RgbaImage::from_pixel(canvas_w, canvas_h, image::Rgba([r, g, b, 255]));
    let bg_luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    let text_color = if bg_luma > 140.0 {
        "#18181b"
    } else {
        "#f4f4f5"
    };

    for (idx, tile) in tiles.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let cell_x = gap + col * (cell + gap);
        let cell_y = gap + row * (row_h + gap);
        let ox = cell_x + (cell.saturating_sub(tile.width())) / 2;
        let oy = cell_y + (cell.saturating_sub(tile.height())) / 2;
        image::imageops::overlay(&mut canvas, tile, i64::from(ox), i64::from(oy));

        if opts.show_labels {
            let fname = inputs[idx]
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("image");
            let truncated: String = if fname.chars().count() > 26 {
                format!("{}...", fname.chars().take(23).collect::<String>())
            } else {
                fname.to_string()
            };
            let escaped = truncated
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;");
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
<text x="{cx}" y="{cy}" text-anchor="middle" font-family="sans-serif" font-size="13" font-weight="600" fill="{color}">{txt}</text>
</svg>"#,
                w = cell,
                h = label_h,
                cx = cell / 2,
                cy = label_h - 8,
                color = text_color,
                txt = escaped,
            );
            let mut opt = resvg::usvg::Options {
                fontdb: cached_fontdb(),
                ..Default::default()
            };
            opt.font_family = "sans-serif".into();
            if let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &opt) {
                if let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(cell, label_h) {
                    resvg::render(
                        &tree,
                        resvg::tiny_skia::Transform::identity(),
                        &mut pixmap.as_mut(),
                    );
                    let raw = pixmap.data();
                    for py in 0..label_h {
                        for px in 0..cell {
                            let i = ((py * cell + px) * 4) as usize;
                            let sa = f32::from(raw[i + 3]) / 255.0;
                            if sa > 0.01 {
                                let dst = canvas.get_pixel_mut(cell_x + px, cell_y + cell + py);
                                for c in 0..3 {
                                    let s = f32::from(raw[i + c]);
                                    let d = f32::from(dst[c]);
                                    dst[c] = (s + d * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_img = DynamicImage::ImageRgba8(canvas);
    encode_image_with_target(&final_img, settings, output, ffmpeg_path)
}

/// Wraps an image in a pure-Rust Browser Window chrome (light/dark with traffic lights)
/// or classic Polaroid print border.
pub fn apply_frame_style(img: DynamicImage, style: crate::settings::FrameStyle) -> DynamicImage {
    use crate::settings::FrameStyle;
    if style == FrameStyle::Plain {
        return img;
    }

    let src = img.to_rgba8();
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 {
        return img;
    }

    match style {
        FrameStyle::Plain => img,
        FrameStyle::Polaroid => {
            let side = (w / 14).clamp(12, 48);
            let top = side;
            let bottom = side * 3;
            let out_w = w + side * 2;
            let out_h = h + top + bottom;
            let mut canvas =
                image::RgbaImage::from_pixel(out_w, out_h, image::Rgba([252, 252, 250, 255]));
            image::imageops::overlay(&mut canvas, &src, i64::from(side), i64::from(top));
            DynamicImage::ImageRgba8(canvas)
        }
        FrameStyle::BrowserLight | FrameStyle::BrowserDark => {
            let dark = style == FrameStyle::BrowserDark;
            let bar_h = (w / 24).clamp(24, 48);
            let border = 1u32;
            let out_w = w + border * 2;
            let out_h = h + bar_h + border * 2;
            let bar_bg = if dark {
                image::Rgba([39, 39, 42, 255])
            } else {
                image::Rgba([244, 244, 245, 255])
            };
            let border_col = if dark {
                image::Rgba([63, 63, 70, 255])
            } else {
                image::Rgba([212, 212, 216, 255])
            };

            let mut canvas = image::RgbaImage::from_pixel(out_w, out_h, bar_bg);
            // Outer 1px border
            for x in 0..out_w {
                canvas.put_pixel(x, 0, border_col);
                canvas.put_pixel(x, out_h - 1, border_col);
            }
            for y in 0..out_h {
                canvas.put_pixel(0, y, border_col);
                canvas.put_pixel(out_w - 1, y, border_col);
            }
            // Subtle divider line below title bar
            for x in border..(out_w - border) {
                canvas.put_pixel(x, border + bar_h - 1, border_col);
            }
            // Three macOS traffic-light dots (red, yellow, green)
            let radius = ((bar_h as f32) * 0.19).clamp(4.0, 8.0);
            let cy = (border as f32) + (bar_h as f32) * 0.5;
            let start_x = (border as f32) + (bar_h as f32) * 0.6;
            let spacing = radius * 3.1;
            let dots = [
                (start_x, [255u8, 95, 86]),
                (start_x + spacing, [255u8, 189, 46]),
                (start_x + spacing * 2.0, [39u8, 201, 63]),
            ];
            let r_ceil = radius.ceil() as i32 + 1;
            for (cx, rgb) in dots {
                let ix0 = (cx.round() as i32 - r_ceil).max(0);
                let ix1 = (cx.round() as i32 + r_ceil).min(out_w as i32 - 1);
                let iy0 = (cy.round() as i32 - r_ceil).max(0);
                let iy1 = (cy.round() as i32 + r_ceil).min(out_h as i32 - 1);
                for py in iy0..=iy1 {
                    for px in ix0..=ix1 {
                        let dist = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                        if dist <= radius + 0.75 {
                            let alpha = ((radius + 0.75 - dist) / 1.25).clamp(0.0, 1.0);
                            let dst = canvas.get_pixel_mut(px as u32, py as u32);
                            for c in 0..3 {
                                dst[c] = (f32::from(rgb[c]) * alpha
                                    + f32::from(dst[c]) * (1.0 - alpha))
                                    .round()
                                    .clamp(0.0, 255.0)
                                    as u8;
                            }
                        }
                    }
                }
            }

            image::imageops::overlay(
                &mut canvas,
                &src,
                i64::from(border),
                i64::from(border + bar_h),
            );
            DynamicImage::ImageRgba8(canvas)
        }
        FrameStyle::FilmStrip => {
            let rail_h = (h / 7).clamp(24, 72);
            let side_pad = (w / 40).clamp(6, 20);
            let out_w = w + side_pad * 2;
            let out_h = h + rail_h * 2;
            let mut canvas =
                image::RgbaImage::from_pixel(out_w, out_h, image::Rgba([16, 16, 20, 255]));
            // Subtle warm film edge lines
            let line_col = image::Rgba([48, 46, 52, 255]);
            for x in side_pad..(out_w - side_pad) {
                canvas.put_pixel(x, rail_h - 2, line_col);
                canvas.put_pixel(x, rail_h + h + 1, line_col);
            }
            // Sprocket holes along top and bottom rails
            let hole_h = ((rail_h as f32) * 0.48).round().clamp(8.0, 32.0) as u32;
            let hole_w = ((hole_h as f32) * 0.72).round().clamp(6.0, 24.0) as u32;
            let pitch = (hole_w * 2).max(16);
            let hole_y_top = (rail_h - hole_h) / 2;
            let hole_y_bot = rail_h + h + (rail_h - hole_h) / 2;
            let hole_col = image::Rgba([244, 244, 245, 255]);
            let mut hx = side_pad;
            while hx + hole_w <= out_w - side_pad {
                for ry in 0..hole_h {
                    for rx in 0..hole_w {
                        // Trim 1px corners for classic rounded 35mm sprocket look
                        let is_corner =
                            (rx == 0 || rx + 1 == hole_w) && (ry == 0 || ry + 1 == hole_h);
                        if !is_corner {
                            canvas.put_pixel(hx + rx, hole_y_top + ry, hole_col);
                            canvas.put_pixel(hx + rx, hole_y_bot + ry, hole_col);
                        }
                    }
                }
                hx += pitch;
            }
            image::imageops::overlay(&mut canvas, &src, i64::from(side_pad), i64::from(rail_h));
            DynamicImage::ImageRgba8(canvas)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub keeper: String,
    pub duplicates: Vec<String>,
}

/// Computes a fast 64-bit perceptual difference hash (dHash) for an image.
fn compute_dhash(path: &Path, ffmpeg_path: Option<&Path>) -> Option<u64> {
    let img = decode_image(path, &ResizeMode::Original, true, ffmpeg_path).ok()?;
    let small = img
        .resize_exact(9, 8, image::imageops::FilterType::Triangle)
        .to_luma8();
    let mut hash = 0u64;
    let mut bit = 0u32;
    for y in 0..8 {
        for x in 0..8 {
            let left = small.get_pixel(x, y)[0];
            let right = small.get_pixel(x + 1, y)[0];
            if left > right {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    Some(hash)
}

/// Scans an image list in parallel via Rayon and groups exact or visually near-duplicate
/// images (Hamming distance <= `max_hamming`, recommended default 5).
pub fn find_duplicate_images(
    paths: &[PathBuf],
    max_hamming: u32,
    ffmpeg_path: Option<&Path>,
) -> Vec<DuplicateGroup> {
    use rayon::prelude::*;

    let hashed: Vec<(String, u64)> = paths
        .par_iter()
        .filter_map(|p| {
            let h = compute_dhash(p, ffmpeg_path)?;
            Some((p.to_string_lossy().into_owned(), h))
        })
        .collect();

    let mut visited = vec![false; hashed.len()];
    let mut groups = Vec::new();

    for i in 0..hashed.len() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        let (ref keeper_path, keeper_hash) = hashed[i];
        let mut dups = Vec::new();

        for j in (i + 1)..hashed.len() {
            if visited[j] {
                continue;
            }
            let dist = (keeper_hash ^ hashed[j].1).count_ones();
            if dist <= max_hamming {
                visited[j] = true;
                dups.push(hashed[j].0.clone());
            }
        }

        if !dups.is_empty() {
            groups.push(DuplicateGroup {
                keeper: keeper_path.clone(),
                duplicates: dups,
            });
        }
    }

    groups
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorSwatch {
    pub hex: String,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub percent: f32,
}

/// Extracts the top `count` dominant colors from an image using fast deterministic k-means
/// quantization on a 64x64 downsampled copy (<10ms).
pub fn extract_color_palette(
    input: &Path,
    count: usize,
    ffmpeg_path: Option<&Path>,
) -> Result<Vec<ColorSwatch>> {
    let k = count.clamp(2, 12);
    let img = decode_image(input, &ResizeMode::Original, true, ffmpeg_path)?;
    let small = img
        .resize_exact(64, 64, image::imageops::FilterType::Triangle)
        .to_rgba8();

    let pixels: Vec<[f32; 3]> = small
        .pixels()
        .filter(|p| p[3] >= 32)
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();

    if pixels.is_empty() {
        return Ok(vec![ColorSwatch {
            hex: "#ffffff".into(),
            r: 255,
            g: 255,
            b: 255,
            percent: 100.0,
        }]);
    }

    // Deterministic evenly-spaced initial centroids
    let step = (pixels.len() / k).max(1);
    let mut centroids: Vec<[f32; 3]> = (0..k)
        .map(|i| pixels[(i * step).min(pixels.len() - 1)])
        .collect();
    let mut counts = vec![0usize; k];

    for _ in 0..12 {
        let mut sums = vec![[0.0f32; 3]; k];
        counts.fill(0);

        for px in &pixels {
            let mut best_idx = 0;
            let mut best_dist = f32::MAX;
            for (ci, c) in centroids.iter().enumerate() {
                let dr = px[0] - c[0];
                let dg = px[1] - c[1];
                let db = px[2] - c[2];
                let d = dr * dr + dg * dg + db * db;
                if d < best_dist {
                    best_dist = d;
                    best_idx = ci;
                }
            }
            sums[best_idx][0] += px[0];
            sums[best_idx][1] += px[1];
            sums[best_idx][2] += px[2];
            counts[best_idx] += 1;
        }

        for ci in 0..k {
            if counts[ci] > 0 {
                let n = counts[ci] as f32;
                centroids[ci] = [sums[ci][0] / n, sums[ci][1] / n, sums[ci][2] / n];
            }
        }
    }

    let total = pixels.len() as f32;
    let mut swatches: Vec<ColorSwatch> = centroids
        .into_iter()
        .zip(counts)
        .filter(|(_, c)| *c > 0)
        .map(|(c, cnt)| {
            let r = c[0].round().clamp(0.0, 255.0) as u8;
            let g = c[1].round().clamp(0.0, 255.0) as u8;
            let b = c[2].round().clamp(0.0, 255.0) as u8;
            ColorSwatch {
                hex: format!("#{:02x}{:02x}{:02x}", r, g, b),
                r,
                g,
                b,
                percent: ((cnt as f32 / total) * 1000.0).round() / 10.0,
            }
        })
        .collect();

    swatches.sort_by(|a, b| {
        b.percent
            .partial_cmp(&a.percent)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(swatches)
}

/// Generates a crisp vector QR code SVG string from `content`.
pub fn generate_qr_svg(content: &str, dark_hex: &str, light_hex: &str) -> Result<String> {
    if content.trim().is_empty() {
        return Err(WandelError::InvalidSettings(
            "QR code content cannot be empty".into(),
        ));
    }
    let code = qrcode::QrCode::new(content.as_bytes())
        .map_err(|e| WandelError::ImageEncode(format!("QR code encode error: {}", e)))?;
    let dark = if dark_hex.starts_with('#') {
        dark_hex
    } else {
        "#000000"
    };
    let light = if light_hex.starts_with('#') {
        light_hex
    } else {
        "#ffffff"
    };
    let svg = code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(512, 512)
        .dark_color(qrcode::render::svg::Color(dark))
        .light_color(qrcode::render::svg::Color(light))
        .build();
    Ok(svg)
}

/// Generates a QR code and saves it as either `.svg` or rasterized `.png` (via `resvg`).
pub fn save_qr_code(
    content: &str,
    dark_hex: &str,
    light_hex: &str,
    size_px: u32,
    output: &Path,
) -> Result<u64> {
    let svg = generate_qr_svg(content, dark_hex, light_hex)?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let is_svg = output
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));

    if is_svg {
        std::fs::write(output, svg.as_bytes())?;
        return Ok(svg.len() as u64);
    }

    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
        .map_err(|e| WandelError::ImageEncode(format!("QR SVG raster error: {}", e)))?;
    let dim = size_px.clamp(128, 2048);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(dim, dim)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate QR pixmap".into()))?;
    let sx = dim as f32 / tree.size().width().max(1.0);
    let sy = dim as f32 / tree.size().height().max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );
    let img = image::RgbaImage::from_raw(dim, dim, pixmap.take())
        .ok_or_else(|| WandelError::ImageEncode("Invalid QR RGBA buffer".into()))?;
    DynamicImage::ImageRgba8(img)
        .save_with_format(output, image::ImageFormat::Png)
        .map_err(|e| WandelError::ImageEncode(format!("QR PNG save error: {}", e)))?;
    Ok(std::fs::metadata(output)?.len())
}

fn sanitize_qr_hex(raw: &str, fallback: &str) -> String {
    let s = raw.trim();
    if s.starts_with('#')
        && (s.len() == 7 || s.len() == 4)
        && s[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        s.to_string()
    } else {
        fallback.to_string()
    }
}

fn load_qr_logo_data_uri(logo_path: &Path) -> Result<String> {
    use base64::Engine as _;
    let is_svg = logo_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));

    let rgba = if is_svg {
        let svg_bytes = std::fs::read(logo_path)?;
        let opt = resvg::usvg::Options {
            fontdb: cached_fontdb(),
            ..Default::default()
        };
        let tree = resvg::usvg::Tree::from_data(&svg_bytes, &opt)
            .map_err(|e| WandelError::ImageDecode(format!("QR logo SVG error: {}", e)))?;
        let dim = 256u32;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(dim, dim)
            .ok_or_else(|| WandelError::ImageEncode("Failed to allocate logo pixmap".into()))?;
        let sx = dim as f32 / tree.size().width().max(1.0);
        let sy = dim as f32 / tree.size().height().max(1.0);
        let scale = sx.min(sy);
        let ox = (dim as f32 - tree.size().width() * scale) * 0.5;
        let oy = (dim as f32 - tree.size().height() * scale) * 0.5;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(ox, oy),
            &mut pixmap.as_mut(),
        );
        image::RgbaImage::from_raw(dim, dim, pixmap.take())
            .ok_or_else(|| WandelError::ImageEncode("Invalid logo RGBA buffer".into()))?
    } else {
        let loaded = image::open(logo_path)
            .map_err(|e| WandelError::ImageDecode(format!("QR logo open error: {}", e)))?;
        loaded.thumbnail(256, 256).to_rgba8()
    };

    let mut png_bytes = Vec::new();
    DynamicImage::ImageRgba8(rgba)
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .map_err(|e| WandelError::ImageEncode(format!("QR logo PNG encode error: {}", e)))?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png_bytes)
    ))
}

/// Generates a Pro Studio styled vector QR code SVG supporting custom module shapes,
/// corner finder eye styles, linear gradients, transparent backgrounds, center brand logo
/// embedding (with automatic High error correction), and optional Scan-Me CTA frame banners.
pub fn generate_styled_qr_svg(content: &str, opts: &crate::settings::QrOptions) -> Result<String> {
    use crate::settings::{QrErrorCorrection, QrEyeStyle, QrModuleStyle};
    use qrcode::{Color, EcLevel, QrCode};

    if content.trim().is_empty() {
        return Err(WandelError::InvalidSettings(
            "QR code content cannot be empty".into(),
        ));
    }

    let has_logo = opts.logo_path.as_ref().is_some_and(|p| p.is_file());
    let ec = if has_logo {
        EcLevel::H
    } else {
        match opts.ec_level {
            QrErrorCorrection::Low => EcLevel::L,
            QrErrorCorrection::Medium => EcLevel::M,
            QrErrorCorrection::Quartile => EcLevel::Q,
            QrErrorCorrection::High => EcLevel::H,
        }
    };

    let code = QrCode::with_error_correction_level(content.as_bytes(), ec)
        .map_err(|e| WandelError::ImageEncode(format!("QR code encode error: {}", e)))?;
    let n = code.width();
    let colors = code.to_colors();

    let margin = usize::from(opts.margin_modules.clamp(1, 8));
    let dark = sanitize_qr_hex(&opts.dark_hex, "#111827");
    let light = sanitize_qr_hex(&opts.light_hex, "#ffffff");
    let grad = opts
        .gradient_hex
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sanitize_qr_hex(s, &dark));
    let eye_color = opts
        .eye_hex
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sanitize_qr_hex(s, &dark));

    let total_w = (n + margin * 2) as f32;
    let frame_label = opts
        .frame_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let banner_h = if frame_label.is_some() {
        (total_w * 0.16).clamp(4.5, 9.0)
    } else {
        0.0
    };
    let total_h = total_w + banner_h;

    let module_fill = if grad.is_some() {
        "url(#wandel_qrg)"
    } else {
        dark.as_str()
    };
    let eye_fill = eye_color.as_deref().unwrap_or(module_fill);

    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {vw:.2} {vh:.2}" width="512" height="{ph}" shape-rendering="geometricPrecision">"##,
        vw = total_w,
        vh = total_h,
        ph = ((512.0 * (total_h / total_w)).round() as u32),
    );

    if let Some(ref ghex) = grad {
        svg.push_str(&format!(
            r##"<defs><linearGradient id="wandel_qrg" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="{vw:.2}" y2="{vw:.2}"><stop offset="0%" stop-color="{d}"/><stop offset="100%" stop-color="{g}"/></linearGradient></defs>"##,
            vw = total_w,
            d = dark,
            g = ghex
        ));
    }

    if !opts.transparent_bg {
        svg.push_str(&format!(
            r##"<rect x="0" y="0" width="{vw:.2}" height="{vh:.2}" fill="{bg}"/>"##,
            vw = total_w,
            vh = total_h,
            bg = light
        ));
    }

    // Compute logo center exclusion box (in QR matrix coordinates)
    let logo_box = if has_logo {
        let frac = opts.logo_scale_percent.clamp(10.0, 28.0) / 100.0;
        let logo_mods = (n as f32 * frac).max(3.0);
        let pad = 0.65f32;
        let half = (logo_mods * 0.5) + pad;
        let center = n as f32 * 0.5;
        Some((center - half, center + half, logo_mods))
    } else {
        None
    };

    let is_finder =
        |x: usize, y: usize| -> bool { ((x < 7 || x + 7 >= n) && y < 7) || (x < 7 && y + 7 >= n) };

    // Draw data modules
    svg.push_str(&format!(r##"<g fill="{f}">"##, f = module_fill));
    for y in 0..n {
        for x in 0..n {
            if is_finder(x, y) || colors[y * n + x] != Color::Dark {
                continue;
            }
            if let Some((min_c, max_c, _)) = logo_box {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                if fx >= min_c && fx <= max_c && fy >= min_c && fy <= max_c {
                    continue;
                }
            }
            let px = (x + margin) as f32;
            let py = (y + margin) as f32;
            match opts.module_style {
                QrModuleStyle::Square => {
                    svg.push_str(&format!(
                        r##"<rect x="{x:.2}" y="{y:.2}" width="1.03" height="1.03"/>"##,
                        x = px,
                        y = py
                    ));
                }
                QrModuleStyle::Rounded => {
                    svg.push_str(&format!(
                        r##"<rect x="{x:.2}" y="{y:.2}" width="0.96" height="0.96" rx="0.22" ry="0.22"/>"##,
                        x = px + 0.02,
                        y = py + 0.02
                    ));
                }
                QrModuleStyle::Dots => {
                    svg.push_str(&format!(
                        r##"<circle cx="{cx:.2}" cy="{cy:.2}" r="0.44"/>"##,
                        cx = px + 0.5,
                        cy = py + 0.5
                    ));
                }
                QrModuleStyle::Diamond => {
                    svg.push_str(&format!(
                        r##"<polygon points="{cx:.2},{t:.2} {r:.2},{cy:.2} {cx:.2},{b:.2} {l:.2},{cy:.2}"/>"##,
                        cx = px + 0.5,
                        cy = py + 0.5,
                        t = py + 0.04,
                        r = px + 0.96,
                        b = py + 0.96,
                        l = px + 0.04
                    ));
                }
            }
        }
    }
    svg.push_str("</g>");

    // Draw 3 corner finder eyes
    let eye_origins = [
        (margin, margin),
        (margin + n - 7, margin),
        (margin, margin + n - 7),
    ];
    svg.push_str(&format!(r##"<g fill="{ef}">"##, ef = eye_fill));
    for (ex, ey) in eye_origins {
        let x = ex as f32;
        let y = ey as f32;
        match opts.eye_style {
            QrEyeStyle::Square => {
                svg.push_str(&format!(
                    r##"<path fill-rule="evenodd" d="M{x:.2} {y:.2}h7v7h-7zM{ix:.2} {iy:.2}h5v5h-5z"/><rect x="{dx:.2}" y="{dy:.2}" width="3" height="3"/>"##,
                    x = x,
                    y = y,
                    ix = x + 1.0,
                    iy = y + 1.0,
                    dx = x + 2.0,
                    dy = y + 2.0
                ));
            }
            QrEyeStyle::Rounded => {
                svg.push_str(&format!(
                    r##"<rect x="{x:.2}" y="{y:.2}" width="6" height="6" rx="0.55" ry="0.55" fill="none" stroke="{ef}" stroke-width="1"/><rect x="{dx:.2}" y="{dy:.2}" width="3" height="3" rx="0.65" ry="0.65"/>"##,
                    x = x + 0.5,
                    y = y + 0.5,
                    ef = eye_fill,
                    dx = x + 2.0,
                    dy = y + 2.0
                ));
            }
            QrEyeStyle::Circle => {
                svg.push_str(&format!(
                    r##"<circle cx="{cx:.2}" cy="{cy:.2}" r="3.0" fill="none" stroke="{ef}" stroke-width="1"/><circle cx="{cx:.2}" cy="{cy:.2}" r="1.5"/>"##,
                    cx = x + 3.5,
                    cy = y + 3.5,
                    ef = eye_fill
                ));
            }
        }
    }
    svg.push_str("</g>");

    // Center logo badge + embedded logo image
    if let (Some(logo_path), Some((_, _, logo_mods))) = (opts.logo_path.as_deref(), logo_box) {
        if logo_path.is_file() {
            let data_uri = load_qr_logo_data_uri(logo_path)?;
            let badge_pad = 0.55f32;
            let badge_size = logo_mods + badge_pad * 2.0;
            let bx = (total_w - badge_size) * 0.5;
            let by = (total_w - badge_size) * 0.5;
            let lx = (total_w - logo_mods) * 0.5;
            let ly = (total_w - logo_mods) * 0.5;
            let badge_bg = if opts.transparent_bg {
                "#ffffff"
            } else {
                light.as_str()
            };
            svg.push_str(&format!(
                r##"<rect x="{bx:.2}" y="{by:.2}" width="{bs:.2}" height="{bs:.2}" rx="{r:.2}" ry="{r:.2}" fill="{bg}"/><image x="{lx:.2}" y="{ly:.2}" width="{ls:.2}" height="{ls:.2}" href="{uri}" preserveAspectRatio="xMidYMid meet"/>"##,
                bx = bx,
                by = by,
                bs = badge_size,
                r = (badge_size * 0.22).min(2.0),
                bg = badge_bg,
                lx = lx,
                ly = ly,
                ls = logo_mods,
                uri = data_uri
            ));
        }
    }

    // Optional bottom Scan-Me CTA frame banner
    if let Some(label) = frame_label {
        let escaped = label
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        let pad_x = (margin as f32).max(1.5);
        let pill_w = (total_w - pad_x * 2.0).max(8.0);
        let pill_h = (banner_h * 0.72).max(3.0);
        let pill_y = total_w + (banner_h - pill_h) * 0.35;
        let font_sz = (pill_h * 0.52).clamp(1.6, 3.8);
        let text_fill = if opts.transparent_bg {
            "#ffffff"
        } else {
            light.as_str()
        };
        svg.push_str(&format!(
            r##"<rect x="{px:.2}" y="{py:.2}" width="{pw:.2}" height="{ph:.2}" rx="{r:.2}" ry="{r:.2}" fill="{f}"/><text x="{cx:.2}" y="{cy:.2}" text-anchor="middle" font-family="sans-serif" font-weight="800" font-size="{fs:.2}" letter-spacing="0.12" fill="{tf}">{txt}</text>"##,
            px = pad_x,
            py = pill_y,
            pw = pill_w,
            ph = pill_h,
            r = pill_h * 0.35,
            f = module_fill,
            cx = total_w * 0.5,
            cy = pill_y + pill_h * 0.68,
            fs = font_sz,
            tf = text_fill,
            txt = escaped
        ));
    }

    svg.push_str("</svg>");
    Ok(svg)
}

/// Saves a styled QR code to `.svg`, `.png`, `.webp`, `.jpg`, or `.pdf`.
pub fn save_styled_qr(
    content: &str,
    opts: &crate::settings::QrOptions,
    size_px: u32,
    output: &Path,
) -> Result<u64> {
    let svg = generate_styled_qr_svg(content, opts)?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let ext = output
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    if ext == "svg" {
        std::fs::write(output, svg.as_bytes())?;
        return Ok(svg.len() as u64);
    }

    let parse_opt = resvg::usvg::Options {
        fontdb: cached_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &parse_opt)
        .map_err(|e| WandelError::ImageEncode(format!("Styled QR SVG raster error: {}", e)))?;
    let dim_w = size_px.clamp(128, 4096);
    let aspect = tree.size().height() / tree.size().width().max(1.0);
    let dim_h = ((dim_w as f32) * aspect).round().max(128.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(dim_w, dim_h)
        .ok_or_else(|| WandelError::ImageEncode("Failed to allocate styled QR pixmap".into()))?;
    let sx = dim_w as f32 / tree.size().width().max(1.0);
    let sy = dim_h as f32 / tree.size().height().max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );

    // Un-premultiply RGBA cleanly
    let mut rgba = vec![0u8; (dim_w as usize) * (dim_h as usize) * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.data().as_chunks::<4>().0.iter())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        let af = f32::from(a) / 255.0;
        dst[0] = (f32::from(src[0]) / af).round().clamp(0.0, 255.0) as u8;
        dst[1] = (f32::from(src[1]) / af).round().clamp(0.0, 255.0) as u8;
        dst[2] = (f32::from(src[2]) / af).round().clamp(0.0, 255.0) as u8;
        dst[3] = a;
    }

    let img = image::RgbaImage::from_raw(dim_w, dim_h, rgba)
        .ok_or_else(|| WandelError::ImageEncode("Invalid styled QR RGBA buffer".into()))?;
    let dyn_img = DynamicImage::ImageRgba8(img);

    match ext.as_str() {
        "webp" => {
            let rgba_buf = dyn_img.to_rgba8();
            let encoder = webp::Encoder::from_rgba(rgba_buf.as_raw(), dim_w, dim_h);
            let mem = encoder.encode_lossless();
            std::fs::write(output, &*mem)?;
        }
        "jpg" | "jpeg" => {
            let rgb = flatten_alpha_to_rgb(&dyn_img, Some("#ffffff"));
            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 95);
            enc.set_progressive(false);
            enc.encode(
                rgb.as_raw(),
                dim_w as u16,
                dim_h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("QR JPEG encode error: {}", e)))?;
            std::fs::write(output, jpeg_bytes)?;
        }
        "pdf" => {
            let tmp_png = std::env::temp_dir().join(format!(
                "wandel_qr_pdf_{}_{}.png",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            dyn_img
                .save_with_format(&tmp_png, image::ImageFormat::Png)
                .map_err(|e| WandelError::ImageEncode(format!("QR PDF temp PNG error: {}", e)))?;
            let res = crate::pdf_engine::merge_images_to_pdf(
                std::slice::from_ref(&tmp_png),
                output,
                &crate::settings::ImageSettings::default(),
                crate::settings::PdfPageFit::FitToImage,
                None,
            );
            let _ = std::fs::remove_file(&tmp_png);
            res?;
        }
        _ => {
            dyn_img
                .save_with_format(output, image::ImageFormat::Png)
                .map_err(|e| WandelError::ImageEncode(format!("QR PNG save error: {}", e)))?;
        }
    }

    Ok(std::fs::metadata(output)?.len())
}

pub(crate) fn classify_qr_payload(content: &str) -> String {
    let trimmed = content.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        "url".into()
    } else if lower.starts_with("wifi:") {
        "wifi".into()
    } else if lower.starts_with("begin:vcard") {
        "vcard".into()
    } else if lower.starts_with("mailto:") {
        "email".into()
    } else if lower.starts_with("tel:") {
        "phone".into()
    } else if lower.starts_with("smsto:") || lower.starts_with("sms:") {
        "sms".into()
    } else if lower.starts_with("begin:vevent") {
        "calendar".into()
    } else {
        "text".into()
    }
}

/// Decodes all QR codes found inside an image file (PNG/JPG/WebP/BMP/TIFF) offline in pure Rust.
pub fn decode_qr_codes(input: &Path) -> Result<Vec<crate::settings::DecodedQr>> {
    let loaded = image::open(input).map_err(|e| {
        WandelError::ImageDecode(format!("Failed to open image for QR scan: {}", e))
    })?;
    // Flatten transparent backgrounds onto white before luma conversion so transparent QR PNGs scan reliably
    let rgb = flatten_alpha_to_rgb(&loaded, Some("#ffffff"));
    let luma = DynamicImage::ImageRgb8(rgb.clone()).to_luma8();

    let run_scan = |gray: image::GrayImage| -> Vec<crate::settings::DecodedQr> {
        let mut prepared = rqrr::PreparedImage::prepare(gray);
        let grids = prepared.detect_grids();
        let mut out = Vec::new();
        for grid in grids {
            if let Ok((_meta, content)) = grid.decode() {
                let kind = classify_qr_payload(&content);
                out.push(crate::settings::DecodedQr { content, kind });
            }
        }
        out
    };

    let results = run_scan(luma);
    if !results.is_empty() {
        return Ok(results);
    }

    // Fallback pass: high-contrast min-channel luma for colored/gradient QR codes
    let min_gray = image::GrayImage::from_fn(rgb.width(), rgb.height(), |x, y| {
        let p = rgb.get_pixel(x, y).0;
        let m = p[0].min(p[1]).min(p[2]);
        image::Luma([if m < 190 { 0 } else { 255 }])
    });
    Ok(run_scan(min_gray))
}

/// Generates a batch of styled QR codes in parallel from `(label, content)` pairs.
pub fn generate_qr_batch(
    entries: &[(String, String)],
    opts: &crate::settings::QrOptions,
    size_px: u32,
    format: &str,
    output_dir: &Path,
) -> Result<Vec<PathBuf>> {
    use rayon::prelude::*;

    if entries.is_empty() {
        return Err(WandelError::InvalidSettings(
            "QR batch entries cannot be empty".into(),
        ));
    }
    std::fs::create_dir_all(output_dir)?;
    let ext = match format.trim().to_ascii_lowercase().as_str() {
        "svg" => "svg",
        "webp" => "webp",
        "jpg" | "jpeg" => "jpg",
        "pdf" => "pdf",
        _ => "png",
    };

    entries
        .par_iter()
        .enumerate()
        .map(|(idx, (label, content))| {
            let safe_name: String = label
                .trim()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let stem = if safe_name.is_empty() {
                format!("qr_{:03}", idx + 1)
            } else {
                safe_name
            };
            let dest = output_dir.join(format!("{}.{}", stem, ext));
            save_styled_qr(content, opts, size_px, &dest)?;
            Ok(dest)
        })
        .collect()
}

/// Generates a print-ready multi-page A4 PDF sticker/label sheet of styled QR codes
/// arranged in a `cols x rows` grid with centered captions underneath each code.
/// Returns `(sheet_count, output_bytes)`.
pub fn generate_qr_sheet_pdf(
    entries: &[(String, String)],
    opts: &crate::settings::QrOptions,
    cols: usize,
    rows: usize,
    output: &Path,
) -> Result<(usize, u64)> {
    use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str};
    use rayon::prelude::*;

    if entries.is_empty() {
        return Err(WandelError::InvalidSettings(
            "QR sheet entries cannot be empty".into(),
        ));
    }
    let c = cols.clamp(1, 6);
    let r = rows.clamp(1, 8);
    let per_page = c * r;

    // Rasterize all QR codes to crisp RGB JPEGs in parallel
    type QrSheetTile = (String, Vec<u8>, u32, u32);
    let rendered: Result<Vec<QrSheetTile>> = entries
        .par_iter()
        .map(|(label, content)| {
            let svg = generate_styled_qr_svg(content, opts)?;
            let parse_opt = resvg::usvg::Options {
                fontdb: cached_fontdb(),
                ..Default::default()
            };
            let tree = resvg::usvg::Tree::from_str(&svg, &parse_opt)
                .map_err(|e| WandelError::ImageEncode(format!("QR sheet SVG error: {}", e)))?;
            let dim_w = 512u32;
            let aspect = tree.size().height() / tree.size().width().max(1.0);
            let dim_h = ((dim_w as f32) * aspect).round().max(128.0) as u32;
            let mut pixmap = resvg::tiny_skia::Pixmap::new(dim_w, dim_h)
                .ok_or_else(|| WandelError::ImageEncode("QR sheet pixmap error".into()))?;
            let sx = dim_w as f32 / tree.size().width().max(1.0);
            let sy = dim_h as f32 / tree.size().height().max(1.0);
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(sx, sy),
                &mut pixmap.as_mut(),
            );
            let mut rgba = vec![0u8; (dim_w as usize) * (dim_h as usize) * 4];
            for (dst, src) in rgba
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(pixmap.data().as_chunks::<4>().0.iter())
            {
                let a = src[3];
                if a == 0 {
                    continue;
                }
                let af = f32::from(a) / 255.0;
                dst[0] = (f32::from(src[0]) / af).round().clamp(0.0, 255.0) as u8;
                dst[1] = (f32::from(src[1]) / af).round().clamp(0.0, 255.0) as u8;
                dst[2] = (f32::from(src[2]) / af).round().clamp(0.0, 255.0) as u8;
                dst[3] = a;
            }
            let img = image::RgbaImage::from_raw(dim_w, dim_h, rgba)
                .ok_or_else(|| WandelError::ImageEncode("QR sheet RGBA mismatch".into()))?;
            let rgb = flatten_alpha_to_rgb(&DynamicImage::ImageRgba8(img), Some("#ffffff"));
            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 92);
            enc.set_progressive(false);
            enc.encode(
                rgb.as_raw(),
                dim_w as u16,
                dim_h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("QR sheet JPEG error: {}", e)))?;
            Ok((label.clone(), jpeg_bytes, dim_w, dim_h))
        })
        .collect();
    let rendered = rendered?;

    let chunks: Vec<&[QrSheetTile]> = rendered.chunks(per_page).collect();
    let sheet_count = chunks.len();

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let font_id = Ref::new(3);
    let mut next_id = 4i32;

    pdf.type1_font(font_id).base_font(Name(b"Helvetica"));

    let mut page_ids = Vec::with_capacity(sheet_count);
    let mut page_specs = Vec::with_capacity(sheet_count);
    for chunk in &chunks {
        let p_id = Ref::new(next_id);
        let content_id = Ref::new(next_id + 1);
        next_id += 2;
        let mut img_ids = Vec::with_capacity(chunk.len());
        for _ in *chunk {
            img_ids.push(Ref::new(next_id));
            next_id += 1;
        }
        page_ids.push(p_id);
        page_specs.push((p_id, content_id, img_ids));
    }

    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    let page_w = 595.0f32;
    let page_h = 842.0f32;
    let margin = 36.0f32;
    let gap = 14.0f32;
    let cell_w = (page_w - margin * 2.0 - gap * (c.saturating_sub(1) as f32)) / c as f32;
    let cell_h = (page_h - margin * 2.0 - gap * (r.saturating_sub(1) as f32)) / r as f32;
    let label_h = 16.0f32;

    for (chunk, (p_id, content_id, img_ids)) in chunks.iter().zip(page_specs) {
        let mut page = pdf.page(p_id);
        page.parent(page_tree_id);
        page.media_box(Rect::new(0.0, 0.0, page_w, page_h));
        page.contents(content_id);
        {
            let mut resources = page.resources();
            resources.fonts().pair(Name(b"F1"), font_id);
            let mut xobjs = resources.x_objects();
            for (i, &img_id) in img_ids.iter().enumerate() {
                let name = format!("Im{}", i);
                xobjs.pair(Name(name.as_bytes()), img_id);
            }
            xobjs.finish();
            resources.finish();
        }
        page.finish();

        let mut content = Content::new();
        for (i, ((label, jpeg_bytes, iw, ih), &img_id)) in
            chunk.iter().zip(img_ids.iter()).enumerate()
        {
            let mut xobj = pdf.image_xobject(img_id, jpeg_bytes);
            xobj.filter(Filter::DctDecode);
            xobj.width(*iw as i32);
            xobj.height(*ih as i32);
            xobj.color_space().device_rgb();
            xobj.bits_per_component(8);
            xobj.finish();

            let col = i % c;
            let row = i / c;
            let cx = margin + (col as f32) * (cell_w + gap);
            let cy_top = page_h - margin - (row as f32) * (cell_h + gap);
            let avail_w = cell_w - 8.0;
            let avail_h = (cell_h - label_h - 8.0).max(24.0);
            let aspect = *iw as f32 / (*ih).max(1) as f32;
            let (draw_w, draw_h) = if avail_w / avail_h > aspect {
                (avail_h * aspect, avail_h)
            } else {
                (avail_w, avail_w / aspect)
            };
            let dx = cx + (cell_w - draw_w) * 0.5;
            let dy = cy_top - draw_h - 4.0;

            let name = format!("Im{}", i);
            content.save_state();
            content.transform([draw_w, 0.0, 0.0, draw_h, dx, dy]);
            content.x_object(Name(name.as_bytes()));
            content.restore_state();

            let clean_label: String = label
                .trim()
                .chars()
                .take(28)
                .map(|ch| {
                    if ch.is_ascii() && !ch.is_control() {
                        ch
                    } else {
                        ' '
                    }
                })
                .collect();
            if !clean_label.is_empty() {
                let font_sz = 9.0f32;
                let est_w = clean_label.len() as f32 * font_sz * 0.52;
                let tx = cx + ((cell_w - est_w) * 0.5).max(2.0);
                let ty = (dy - 11.0).max(margin * 0.5);
                content.begin_text();
                content.set_fill_rgb(0.15, 0.16, 0.20);
                content.set_font(Name(b"F1"), font_sz);
                content.set_text_matrix([1.0, 0.0, 0.0, 1.0, tx, ty]);
                content.show(Str(clean_label.as_bytes()));
                content.end_text();
            }
        }
        pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok((sheet_count, final_bytes.len() as u64))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataUrlExport {
    pub data_url: String,
    pub mime: String,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
}

/// Converts an image according to `settings` and returns a ready-to-paste Base64 Data URL.
pub fn export_image_data_url(
    input: &Path,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<DataUrlExport> {
    let processed = process_image_pipeline(input, settings, ffmpeg_path)?;
    let (width, height) = processed.dimensions();

    let ext = settings.format.extension();
    let mime = match settings.format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpg => "image/jpeg",
        ImageFormat::Webp => "image/webp",
        ImageFormat::Avif => "image/avif",
        ImageFormat::Gif => "image/gif",
        ImageFormat::Bmp => "image/bmp",
        ImageFormat::Tiff => "image/tiff",
        ImageFormat::Ico => "image/x-icon",
        ImageFormat::Heic => "image/heic",
        ImageFormat::Jxl => "image/jxl",
        ImageFormat::Svg => "image/svg+xml",
    }
    .to_string();

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_path = std::env::temp_dir().join(format!(
        "wandel_dataurl_{}_{}.{}",
        std::process::id(),
        unique,
        ext
    ));

    let bytes = encode_image_with_target(&processed, settings, &temp_path, ffmpeg_path)?;
    let raw = std::fs::read(&temp_path)?;
    let _ = std::fs::remove_file(&temp_path);

    let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
    Ok(DataUrlExport {
        data_url: format!("data:{};base64,{}", mime, b64),
        mime,
        bytes,
        width,
        height,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponsiveSetResult {
    pub files: Vec<String>,
    pub html_snippet: String,
}

/// Generates a Responsive Web `srcset` bundle (320w, 640w, 1024w, 1920w, never upscaling)
/// in parallel across CPU cores and writes a ready-to-paste `snippet.html`.
pub fn generate_responsive_set(
    input: &Path,
    output_dir: &Path,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<ResponsiveSetResult> {
    use rayon::prelude::*;

    std::fs::create_dir_all(output_dir)?;
    let base = decode_image(input, &ResizeMode::Original, true, ffmpeg_path)?;
    let orig_w = base.width().max(1);
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let ext = if settings.format.can_encode() {
        settings.format.extension()
    } else {
        "webp"
    };
    let target_fmt = if settings.format.can_encode() {
        settings.format
    } else {
        ImageFormat::Webp
    };

    let mut widths: Vec<u32> = [320, 640, 1024, 1920]
        .into_iter()
        .filter(|&w| w < orig_w)
        .collect();
    widths.push(orig_w);

    let generated: Result<Vec<(u32, String, PathBuf)>> = widths
        .par_iter()
        .map(|&w| {
            let mut variant_settings = settings.clone();
            variant_settings.format = target_fmt;
            variant_settings.resize = ResizeMode::MaxDimensions {
                width: Some(w),
                height: None,
            };
            variant_settings.never_upscale = true;

            let fname = format!("{}-{}w.{}", stem, w, ext);
            let dest = output_dir.join(&fname);
            let processed =
                apply_post_decode_pipeline(base.clone(), &variant_settings, false, ffmpeg_path)?;
            let actual_w = processed.width();
            encode_image_with_target(&processed, &variant_settings, &dest, ffmpeg_path)?;
            Ok((actual_w, fname, dest))
        })
        .collect();

    let mut generated = generated?;
    generated.sort_by_key(|(w, _, _)| *w);

    let srcset_entries: Vec<String> = generated
        .iter()
        .map(|(w, fname, _)| format!("{} {}w", fname, w))
        .collect();
    let default_src = generated
        .last()
        .map(|(_, fname, _)| fname.as_str())
        .unwrap_or("");
    let html_snippet = format!(
        "<img\n  src=\"{}\"\n  srcset=\"{}\"\n  sizes=\"(max-width: 768px) 100vw, 1024px\"\n  alt=\"{}\"\n  loading=\"lazy\"\n/>",
        default_src,
        srcset_entries.join(", "),
        stem
    );

    let snippet_path = output_dir.join(format!("{}-srcset.html", stem));
    std::fs::write(&snippet_path, &html_snippet)?;

    let mut files: Vec<String> = generated
        .into_iter()
        .map(|(_, _, p)| p.to_string_lossy().into_owned())
        .collect();
    files.push(snippet_path.to_string_lossy().into_owned());

    Ok(ResponsiveSetResult {
        files,
        html_snippet,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonOptions {
    #[serde(default)]
    pub vertical: bool,
    #[serde(default = "default_compare_gap")]
    pub gap_px: u32,
    #[serde(default = "default_compare_bg")]
    pub background_hex: String,
    #[serde(default)]
    pub left_label: Option<String>,
    #[serde(default)]
    pub right_label: Option<String>,
}

fn default_compare_gap() -> u32 {
    8
}

fn default_compare_bg() -> String {
    "#18181b".into()
}

impl Default for ComparisonOptions {
    fn default() -> Self {
        Self {
            vertical: false,
            gap_px: default_compare_gap(),
            background_hex: default_compare_bg(),
            left_label: Some("Before".into()),
            right_label: Some("After".into()),
        }
    }
}

/// Generates a side-by-side or stacked Before/After comparison collage from two images.
pub fn create_comparison_image(
    first: &Path,
    second: &Path,
    output: &Path,
    opts: &ComparisonOptions,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<u64> {
    let img1 = decode_image(first, &ResizeMode::Original, true, ffmpeg_path)?;
    let img2_raw = decode_image(second, &ResizeMode::Original, true, ffmpeg_path)?;

    let (w1, h1) = img1.dimensions();
    let (w2_raw, h2_raw) = img2_raw.dimensions();
    let gap = opts.gap_px.min(64);

    let img2 = if opts.vertical {
        if w2_raw != w1 && w2_raw > 0 {
            let scaled_h = ((f64::from(h2_raw) * f64::from(w1)) / f64::from(w2_raw))
                .round()
                .max(1.0) as u32;
            resize_image(
                img2_raw,
                &ResizeMode::Exact {
                    width: w1,
                    height: scaled_h,
                    keep_aspect_ratio: false,
                },
                false,
            )?
        } else {
            img2_raw
        }
    } else if h2_raw != h1 && h2_raw > 0 {
        let scaled_w = ((f64::from(w2_raw) * f64::from(h1)) / f64::from(h2_raw))
            .round()
            .max(1.0) as u32;
        resize_image(
            img2_raw,
            &ResizeMode::Exact {
                width: scaled_w,
                height: h1,
                keep_aspect_ratio: false,
            },
            false,
        )?
    } else {
        img2_raw
    };

    let (w2, h2) = img2.dimensions();
    let (canvas_w, canvas_h, x2, y2) = if opts.vertical {
        (w1.max(w2), h1 + gap + h2, 0u32, h1 + gap)
    } else {
        (w1 + gap + w2, h1.max(h2), w1 + gap, 0u32)
    };

    let [bg_r, bg_g, bg_b] = parse_hex_rgb(&opts.background_hex);
    let mut canvas =
        image::RgbaImage::from_pixel(canvas_w, canvas_h, image::Rgba([bg_r, bg_g, bg_b, 255]));
    image::imageops::overlay(&mut canvas, &img1.to_rgba8(), 0, 0);
    image::imageops::overlay(&mut canvas, &img2.to_rgba8(), i64::from(x2), i64::from(y2));

    let draw_badge = |canvas: &mut image::RgbaImage, text: &str, bx: u32, by: u32| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let escaped = trimmed
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        let font_px = ((canvas_w.min(canvas_h) as f32) * 0.045).clamp(14.0, 32.0);
        let pad_x = font_px * 0.65;
        let pad_y = font_px * 0.35;
        let pill_w = ((trimmed.chars().count() as f32) * font_px * 0.62 + pad_x * 2.0)
            .ceil()
            .min((canvas_w / 2).max(60) as f32) as u32;
        let pill_h = (font_px + pad_y * 2.0).ceil() as u32;
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
                <rect x="0" y="0" width="{w}" height="{h}" rx="{rx:.1}" fill="#09090b" fill-opacity="0.78"/>
                <text x="{tx:.1}" y="{ty:.1}" text-anchor="middle" font-family="sans-serif" font-weight="700" font-size="{fs:.1}" fill="#ffffff">{text}</text>
            </svg>"##,
            w = pill_w,
            h = pill_h,
            rx = (pill_h as f32) * 0.35,
            tx = pill_w as f32 / 2.0,
            ty = pad_y + font_px * 0.82,
            fs = font_px,
            text = escaped,
        );
        let opt = resvg::usvg::Options {
            fontdb: cached_fontdb(),
            ..Default::default()
        };
        if let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &opt) {
            if let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(pill_w, pill_h) {
                resvg::render(
                    &tree,
                    resvg::tiny_skia::Transform::identity(),
                    &mut pixmap.as_mut(),
                );
                let raw = pixmap.take();
                if let Some(badge) = image::RgbaImage::from_raw(pill_w, pill_h, raw) {
                    image::imageops::overlay(canvas, &badge, i64::from(bx), i64::from(by));
                }
            }
        }
    };

    let inset = (canvas_w.min(canvas_h) / 36).clamp(8, 24);
    if let Some(ref lbl) = opts.left_label {
        draw_badge(&mut canvas, lbl, inset, inset);
    }
    if let Some(ref lbl) = opts.right_label {
        draw_badge(&mut canvas, lbl, x2 + inset, y2 + inset);
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_img = DynamicImage::ImageRgba8(canvas);
    encode_image_with_target(&final_img, settings, output, ffmpeg_path)
}

/// Slices an image into an equal `cols x rows` grid of tiles (e.g. 3x1 carousel or 3x3 grid)
/// in parallel across CPU cores.
pub fn split_image_grid(
    input: &Path,
    output_dir: &Path,
    cols: u32,
    rows: u32,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<Vec<String>> {
    use rayon::prelude::*;

    let c = cols.clamp(1, 12);
    let r = rows.clamp(1, 12);
    if c == 1 && r == 1 {
        return Err(WandelError::InvalidSettings(
            "Grid slice requires at least 2 tiles (cols > 1 or rows > 1)".into(),
        ));
    }

    let processed = process_image_pipeline(input, settings, ffmpeg_path)?;
    let (w, h) = processed.dimensions();
    let tile_w = (w / c).max(1);
    let tile_h = (h / r).max(1);

    std::fs::create_dir_all(output_dir)?;
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("tile");
    let target_fmt = if settings.format.can_encode() {
        settings.format
    } else {
        ImageFormat::Png
    };
    let ext = target_fmt.extension();
    let mut tile_settings = settings.clone();
    tile_settings.format = target_fmt;

    let coords: Vec<(u32, u32)> = (0..r)
        .flat_map(|row| (0..c).map(move |col| (row, col)))
        .collect();

    let results: Result<Vec<String>> = coords
        .par_iter()
        .map(|&(row, col)| {
            let x = col * tile_w;
            let y = row * tile_h;
            let cw = if col == c - 1 { w - x } else { tile_w };
            let ch = if row == r - 1 { h - y } else { tile_h };
            let tile = processed.crop_imm(x, y, cw.max(1), ch.max(1));
            let dest = output_dir.join(format!("{}_r{}_c{}.{}", stem, row + 1, col + 1, ext));
            encode_image_with_target(&tile, &tile_settings, &dest, ffmpeg_path)?;
            Ok(dest.to_string_lossy().into_owned())
        })
        .collect();

    let mut files = results?;
    files.sort();
    Ok(files)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpriteSheetResult {
    pub image_path: String,
    pub css_path: String,
    pub css_snippet: String,
    pub width: u32,
    pub height: u32,
    pub count: usize,
}

/// Packs 2+ images into a compact shelf-packed transparent sprite sheet and writes a matching `.css` map.
pub fn create_sprite_sheet(
    inputs: &[PathBuf],
    output: &Path,
    padding_px: u32,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<SpriteSheetResult> {
    use rayon::prelude::*;

    if inputs.len() < 2 {
        return Err(WandelError::InvalidSettings(
            "At least 2 images are required to create a sprite sheet".into(),
        ));
    }

    let pad = padding_px.min(32);

    let decoded: Result<Vec<(String, image::RgbaImage)>> = inputs
        .par_iter()
        .map(|p| {
            let img = decode_image(p, &ResizeMode::Original, true, ffmpeg_path)?.to_rgba8();
            let raw_name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("sprite");
            let clean: String = raw_name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            Ok((clean.trim_matches('-').to_string(), img))
        })
        .collect();
    let mut items = decoded?;
    // Sort tallest first for compact shelf packing
    items.sort_by_key(|b| std::cmp::Reverse(b.1.height()));

    let total_area: u64 = items
        .iter()
        .map(|(_, im)| u64::from(im.width() + pad) * u64::from(im.height() + pad))
        .sum();
    let max_item_w = items.iter().map(|(_, im)| im.width()).max().unwrap_or(1);
    let target_row_w = ((total_area as f64 * 1.15).sqrt().ceil() as u32).max(max_item_w);

    let mut placements: Vec<(String, u32, u32, u32, u32, usize)> = Vec::with_capacity(items.len());
    let mut cur_x = 0u32;
    let mut cur_y = 0u32;
    let mut shelf_h = 0u32;
    let mut canvas_w = 0u32;

    for (idx, (name, im)) in items.iter().enumerate() {
        let (w, h) = im.dimensions();
        if cur_x > 0 && cur_x + w > target_row_w {
            cur_x = 0;
            cur_y += shelf_h + pad;
            shelf_h = 0;
        }
        placements.push((name.clone(), cur_x, cur_y, w, h, idx));
        cur_x += w + pad;
        shelf_h = shelf_h.max(h);
        canvas_w = canvas_w.max(cur_x.saturating_sub(pad));
    }
    let canvas_h = (cur_y + shelf_h).max(1);
    canvas_w = canvas_w.max(1);

    let mut canvas = image::RgbaImage::from_pixel(canvas_w, canvas_h, image::Rgba([0, 0, 0, 0]));
    let file_name = output
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("sprites.png");

    let mut css = format!(
        ".sprite {{\n  background-image: url('{}');\n  background-repeat: no-repeat;\n  display: inline-block;\n}}\n",
        file_name
    );

    for (i, (name, x, y, w, h, idx)) in placements.iter().enumerate() {
        image::imageops::overlay(&mut canvas, &items[*idx].1, i64::from(*x), i64::from(*y));
        let cls = if name.is_empty() {
            format!("item-{}", i + 1)
        } else {
            name.clone()
        };
        css.push_str(&format!(
            ".sprite-{} {{ width: {}px; height: {}px; background-position: -{}px -{}px; }}\n",
            cls, w, h, x, y
        ));
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out_settings = settings.clone();
    if !out_settings.format.can_encode() {
        out_settings.format = ImageFormat::Png;
    }
    let sheet_img = DynamicImage::ImageRgba8(canvas);
    encode_image_with_target(&sheet_img, &out_settings, output, ffmpeg_path)?;

    let css_path = output.with_extension("css");
    std::fs::write(&css_path, &css)?;

    Ok(SpriteSheetResult {
        image_path: output.to_string_lossy().into_owned(),
        css_path: css_path.to_string_lossy().into_owned(),
        css_snippet: css,
        width: canvas_w,
        height: canvas_h,
        count: items.len(),
    })
}

/// Generates a 5-platform Social Media Kit (OG Card, YouTube Thumb, IG Square, IG Story, X Header)
/// in parallel using smart center-fill aspect cropping and SIMD `fast_image_resize`.
pub fn generate_social_kit(
    input: &Path,
    output_dir: &Path,
    format: ImageFormat,
    ffmpeg_path: Option<&Path>,
) -> Result<Vec<String>> {
    use rayon::prelude::*;

    let out_fmt = if format.can_encode() {
        format
    } else {
        ImageFormat::Jpg
    };
    let ext = out_fmt.extension();
    let img = decode_image(input, &ResizeMode::Original, false, ffmpeg_path)?;
    std::fs::create_dir_all(output_dir)?;

    let specs: &[(&str, u32, u32)] = &[
        ("og_card_1200x630", 1200, 630),
        ("youtube_thumb_1280x720", 1280, 720),
        ("instagram_square_1080x1080", 1080, 1080),
        ("instagram_story_1080x1920", 1080, 1920),
        ("x_header_1500x500", 1500, 500),
    ];

    let (src_w, src_h) = (img.width().max(1), img.height().max(1));

    specs
        .par_iter()
        .map(|&(name, tw, th)| {
            // Smart center-fill aspect crop so output fills target dimensions with zero distortion
            let target_ratio = tw as f64 / th as f64;
            let src_ratio = src_w as f64 / src_h as f64;
            let (cw, ch) = if src_ratio > target_ratio {
                let ch = src_h;
                let cw = ((ch as f64 * target_ratio).round() as u32).clamp(1, src_w);
                (cw, ch)
            } else {
                let cw = src_w;
                let ch = ((cw as f64 / target_ratio).round() as u32).clamp(1, src_h);
                (cw, ch)
            };
            let cx = (src_w - cw) / 2;
            let cy = (src_h - ch) / 2;
            let cropped = img.crop_imm(cx, cy, cw, ch);
            let resized = resize_image(
                cropped,
                &ResizeMode::Exact {
                    width: tw,
                    height: th,
                    keep_aspect_ratio: false,
                },
                false,
            )?;
            let dest = output_dir.join(format!("{}.{}", name, ext));
            let enc_settings = ImageSettings {
                format: out_fmt,
                quality: 88,
                ..Default::default()
            };
            encode_image_with_target(&resized, &enc_settings, &dest, ffmpeg_path)?;
            Ok(dest.to_string_lossy().into_owned())
        })
        .collect()
}

/// Creates a looping animated GIF from a sequence of images completely in pure Rust
/// (parallel decode + SIMD resize to uniform canvas, encoded via `image::codecs::gif::GifEncoder`).
pub fn create_animated_gif(
    inputs: &[PathBuf],
    output: &Path,
    delay_ms: u32,
    max_width: Option<u32>,
    ffmpeg_path: Option<&Path>,
) -> Result<u64> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame};
    use rayon::prelude::*;

    if inputs.len() < 2 {
        return Err(WandelError::InvalidSettings(
            "At least 2 images are required to create an animated GIF".into(),
        ));
    }

    let first = decode_image(&inputs[0], &ResizeMode::Original, false, ffmpeg_path)?;
    let (mut tw, mut th) = (first.width().max(1), first.height().max(1));
    if let Some(mw) = max_width {
        if mw > 0 && tw > mw {
            let ratio = f64::from(mw) / f64::from(tw);
            tw = mw;
            th = ((f64::from(th) * ratio).round() as u32).max(1);
        }
    }

    let resize_mode = ResizeMode::Exact {
        width: tw,
        height: th,
        keep_aspect_ratio: false,
    };

    let rgba_frames: Result<Vec<image::RgbaImage>> = inputs
        .par_iter()
        .map(|p| {
            let img = decode_image(p, &ResizeMode::Original, false, ffmpeg_path)?;
            let normalized = if img.width() == tw && img.height() == th {
                img
            } else {
                resize_image(img, &resize_mode, false)?
            };
            Ok(normalized.into_rgba8())
        })
        .collect();
    let rgba_frames = rgba_frames?;

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(output)?;
    let mut encoder = GifEncoder::new_with_speed(file, 10);
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|e| WandelError::ImageEncode(format!("GIF repeat error: {}", e)))?;

    let delay = Delay::from_numer_denom_ms(delay_ms.clamp(20, 10_000), 1);
    for rgba in rgba_frames {
        let frame = Frame::from_parts(rgba, 0, 0, delay);
        encoder
            .encode_frame(frame)
            .map_err(|e| WandelError::ImageEncode(format!("GIF encode error: {}", e)))?;
    }
    drop(encoder);

    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Extracts every frame of an animated GIF into numbered images in parallel via `rayon` (pure Rust).
pub fn extract_gif_frames(
    input: &Path,
    output_dir: &Path,
    format: ImageFormat,
) -> Result<Vec<String>> {
    use image::codecs::gif::GifDecoder;
    use image::AnimationDecoder;
    use rayon::prelude::*;

    let out_fmt = if format.can_encode() {
        format
    } else {
        ImageFormat::Png
    };
    let ext = out_fmt.extension();
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("gif");

    let file = std::fs::File::open(input)?;
    let decoder = GifDecoder::new(std::io::BufReader::new(file))
        .map_err(|e| WandelError::ImageDecode(format!("GIF decode error: {}", e)))?;
    let frames = decoder
        .into_frames()
        .collect_frames()
        .map_err(|e| WandelError::ImageDecode(format!("GIF frame error: {}", e)))?;

    if frames.is_empty() {
        return Err(WandelError::ImageDecode("GIF contains no frames".into()));
    }

    std::fs::create_dir_all(output_dir)?;

    frames
        .into_par_iter()
        .enumerate()
        .map(|(idx, frame)| {
            let img = DynamicImage::ImageRgba8(frame.into_buffer());
            let dest = output_dir.join(format!("{}_frame_{:04}.{}", stem, idx + 1, ext));
            let enc_settings = ImageSettings {
                format: out_fmt,
                quality: 90,
                ..Default::default()
            };
            encode_image_with_target(&img, &enc_settings, &dest, None)?;
            Ok(dest.to_string_lossy().into_owned())
        })
        .collect()
}

/// Stitches 2+ images seamlessly vertically or horizontally at full resolution with optional gap & backdrop.
pub fn stitch_images(
    inputs: &[PathBuf],
    output: &Path,
    vertical: bool,
    gap_px: u32,
    bg_hex: &str,
    settings: &ImageSettings,
    ffmpeg_path: Option<&Path>,
) -> Result<u64> {
    use rayon::prelude::*;

    if inputs.len() < 2 {
        return Err(WandelError::InvalidSettings(
            "At least 2 images are required to stitch".into(),
        ));
    }

    let decoded: Result<Vec<DynamicImage>> = inputs
        .par_iter()
        .map(|p| decode_image(p, &ResizeMode::Original, false, ffmpeg_path))
        .collect();
    let imgs = decoded?;

    let bg = parse_hex_rgb(bg_hex);
    let bg_px = image::Rgba([bg[0], bg[1], bg[2], 255]);
    let gap = gap_px.min(200);

    let canvas = if vertical {
        let target_w = imgs.iter().map(|i| i.width()).max().unwrap_or(1).max(1);
        let scaled: Result<Vec<image::RgbaImage>> = imgs
            .into_par_iter()
            .map(|img| {
                if img.width() == target_w {
                    Ok(img.into_rgba8())
                } else {
                    let ratio = f64::from(target_w) / f64::from(img.width().max(1));
                    let nh = ((f64::from(img.height()) * ratio).round() as u32).max(1);
                    Ok(resize_image(
                        img,
                        &ResizeMode::Exact {
                            width: target_w,
                            height: nh,
                            keep_aspect_ratio: false,
                        },
                        false,
                    )?
                    .into_rgba8())
                }
            })
            .collect();
        let scaled = scaled?;
        let total_h: u32 = scaled.iter().map(|i| i.height()).sum::<u32>()
            + gap * (scaled.len().saturating_sub(1) as u32);
        let mut c = image::RgbaImage::from_pixel(target_w, total_h.max(1), bg_px);
        let mut y = 0i64;
        for part in scaled {
            image::imageops::overlay(&mut c, &part, 0, y);
            y += i64::from(part.height() + gap);
        }
        c
    } else {
        let target_h = imgs.iter().map(|i| i.height()).max().unwrap_or(1).max(1);
        let scaled: Result<Vec<image::RgbaImage>> = imgs
            .into_par_iter()
            .map(|img| {
                if img.height() == target_h {
                    Ok(img.into_rgba8())
                } else {
                    let ratio = f64::from(target_h) / f64::from(img.height().max(1));
                    let nw = ((f64::from(img.width()) * ratio).round() as u32).max(1);
                    Ok(resize_image(
                        img,
                        &ResizeMode::Exact {
                            width: nw,
                            height: target_h,
                            keep_aspect_ratio: false,
                        },
                        false,
                    )?
                    .into_rgba8())
                }
            })
            .collect();
        let scaled = scaled?;
        let total_w: u32 = scaled.iter().map(|i| i.width()).sum::<u32>()
            + gap * (scaled.len().saturating_sub(1) as u32);
        let mut c = image::RgbaImage::from_pixel(total_w.max(1), target_h, bg_px);
        let mut x = 0i64;
        for part in scaled {
            image::imageops::overlay(&mut c, &part, x, 0);
            x += i64::from(part.width() + gap);
        }
        c
    };

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut enc = settings.clone();
    if !enc.format.can_encode() {
        enc.format = ImageFormat::Png;
    }
    encode_image_with_target(&DynamicImage::ImageRgba8(canvas), &enc, output, ffmpeg_path)
}

/// Generates an ultra-tiny (< 1 KB) blurred inline Base64 WebP Low-Quality Image Placeholder (LQIP)
/// for instant zero-CLS web image loading.
pub fn generate_lqip(
    input: &Path,
    max_width: u32,
    ffmpeg_path: Option<&Path>,
) -> Result<DataUrlExport> {
    let w = max_width.clamp(8, 64);
    let settings = ImageSettings {
        format: ImageFormat::Webp,
        quality: 45,
        resize: ResizeMode::MaxDimensions {
            width: Some(w),
            height: Some(w),
        },
        blur_sigma: 1.2,
        never_upscale: true,
        ..Default::default()
    };
    export_image_data_url(input, &settings, ffmpeg_path)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PixelDiffResult {
    pub output_path: String,
    pub width: u32,
    pub height: u32,
    pub total_pixels: u64,
    pub changed_pixels: u64,
    pub diff_percent: f64,
}

/// Compares two images pixel-by-pixel in parallel via `rayon`, highlights changed pixels in
/// vivid magenta over a dimmed grayscale base, and writes a PNG diff report image.
pub fn create_pixel_diff(
    first: &Path,
    second: &Path,
    output: &Path,
    threshold: u8,
    ffmpeg_path: Option<&Path>,
) -> Result<PixelDiffResult> {
    use rayon::prelude::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    let img_a = decode_image(first, &ResizeMode::Original, false, ffmpeg_path)?;
    let img_b_raw = decode_image(second, &ResizeMode::Original, false, ffmpeg_path)?;

    let (w, h) = (img_a.width().max(1), img_a.height().max(1));
    let img_b = if img_b_raw.width() == w && img_b_raw.height() == h {
        img_b_raw
    } else {
        resize_image(
            img_b_raw,
            &ResizeMode::Exact {
                width: w,
                height: h,
                keep_aspect_ratio: false,
            },
            false,
        )?
    };

    let rgba_a = img_a.into_rgba8();
    let rgba_b = img_b.into_rgba8();
    let raw_a = rgba_a.as_raw();
    let raw_b = rgba_b.as_raw();
    let mut out_raw = vec![0u8; raw_a.len()];
    let changed = AtomicU64::new(0);
    let thresh = i32::from(threshold);

    out_raw
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(idx, dst)| {
            let off = idx * 4;
            let dr = (i32::from(raw_a[off]) - i32::from(raw_b[off])).abs();
            let dg = (i32::from(raw_a[off + 1]) - i32::from(raw_b[off + 1])).abs();
            let db = (i32::from(raw_a[off + 2]) - i32::from(raw_b[off + 2])).abs();
            let da = (i32::from(raw_a[off + 3]) - i32::from(raw_b[off + 3])).abs();
            if dr > thresh || dg > thresh || db > thresh || da > thresh {
                changed.fetch_add(1, Ordering::Relaxed);
                dst[0] = 244;
                dst[1] = 63;
                dst[2] = 148;
                dst[3] = 255;
            } else {
                let lum = ((u32::from(raw_a[off]) * 30
                    + u32::from(raw_a[off + 1]) * 59
                    + u32::from(raw_a[off + 2]) * 11)
                    / 100) as u8;
                let dimmed = (u16::from(lum) * 45 / 100) as u8;
                dst[0] = dimmed;
                dst[1] = dimmed;
                dst[2] = dimmed;
                dst[3] = 255;
            }
        });

    let diff_img = image::RgbaImage::from_raw(w, h, out_raw)
        .ok_or_else(|| WandelError::ImageEncode("Failed to construct diff RGBA image".into()))?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let enc_settings = ImageSettings {
        format: ImageFormat::Png,
        ..Default::default()
    };
    encode_image_with_target(
        &DynamicImage::ImageRgba8(diff_img),
        &enc_settings,
        output,
        ffmpeg_path,
    )?;

    let total_pixels = u64::from(w) * u64::from(h);
    let changed_pixels = changed.load(Ordering::Relaxed);
    let diff_percent = if total_pixels > 0 {
        (changed_pixels as f64 / total_pixels as f64) * 100.0
    } else {
        0.0
    };

    Ok(PixelDiffResult {
        output_path: output.to_string_lossy().into_owned(),
        width: w,
        height: h,
        total_pixels,
        changed_pixels,
        diff_percent,
    })
}

/// Cinema 1/4 Black Pro-Mist highlight diffusion + gentle shadow lift (pure-Rust parallel).
fn apply_pro_mist_diffusion(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;

    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 4 || h < 4 {
        return DynamicImage::ImageRgba8(rgba);
    }

    // Downscale 4x for fast wide-radius cinema halation/diffusion
    let dw = (w / 4).max(2);
    let dh = (h / 4).max(2);
    let mut hi_raw = vec![0u8; (w * h * 4) as usize];
    let src_raw = rgba.as_raw();
    hi_raw
        .par_chunks_exact_mut(4)
        .zip(src_raw.par_chunks_exact(4))
        .for_each(|(dst, src)| {
            let luma =
                (0.299 * src[0] as f32 + 0.587 * src[1] as f32 + 0.114 * src[2] as f32) / 255.0;
            // Soft-knee highlight isolation above 0.55
            let k = ((luma - 0.55) / 0.45).clamp(0.0, 1.0);
            let w_hi = k * k;
            dst[0] = (src[0] as f32 * w_hi).round() as u8;
            dst[1] = (src[1] as f32 * w_hi).round() as u8;
            dst[2] = (src[2] as f32 * w_hi).round() as u8;
            dst[3] = 255;
        });

    let hi_img = image::RgbaImage::from_raw(w, h, hi_raw).unwrap_or_else(|| rgba.clone());
    let small = image::imageops::resize(&hi_img, dw, dh, image::imageops::FilterType::Triangle);
    let blurred_small = image::imageops::blur(&small, 2.8 + strength * 3.2);
    let glow = image::imageops::resize(&blurred_small, w, h, image::imageops::FilterType::Triangle);

    let mut out_raw = vec![0u8; (w * h * 4) as usize];
    let glow_raw = glow.as_raw();
    let mix = strength * 0.72;
    let shadow_lift = strength * 10.0;

    out_raw
        .par_chunks_exact_mut(4)
        .zip(
            src_raw
                .par_chunks_exact(4)
                .zip(glow_raw.par_chunks_exact(4)),
        )
        .for_each(|(dst, (s, g))| {
            for c in 0..3 {
                let base = (s[c] as f32 + shadow_lift * (1.0 - s[c] as f32 / 255.0)).min(255.0);
                let gl = g[c] as f32;
                // Screen blend highlight glow onto base
                let screened: f32 = 255.0 - ((255.0 - base) * (255.0 - gl * mix)) / 255.0;
                dst[c] = screened.clamp(0.0, 255.0).round() as u8;
            }
            dst[3] = s[3];
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(rgba))
}

/// Adaptive local contrast / micro-detail enhancement with halo suppression (pure-Rust parallel).
fn apply_detail_enhance(img: DynamicImage, strength: f32) -> DynamicImage {
    use rayon::prelude::*;

    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 4 || h < 4 {
        return DynamicImage::ImageRgba8(rgba);
    }

    let dw = (w / 2).max(2);
    let dh = (h / 2).max(2);
    let small = image::imageops::resize(&rgba, dw, dh, image::imageops::FilterType::Triangle);
    let blurred = image::imageops::blur(&small, 1.8);
    let low_freq = image::imageops::resize(&blurred, w, h, image::imageops::FilterType::Triangle);

    let src_raw = rgba.as_raw();
    let lf_raw = low_freq.as_raw();
    let mut out_raw = vec![0u8; (w * h * 4) as usize];
    let gain = strength * 1.35;

    out_raw
        .par_chunks_exact_mut(4)
        .zip(src_raw.par_chunks_exact(4).zip(lf_raw.par_chunks_exact(4)))
        .for_each(|(dst, (s, l))| {
            for c in 0..3 {
                let sv = s[c] as f32;
                let lv = l[c] as f32;
                let diff = sv - lv;
                // Soft-clamp large edge deltas to avoid harsh halos
                let damped = diff / (1.0 + (diff.abs() / 42.0));
                dst[c] = (sv + damped * gain).clamp(0.0, 255.0).round() as u8;
            }
            dst[3] = s[3];
        });

    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, out_raw).unwrap_or(rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use tempfile::tempdir;

    #[test]
    fn converts_and_resizes_png_to_webp_jpg_avif() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("sample.png");

        // Create a 120x80 gradient PNG
        let img = ImageBuffer::from_fn(120, 80, |x, y| {
            Rgba([(x * 2) as u8, (y * 3) as u8, 180, 255])
        });
        DynamicImage::ImageRgba8(img).save(&src).unwrap();

        for (fmt, ext) in [
            (ImageFormat::Webp, "webp"),
            (ImageFormat::Jpg, "jpg"),
            (ImageFormat::Avif, "avif"),
            (ImageFormat::Png, "out.png"),
        ] {
            let dst = dir.path().join(format!("out.{}", ext));
            let settings = ImageSettings {
                format: fmt,
                quality: 80,
                lossless: false,
                resize: ResizeMode::MaxDimensions {
                    width: Some(60),
                    height: None,
                },
                never_upscale: true,
                strip_metadata: true,
                ..Default::default()
            };
            let bytes = convert_image(&src, &dst, &settings, None).unwrap();
            assert!(bytes > 0);
            assert!(dst.exists());
            if fmt != ImageFormat::Avif {
                let (w, h) = image::image_dimensions(&dst).unwrap();
                assert_eq!((w, h), (60, 40));
            }
        }
    }
}
