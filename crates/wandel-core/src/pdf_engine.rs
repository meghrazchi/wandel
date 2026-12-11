use crate::error::{Result, WandelError};
use crate::image_engine::{
    apply_post_decode_pipeline, encode_image_with_target, make_thumbnail_data_url,
    process_image_pipeline,
};
use crate::naming::{NamingContext, OutputPathAllocator};
use crate::settings::{ImageSettings, OutputSettings, PdfPageFit, PdfSettings};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf as HayroPdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::{DynamicImage, RgbaImage};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

struct PreparedPdfPage {
    jpeg_bytes: Vec<u8>,
    width_px: u32,
    height_px: u32,
}

/// Merges an ordered list of images into a single multi-page PDF document in parallel.
/// Each image goes through the configured transforms, resize, grayscale/sharpen, and watermarks.
pub fn merge_images_to_pdf(
    inputs: &[PathBuf],
    output: &Path,
    settings: &ImageSettings,
    page_fit: PdfPageFit,
    ffmpeg_path: Option<&Path>,
) -> Result<u64> {
    if inputs.is_empty() {
        return Err(WandelError::InvalidSettings(
            "No images provided for PDF merge".into(),
        ));
    }

    let quality = settings.quality.clamp(20, 100);

    // Decode, transform, resize, and JPEG-encode all pages in parallel across all CPU cores
    let pages: Result<Vec<PreparedPdfPage>> = inputs
        .par_iter()
        .map(|path| {
            let processed = process_image_pipeline(path, settings, ffmpeg_path)?;
            let rgb = processed.to_rgb8();
            let (w, h) = (rgb.width(), rgb.height());
            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, quality);
            enc.set_progressive(false); // Baseline JPEG is universally supported in PDF viewers
            enc.encode(
                rgb.as_raw(),
                w as u16,
                h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("PDF JPEG encode error: {}", e)))?;
            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: w,
                height_px: h,
            })
        })
        .collect();

    let pages = pages?;

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);

    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(pages.len());

    // Allocate 3 object IDs per page: Page, Image XObject, Content Stream
    let mut page_triples = Vec::with_capacity(pages.len());
    for _ in &pages {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    for (page_data, (page_id, img_id, content_id)) in pages.iter().zip(page_triples) {
        let (page_w, page_h, draw_x, draw_y, draw_w, draw_h) = match page_fit {
            PdfPageFit::FitToImage => {
                // 72 PDF points per inch; clamp to comfortable display size
                let w = page_data.width_px as f32;
                let h = page_data.height_px as f32;
                (w, h, 0.0, 0.0, w, h)
            }
            PdfPageFit::A4 => fit_into_box(
                page_data.width_px,
                page_data.height_px,
                595.28,
                841.89,
                24.0,
            ),
            PdfPageFit::Letter => {
                fit_into_box(page_data.width_px, page_data.height_px, 612.0, 792.0, 24.0)
            }
        };

        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, page_w, page_h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = pdf.image_xobject(img_id, &page_data.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(page_data.width_px as i32);
        img_xobj.height(page_data.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([draw_w, 0.0, 0.0, draw_h, draw_x, draw_y]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let pdf_bytes = pdf.finish();
    std::fs::write(output, &pdf_bytes)?;
    Ok(pdf_bytes.len() as u64)
}

fn fit_into_box(
    img_w: u32,
    img_h: u32,
    page_w: f32,
    page_h: f32,
    margin: f32,
) -> (f32, f32, f32, f32, f32, f32) {
    let avail_w = (page_w - margin * 2.0).max(1.0);
    let avail_h = (page_h - margin * 2.0).max(1.0);
    let scale = (avail_w / img_w.max(1) as f32).min(avail_h / img_h.max(1) as f32);
    let draw_w = img_w as f32 * scale;
    let draw_h = img_h as f32 * scale;
    let draw_x = (page_w - draw_w) / 2.0;
    let draw_y = (page_h - draw_h) / 2.0;
    (page_w, page_h, draw_x, draw_y, draw_w, draw_h)
}

/// Parses a 1-based page range spec like `"1-3,5,7-9"` into sorted, deduplicated 0-based indices.
/// Empty or invalid specs default to all pages (`0..total_pages`).
pub fn parse_page_range(spec: &str, total_pages: usize) -> Vec<usize> {
    if total_pages == 0 {
        return Vec::new();
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return (0..total_pages).collect();
    }
    if trimmed.eq_ignore_ascii_case("reverse") {
        return (0..total_pages).rev().collect();
    }
    if trimmed.eq_ignore_ascii_case("odd") {
        return (0..total_pages).step_by(2).collect();
    }
    if trimmed.eq_ignore_ascii_case("even") {
        return (1..total_pages).step_by(2).collect();
    }

    let mut set = BTreeSet::new();
    for part in trimmed.split(',') {
        let p = part.trim();
        if let Some((start_s, end_s)) = p.split_once('-') {
            if let (Ok(s), Ok(e)) = (
                start_s.trim().parse::<usize>(),
                end_s.trim().parse::<usize>(),
            ) {
                let lo = s.max(1).min(total_pages);
                let hi = e.max(lo).min(total_pages);
                for idx in lo..=hi {
                    set.insert(idx - 1);
                }
            }
        } else if let Ok(page_num) = p.parse::<usize>() {
            if page_num >= 1 && page_num <= total_pages {
                set.insert(page_num - 1);
            }
        }
    }

    if set.is_empty() {
        (0..total_pages).collect()
    } else {
        set.into_iter().collect()
    }
}

fn pixmap_to_dynamic_image(pixmap: hayro::vello_cpu::Pixmap) -> Result<DynamicImage> {
    let w = u32::from(pixmap.width());
    let h = u32::from(pixmap.height());
    // Rendered onto opaque WHITE background, so premultiplied RGBA == straight RGBA
    let raw = pixmap.data_as_u8_slice().to_vec();
    let img = RgbaImage::from_raw(w, h, raw)
        .ok_or_else(|| WandelError::ImageDecode("Invalid PDF rendered pixmap dimensions".into()))?;
    Ok(DynamicImage::ImageRgba8(img))
}

/// Fast PDF inspection: returns `(page_count, first_page_w, first_page_h, thumbnail_data_url)`.
pub fn inspect_pdf(path: &Path) -> (Option<u32>, Option<u32>, Option<u32>, Option<String>) {
    let Ok(bytes) = std::fs::read(path) else {
        return (None, None, None, None);
    };
    let Ok(pdf) = HayroPdf::new(Arc::new(bytes)) else {
        return (None, None, None, None);
    };

    let pages = pdf.pages();
    let page_count = pages.len() as u32;
    let Some(first) = pages.first() else {
        return (Some(0), None, None, None);
    };

    let (pw, ph) = first.render_dimensions();
    let thumb_scale = (96.0 / pw.max(ph).max(1.0)).clamp(0.05, 1.0);
    let cache = RenderCache::new();
    let pixmap = hayro::render(
        first,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: thumb_scale,
            y_scale: thumb_scale,
            bg_color: WHITE,
        },
    );
    let thumb = pixmap_to_dynamic_image(pixmap)
        .ok()
        .and_then(|img| make_thumbnail_data_url(&img));

    (
        Some(page_count),
        Some(pw.round() as u32),
        Some(ph.round() as u32),
        thumb,
    )
}

/// Rasterizes selected pages of a PDF in parallel using pure-Rust `hayro` and encodes
/// each page using Wandel's full `ImageSettings` pipeline (PNG, JPG, WebP, AVIF, etc.).
/// Returns `(first_output_path, total_output_bytes)`.
#[allow(clippy::too_many_arguments)]
pub fn convert_pdf_to_images<F>(
    input: &Path,
    pdf_settings: &PdfSettings,
    image_settings: &ImageSettings,
    output_settings: &OutputSettings,
    allocator: &OutputPathAllocator,
    relative_dir: Option<&str>,
    ffmpeg_path: Option<&Path>,
    cancel_flag: &AtomicBool,
    on_progress: F,
) -> Result<(PathBuf, u64)>
where
    F: Fn(f32) + Send + Sync,
{
    if !image_settings.format.can_encode() {
        return Err(WandelError::UnsupportedFormat(format!(
            "Cannot encode PDF pages to {}",
            image_settings.format.display_name()
        )));
    }

    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;

    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let page_indices = parse_page_range(&pdf_settings.page_range, total_pages);
    let selected_count = page_indices.len();
    let scale = (f32::from(pdf_settings.dpi.clamp(72, 600))) / 72.0;
    let ext = image_settings.format.extension();
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");

    let completed_pages = AtomicUsize::new(0);

    // Render and encode each page in parallel across CPU cores
    let results: Result<Vec<(PathBuf, u64)>> = page_indices
        .par_iter()
        .map_init(RenderCache::new, |cache, &page_idx| {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(WandelError::Cancelled);
            }

            let page = pdf
                .pages()
                .get(page_idx)
                .ok_or_else(|| WandelError::ImageDecode("PDF page index out of bounds".into()))?;

            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );

            let rendered_img = pixmap_to_dynamic_image(pixmap)?;
            let processed =
                apply_post_decode_pipeline(rendered_img, image_settings, false, ffmpeg_path)?;

            let mut page_output_settings = output_settings.clone();
            if page_output_settings.rename_template.trim().is_empty() {
                page_output_settings.rename_template = format!("{}_page_{:03}", stem, page_idx + 1);
            }
            let ctx = NamingContext {
                index: page_idx,
                width: Some(processed.width()),
                height: Some(processed.height()),
                relative_dir,
            };
            let dest = allocator.allocate_with_context(input, ext, &page_output_settings, &ctx)?;

            let out_bytes =
                encode_image_with_target(&processed, image_settings, &dest, ffmpeg_path)?;

            let done = completed_pages.fetch_add(1, Ordering::Relaxed) + 1;
            on_progress((done as f32 / selected_count as f32) * 100.0);

            Ok((dest, out_bytes))
        })
        .collect();

    let outputs = results?;
    let first_path = outputs
        .first()
        .map(|(p, _)| p.clone())
        .unwrap_or_else(|| input.to_path_buf());
    let total_bytes: u64 = outputs.iter().map(|(_, b)| *b).sum();
    Ok((first_path, total_bytes))
}

/// Merges multiple existing PDF files losslessly into a single PDF document (pure Rust via `lopdf`).
pub fn merge_pdfs(inputs: &[PathBuf], output: &Path) -> Result<u64> {
    use lopdf::{Document, Object, ObjectId};
    use std::collections::BTreeMap;

    if inputs.len() < 2 {
        return Err(WandelError::InvalidSettings(
            "At least 2 PDF files are required to merge".into(),
        ));
    }

    let mut max_id = 1u32;
    let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut merged = Document::with_version("1.7");

    for path in inputs {
        let mut doc = Document::load(path).map_err(|e| {
            WandelError::ImageDecode(format!("Failed to load PDF {}: {}", path.display(), e))
        })?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        for (_, object_id) in doc.get_pages() {
            if let Ok(obj) = doc.get_object(object_id) {
                documents_pages.insert(object_id, obj.to_owned());
            }
        }
        documents_objects.extend(doc.objects);
    }

    let mut catalog_object: Option<(ObjectId, Object)> = None;
    let mut pages_object: Option<(ObjectId, Object)> = None;

    for (object_id, object) in documents_objects {
        match object.type_name().unwrap_or(b"") {
            b"Catalog" => {
                if catalog_object.is_none() {
                    catalog_object = Some((object_id, object));
                }
            }
            b"Pages" => {
                if let Ok(dictionary) = object.as_dict() {
                    let mut dictionary = dictionary.clone();
                    if let Some((_, ref existing)) = pages_object {
                        if let Ok(old_dict) = existing.as_dict() {
                            dictionary.extend(old_dict);
                        }
                    }
                    pages_object = Some((
                        pages_object.map(|(id, _)| id).unwrap_or(object_id),
                        Object::Dictionary(dictionary),
                    ));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                merged.objects.insert(object_id, object);
            }
        }
    }

    let (pages_id, pages_obj) = pages_object
        .ok_or_else(|| WandelError::ImageDecode("No Pages root found in input PDFs".into()))?;
    let (catalog_id, catalog_obj) = catalog_object
        .ok_or_else(|| WandelError::ImageDecode("No Catalog root found in input PDFs".into()))?;

    for (page_id, mut page_obj) in documents_pages.clone() {
        if let Ok(dict) = page_obj.as_dict_mut() {
            dict.set("Parent", pages_id);
        }
        merged.objects.insert(page_id, page_obj);
    }

    if let Ok(mut pages_dict) = pages_obj.as_dict().cloned() {
        pages_dict.set("Count", documents_pages.len() as u32);
        pages_dict.set(
            "Kids",
            documents_pages
                .keys()
                .map(|&id| Object::Reference(id))
                .collect::<Vec<_>>(),
        );
        merged
            .objects
            .insert(pages_id, Object::Dictionary(pages_dict));
    }

    if let Ok(mut catalog_dict) = catalog_obj.as_dict().cloned() {
        catalog_dict.set("Pages", pages_id);
        catalog_dict.remove(b"Outlines");
        merged
            .objects
            .insert(catalog_id, Object::Dictionary(catalog_dict));
    }

    merged.trailer.set("Root", catalog_id);
    merged.max_id = merged.objects.len() as u32;
    merged.renumber_objects();
    merged.adjust_zero_pages();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    merged
        .save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save merged PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Extracts a 1-based page range (e.g. `"1-3,5"`) from `input` into a standalone PDF without rasterizing.
pub fn split_pdf(input: &Path, page_range: &str, output: &Path) -> Result<u64> {
    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let total_pages = doc.get_pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let keep_zero_based: BTreeSet<usize> = parse_page_range(page_range, total_pages)
        .into_iter()
        .collect();
    let delete_one_based: Vec<u32> = (1..=total_pages)
        .filter(|p| !keep_zero_based.contains(&(p - 1)))
        .map(|p| p as u32)
        .collect();

    if !delete_one_based.is_empty() {
        doc.delete_pages(&delete_one_based);
    }
    doc.prune_objects();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save split PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Compresses a bloated/scanned PDF by rasterizing pages in parallel via `hayro` at `dpi`
/// and re-embedding them as compact baseline JPEGs at `quality` (1..=100) via `pdf-writer`.
pub fn compress_pdf(input: &Path, output: &Path, dpi: u16, quality: u8) -> Result<u64> {
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 300)) / 72.0;
    let q = quality.clamp(25, 95);

    let pages: Result<Vec<PreparedPdfPage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let img = pixmap_to_dynamic_image(pixmap)?;
            let rgb = img.to_rgb8();
            let (w, h) = (rgb.width(), rgb.height());
            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, q);
            enc.set_progressive(false);
            enc.encode(
                rgb.as_raw(),
                w as u16,
                h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("PDF compress JPEG error: {}", e)))?;
            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: w,
                height_px: h,
            })
        })
        .collect();

    let pages = pages?;

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(pages.len());
    let mut page_triples = Vec::with_capacity(pages.len());

    for _ in &pages {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    for (page_data, (page_id, img_id, content_id)) in pages.iter().zip(page_triples) {
        let w = (page_data.width_px as f32) / scale;
        let h = (page_data.height_px as f32) / scale;
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &page_data.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(page_data.width_px as i32);
        img_xobj.height(page_data.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok(final_bytes.len() as u64)
}

/// Parses an ordered 1-based page specification like `"3,1-2,5"` into deduplicated 0-based indices
/// preserving the exact order requested by the user.
pub fn parse_ordered_page_spec(spec: &str, total_pages: usize) -> Vec<usize> {
    if total_pages == 0 {
        return Vec::new();
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return (0..total_pages).collect();
    }
    if trimmed.eq_ignore_ascii_case("reverse") {
        return (0..total_pages).rev().collect();
    }
    if trimmed.eq_ignore_ascii_case("odd") {
        return (0..total_pages).step_by(2).collect();
    }
    if trimmed.eq_ignore_ascii_case("even") {
        return (1..total_pages).step_by(2).collect();
    }

    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push_page = |one_based: usize| {
        if one_based >= 1 && one_based <= total_pages {
            let idx = one_based - 1;
            if seen.insert(idx) {
                out.push(idx);
            }
        }
    };

    for part in trimmed.split(',') {
        let p = part.trim();
        if let Some((start_s, end_s)) = p.split_once('-') {
            if let (Ok(s), Ok(e)) = (
                start_s.trim().parse::<usize>(),
                end_s.trim().parse::<usize>(),
            ) {
                let s_clamped = s.clamp(1, total_pages);
                let e_clamped = e.clamp(1, total_pages);
                if s_clamped <= e_clamped {
                    for pg in s_clamped..=e_clamped {
                        push_page(pg);
                    }
                } else {
                    for pg in (e_clamped..=s_clamped).rev() {
                        push_page(pg);
                    }
                }
            }
        } else if let Ok(pg) = p.parse::<usize>() {
            push_page(pg);
        }
    }

    out
}

/// Losslessly rotates pages of an existing PDF clockwise by `degrees` (90, 180, or 270).
/// If `page_spec` is `None` or empty, rotates all pages.
pub fn rotate_pdf_pages(
    input: &Path,
    output: &Path,
    degrees: u16,
    page_spec: Option<&str>,
) -> Result<u64> {
    let delta = i64::from(degrees % 360);
    if !matches!(delta, 0 | 90 | 180 | 270) {
        return Err(WandelError::InvalidSettings(
            "PDF rotation degrees must be a multiple of 90 (90, 180, or 270)".into(),
        ));
    }

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total_pages = pages.len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let target_indices = match page_spec {
        Some(spec) if !spec.trim().is_empty() => parse_page_range(spec, total_pages),
        _ => (0..total_pages).collect(),
    };

    for idx in target_indices {
        let page_num = (idx + 1) as u32;
        if let Some(&obj_id) = pages.get(&page_num) {
            if let Ok(obj) = doc.get_object_mut(obj_id) {
                if let Ok(dict) = obj.as_dict_mut() {
                    let current = dict
                        .get(b"Rotate")
                        .ok()
                        .and_then(|o| o.as_i64().ok())
                        .unwrap_or(0);
                    let next_rot = (current + delta).rem_euclid(360);
                    dict.set("Rotate", lopdf::Object::Integer(next_rot));
                }
            }
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save rotated PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Losslessly reorders or extracts pages of a PDF according to a 1-based ordered spec (e.g. `"3,1-2"`).
pub fn reorder_pdf_pages(input: &Path, output: &Path, page_spec: &str) -> Result<u64> {
    use lopdf::Object;

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total_pages = pages.len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let ordered_zero_based = parse_ordered_page_spec(page_spec, total_pages);
    if ordered_zero_based.is_empty() {
        return Err(WandelError::InvalidSettings(format!(
            "Page specification '{}' matched no valid pages (1..={})",
            page_spec, total_pages
        )));
    }

    let kept_ids: Vec<lopdf::ObjectId> = ordered_zero_based
        .iter()
        .filter_map(|&idx| pages.get(&((idx + 1) as u32)).copied())
        .collect();

    // Locate the root /Pages dictionary from the catalog
    let root_pages_id = doc
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .and_then(|cat_id| doc.get_object(cat_id).ok())
        .and_then(|cat| cat.as_dict().ok())
        .and_then(|cat_dict| cat_dict.get(b"Pages").ok())
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| WandelError::ImageDecode("PDF catalog missing /Pages reference".into()))?;

    for &page_id in &kept_ids {
        if let Ok(obj) = doc.get_object_mut(page_id) {
            if let Ok(dict) = obj.as_dict_mut() {
                dict.set("Parent", Object::Reference(root_pages_id));
            }
        }
    }

    if let Ok(pages_obj) = doc.get_object_mut(root_pages_id) {
        if let Ok(pages_dict) = pages_obj.as_dict_mut() {
            pages_dict.set("Count", Object::Integer(kept_ids.len() as i64));
            pages_dict.set(
                "Kids",
                Object::Array(kept_ids.iter().map(|&id| Object::Reference(id)).collect()),
            );
        }
    }

    doc.prune_objects();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save reordered PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Losslessly stamps diagonal text (e.g. `"CONFIDENTIAL"`, `"DRAFT"`) onto every page of a PDF
/// using pure Rust `lopdf` without rasterizing pages.
pub fn stamp_pdf_text(input: &Path, output: &Path, text: &str) -> Result<u64> {
    use lopdf::{Dictionary, Object, Stream};

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(WandelError::InvalidSettings(
            "PDF stamp text cannot be empty".into(),
        ));
    }

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    // Add a standard Type1 Helvetica font resource
    let mut font_dict = Dictionary::new();
    font_dict.set("Type", Object::Name(b"Font".to_vec()));
    font_dict.set("Subtype", Object::Name(b"Type1".to_vec()));
    font_dict.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
    let font_id = doc.add_object(Object::Dictionary(font_dict));

    let escaped = trimmed
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");

    for &page_id in pages.values() {
        // Read page dimensions from /MediaBox (fallback A4)
        let (pw, ph) = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"MediaBox").ok())
            .and_then(|mb| mb.as_array().ok())
            .and_then(|arr| {
                if arr.len() >= 4 {
                    let x0 = arr[0]
                        .as_float()
                        .or_else(|_| arr[0].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y0 = arr[1]
                        .as_float()
                        .or_else(|_| arr[1].as_i64().map(|v| v as f32))
                        .ok()?;
                    let x1 = arr[2]
                        .as_float()
                        .or_else(|_| arr[2].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y1 = arr[3]
                        .as_float()
                        .or_else(|_| arr[3].as_i64().map(|v| v as f32))
                        .ok()?;
                    Some(((x1 - x0).abs().max(72.0), (y1 - y0).abs().max(72.0)))
                } else {
                    None
                }
            })
            .unwrap_or((595.28, 841.89));

        let font_size = (pw.min(ph) * 0.095).clamp(18.0, 72.0);
        let approx_width = (trimmed.chars().count() as f32) * font_size * 0.56;
        let offset = (approx_width * std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        let cx = (pw * 0.5 - offset).max(12.0);
        let cy = (ph * 0.5 - offset).max(12.0);

        let ops = format!(
            "q\n0.65 0.18 0.18 rg\nBT\n/WandelStampFont {:.1} Tf\n0.7071 0.7071 -0.7071 0.7071 {:.1} {:.1} Tm\n({}) Tj\nET\nQ\n",
            font_size, cx, cy, escaped
        );
        let stamp_stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            ops.into_bytes(),
        )));

        // Resolve or create /Resources and /Font on the page
        let existing_res_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Resources").ok())
            .and_then(|r| r.as_reference().ok());

        if let Some(res_id) = existing_res_ref {
            let font_ref = doc
                .get_object(res_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Font").ok())
                .and_then(|f| f.as_reference().ok());
            if let Some(fid) = font_ref {
                if let Ok(Ok(fdict)) = doc.get_object_mut(fid).map(|o| o.as_dict_mut()) {
                    fdict.set("WandelStampFont", Object::Reference(font_id));
                }
            } else if let Ok(Ok(rdict)) = doc.get_object_mut(res_id).map(|o| o.as_dict_mut()) {
                let mut fdict = rdict
                    .get(b"Font")
                    .ok()
                    .and_then(|f| f.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                fdict.set("WandelStampFont", Object::Reference(font_id));
                rdict.set("Font", Object::Dictionary(fdict));
            }
        } else if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let mut rdict = pdict
                .get(b"Resources")
                .ok()
                .and_then(|r| r.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut fdict = rdict
                .get(b"Font")
                .ok()
                .and_then(|f| f.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            fdict.set("WandelStampFont", Object::Reference(font_id));
            rdict.set("Font", Object::Dictionary(fdict));
            pdict.set("Resources", Object::Dictionary(rdict));
        }

        // Append stamp_stream_id to /Contents
        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let new_contents = match pdict.get(b"Contents").ok().cloned() {
                Some(Object::Array(mut arr)) => {
                    arr.push(Object::Reference(stamp_stream_id));
                    Object::Array(arr)
                }
                Some(other) => Object::Array(vec![other, Object::Reference(stamp_stream_id)]),
                None => Object::Reference(stamp_stream_id),
            };
            pdict.set("Contents", new_contents);
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save stamped PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Losslessly adds centered bottom-margin page numbers to every page of a PDF using `lopdf`.
/// `format_template` supports `{n}` (1-based page number) and `{total}` (total pages),
/// defaulting to `"{n} / {total}"` if empty.
pub fn number_pdf_pages(input: &Path, output: &Path, format_template: &str) -> Result<u64> {
    use lopdf::{Dictionary, Object, Stream};

    let template = if format_template.trim().is_empty() {
        "{n} / {total}"
    } else {
        format_template.trim()
    };

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let mut font_dict = Dictionary::new();
    font_dict.set("Type", Object::Name(b"Font".to_vec()));
    font_dict.set("Subtype", Object::Name(b"Type1".to_vec()));
    font_dict.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    let font_id = doc.add_object(Object::Dictionary(font_dict));

    for (page_num, &page_id) in &pages {
        let pw = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"MediaBox").ok())
            .and_then(|mb| mb.as_array().ok())
            .and_then(|arr| {
                if arr.len() >= 4 {
                    let x0 = arr[0]
                        .as_float()
                        .or_else(|_| arr[0].as_i64().map(|v| v as f32))
                        .ok()?;
                    let x1 = arr[2]
                        .as_float()
                        .or_else(|_| arr[2].as_i64().map(|v| v as f32))
                        .ok()?;
                    Some((x1 - x0).abs().max(72.0))
                } else {
                    None
                }
            })
            .unwrap_or(595.28);

        let label = template
            .replace("{n}", &page_num.to_string())
            .replace("{total}", &total.to_string());
        let escaped = label
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");

        let font_size = 10.5f32;
        let approx_w = (label.chars().count() as f32) * font_size * 0.52;
        let x = ((pw - approx_w) / 2.0).max(12.0);
        let y = 18.0f32;

        let ops = format!(
            "q\n0.35 0.35 0.35 rg\nBT\n/WandelPageNumFont {:.1} Tf\n1 0 0 1 {:.1} {:.1} Tm\n({}) Tj\nET\nQ\n",
            font_size, x, y, escaped
        );
        let num_stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            ops.into_bytes(),
        )));

        let existing_res_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Resources").ok())
            .and_then(|r| r.as_reference().ok());

        if let Some(res_id) = existing_res_ref {
            let font_ref = doc
                .get_object(res_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Font").ok())
                .and_then(|f| f.as_reference().ok());
            if let Some(fid) = font_ref {
                if let Ok(Ok(fdict)) = doc.get_object_mut(fid).map(|o| o.as_dict_mut()) {
                    fdict.set("WandelPageNumFont", Object::Reference(font_id));
                }
            } else if let Ok(Ok(rdict)) = doc.get_object_mut(res_id).map(|o| o.as_dict_mut()) {
                let mut fdict = rdict
                    .get(b"Font")
                    .ok()
                    .and_then(|f| f.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                fdict.set("WandelPageNumFont", Object::Reference(font_id));
                rdict.set("Font", Object::Dictionary(fdict));
            }
        } else if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let mut rdict = pdict
                .get(b"Resources")
                .ok()
                .and_then(|r| r.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut fdict = rdict
                .get(b"Font")
                .ok()
                .and_then(|f| f.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            fdict.set("WandelPageNumFont", Object::Reference(font_id));
            rdict.set("Font", Object::Dictionary(fdict));
            pdict.set("Resources", Object::Dictionary(rdict));
        }

        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let new_contents = match pdict.get(b"Contents").ok().cloned() {
                Some(Object::Array(mut arr)) => {
                    arr.push(Object::Reference(num_stream_id));
                    Object::Array(arr)
                }
                Some(other) => Object::Array(vec![other, Object::Reference(num_stream_id)]),
                None => Object::Reference(num_stream_id),
            };
            pdict.set("Contents", new_contents);
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save numbered PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Losslessly extracts embedded raster images (JPEG `/DCTDecode` and RGB/Gray `/FlateDecode`)
/// from an existing PDF document into `output_dir` using pure Rust `lopdf`.
pub fn extract_pdf_images(input: &Path, output_dir: &Path) -> Result<Vec<String>> {
    use lopdf::Object;

    let doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;

    std::fs::create_dir_all(output_dir)?;
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("pdf");

    let mut extracted = Vec::new();
    let mut counter = 0usize;

    for obj in doc.objects.values() {
        let Ok(stream) = obj.as_stream() else {
            continue;
        };
        let is_image = stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok())
            .is_some_and(|n| n == b"Image");
        if !is_image {
            continue;
        }

        let is_jpeg = match stream.dict.get(b"Filter").ok() {
            Some(Object::Name(n)) => n == b"DCTDecode",
            Some(Object::Array(arr)) => arr
                .iter()
                .any(|f| matches!(f, Object::Name(n) if n == b"DCTDecode")),
            _ => false,
        };

        if is_jpeg && !stream.content.is_empty() {
            counter += 1;
            let dest = output_dir.join(format!("{}_img_{:03}.jpg", stem, counter));
            std::fs::write(&dest, &stream.content)?;
            extracted.push(dest.to_string_lossy().into_owned());
            continue;
        }

        let w = stream
            .dict
            .get(b"Width")
            .ok()
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0) as u32;
        let h = stream
            .dict
            .get(b"Height")
            .ok()
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0) as u32;
        if w == 0 || h == 0 {
            continue;
        }

        let raw = stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone());
        let expected_rgb = (w as usize) * (h as usize) * 3;
        let expected_gray = (w as usize) * (h as usize);

        if raw.len() == expected_rgb {
            if let Some(rgb) = image::RgbImage::from_raw(w, h, raw) {
                counter += 1;
                let dest = output_dir.join(format!("{}_img_{:03}.png", stem, counter));
                DynamicImage::ImageRgb8(rgb)
                    .save(&dest)
                    .map_err(|e| WandelError::ImageEncode(e.to_string()))?;
                extracted.push(dest.to_string_lossy().into_owned());
            }
        } else if raw.len() == expected_gray {
            if let Some(gray) = image::GrayImage::from_raw(w, h, raw) {
                counter += 1;
                let dest = output_dir.join(format!("{}_img_{:03}.png", stem, counter));
                DynamicImage::ImageLuma8(gray)
                    .save(&dest)
                    .map_err(|e| WandelError::ImageEncode(e.to_string()))?;
                extracted.push(dest.to_string_lossy().into_owned());
            }
        }
    }

    if extracted.is_empty() {
        return Err(WandelError::ImageDecode(
            "No extractable embedded raster images found in this PDF".into(),
        ));
    }

    Ok(extracted)
}

/// Losslessly strips identifying metadata (`/Info` trailer dictionary and `/Metadata` XMP stream)
/// from a PDF without altering any page content.
pub fn scrub_pdf_metadata(input: &Path, output: &Path) -> Result<u64> {
    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;

    doc.trailer.remove(b"Info");

    if let Some(cat_id) = doc
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
    {
        if let Ok(Ok(cat_dict)) = doc.get_object_mut(cat_id).map(|o| o.as_dict_mut()) {
            cat_dict.remove(b"Metadata");
        }
    }

    doc.prune_objects();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save cleaned PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageThumb {
    pub page: usize,
    pub width: u32,
    pub height: u32,
    pub thumbnail_data_url: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPagePlan {
    /// 1-based source page number.
    pub page: usize,
    /// Additional clockwise rotation in degrees (multiple of 90).
    #[serde(default)]
    pub rotation_delta: i32,
}

/// Renders lightweight JPEG data-URL thumbnails for every page of a PDF in parallel via `hayro` + `rayon`.
pub fn render_pdf_thumbnails(input: &Path, max_edge_px: u32) -> Result<Vec<PdfPageThumb>> {
    use base64::Engine;

    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let max_edge = max_edge_px.clamp(80, 512) as f32;

    (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("PDF page index out of bounds".into()))?;
            let (pw, ph) = page.render_dimensions();
            let scale = (max_edge / pw.max(ph).max(1.0)).clamp(0.1, 2.0);
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let img = pixmap_to_dynamic_image(pixmap)?;
            let rgb = img.to_rgb8();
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
            .map_err(|e| WandelError::ImageEncode(format!("PDF thumb JPEG error: {}", e)))?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);
            Ok(PdfPageThumb {
                page: idx + 1,
                width: pw.round() as u32,
                height: ph.round() as u32,
                thumbnail_data_url: format!("data:image/jpeg;base64,{}", b64),
            })
        })
        .collect()
}

/// Losslessly reorders, duplicates, deletes, and rotates individual pages of a PDF in a single `lopdf` pass.
pub fn organize_pdf_pages(input: &Path, output: &Path, plan: &[PdfPagePlan]) -> Result<u64> {
    use lopdf::Object;

    if plan.is_empty() {
        return Err(WandelError::InvalidSettings(
            "At least one page must remain in the organized PDF".into(),
        ));
    }

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total_pages = pages.len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    for item in plan {
        if item.page == 0 || item.page > total_pages {
            return Err(WandelError::InvalidSettings(format!(
                "Page {} is out of range (1..={})",
                item.page, total_pages
            )));
        }
        if item.rotation_delta.rem_euclid(90) != 0 {
            return Err(WandelError::InvalidSettings(format!(
                "Rotation delta {} must be a multiple of 90",
                item.rotation_delta
            )));
        }
    }

    let root_pages_id = doc
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .and_then(|cat_id| doc.get_object(cat_id).ok())
        .and_then(|cat| cat.as_dict().ok())
        .and_then(|cat_dict| cat_dict.get(b"Pages").ok())
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| WandelError::ImageDecode("PDF catalog missing /Pages reference".into()))?;

    let mut used_ids: BTreeSet<lopdf::ObjectId> = BTreeSet::new();
    let mut final_ids: Vec<lopdf::ObjectId> = Vec::with_capacity(plan.len());

    for item in plan {
        let src_id = *pages
            .get(&(item.page as u32))
            .ok_or_else(|| WandelError::ImageDecode(format!("Missing page {}", item.page)))?;
        let target_id = if used_ids.insert(src_id) {
            src_id
        } else {
            let cloned = doc
                .get_object(src_id)
                .map_err(|e| WandelError::ImageDecode(format!("Failed to clone page: {}", e)))?
                .clone();
            doc.add_object(cloned)
        };

        if let Ok(obj) = doc.get_object_mut(target_id) {
            if let Ok(dict) = obj.as_dict_mut() {
                dict.set("Parent", Object::Reference(root_pages_id));
                let delta = i64::from(item.rotation_delta.rem_euclid(360));
                if delta != 0 {
                    let current = dict
                        .get(b"Rotate")
                        .ok()
                        .and_then(|o| o.as_i64().ok())
                        .unwrap_or(0);
                    let next_rot = (current + delta).rem_euclid(360);
                    dict.set("Rotate", Object::Integer(next_rot));
                }
            }
        }
        final_ids.push(target_id);
    }

    if let Ok(pages_obj) = doc.get_object_mut(root_pages_id) {
        if let Ok(pages_dict) = pages_obj.as_dict_mut() {
            pages_dict.set("Count", Object::Integer(final_ids.len() as i64));
            pages_dict.set(
                "Kids",
                Object::Array(final_ids.iter().map(|&id| Object::Reference(id)).collect()),
            );
        }
    }

    doc.prune_objects();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save organized PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Extracts plain text page-by-page from a PDF completely offline using `lopdf`.
pub fn extract_pdf_text(input: &Path) -> Result<Vec<(u32, String)>> {
    let doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }
    let mut out = Vec::with_capacity(pages.len());
    for &page_num in pages.keys() {
        let text = doc
            .extract_text(&[page_num])
            .unwrap_or_default()
            .trim()
            .to_string();
        out.push((page_num, text));
    }
    Ok(out)
}

/// Extracts all page text from a PDF and saves it as a clean page-delimited UTF-8 `.txt` file.
/// Returns `(page_count, output_bytes)`.
pub fn export_pdf_text_file(input: &Path, output: &Path) -> Result<(usize, u64)> {
    let pages = extract_pdf_text(input)?;
    let page_count = pages.len();
    let mut content = String::new();
    for (idx, (page_num, text)) in pages.iter().enumerate() {
        if idx > 0 {
            content.push_str("\n\n");
        }
        content.push_str(&format!("--- Page {} ---\n{}", page_num, text));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output, content.as_bytes())?;
    Ok((page_count, content.len() as u64))
}

/// Converts a light-background PDF into an eye-friendly dark-mode PDF in parallel via `hayro` + `rayon`
/// (maps pure white `#ffffff` -> `#18181b` and black `#000000` -> `#e4e4e7`) and repacks via `pdf-writer`.
pub fn convert_pdf_dark_mode(input: &Path, output: &Path, dpi: u16) -> Result<u64> {
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 300)) / 72.0;

    let pages: Result<Vec<PreparedPdfPage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let img = pixmap_to_dynamic_image(pixmap)?;
            let mut rgb = img.to_rgb8();
            // Smooth dark-mode palette inversion: white (255) -> zinc-900 (24,24,27), black (0) -> zinc-200 (228,228,231)
            for px in rgb.as_mut().as_chunks_mut::<3>().0 {
                let r = 255.0 - f32::from(px[0]);
                let g = 255.0 - f32::from(px[1]);
                let b = 255.0 - f32::from(px[2]);
                px[0] = (24.0 + r * (204.0 / 255.0)).round().clamp(0.0, 255.0) as u8;
                px[1] = (24.0 + g * (204.0 / 255.0)).round().clamp(0.0, 255.0) as u8;
                px[2] = (27.0 + b * (204.0 / 255.0)).round().clamp(0.0, 255.0) as u8;
            }
            let (w, h) = (rgb.width(), rgb.height());
            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 84);
            enc.set_progressive(false);
            enc.encode(
                rgb.as_raw(),
                w as u16,
                h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("Dark PDF JPEG error: {}", e)))?;
            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: w,
                height_px: h,
            })
        })
        .collect();

    let pages = pages?;

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(pages.len());
    let mut page_triples = Vec::with_capacity(pages.len());

    for _ in &pages {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    for (page_data, (page_id, img_id, content_id)) in pages.iter().zip(page_triples) {
        let w = (page_data.width_px as f32) / scale;
        let h = (page_data.height_px as f32) / scale;
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &page_data.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(page_data.width_px as i32);
        img_xobj.height(page_data.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok(final_bytes.len() as u64)
}

/// Exports a PDF as clean, RAG-ready Markdown (`.md`) with YAML frontmatter and `## Page N` headings.
/// Returns `(page_count, output_bytes)`.
pub fn export_pdf_markdown_file(input: &Path, output: &Path) -> Result<(usize, u64)> {
    let pages = extract_pdf_text(input)?;
    let page_count = pages.len();
    let title = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Document");
    let file_name = input
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.pdf");

    let mut md = format!(
        "---\nsource: \"{}\"\npages: {}\n---\n\n# {}\n",
        file_name.replace('"', "\\\""),
        page_count,
        title
    );

    for (page_num, text) in &pages {
        md.push_str(&format!("\n## Page {}\n\n", page_num));
        let cleaned: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if cleaned.is_empty() {
            md.push_str("_(No extractable text on this page)_\n");
        } else {
            md.push_str(&cleaned.join("\n\n"));
            md.push('\n');
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output, md.as_bytes())?;
    Ok((page_count, md.len() as u64))
}

/// Imposes pairs of PDF pages side-by-side (2-Up) onto clean landscape sheets in parallel via `hayro` + `rayon`.
/// Returns `(sheet_count, output_bytes)`.
pub fn convert_pdf_two_up(input: &Path, output: &Path, dpi: u16) -> Result<(usize, u64)> {
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;

    let rendered: Result<Vec<image::RgbImage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            Ok(pixmap_to_dynamic_image(pixmap)?.to_rgb8())
        })
        .collect();
    let rendered = rendered?;

    let gutter = (16.0 * scale).round().max(8.0) as u32;
    let margin = (18.0 * scale).round().max(10.0) as u32;

    let sheets: Result<Vec<PreparedPdfPage>> = rendered
        .chunks(2)
        .collect::<Vec<_>>()
        .into_par_iter()
        .map(|pair| {
            let left = &pair[0];
            let right = pair.get(1);
            let slot_w = right.map_or(left.width(), |r| left.width().max(r.width()));
            let slot_h = right.map_or(left.height(), |r| left.height().max(r.height()));
            let sheet_w = margin * 2 + slot_w * 2 + gutter;
            let sheet_h = margin * 2 + slot_h;

            let mut canvas =
                image::RgbImage::from_pixel(sheet_w, sheet_h, image::Rgb([255, 255, 255]));
            image::imageops::overlay(&mut canvas, left, i64::from(margin), i64::from(margin));
            if let Some(r) = right {
                image::imageops::overlay(
                    &mut canvas,
                    r,
                    i64::from(margin + slot_w + gutter),
                    i64::from(margin),
                );
            }

            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 84);
            enc.set_progressive(false);
            enc.encode(
                canvas.as_raw(),
                sheet_w as u16,
                sheet_h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("2-Up PDF JPEG error: {}", e)))?;

            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: sheet_w,
                height_px: sheet_h,
            })
        })
        .collect();
    let sheets = sheets?;
    let sheet_count = sheets.len();

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(sheet_count);
    let mut page_triples = Vec::with_capacity(sheet_count);

    for _ in &sheets {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    for (sheet, (page_id, img_id, content_id)) in sheets.iter().zip(page_triples) {
        let w = (sheet.width_px as f32) / scale;
        let h = (sheet.height_px as f32) / scale;
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &sheet.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(sheet.width_px as i32);
        img_xobj.height(sheet.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok((sheet_count, final_bytes.len() as u64))
}

/// Composes a PDF into printer-ready saddle-stitch booklet spreads (2-up landscape sheets):
/// pads page count to a multiple of 4 with blank white pages, then pairs pages in
/// saddle-stitch order (`[N, 1]`, `[2, N-1]`, `[N-2, 3]`, `[4, N-3]`, ...) in parallel.
/// Returns `(sheet_count, output_bytes)`.
pub fn create_booklet_pdf(input: &Path, output: &Path, dpi: u16) -> Result<(usize, u64)> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf as HayroPdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};
    use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
    use rayon::prelude::*;

    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;

    let rendered: Result<Vec<image::RgbImage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            Ok(pixmap_to_dynamic_image(pixmap)?.to_rgb8())
        })
        .collect();
    let rendered = rendered?;

    // Pad logical page count up to a multiple of 4 for saddle-stitch folding
    let padded_count = total_pages.div_ceil(4) * 4;
    let num_sheets = padded_count / 2;
    let default_w = rendered[0].width();
    let default_h = rendered[0].height();
    let gutter = (12.0 * scale).round().max(6.0) as u32;
    let margin = (18.0 * scale).round().max(10.0) as u32;

    // Build saddle-stitch spread pairs:
    // Sheet 0 (front): [N-1, 0], Sheet 1 (back): [1, N-2], Sheet 2: [N-3, 2], Sheet 3: [3, N-4], ...
    let pairs: Vec<(usize, usize)> = (0..num_sheets)
        .map(|s| {
            if s % 2 == 0 {
                (padded_count - 1 - s, s)
            } else {
                (s, padded_count - 1 - s)
            }
        })
        .collect();

    let sheets: Result<Vec<PreparedPdfPage>> = pairs
        .into_par_iter()
        .map(|(left_idx, right_idx)| {
            let left = rendered.get(left_idx);
            let right = rendered.get(right_idx);
            let slot_w = left
                .map(|i| i.width())
                .unwrap_or(default_w)
                .max(right.map(|i| i.width()).unwrap_or(default_w));
            let slot_h = left
                .map(|i| i.height())
                .unwrap_or(default_h)
                .max(right.map(|i| i.height()).unwrap_or(default_h));
            let sheet_w = margin * 2 + slot_w * 2 + gutter;
            let sheet_h = margin * 2 + slot_h;

            let mut canvas =
                image::RgbImage::from_pixel(sheet_w, sheet_h, image::Rgb([255, 255, 255]));
            if let Some(l) = left {
                image::imageops::overlay(&mut canvas, l, i64::from(margin), i64::from(margin));
            }
            if let Some(r) = right {
                image::imageops::overlay(
                    &mut canvas,
                    r,
                    i64::from(margin + slot_w + gutter),
                    i64::from(margin),
                );
            }

            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 84);
            enc.set_progressive(false);
            enc.encode(
                canvas.as_raw(),
                sheet_w as u16,
                sheet_h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("Booklet PDF JPEG error: {}", e)))?;

            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: sheet_w,
                height_px: sheet_h,
            })
        })
        .collect();
    let sheets = sheets?;
    let sheet_count = sheets.len();

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(sheet_count);
    let mut page_triples = Vec::with_capacity(sheet_count);

    for _ in &sheets {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    for (sheet, (page_id, img_id, content_id)) in sheets.iter().zip(page_triples) {
        let w = (sheet.width_px as f32) / scale;
        let h = (sheet.height_px as f32) / scale;
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &sheet.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(sheet.width_px as i32);
        img_xobj.height(sheet.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok((sheet_count, final_bytes.len() as u64))
}

/// Normalizes every page of a mixed-size PDF onto uniform A4 (`595 x 842 pt`) or
/// US Letter (`612 x 792 pt`) sheets in parallel, preserving aspect ratio and centering cleanly.
/// Returns `(page_count, output_bytes)`.
pub fn normalize_pdf_pages(
    input: &Path,
    output: &Path,
    page_fit: PdfPageFit,
    dpi: u16,
) -> Result<(usize, u64)> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf as HayroPdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};
    use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
    use rayon::prelude::*;

    let (page_w_pt, page_h_pt) = match page_fit {
        PdfPageFit::Letter => (612.0f32, 792.0f32),
        PdfPageFit::A4 | PdfPageFit::FitToImage => (595.0f32, 842.0f32),
    };

    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;

    let pages: Result<Vec<PreparedPdfPage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let rgb = pixmap_to_dynamic_image(pixmap)?.to_rgb8();
            let (w, h) = rgb.dimensions();

            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 86);
            enc.set_progressive(false);
            enc.encode(
                rgb.as_raw(),
                w as u16,
                h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("Normalize PDF JPEG error: {}", e)))?;

            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: w,
                height_px: h,
            })
        })
        .collect();
    let pages = pages?;
    let count = pages.len();

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(count);
    let mut page_triples = Vec::with_capacity(count);

    for _ in &pages {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    let margin_pt = 18.0f32;
    let avail_w = (page_w_pt - margin_pt * 2.0).max(72.0);
    let avail_h = (page_h_pt - margin_pt * 2.0).max(72.0);

    for (pg, (page_id, img_id, content_id)) in pages.iter().zip(page_triples) {
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, page_w_pt, page_h_pt));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &pg.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(pg.width_px as i32);
        img_xobj.height(pg.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let aspect = (pg.width_px.max(1) as f32) / (pg.height_px.max(1) as f32);
        let (draw_w, draw_h) = if avail_w / avail_h > aspect {
            (avail_h * aspect, avail_h)
        } else {
            (avail_w, avail_w / aspect)
        };
        let tx = (page_w_pt - draw_w) / 2.0;
        let ty = (page_h_pt - draw_h) / 2.0;

        let mut content = Content::new();
        content.save_state();
        content.transform([draw_w, 0.0, 0.0, draw_h, tx, ty]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok((count, final_bytes.len() as u64))
}

/// Splits every page of a PDF into a `cols x rows` tiled grid of printable pages
/// (e.g. `2x2` = 4 pages or `3x3` = 9 pages per source page) for home/office wall posters.
/// Includes a subtle 2% edge overlap so tiles align cleanly when taped together.
/// Returns `(total_tile_pages, output_bytes)`.
pub fn tile_pdf_poster(
    input: &Path,
    output: &Path,
    cols: u32,
    rows: u32,
    dpi: u16,
) -> Result<(usize, u64)> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf as HayroPdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};
    use image::GenericImageView;
    use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
    use rayon::prelude::*;

    let cols = cols.clamp(1, 6);
    let rows = rows.clamp(1, 6);

    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;

    let tile_groups: Result<Vec<Vec<PreparedPdfPage>>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let full = pixmap_to_dynamic_image(pixmap)?;
            let (fw, fh) = full.dimensions();
            let base_tw = (fw / cols).max(1);
            let base_th = (fh / rows).max(1);
            let overlap_x = ((base_tw as f32) * 0.02).round() as u32;
            let overlap_y = ((base_th as f32) * 0.02).round() as u32;

            let mut out_tiles = Vec::with_capacity((cols * rows) as usize);
            for r in 0..rows {
                for c in 0..cols {
                    let x0 = (c * base_tw).saturating_sub(if c > 0 { overlap_x } else { 0 });
                    let y0 = (r * base_th).saturating_sub(if r > 0 { overlap_y } else { 0 });
                    let x1 = if c + 1 == cols {
                        fw
                    } else {
                        ((c + 1) * base_tw + overlap_x).min(fw)
                    };
                    let y1 = if r + 1 == rows {
                        fh
                    } else {
                        ((r + 1) * base_th + overlap_y).min(fh)
                    };
                    let tw = x1.saturating_sub(x0).max(1);
                    let th = y1.saturating_sub(y0).max(1);
                    let tile_rgb = full.crop_imm(x0, y0, tw, th).to_rgb8();

                    let mut jpeg_bytes = Vec::new();
                    let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 86);
                    enc.set_progressive(false);
                    enc.encode(
                        tile_rgb.as_raw(),
                        tw as u16,
                        th as u16,
                        jpeg_encoder::ColorType::Rgb,
                    )
                    .map_err(|e| {
                        WandelError::ImageEncode(format!("Poster tile JPEG error: {}", e))
                    })?;

                    out_tiles.push(PreparedPdfPage {
                        jpeg_bytes,
                        width_px: tw,
                        height_px: th,
                    });
                }
            }
            Ok(out_tiles)
        })
        .collect();
    let tiles: Vec<PreparedPdfPage> = tile_groups?.into_iter().flatten().collect();
    let tile_count = tiles.len();

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(tile_count);
    let mut page_triples = Vec::with_capacity(tile_count);

    for _ in &tiles {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    for (tile, (page_id, img_id, content_id)) in tiles.iter().zip(page_triples) {
        let w = (tile.width_px as f32) / scale;
        let h = (tile.height_px as f32) / scale;
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &tile.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(tile.width_px as i32);
        img_xobj.height(tile.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok((tile_count, final_bytes.len() as u64))
}

/// Losslessly stamps vector Helvetica header and/or footer text onto every page of a PDF
/// without rasterizing or altering existing selectable text.
/// Expands `{n}` (1-based page number) and `{total}` (total pages).
/// Returns `(page_count, output_bytes)`.
pub fn stamp_pdf_header_footer(
    input: &Path,
    output: &Path,
    header: Option<&str>,
    footer: Option<&str>,
) -> Result<(usize, u64)> {
    use lopdf::{Dictionary, Object, Stream};

    let header_tpl = header.map(str::trim).filter(|s| !s.is_empty());
    let footer_tpl = footer.map(str::trim).filter(|s| !s.is_empty());
    if header_tpl.is_none() && footer_tpl.is_none() {
        return Err(WandelError::ImageDecode(
            "Provide at least a header or footer text string".into(),
        ));
    }

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let mut font_dict = Dictionary::new();
    font_dict.set("Type", Object::Name(b"Font".to_vec()));
    font_dict.set("Subtype", Object::Name(b"Type1".to_vec()));
    font_dict.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    let font_id = doc.add_object(Object::Dictionary(font_dict));

    let escape_pdf = |s: &str| -> String {
        s.replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)")
    };

    for (page_num, &page_id) in &pages {
        let (pw, ph) = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"MediaBox").ok())
            .and_then(|mb| mb.as_array().ok())
            .and_then(|arr| {
                if arr.len() >= 4 {
                    let x0 = arr[0]
                        .as_float()
                        .or_else(|_| arr[0].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y0 = arr[1]
                        .as_float()
                        .or_else(|_| arr[1].as_i64().map(|v| v as f32))
                        .ok()?;
                    let x1 = arr[2]
                        .as_float()
                        .or_else(|_| arr[2].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y1 = arr[3]
                        .as_float()
                        .or_else(|_| arr[3].as_i64().map(|v| v as f32))
                        .ok()?;
                    Some(((x1 - x0).abs().max(72.0), (y1 - y0).abs().max(72.0)))
                } else {
                    None
                }
            })
            .unwrap_or((595.28, 841.89));

        let font_size = 10.0f32;
        let mut ops = String::from("q\n0.35 0.35 0.35 rg\n");

        if let Some(tpl) = header_tpl {
            let label = tpl
                .replace("{n}", &page_num.to_string())
                .replace("{total}", &total.to_string());
            let approx_w = (label.chars().count() as f32) * font_size * 0.52;
            let x = ((pw - approx_w) / 2.0).max(12.0);
            let y = (ph - 22.0).max(24.0);
            ops.push_str(&format!(
                "BT\n/WandelHfFont {:.1} Tf\n1 0 0 1 {:.1} {:.1} Tm\n({}) Tj\nET\n",
                font_size,
                x,
                y,
                escape_pdf(&label)
            ));
        }

        if let Some(tpl) = footer_tpl {
            let label = tpl
                .replace("{n}", &page_num.to_string())
                .replace("{total}", &total.to_string());
            let approx_w = (label.chars().count() as f32) * font_size * 0.52;
            let x = ((pw - approx_w) / 2.0).max(12.0);
            let y = 16.0f32;
            ops.push_str(&format!(
                "BT\n/WandelHfFont {:.1} Tf\n1 0 0 1 {:.1} {:.1} Tm\n({}) Tj\nET\n",
                font_size,
                x,
                y,
                escape_pdf(&label)
            ));
        }
        ops.push_str("Q\n");

        let hf_stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            ops.into_bytes(),
        )));

        let existing_res_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Resources").ok())
            .and_then(|r| r.as_reference().ok());

        if let Some(res_id) = existing_res_ref {
            let font_ref = doc
                .get_object(res_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Font").ok())
                .and_then(|f| f.as_reference().ok());
            if let Some(fid) = font_ref {
                if let Ok(Ok(fdict)) = doc.get_object_mut(fid).map(|o| o.as_dict_mut()) {
                    fdict.set("WandelHfFont", Object::Reference(font_id));
                }
            } else if let Ok(Ok(rdict)) = doc.get_object_mut(res_id).map(|o| o.as_dict_mut()) {
                let mut fdict = rdict
                    .get(b"Font")
                    .ok()
                    .and_then(|f| f.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                fdict.set("WandelHfFont", Object::Reference(font_id));
                rdict.set("Font", Object::Dictionary(fdict));
            }
        } else if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let mut rdict = pdict
                .get(b"Resources")
                .ok()
                .and_then(|r| r.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut fdict = rdict
                .get(b"Font")
                .ok()
                .and_then(|f| f.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            fdict.set("WandelHfFont", Object::Reference(font_id));
            rdict.set("Font", Object::Dictionary(fdict));
            pdict.set("Resources", Object::Dictionary(rdict));
        }

        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let new_contents = match pdict.get(b"Contents").ok().cloned() {
                Some(Object::Array(mut arr)) => {
                    arr.push(Object::Reference(hf_stream_id));
                    Object::Array(arr)
                }
                Some(other) => Object::Array(vec![other, Object::Reference(hf_stream_id)]),
                None => Object::Reference(hf_stream_id),
            };
            pdict.set("Contents", new_contents);
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output).map_err(|e| {
        WandelError::ImageEncode(format!("Failed to save PDF with header/footer: {}", e))
    })?;
    let size = std::fs::metadata(output)?.len();
    Ok((total, size))
}

/// Converts every page of a PDF to crisp true 8-bit `DeviceGray` (monochrome print-saver)
/// in parallel via `hayro` + `rayon` + `pdf-writer`, dramatically shrinking color PDFs.
/// Returns `(page_count, output_bytes)`.
pub fn convert_pdf_grayscale(
    input: &Path,
    output: &Path,
    dpi: u16,
    quality: u8,
) -> Result<(usize, u64)> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf as HayroPdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};
    use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
    use rayon::prelude::*;

    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;
    let q = quality.clamp(30, 95);

    let pages: Result<Vec<PreparedPdfPage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let gray = pixmap_to_dynamic_image(pixmap)?.to_luma8();
            let (w, h) = gray.dimensions();

            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, q);
            enc.set_progressive(false);
            enc.encode(
                gray.as_raw(),
                w as u16,
                h as u16,
                jpeg_encoder::ColorType::Luma,
            )
            .map_err(|e| WandelError::ImageEncode(format!("Grayscale PDF JPEG error: {}", e)))?;

            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: w,
                height_px: h,
            })
        })
        .collect();
    let pages = pages?;
    let count = pages.len();

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(count);
    let mut page_triples = Vec::with_capacity(count);

    for _ in &pages {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    for (pg, (page_id, img_id, content_id)) in pages.iter().zip(page_triples) {
        let w = (pg.width_px as f32) / scale;
        let h = (pg.height_px as f32) / scale;
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &pg.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(pg.width_px as i32);
        img_xobj.height(pg.height_px as i32);
        img_xobj.color_space().device_gray();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok((count, final_bytes.len() as u64))
}

/// Losslessly stamps sequential legal/archival Bates numbers (e.g. `DOC-000001`, `DOC-000002`, ...)
/// in the bottom-right corner of every page of a PDF without rasterizing selectable vector text.
/// Returns `(page_count, output_bytes)`.
pub fn bates_number_pdf(
    input: &Path,
    output: &Path,
    prefix: &str,
    start_num: u64,
    digits: usize,
) -> Result<(usize, u64)> {
    use lopdf::{Dictionary, Object, Stream};

    let width = digits.clamp(1, 12);
    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let mut font_dict = Dictionary::new();
    font_dict.set("Type", Object::Name(b"Font".to_vec()));
    font_dict.set("Subtype", Object::Name(b"Type1".to_vec()));
    font_dict.set("BaseFont", Object::Name(b"Courier-Bold".to_vec()));
    let font_id = doc.add_object(Object::Dictionary(font_dict));

    for (idx, (_, &page_id)) in pages.iter().enumerate() {
        let pw = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"MediaBox").ok())
            .and_then(|mb| mb.as_array().ok())
            .and_then(|arr| {
                if arr.len() >= 4 {
                    let x0 = arr[0]
                        .as_float()
                        .or_else(|_| arr[0].as_i64().map(|v| v as f32))
                        .ok()?;
                    let x1 = arr[2]
                        .as_float()
                        .or_else(|_| arr[2].as_i64().map(|v| v as f32))
                        .ok()?;
                    Some((x1 - x0).abs().max(72.0))
                } else {
                    None
                }
            })
            .unwrap_or(595.28);

        let num = start_num.saturating_add(idx as u64);
        let label = format!("{}{:0width$}", prefix, num, width = width);
        let escaped = label
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");

        let font_size = 10.0f32;
        let approx_w = (label.chars().count() as f32) * font_size * 0.6;
        let x = (pw - approx_w - 20.0).max(12.0);
        let y = 16.0f32;

        let ops = format!(
            "q\n0.15 0.15 0.15 rg\nBT\n/WandelBatesFont {:.1} Tf\n1 0 0 1 {:.1} {:.1} Tm\n({}) Tj\nET\nQ\n",
            font_size, x, y, escaped
        );
        let stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            ops.into_bytes(),
        )));

        let existing_res_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Resources").ok())
            .and_then(|r| r.as_reference().ok());

        if let Some(res_id) = existing_res_ref {
            let font_ref = doc
                .get_object(res_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Font").ok())
                .and_then(|f| f.as_reference().ok());
            if let Some(fid) = font_ref {
                if let Ok(Ok(fdict)) = doc.get_object_mut(fid).map(|o| o.as_dict_mut()) {
                    fdict.set("WandelBatesFont", Object::Reference(font_id));
                }
            } else if let Ok(Ok(rdict)) = doc.get_object_mut(res_id).map(|o| o.as_dict_mut()) {
                let mut fdict = rdict
                    .get(b"Font")
                    .ok()
                    .and_then(|f| f.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                fdict.set("WandelBatesFont", Object::Reference(font_id));
                rdict.set("Font", Object::Dictionary(fdict));
            }
        } else if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let mut rdict = pdict
                .get(b"Resources")
                .ok()
                .and_then(|r| r.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut fdict = rdict
                .get(b"Font")
                .ok()
                .and_then(|f| f.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            fdict.set("WandelBatesFont", Object::Reference(font_id));
            rdict.set("Font", Object::Dictionary(fdict));
            pdict.set("Resources", Object::Dictionary(rdict));
        }

        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let new_contents = match pdict.get(b"Contents").ok().cloned() {
                Some(Object::Array(mut arr)) => {
                    arr.push(Object::Reference(stream_id));
                    Object::Array(arr)
                }
                Some(other) => Object::Array(vec![other, Object::Reference(stream_id)]),
                None => Object::Reference(stream_id),
            };
            pdict.set("Contents", new_contents);
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output).map_err(|e| {
        WandelError::ImageEncode(format!("Failed to save Bates-numbered PDF: {}", e))
    })?;
    let size = std::fs::metadata(output)?.len();
    Ok((total, size))
}

/// Losslessly stamps a PNG, SVG, WebP, or JPEG logo/signature image onto every page of a PDF
/// using an embedded `/XObject` `/Image` with a Flate-compressed 8-bit `/SMask` alpha channel,
/// preserving all original vector text, fonts, and hyperlinks.
pub fn stamp_pdf_image(
    input: &Path,
    logo_path: &Path,
    output: &Path,
    scale_percent: f32,
    position: crate::settings::WatermarkPosition,
) -> Result<(usize, u64)> {
    use lopdf::{Dictionary, Object, Stream};

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let decoded = crate::image_engine::decode_image(
        logo_path,
        &crate::settings::ResizeMode::Original,
        true,
        None,
    )?;
    let rgba = decoded.to_rgba8();
    let (img_w, img_h) = rgba.dimensions();
    if img_w == 0 || img_h == 0 {
        return Err(WandelError::ImageDecode(
            "Logo image has zero dimensions".into(),
        ));
    }

    let pixel_count = (img_w as usize) * (img_h as usize);
    let mut rgb_bytes = Vec::with_capacity(pixel_count * 3);
    let mut alpha_bytes = Vec::with_capacity(pixel_count);
    let mut has_alpha = false;
    for px in rgba.pixels() {
        rgb_bytes.push(px[0]);
        rgb_bytes.push(px[1]);
        rgb_bytes.push(px[2]);
        alpha_bytes.push(px[3]);
        if px[3] < 255 {
            has_alpha = true;
        }
    }

    let smask_id = if has_alpha {
        let mut smask_dict = Dictionary::new();
        smask_dict.set("Type", Object::Name(b"XObject".to_vec()));
        smask_dict.set("Subtype", Object::Name(b"Image".to_vec()));
        smask_dict.set("Width", Object::Integer(img_w as i64));
        smask_dict.set("Height", Object::Integer(img_h as i64));
        smask_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        smask_dict.set("BitsPerComponent", Object::Integer(8));
        let mut smask_stream = Stream::new(smask_dict, alpha_bytes);
        let _ = smask_stream.compress();
        Some(doc.add_object(Object::Stream(smask_stream)))
    } else {
        None
    };

    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(img_w as i64));
    img_dict.set("Height", Object::Integer(img_h as i64));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    if let Some(sid) = smask_id {
        img_dict.set("SMask", Object::Reference(sid));
    }
    let mut img_stream = Stream::new(img_dict, rgb_bytes);
    let _ = img_stream.compress();
    let img_xobj_id = doc.add_object(Object::Stream(img_stream));

    let frac = (scale_percent.clamp(2.0, 95.0)) / 100.0;
    let aspect = (img_h as f32) / (img_w as f32);

    for &page_id in pages.values() {
        let (pw, ph) = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"MediaBox").ok())
            .and_then(|mb| mb.as_array().ok())
            .and_then(|arr| {
                if arr.len() >= 4 {
                    let x0 = arr[0]
                        .as_float()
                        .or_else(|_| arr[0].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y0 = arr[1]
                        .as_float()
                        .or_else(|_| arr[1].as_i64().map(|v| v as f32))
                        .ok()?;
                    let x1 = arr[2]
                        .as_float()
                        .or_else(|_| arr[2].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y1 = arr[3]
                        .as_float()
                        .or_else(|_| arr[3].as_i64().map(|v| v as f32))
                        .ok()?;
                    Some(((x1 - x0).abs().max(72.0), (y1 - y0).abs().max(72.0)))
                } else {
                    None
                }
            })
            .unwrap_or((595.28, 841.89));

        let mut draw_w = pw * frac;
        let mut draw_h = draw_w * aspect;
        if draw_h > ph * 0.85 {
            draw_h = ph * 0.85;
            draw_w = draw_h / aspect;
        }
        let margin = 20.0f32;
        let (x, y) = match position {
            crate::settings::WatermarkPosition::TopLeft => (margin, ph - draw_h - margin),
            crate::settings::WatermarkPosition::TopCenter => {
                ((pw - draw_w) * 0.5, ph - draw_h - margin)
            }
            crate::settings::WatermarkPosition::TopRight => {
                (pw - draw_w - margin, ph - draw_h - margin)
            }
            crate::settings::WatermarkPosition::MiddleLeft => (margin, (ph - draw_h) * 0.5),
            crate::settings::WatermarkPosition::Center => {
                ((pw - draw_w) * 0.5, (ph - draw_h) * 0.5)
            }
            crate::settings::WatermarkPosition::MiddleRight => {
                (pw - draw_w - margin, (ph - draw_h) * 0.5)
            }
            crate::settings::WatermarkPosition::BottomLeft => (margin, margin),
            crate::settings::WatermarkPosition::BottomCenter => ((pw - draw_w) * 0.5, margin),
            crate::settings::WatermarkPosition::BottomRight
            | crate::settings::WatermarkPosition::Custom => (pw - draw_w - margin, margin),
        };

        let ops = format!(
            "q\n{:.2} 0 0 {:.2} {:.2} {:.2} cm\n/WandelLogoXObj Do\nQ\n",
            draw_w, draw_h, x, y
        );
        let stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            ops.into_bytes(),
        )));

        let existing_res_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Resources").ok())
            .and_then(|r| r.as_reference().ok());

        if let Some(res_id) = existing_res_ref {
            let xobj_ref = doc
                .get_object(res_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"XObject").ok())
                .and_then(|x| x.as_reference().ok());
            if let Some(xid) = xobj_ref {
                if let Ok(Ok(xdict)) = doc.get_object_mut(xid).map(|o| o.as_dict_mut()) {
                    xdict.set("WandelLogoXObj", Object::Reference(img_xobj_id));
                }
            } else if let Ok(Ok(rdict)) = doc.get_object_mut(res_id).map(|o| o.as_dict_mut()) {
                let mut xdict = rdict
                    .get(b"XObject")
                    .ok()
                    .and_then(|x| x.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                xdict.set("WandelLogoXObj", Object::Reference(img_xobj_id));
                rdict.set("XObject", Object::Dictionary(xdict));
            }
        } else if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let mut rdict = pdict
                .get(b"Resources")
                .ok()
                .and_then(|r| r.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut xdict = rdict
                .get(b"XObject")
                .ok()
                .and_then(|x| x.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            xdict.set("WandelLogoXObj", Object::Reference(img_xobj_id));
            rdict.set("XObject", Object::Dictionary(xdict));
            pdict.set("Resources", Object::Dictionary(rdict));
        }

        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let new_contents = match pdict.get(b"Contents").ok().cloned() {
                Some(Object::Array(mut arr)) => {
                    arr.push(Object::Reference(stream_id));
                    Object::Array(arr)
                }
                Some(other) => Object::Array(vec![other, Object::Reference(stream_id)]),
                None => Object::Reference(stream_id),
            };
            pdict.set("Contents", new_contents);
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save stamped PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((total, size))
}

/// Losslessly expands every page's `/MediaBox` (and `/CropBox` if present) by the specified
/// point margins (`left_pt`, `right_pt`, `top_pt`, `bottom_pt`), adding clean white binding
/// gutters or note-taking space without altering or re-encoding any page content.
pub fn add_pdf_margins(
    input: &Path,
    output: &Path,
    left_pt: f32,
    right_pt: f32,
    top_pt: f32,
    bottom_pt: f32,
) -> Result<(usize, u64)> {
    use lopdf::Object;

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let l = left_pt.clamp(0.0, 500.0);
    let r = right_pt.clamp(0.0, 500.0);
    let t = top_pt.clamp(0.0, 500.0);
    let b = bottom_pt.clamp(0.0, 500.0);

    let parse_box = |arr: &[Object]| -> Option<[f32; 4]> {
        if arr.len() < 4 {
            return None;
        }
        let get = |obj: &Object| -> Option<f32> {
            obj.as_float()
                .or_else(|_| obj.as_i64().map(|v| v as f32))
                .ok()
        };
        Some([get(&arr[0])?, get(&arr[1])?, get(&arr[2])?, get(&arr[3])?])
    };

    for &page_id in pages.values() {
        let media = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"MediaBox").ok())
            .and_then(|mb| mb.as_array().ok())
            .and_then(|arr| parse_box(arr))
            .unwrap_or([0.0, 0.0, 595.28, 841.89]);

        let new_media = vec![
            Object::Real(media[0] - l),
            Object::Real(media[1] - b),
            Object::Real(media[2] + r),
            Object::Real(media[3] + t),
        ];

        let new_crop = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"CropBox").ok())
            .and_then(|cb| cb.as_array().ok())
            .and_then(|arr| parse_box(arr))
            .map(|cb| {
                vec![
                    Object::Real(cb[0] - l),
                    Object::Real(cb[1] - b),
                    Object::Real(cb[2] + r),
                    Object::Real(cb[3] + t),
                ]
            });

        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            pdict.set("MediaBox", Object::Array(new_media));
            if let Some(cb) = new_crop {
                pdict.set("CropBox", Object::Array(cb));
            }
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save padded PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((total, size))
}

/// Losslessly stamps a crisp, scannable monochrome QR code onto every page of a PDF using an
/// embedded Flate-compressed 8-bit `DeviceGray` `/XObject` `/Image`, preserving all original
/// vector text, fonts, annotations, and hyperlinks.
pub fn stamp_pdf_qr(
    input: &Path,
    output: &Path,
    content: &str,
    size_pt: f32,
    position: crate::settings::WatermarkPosition,
) -> Result<(usize, u64)> {
    use lopdf::{Dictionary, Object, Stream};
    use qrcode::{Color, QrCode};

    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(WandelError::ImageEncode(
            "QR code content cannot be empty".into(),
        ));
    }

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let code = QrCode::new(trimmed.as_bytes())
        .map_err(|e| WandelError::ImageEncode(format!("Failed to encode QR code: {}", e)))?;
    let qr_side = code.width();
    let quiet = 4usize;
    let scale = 6usize;
    let total_mods = qr_side + quiet * 2;
    let px_side = total_mods * scale;

    let mut gray_bytes = vec![255u8; px_side * px_side];
    for my in 0..qr_side {
        for mx in 0..qr_side {
            if code[(mx, my)] == Color::Dark {
                let y0 = (my + quiet) * scale;
                let x0 = (mx + quiet) * scale;
                for dy in 0..scale {
                    let row_start = (y0 + dy) * px_side + x0;
                    for px in &mut gray_bytes[row_start..row_start + scale] {
                        *px = 0;
                    }
                }
            }
        }
    }

    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(px_side as i64));
    img_dict.set("Height", Object::Integer(px_side as i64));
    img_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    let mut img_stream = Stream::new(img_dict, gray_bytes);
    let _ = img_stream.compress();
    let qr_xobj_id = doc.add_object(Object::Stream(img_stream));

    let draw_sz = size_pt.clamp(36.0, 220.0);

    for &page_id in pages.values() {
        let (pw, ph) = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"MediaBox").ok())
            .and_then(|mb| mb.as_array().ok())
            .and_then(|arr| {
                if arr.len() >= 4 {
                    let x0 = arr[0]
                        .as_float()
                        .or_else(|_| arr[0].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y0 = arr[1]
                        .as_float()
                        .or_else(|_| arr[1].as_i64().map(|v| v as f32))
                        .ok()?;
                    let x1 = arr[2]
                        .as_float()
                        .or_else(|_| arr[2].as_i64().map(|v| v as f32))
                        .ok()?;
                    let y1 = arr[3]
                        .as_float()
                        .or_else(|_| arr[3].as_i64().map(|v| v as f32))
                        .ok()?;
                    Some(((x1 - x0).abs().max(72.0), (y1 - y0).abs().max(72.0)))
                } else {
                    None
                }
            })
            .unwrap_or((595.28, 841.89));

        let sz = draw_sz.min(pw * 0.45).min(ph * 0.45);
        let margin = 20.0f32;
        let (x, y) = match position {
            crate::settings::WatermarkPosition::TopLeft => (margin, ph - sz - margin),
            crate::settings::WatermarkPosition::TopCenter => ((pw - sz) * 0.5, ph - sz - margin),
            crate::settings::WatermarkPosition::TopRight => (pw - sz - margin, ph - sz - margin),
            crate::settings::WatermarkPosition::MiddleLeft => (margin, (ph - sz) * 0.5),
            crate::settings::WatermarkPosition::Center => ((pw - sz) * 0.5, (ph - sz) * 0.5),
            crate::settings::WatermarkPosition::MiddleRight => (pw - sz - margin, (ph - sz) * 0.5),
            crate::settings::WatermarkPosition::BottomLeft => (margin, margin),
            crate::settings::WatermarkPosition::BottomCenter => ((pw - sz) * 0.5, margin),
            crate::settings::WatermarkPosition::BottomRight
            | crate::settings::WatermarkPosition::Custom => (pw - sz - margin, margin),
        };

        let ops = format!(
            "q\n{:.2} 0 0 {:.2} {:.2} {:.2} cm\n/WandelQrXObj Do\nQ\n",
            sz, sz, x, y
        );
        let stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            ops.into_bytes(),
        )));

        let existing_res_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Resources").ok())
            .and_then(|r| r.as_reference().ok());

        if let Some(res_id) = existing_res_ref {
            let xobj_ref = doc
                .get_object(res_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"XObject").ok())
                .and_then(|x| x.as_reference().ok());
            if let Some(xid) = xobj_ref {
                if let Ok(Ok(xdict)) = doc.get_object_mut(xid).map(|o| o.as_dict_mut()) {
                    xdict.set("WandelQrXObj", Object::Reference(qr_xobj_id));
                }
            } else if let Ok(Ok(rdict)) = doc.get_object_mut(res_id).map(|o| o.as_dict_mut()) {
                let mut xdict = rdict
                    .get(b"XObject")
                    .ok()
                    .and_then(|x| x.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                xdict.set("WandelQrXObj", Object::Reference(qr_xobj_id));
                rdict.set("XObject", Object::Dictionary(xdict));
            }
        } else if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let mut rdict = pdict
                .get(b"Resources")
                .ok()
                .and_then(|r| r.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut xdict = rdict
                .get(b"XObject")
                .ok()
                .and_then(|x| x.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            xdict.set("WandelQrXObj", Object::Reference(qr_xobj_id));
            rdict.set("XObject", Object::Dictionary(xdict));
            pdict.set("Resources", Object::Dictionary(rdict));
        }

        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            let new_contents = match pdict.get(b"Contents").ok().cloned() {
                Some(Object::Array(mut arr)) => {
                    arr.push(Object::Reference(stream_id));
                    Object::Array(arr)
                }
                Some(other) => Object::Array(vec![other, Object::Reference(stream_id)]),
                None => Object::Reference(stream_id),
            };
            pdict.set("Contents", new_contents);
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save QR-stamped PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((total, size))
}

/// Losslessly strips all `/Annots` entries (sticky notes, review comments, highlights,
/// form widgets, and embedded URI links) from every page of a PDF without altering or
/// re-encoding any page text, fonts, or images.
/// Returns `(pages_processed, annotations_removed, output_bytes)`.
pub fn strip_pdf_annotations(input: &Path, output: &Path) -> Result<(usize, usize, u64)> {
    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let mut removed_count = 0usize;
    for &page_id in pages.values() {
        let count_on_page = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Annots").ok())
            .map(|ann| match ann {
                lopdf::Object::Array(arr) => arr.len(),
                lopdf::Object::Reference(rid) => doc
                    .get_object(*rid)
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .map(|arr| arr.len())
                    .unwrap_or(1),
                _ => 1,
            })
            .unwrap_or(0);

        if count_on_page > 0 {
            if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
                pdict.remove(b"Annots");
                removed_count += count_on_page;
            }
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save sanitized PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((total, removed_count, size))
}

/// Losslessly crops every page of a PDF to a normalized top-left-origin rectangle
/// `(x, y, width, height)` in `0.0..=1.0` by updating `/MediaBox` and `/CropBox` in PDF
/// coordinates, preserving all vector text, fonts, and hyperlinks without rasterization.
pub fn crop_pdf_box(
    input: &Path,
    output: &Path,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Result<(usize, u64)> {
    use lopdf::Object;

    let nx = x.clamp(0.0, 0.95);
    let ny = y.clamp(0.0, 0.95);
    let nw = width.clamp(0.05, 1.0 - nx);
    let nh = height.clamp(0.05, 1.0 - ny);

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let total = pages.len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let parse_box = |arr: &[Object]| -> Option<[f32; 4]> {
        if arr.len() < 4 {
            return None;
        }
        let get = |obj: &Object| -> Option<f32> {
            obj.as_float()
                .or_else(|_| obj.as_i64().map(|v| v as f32))
                .ok()
        };
        Some([get(&arr[0])?, get(&arr[1])?, get(&arr[2])?, get(&arr[3])?])
    };

    for &page_id in pages.values() {
        let base = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| {
                d.get(b"CropBox")
                    .ok()
                    .or_else(|| d.get(b"MediaBox").ok())
                    .and_then(|b| b.as_array().ok())
                    .and_then(|arr| parse_box(arr))
            })
            .unwrap_or([0.0, 0.0, 595.28, 841.89]);

        let pw = (base[2] - base[0]).abs().max(72.0);
        let ph = (base[3] - base[1]).abs().max(72.0);
        let left = base[0].min(base[2]);
        let bottom = base[1].min(base[3]);

        // Convert top-left normalized (nx, ny, nw, nh) into PDF bottom-left coordinates
        let new_x0 = left + pw * nx;
        let new_x1 = left + pw * (nx + nw);
        let new_y1 = bottom + ph * (1.0 - ny);
        let new_y0 = bottom + ph * (1.0 - ny - nh);

        let box_arr = vec![
            Object::Real(new_x0),
            Object::Real(new_y0),
            Object::Real(new_x1),
            Object::Real(new_y1),
        ];

        if let Ok(Ok(pdict)) = doc.get_object_mut(page_id).map(|o| o.as_dict_mut()) {
            pdict.set("CropBox", Object::Array(box_arr.clone()));
            pdict.set("MediaBox", Object::Array(box_arr));
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save cropped PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((total, size))
}

/// Losslessly splits a multi-page PDF into two separate PDFs: `odd_output` (1-based pages
/// 1, 3, 5...) and `even_output` (1-based pages 2, 4, 6...), preserving all vector text,
/// fonts, and hyperlinks. Returns `(odd_pages, even_pages, odd_bytes, even_bytes)`.
pub fn split_pdf_odd_even(
    input: &Path,
    odd_output: &Path,
    even_output: &Path,
) -> Result<(usize, usize, u64, u64)> {
    let doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let total = doc.get_pages().len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let odd_list: Vec<String> = (1..=total).step_by(2).map(|p| p.to_string()).collect();
    let even_list: Vec<String> = (2..=total).step_by(2).map(|p| p.to_string()).collect();

    let odd_bytes = if !odd_list.is_empty() {
        reorder_pdf_pages(input, odd_output, &odd_list.join(","))?
    } else {
        0
    };
    let even_bytes = if !even_list.is_empty() {
        reorder_pdf_pages(input, even_output, &even_list.join(","))?
    } else {
        0
    };

    Ok((odd_list.len(), even_list.len(), odd_bytes, even_bytes))
}

/// Losslessly duplicates every page of a PDF `copies` times (`2..=10`), either collated
/// (`1,2,3, 1,2,3`) or uncollated (`1,1, 2,2, 3,3`), preserving all vector text, fonts,
/// and hyperlinks. Returns `(output_page_count, output_bytes)`.
pub fn duplicate_pdf_pages(
    input: &Path,
    output: &Path,
    copies: usize,
    collate: bool,
) -> Result<(usize, u64)> {
    let doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let total = doc.get_pages().len();
    if total == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }
    let n = copies.clamp(2, 10);
    let mut plan = Vec::with_capacity(total * n);
    if collate {
        for _ in 0..n {
            for p in 1..=total {
                plan.push(PdfPagePlan {
                    page: p,
                    rotation_delta: 0,
                });
            }
        }
    } else {
        for p in 1..=total {
            for _ in 0..n {
                plan.push(PdfPagePlan {
                    page: p,
                    rotation_delta: 0,
                });
            }
        }
    }
    let bytes = organize_pdf_pages(input, output, &plan)?;
    Ok((plan.len(), bytes))
}

/// Losslessly sets document properties (`/Title`, `/Author`, `/Subject`, `/Keywords`) in a PDF's
/// `/Info` dictionary without altering or re-encoding any page content.
pub fn set_pdf_metadata(
    input: &Path,
    output: &Path,
    title: Option<&str>,
    author: Option<&str>,
    subject: Option<&str>,
    keywords: Option<&str>,
) -> Result<u64> {
    use lopdf::{Dictionary, Object, StringFormat};

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;

    let info_id = if let Some(id) = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| o.as_reference().ok())
    {
        id
    } else {
        let new_id = doc.add_object(Object::Dictionary(Dictionary::new()));
        doc.trailer.set("Info", Object::Reference(new_id));
        new_id
    };

    if let Ok(Ok(dict)) = doc.get_object_mut(info_id).map(|o| o.as_dict_mut()) {
        let set_str = |d: &mut Dictionary, key: &str, val: Option<&str>| {
            if let Some(v) = val {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    d.set(
                        key,
                        Object::String(trimmed.as_bytes().to_vec(), StringFormat::Literal),
                    );
                }
            }
        };
        set_str(dict, "Title", title);
        set_str(dict, "Author", author);
        set_str(dict, "Subject", subject);
        set_str(dict, "Keywords", keywords);
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save PDF metadata: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok(size)
}

/// Automatically detects blank (near-white) pages in parallel at 48 DPI via `hayro` + `rayon`
/// and losslessly deletes only those pages via `lopdf`, preserving vector text on all kept pages.
/// Returns `(kept_pages, removed_pages, output_bytes)`.
pub fn remove_blank_pdf_pages(
    input: &Path,
    output: &Path,
    white_threshold: f32,
) -> Result<(usize, usize, u64)> {
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let thresh = white_threshold.clamp(0.90, 0.9999);
    let scale = 48.0f32 / 72.0;

    let blank_flags: Result<Vec<bool>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let rgb = pixmap_to_dynamic_image(pixmap)?.to_rgb8();
            let total_px = (rgb.width() as usize) * (rgb.height() as usize);
            if total_px == 0 {
                return Ok(true);
            }
            let near_white = rgb
                .as_raw()
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|px| px[0] >= 245 && px[1] >= 245 && px[2] >= 245)
                .count();
            Ok((near_white as f32 / total_px as f32) >= thresh)
        })
        .collect();
    let blank_flags = blank_flags?;

    let delete_one_based: Vec<u32> = blank_flags
        .iter()
        .enumerate()
        .filter_map(|(idx, &is_blank)| is_blank.then_some((idx + 1) as u32))
        .collect();

    if delete_one_based.len() == total_pages {
        return Err(WandelError::InvalidSettings(
            "All pages appear blank; refusing to produce an empty PDF".into(),
        ));
    }

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    if !delete_one_based.is_empty() {
        doc.delete_pages(&delete_one_based);
        doc.prune_objects();
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save deblanked PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    let removed = delete_one_based.len();
    let kept = total_pages - removed;
    Ok((kept, removed, size))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSearchMatch {
    pub page: u32,
    pub occurrences: usize,
    pub snippet: String,
}

/// Searches a PDF offline for `query` and returns every matching page with occurrence count and context snippet.
pub fn search_pdf_text(
    input: &Path,
    query: &str,
    case_sensitive: bool,
) -> Result<Vec<PdfSearchMatch>> {
    let q = query.trim();
    if q.is_empty() {
        return Err(WandelError::InvalidSettings(
            "Search query cannot be empty".into(),
        ));
    }

    let pages = extract_pdf_text(input)?;
    let needle = if case_sensitive {
        q.to_string()
    } else {
        q.to_ascii_lowercase()
    };

    let mut matches = Vec::new();
    for (page_num, text) in pages {
        let hay = if case_sensitive {
            text.clone()
        } else {
            text.to_ascii_lowercase()
        };
        let count = hay.matches(&needle).count();
        if count > 0 {
            let snippet = if let Some(pos) = hay.find(&needle) {
                let start = text
                    .char_indices()
                    .take_while(|(i, _)| *i <= pos.saturating_sub(40))
                    .last()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                let end = text
                    .char_indices()
                    .find(|(i, _)| *i >= (pos + needle.len() + 60).min(text.len()))
                    .map(|(i, _)| i)
                    .unwrap_or(text.len());
                text[start..end].replace('\n', " ").trim().to_string()
            } else {
                String::new()
            };
            matches.push(PdfSearchMatch {
                page: page_num,
                occurrences: count,
                snippet,
            });
        }
    }
    Ok(matches)
}

/// Losslessly interleaves two PDFs (`odd_pdf` and `even_pdf`) for single-sided duplex scanner workflows.
/// When `reverse_even` is true, even pages are taken in reverse order (`O1, En, O2, En-1, ...`).
/// Returns `(total_pages, output_bytes)`.
pub fn interleave_pdfs(
    odd_pdf: &Path,
    even_pdf: &Path,
    reverse_even: bool,
    output: &Path,
) -> Result<(usize, u64)> {
    use lopdf::{Document, Object, ObjectId};
    use std::collections::BTreeMap;

    let mut doc_odd = Document::load(odd_pdf)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load odd PDF: {}", e)))?;
    let mut doc_even = Document::load(even_pdf)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load even PDF: {}", e)))?;

    let mut max_id = 1u32;
    doc_odd.renumber_objects_with(max_id);
    max_id = doc_odd.max_id + 1;
    doc_even.renumber_objects_with(max_id);

    let odd_ids: Vec<ObjectId> = doc_odd.get_pages().into_values().collect();
    let mut even_ids: Vec<ObjectId> = doc_even.get_pages().into_values().collect();
    if reverse_even {
        even_ids.reverse();
    }

    if odd_ids.is_empty() && even_ids.is_empty() {
        return Err(WandelError::ImageDecode(
            "Both input PDFs have no pages".into(),
        ));
    }

    let mut ordered_ids: Vec<ObjectId> = Vec::with_capacity(odd_ids.len() + even_ids.len());
    let max_len = odd_ids.len().max(even_ids.len());
    for i in 0..max_len {
        if let Some(&id) = odd_ids.get(i) {
            ordered_ids.push(id);
        }
        if let Some(&id) = even_ids.get(i) {
            ordered_ids.push(id);
        }
    }

    let mut all_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    for &id in &odd_ids {
        if let Ok(obj) = doc_odd.get_object(id) {
            all_pages.insert(id, obj.to_owned());
        }
    }
    for &id in &even_ids {
        if let Ok(obj) = doc_even.get_object(id) {
            all_pages.insert(id, obj.to_owned());
        }
    }

    let mut all_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    all_objects.extend(doc_odd.objects);
    all_objects.extend(doc_even.objects);

    let mut merged = Document::with_version("1.7");
    let mut catalog_object: Option<(ObjectId, Object)> = None;
    let mut pages_object: Option<(ObjectId, Object)> = None;

    for (object_id, object) in all_objects {
        match object.type_name().unwrap_or(b"") {
            b"Catalog" => {
                if catalog_object.is_none() {
                    catalog_object = Some((object_id, object));
                }
            }
            b"Pages" => {
                if let Ok(dictionary) = object.as_dict() {
                    let mut dictionary = dictionary.clone();
                    if let Some((_, ref existing)) = pages_object {
                        if let Ok(old_dict) = existing.as_dict() {
                            dictionary.extend(old_dict);
                        }
                    }
                    pages_object = Some((
                        pages_object.map(|(id, _)| id).unwrap_or(object_id),
                        Object::Dictionary(dictionary),
                    ));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                merged.objects.insert(object_id, object);
            }
        }
    }

    let (pages_id, pages_obj) = pages_object
        .ok_or_else(|| WandelError::ImageDecode("No Pages root found in input PDFs".into()))?;
    let (catalog_id, catalog_obj) = catalog_object
        .ok_or_else(|| WandelError::ImageDecode("No Catalog root found in input PDFs".into()))?;

    for &page_id in &ordered_ids {
        if let Some(mut page_obj) = all_pages.get(&page_id).cloned() {
            if let Ok(dict) = page_obj.as_dict_mut() {
                dict.set("Parent", pages_id);
            }
            merged.objects.insert(page_id, page_obj);
        }
    }

    if let Ok(mut pages_dict) = pages_obj.as_dict().cloned() {
        pages_dict.set("Count", ordered_ids.len() as u32);
        pages_dict.set(
            "Kids",
            ordered_ids
                .iter()
                .map(|&id| Object::Reference(id))
                .collect::<Vec<_>>(),
        );
        merged
            .objects
            .insert(pages_id, Object::Dictionary(pages_dict));
    }

    if let Ok(mut catalog_dict) = catalog_obj.as_dict().cloned() {
        catalog_dict.set("Pages", pages_id);
        catalog_dict.remove(b"Outlines");
        merged
            .objects
            .insert(catalog_id, Object::Dictionary(catalog_dict));
    }

    merged.trailer.set("Root", catalog_id);
    merged.max_id = merged.objects.len() as u32;
    merged.renumber_objects();
    merged.adjust_zero_pages();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    merged
        .save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save interleaved PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((ordered_ids.len(), size))
}

/// Losslessly auto-crops excess white outer margins on every page of a PDF.
///
/// Renders each page in parallel at 72 DPI via `hayro` to compute its tight non-white
/// content bounding box, then updates each page's `/CropBox` in `lopdf` with zero
/// re-rasterization (preserving selectable vector text and crisp graphics).
/// Returns `(cropped_pages, output_bytes)`.
pub fn crop_pdf_margins(input: &Path, output: &Path, margin_pt: f32) -> Result<(usize, u64)> {
    use lopdf::Object;
    use rayon::prelude::*;

    let raw_bytes = std::fs::read(input)?;
    let pdf = hayro::hayro_syntax::Pdf::new(Arc::new(raw_bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let page_count = pdf.pages().len();
    if page_count == 0 {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }

    let pad = margin_pt.clamp(0.0, 144.0);

    // Parallel bounding-box scan at 72 DPI (1 px == 1 PDF point)
    let crop_boxes: Vec<Option<[f32; 4]>> = (0..page_count)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf.pages().get(idx)?;
            let (pw, ph) = page.render_dimensions();
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: 1.0,
                    y_scale: 1.0,
                    bg_color: WHITE,
                },
            );
            let w = pixmap.width() as u32;
            let h = pixmap.height() as u32;
            if w == 0 || h == 0 {
                return None;
            }
            let mut min_x = w;
            let mut min_y = h;
            let mut max_x = 0u32;
            let mut max_y = 0u32;
            let mut found = false;

            for (i, px) in pixmap.data().iter().enumerate() {
                if px.r < 245 || px.g < 245 || px.b < 245 {
                    let x = (i as u32) % w;
                    let y = (i as u32) / w;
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
                return None;
            }

            let sx = pw / (w as f32);
            let sy = ph / (h as f32);
            let llx = (min_x as f32 * sx - pad).max(0.0);
            let urx = ((max_x + 1) as f32 * sx + pad).min(pw);
            let lly = (ph - (max_y + 1) as f32 * sy - pad).max(0.0);
            let ury = (ph - min_y as f32 * sy + pad).min(ph);

            if urx - llx >= 16.0 && ury - lly >= 16.0 {
                Some([llx, lly, urx, ury])
            } else {
                None
            }
        })
        .collect();

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let mut cropped_count = 0usize;

    for (idx, maybe_box) in crop_boxes.into_iter().enumerate() {
        let Some([llx, lly, urx, ury]) = maybe_box else {
            continue;
        };
        if let Some(&page_id) = pages.get(&((idx + 1) as u32)) {
            if let Ok(obj) = doc.get_object_mut(page_id) {
                if let Ok(dict) = obj.as_dict_mut() {
                    let rect = Object::Array(vec![
                        Object::Real(llx),
                        Object::Real(lly),
                        Object::Real(urx),
                        Object::Real(ury),
                    ]);
                    dict.set("CropBox", rect);
                    cropped_count += 1;
                }
            }
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save cropped PDF: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((cropped_count, size))
}

/// Losslessly splits a PDF into fixed-size multi-page chunks (e.g. every `pages_per_chunk` pages)
/// written as `<stem>_part01.pdf`, `<stem>_part02.pdf`, etc. in `output_dir`.
pub fn split_pdf_chunks(
    input: &Path,
    output_dir: &Path,
    pages_per_chunk: usize,
) -> Result<Vec<PathBuf>> {
    let chunk_size = pages_per_chunk.max(1);
    let doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let total_pages = doc.get_pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    std::fs::create_dir_all(output_dir)?;
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");

    let mut outputs = Vec::new();
    let mut chunk_idx = 1usize;
    let mut start = 1usize;
    while start <= total_pages {
        let end = (start + chunk_size - 1).min(total_pages);
        let spec = if start == end {
            format!("{}", start)
        } else {
            format!("{}-{}", start, end)
        };
        let out_path = output_dir.join(format!("{}_part{:02}.pdf", stem, chunk_idx));
        reorder_pdf_pages(input, &out_path, &spec)?;
        outputs.push(out_path);
        start = end + 1;
        chunk_idx += 1;
    }

    Ok(outputs)
}

/// Imposes up to 4 PDF pages per landscape sheet (`2x2` handout grid) in parallel.
/// Returns `(sheet_count, output_bytes)`.
pub fn convert_pdf_four_up(input: &Path, output: &Path, dpi: u16) -> Result<(usize, u64)> {
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;

    let rendered: Result<Vec<image::RgbImage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            Ok(pixmap_to_dynamic_image(pixmap)?.to_rgb8())
        })
        .collect();
    let rendered = rendered?;

    let gutter = (16.0 * scale).round().max(8.0) as u32;
    let margin = (18.0 * scale).round().max(10.0) as u32;

    let sheets: Result<Vec<PreparedPdfPage>> = rendered
        .chunks(4)
        .collect::<Vec<_>>()
        .into_par_iter()
        .map(|quad| {
            let slot_w = quad.iter().map(|im| im.width()).max().unwrap_or(1);
            let slot_h = quad.iter().map(|im| im.height()).max().unwrap_or(1);
            let sheet_w = margin * 2 + slot_w * 2 + gutter;
            let sheet_h = margin * 2 + slot_h * 2 + gutter;

            let mut canvas =
                image::RgbImage::from_pixel(sheet_w, sheet_h, image::Rgb([255, 255, 255]));
            let coords = [
                (margin, margin),
                (margin + slot_w + gutter, margin),
                (margin, margin + slot_h + gutter),
                (margin + slot_w + gutter, margin + slot_h + gutter),
            ];
            for (im, &(ox, oy)) in quad.iter().zip(coords.iter()) {
                image::imageops::overlay(&mut canvas, im, i64::from(ox), i64::from(oy));
            }

            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 84);
            enc.set_progressive(false);
            enc.encode(
                canvas.as_raw(),
                sheet_w as u16,
                sheet_h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("4-Up PDF JPEG error: {}", e)))?;

            Ok(PreparedPdfPage {
                jpeg_bytes,
                width_px: sheet_w,
                height_px: sheet_h,
            })
        })
        .collect();
    let sheets = sheets?;
    let sheet_count = sheets.len();

    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(sheet_count);
    let mut page_triples = Vec::with_capacity(sheet_count);

    for _ in &sheets {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    // Landscape A4 sheet points (842 x 595 pt) scaled to preserve canvas aspect ratio
    let pt_w = 842.0f32;
    let pt_h = 595.0f32;
    for (sheet, (p_id, img_id, content_id)) in sheets.iter().zip(page_triples) {
        let mut page = out_pdf.page(p_id);
        page.parent(page_tree_id);
        page.media_box(Rect::new(0.0, 0.0, pt_w, pt_h));
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &sheet.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(sheet.width_px as i32);
        img_xobj.height(sheet.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let aspect = sheet.width_px as f32 / sheet.height_px.max(1) as f32;
        let (draw_w, draw_h) = if aspect >= pt_w / pt_h {
            (pt_w, pt_w / aspect)
        } else {
            (pt_h * aspect, pt_h)
        };
        let dx = (pt_w - draw_w) * 0.5;
        let dy = (pt_h - draw_h) * 0.5;

        let mut content = Content::new();
        content.save_state();
        content.transform([draw_w, 0.0, 0.0, draw_h, dx, dy]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok((sheet_count, final_bytes.len() as u64))
}

/// Losslessly inserts a blank white page after every `after_every` pages (default 1 = after every page)
/// matching each preceding page's `MediaBox` for duplex printing or hand-written note sheets.
/// Returns `(total_output_pages, output_bytes)`.
pub fn insert_blank_pdf_pages(
    input: &Path,
    output: &Path,
    after_every: usize,
) -> Result<(usize, u64)> {
    use lopdf::Object;
    let step = after_every.max(1);
    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages_map = doc.get_pages();
    if pages_map.is_empty() {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let ordered_ids: Vec<lopdf::ObjectId> = pages_map.values().copied().collect();
    let pages_root_id = doc
        .catalog()
        .and_then(|cat| cat.get(b"Pages"))
        .and_then(|o| o.as_reference())
        .map_err(|e| WandelError::ImageDecode(format!("Missing PDF /Pages tree: {}", e)))?;

    let mut new_kids: Vec<Object> = Vec::with_capacity(ordered_ids.len() * 2);
    for (idx, page_id) in ordered_ids.iter().enumerate() {
        new_kids.push(Object::Reference(*page_id));

        if (idx + 1) % step == 0 {
            let media_box = doc
                .get_object(*page_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"MediaBox").ok())
                .cloned()
                .unwrap_or_else(|| {
                    Object::Array(vec![
                        Object::Real(0.0),
                        Object::Real(0.0),
                        Object::Real(595.0),
                        Object::Real(842.0),
                    ])
                });

            let mut blank_dict = lopdf::Dictionary::new();
            blank_dict.set("Type", Object::Name(b"Page".to_vec()));
            blank_dict.set("Parent", Object::Reference(pages_root_id));
            blank_dict.set("MediaBox", media_box);
            blank_dict.set("Resources", Object::Dictionary(lopdf::Dictionary::new()));
            let blank_id = doc.add_object(Object::Dictionary(blank_dict));
            new_kids.push(Object::Reference(blank_id));
        }
    }

    for &pid in &ordered_ids {
        if let Ok(obj) = doc.get_object_mut(pid) {
            if let Ok(dict) = obj.as_dict_mut() {
                dict.set("Parent", Object::Reference(pages_root_id));
            }
        }
    }

    let total_pages = new_kids.len();
    if let Ok(root_obj) = doc.get_object_mut(pages_root_id) {
        if let Ok(root_dict) = root_obj.as_dict_mut() {
            root_dict.set("Kids", Object::Array(new_kids));
            root_dict.set("Count", Object::Integer(total_pages as i64));
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save PDF with blanks: {}", e)))?;
    let size = std::fs::metadata(output)?.len();
    Ok((total_pages, size))
}

/// Generates a clean, pure-vector A4 Title / Cover page and prepends it losslessly to `input`.
/// Returns `(total_output_pages, output_bytes)`.
pub fn add_pdf_cover_page(
    input: &Path,
    output: &Path,
    title: &str,
    subtitle: Option<&str>,
    author: Option<&str>,
) -> Result<(usize, u64)> {
    use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};

    let clean_title = title.trim();
    if clean_title.is_empty() {
        return Err(WandelError::ImageEncode(
            "Cover page title cannot be empty".into(),
        ));
    }

    let sanitize_pdf_ascii = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii() && !c.is_control() {
                    c
                } else {
                    ' '
                }
            })
            .collect()
    };

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let page_id = Ref::new(3);
    let font_bold_id = Ref::new(4);
    let font_reg_id = Ref::new(5);
    let content_id = Ref::new(6);

    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id).kids([page_id]).count(1);

    let mut page = pdf.page(page_id);
    page.parent(page_tree_id);
    page.media_box(Rect::new(0.0, 0.0, 595.0, 842.0));
    page.contents(content_id);
    let mut resources = page.resources();
    let mut fonts = resources.fonts();
    fonts.pair(Name(b"F1"), font_bold_id);
    fonts.pair(Name(b"F2"), font_reg_id);
    fonts.finish();
    resources.finish();
    page.finish();

    pdf.type1_font(font_bold_id)
        .base_font(Name(b"Helvetica-Bold"));
    pdf.type1_font(font_reg_id).base_font(Name(b"Helvetica"));

    let mut content = Content::new();
    // Indigo accent header bar across top
    content.save_state();
    content.set_fill_rgb(0.31, 0.27, 0.90);
    content.rect(64.0, 620.0, 72.0, 6.0);
    content.fill_nonzero();
    content.restore_state();

    // Word-wrap title up to 28 chars per line
    let title_ascii = sanitize_pdf_ascii(clean_title);
    let mut title_lines: Vec<String> = Vec::new();
    let mut cur_line = String::new();
    for word in title_ascii.split_whitespace() {
        if !cur_line.is_empty() && cur_line.len() + 1 + word.len() > 28 {
            title_lines.push(cur_line);
            cur_line = word.to_string();
        } else {
            if !cur_line.is_empty() {
                cur_line.push(' ');
            }
            cur_line.push_str(word);
        }
    }
    if !cur_line.is_empty() {
        title_lines.push(cur_line);
    }

    content.begin_text();
    content.set_fill_rgb(0.09, 0.09, 0.11);
    content.set_font(Name(b"F1"), 32.0);
    let mut y = 568.0f32;
    for line in title_lines.iter().take(4) {
        content.set_text_matrix([1.0, 0.0, 0.0, 1.0, 64.0, y]);
        content.show(Str(line.as_bytes()));
        y -= 40.0;
    }
    if let Some(sub) = subtitle.map(str::trim).filter(|s| !s.is_empty()) {
        let sub_ascii = sanitize_pdf_ascii(sub);
        content.set_fill_rgb(0.32, 0.34, 0.40);
        content.set_font(Name(b"F2"), 16.0);
        content.set_text_matrix([1.0, 0.0, 0.0, 1.0, 64.0, (y - 12.0).max(200.0)]);
        content.show(Str(sub_ascii.as_bytes()));
    }
    if let Some(auth) = author.map(str::trim).filter(|s| !s.is_empty()) {
        let auth_ascii = sanitize_pdf_ascii(auth);
        content.set_fill_rgb(0.45, 0.47, 0.53);
        content.set_font(Name(b"F2"), 12.0);
        content.set_text_matrix([1.0, 0.0, 0.0, 1.0, 64.0, 84.0]);
        content.show(Str(auth_ascii.as_bytes()));
    }
    content.end_text();
    pdf.stream(content_id, &content.finish());

    let unique_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let cover_tmp = std::env::temp_dir().join(format!(
        "wandel_cover_{}_{}.pdf",
        std::process::id(),
        unique_ns
    ));
    std::fs::write(&cover_tmp, pdf.finish())?;

    let merged = merge_pdfs(&[cover_tmp.clone(), input.to_path_buf()], output);
    let _ = std::fs::remove_file(&cover_tmp);
    let bytes = merged?;
    let total_pages = inspect_pdf(output).0.unwrap_or(1) as usize;
    Ok((total_pages, bytes))
}

/// Renders all pages of a PDF in parallel and stitches them vertically into one continuous
/// scrolling PNG, WebP, or JPG image. Returns `(page_count, width, height, output_bytes)`.
pub fn convert_pdf_to_long_image(
    input: &Path,
    output: &Path,
    dpi: u16,
    gap_px: u32,
) -> Result<(usize, u32, u32, u64)> {
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF contains no pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;
    let rendered: Result<Vec<image::RgbImage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            Ok(pixmap_to_dynamic_image(pixmap)?.to_rgb8())
        })
        .collect();
    let rendered = rendered?;

    let gap = gap_px.min(200);
    let canvas_w = rendered.iter().map(|im| im.width()).max().unwrap_or(1);
    let canvas_h: u32 = rendered
        .iter()
        .map(|im| im.height())
        .sum::<u32>()
        .saturating_add(gap.saturating_mul(rendered.len().saturating_sub(1) as u32));

    let mut canvas = image::RgbImage::from_pixel(canvas_w, canvas_h, image::Rgb([255, 255, 255]));
    let mut y_cursor = 0i64;
    for im in &rendered {
        let ox = i64::from(canvas_w.saturating_sub(im.width()) / 2);
        image::imageops::overlay(&mut canvas, im, ox, y_cursor);
        y_cursor += i64::from(im.height()) + i64::from(gap);
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let ext = output
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    match ext.as_str() {
        "webp" => {
            let enc = webp::Encoder::from_rgb(canvas.as_raw(), canvas_w, canvas_h);
            std::fs::write(output, &*enc.encode(88.0))?;
        }
        "jpg" | "jpeg" => {
            let mut jpeg_bytes = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 90);
            enc.set_progressive(false);
            enc.encode(
                canvas.as_raw(),
                canvas_w as u16,
                canvas_h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| WandelError::ImageEncode(format!("PDF long JPG error: {}", e)))?;
            std::fs::write(output, jpeg_bytes)?;
        }
        _ => {
            DynamicImage::ImageRgb8(canvas)
                .save_with_format(output, image::ImageFormat::Png)
                .map_err(|e| WandelError::ImageEncode(format!("PDF long PNG error: {}", e)))?;
        }
    }
    let size = std::fs::metadata(output)?.len();
    Ok((total_pages, canvas_w, canvas_h, size))
}

/// Scans every page of a PDF in parallel (`hayro` + `rayon` + `rqrr`) and returns all embedded
/// QR codes found along with their 1-based page numbers and classified payload types.
pub fn scan_pdf_qr_codes(input: &Path, dpi: u16) -> Result<Vec<crate::settings::PdfQrHit>> {
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Ok(Vec::new());
    }

    let scale = f32::from(dpi.clamp(96, 240)) / 72.0;
    let per_page: Result<Vec<Vec<crate::settings::PdfQrHit>>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let gray = pixmap_to_dynamic_image(pixmap)?.to_luma8();
            let mut prepared = rqrr::PreparedImage::prepare(gray);
            let grids = prepared.detect_grids();
            let mut hits = Vec::new();
            for grid in grids {
                if let Ok((_meta, content)) = grid.decode() {
                    let kind = crate::image_engine::classify_qr_payload(&content);
                    hits.push(crate::settings::PdfQrHit {
                        page: idx + 1,
                        content,
                        kind,
                    });
                }
            }
            Ok(hits)
        })
        .collect();

    Ok(per_page?.into_iter().flatten().collect())
}

fn encode_rgb_as_pdf_page(rgb: &image::RgbImage, quality: u8) -> Result<PreparedPdfPage> {
    let (w, h) = rgb.dimensions();
    let mut jpeg_bytes = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, quality);
    enc.set_progressive(false);
    enc.encode(
        rgb.as_raw(),
        w as u16,
        h as u16,
        jpeg_encoder::ColorType::Rgb,
    )
    .map_err(|e| WandelError::ImageEncode(format!("PDF JPEG encode error: {}", e)))?;
    Ok(PreparedPdfPage {
        jpeg_bytes,
        width_px: w,
        height_px: h,
    })
}

fn write_prepared_pages_to_pdf(
    pages: &[PreparedPdfPage],
    scale: f32,
    output: &Path,
) -> Result<u64> {
    let mut out_pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut page_ids = Vec::with_capacity(pages.len());
    let mut page_triples = Vec::with_capacity(pages.len());

    for _ in pages {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    out_pdf.catalog(catalog_id).pages(page_tree_id);
    out_pdf
        .pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    let inv_scale = 1.0 / scale.max(0.1);
    for (page_data, (page_id, img_id, content_id)) in pages.iter().zip(page_triples) {
        let w = (page_data.width_px as f32) * inv_scale;
        let h = (page_data.height_px as f32) * inv_scale;
        let mut page = out_pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), img_id);
        page.finish();

        let mut img_xobj = out_pdf.image_xobject(img_id, &page_data.jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(page_data.width_px as i32);
        img_xobj.height(page_data.height_px as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        out_pdf.stream(content_id, &content.finish());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let final_bytes = out_pdf.finish();
    std::fs::write(output, &final_bytes)?;
    Ok(final_bytes.len() as u64)
}

fn render_hayro_page<'a>(
    doc: &'a HayroPdf,
    cache: &RenderCache<'a>,
    page_idx: usize,
    scale: f32,
) -> Result<image::RgbImage> {
    let page = doc
        .pages()
        .get(page_idx)
        .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
    let pixmap = hayro::render(
        page,
        cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    Ok(pixmap_to_dynamic_image(pixmap)?.to_rgb8())
}

/// Visually compares two PDFs page-by-page in parallel (`hayro` + `rayon`), highlights pixel-level
/// changes in vivid magenta over a dimmed grayscale page canvas, and writes a multi-page Diff PDF
/// directly in memory with zero temporary disk I/O.
pub fn compare_pdfs(
    pdf_a: &Path,
    pdf_b: &Path,
    output: &Path,
    dpi: u16,
    threshold: u8,
) -> Result<crate::settings::PdfDiffResult> {
    let bytes_a = Arc::new(std::fs::read(pdf_a)?);
    let bytes_b = Arc::new(std::fs::read(pdf_b)?);
    let doc_a = HayroPdf::new(Arc::clone(&bytes_a))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse first PDF: {:?}", e)))?;
    let doc_b = HayroPdf::new(Arc::clone(&bytes_b))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse second PDF: {:?}", e)))?;
    let count_a = doc_a.pages().len();
    let count_b = doc_b.pages().len();
    let total_pages = count_a.max(count_b);
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("Both PDFs have 0 pages".into()));
    }

    let scale = f32::from(dpi.clamp(72, 240)) / 72.0;
    let thresh = threshold.max(1);

    let rendered: Result<Vec<(crate::settings::PdfDiffPage, PreparedPdfPage)>> = (0..total_pages)
        .into_par_iter()
        .map_init(
            || (RenderCache::new(), RenderCache::new()),
            |(cache_a, cache_b), idx| {
                let img_a_opt = if idx < count_a {
                    Some(render_hayro_page(&doc_a, cache_a, idx, scale)?)
                } else {
                    None
                };
                let img_b_opt = if idx < count_b {
                    Some(render_hayro_page(&doc_b, cache_b, idx, scale)?)
                } else {
                    None
                };

                let (img_a, img_b) = match (img_a_opt, img_b_opt) {
                    (Some(a), Some(b)) => {
                        if a.dimensions() == b.dimensions() {
                            (a, b)
                        } else {
                            let resized = image::imageops::resize(
                                &b,
                                a.width(),
                                a.height(),
                                image::imageops::FilterType::Triangle,
                            );
                            (a, resized)
                        }
                    }
                    (Some(a), None) => {
                        let blank = image::RgbImage::from_pixel(
                            a.width(),
                            a.height(),
                            image::Rgb([255, 255, 255]),
                        );
                        (a, blank)
                    }
                    (None, Some(b)) => {
                        let blank = image::RgbImage::from_pixel(
                            b.width(),
                            b.height(),
                            image::Rgb([255, 255, 255]),
                        );
                        (blank, b)
                    }
                    (None, None) => unreachable!(),
                };

                let (w, h) = img_a.dimensions();
                let mut diff_img = image::RgbImage::new(w, h);
                let mut changed_pixels: u64 = 0;
                let total_pixels = u64::from(w) * u64::from(h);

                for (dst, (pa, pb)) in diff_img
                    .pixels_mut()
                    .zip(img_a.pixels().zip(img_b.pixels()))
                {
                    let dr = pa.0[0].abs_diff(pb.0[0]);
                    let dg = pa.0[1].abs_diff(pb.0[1]);
                    let db = pa.0[2].abs_diff(pb.0[2]);
                    if dr.max(dg).max(db) > thresh {
                        changed_pixels += 1;
                        dst.0 = [236, 72, 153];
                    } else {
                        let luma = (u16::from(pa.0[0]) * 30
                            + u16::from(pa.0[1]) * 59
                            + u16::from(pa.0[2]) * 11)
                            / 100;
                        let soft = ((luma + 255) / 2) as u8;
                        dst.0 = [soft, soft, soft];
                    }
                }

                let diff_percent = if total_pixels > 0 {
                    (changed_pixels as f32 / total_pixels as f32) * 100.0
                } else {
                    0.0
                };

                let prepared = encode_rgb_as_pdf_page(&diff_img, 88)?;
                Ok((
                    crate::settings::PdfDiffPage {
                        page: idx + 1,
                        changed_pixels,
                        total_pixels,
                        diff_percent,
                    },
                    prepared,
                ))
            },
        )
        .collect();

    let results = rendered?;
    let mut pages = Vec::with_capacity(results.len());
    let mut prepared_pages = Vec::with_capacity(results.len());
    let mut changed_pages = 0usize;
    let mut max_diff_percent = 0.0f32;

    for (stat, prep) in results {
        if stat.changed_pixels > 0 {
            changed_pages += 1;
        }
        if stat.diff_percent > max_diff_percent {
            max_diff_percent = stat.diff_percent;
        }
        pages.push(stat);
        prepared_pages.push(prep);
    }

    let output_bytes = write_prepared_pages_to_pdf(&prepared_pages, scale, output)?;

    Ok(crate::settings::PdfDiffResult {
        pages,
        changed_pages,
        max_diff_percent,
        output_bytes,
    })
}

/// Permanently redacts normalized rectangular regions on selected PDF pages by rasterizing
/// via `hayro` + `rayon`, burning solid opaque black pixels over the redacted boxes (destroying
/// underlying text completely), and writing a flattened PDF directly in memory.
pub fn redact_pdf_boxes(
    input: &Path,
    output: &Path,
    boxes: &[crate::settings::NormalizedCrop],
    pages_spec: &str,
    dpi: u16,
) -> Result<(usize, u64)> {
    if boxes.is_empty() {
        return Err(WandelError::ImageDecode(
            "At least one redaction box is required".into(),
        ));
    }
    let bytes = Arc::new(std::fs::read(input)?);
    let pdf = HayroPdf::new(Arc::clone(&bytes))
        .map_err(|e| WandelError::ImageDecode(format!("Failed to parse PDF: {:?}", e)))?;
    let total_pages = pdf.pages().len();
    if total_pages == 0 {
        return Err(WandelError::ImageDecode("PDF has 0 pages".into()));
    }

    let target_pages: std::collections::HashSet<usize> = if pages_spec.trim().is_empty() {
        (0..total_pages).collect()
    } else {
        parse_page_range(pages_spec, total_pages)
            .into_iter()
            .collect()
    };
    let scale = f32::from(dpi.clamp(96, 240)) / 72.0;

    let rendered: Result<Vec<PreparedPdfPage>> = (0..total_pages)
        .into_par_iter()
        .map_init(RenderCache::new, |cache, idx| {
            let page = pdf
                .pages()
                .get(idx)
                .ok_or_else(|| WandelError::ImageDecode("Page index out of bounds".into()))?;
            let pixmap = hayro::render(
                page,
                cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let mut rgb = pixmap_to_dynamic_image(pixmap)?.to_rgb8();
            if target_pages.contains(&idx) {
                let (w, h) = rgb.dimensions();
                for b in boxes {
                    let x0 = ((b.x.clamp(0.0, 1.0) * w as f32).floor() as u32).min(w);
                    let y0 = ((b.y.clamp(0.0, 1.0) * h as f32).floor() as u32).min(h);
                    let x1 = (((b.x + b.width).clamp(0.0, 1.0) * w as f32).ceil() as u32).min(w);
                    let y1 = (((b.y + b.height).clamp(0.0, 1.0) * h as f32).ceil() as u32).min(h);
                    for py in y0..y1 {
                        for px in x0..x1 {
                            rgb.put_pixel(px, py, image::Rgb([0, 0, 0]));
                        }
                    }
                }
            }
            encode_rgb_as_pdf_page(&rgb, 90)
        })
        .collect();

    let prepared_pages = rendered?;
    let out_bytes = write_prepared_pages_to_pdf(&prepared_pages, scale, output)?;
    Ok((target_pages.len(), out_bytes))
}

/// Extracts all clickable `/Annots` `/URI` hyperlinks and plain-text `http(s)://` / `mailto:` URLs
/// from every page of a PDF completely offline (deduplicated per page).
pub fn extract_pdf_links(input: &Path) -> Result<Vec<crate::settings::PdfLinkHit>> {
    let doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    let mut hits = Vec::new();
    let mut seen: std::collections::HashSet<(usize, String)> = std::collections::HashSet::new();

    for (&page_num, &page_id) in &pages {
        let p = page_num as usize;
        // 1. Inspect clickable /Annots -> /A -> /URI links
        if let Ok(page_dict) = doc.get_dictionary(page_id) {
            if let Ok(annots_obj) = page_dict.get(b"Annots") {
                let resolved_annots = match annots_obj {
                    lopdf::Object::Reference(r) => doc.get_object(*r).ok(),
                    other => Some(other),
                };
                if let Some(lopdf::Object::Array(arr)) = resolved_annots {
                    for item in arr {
                        let annot_dict = match item {
                            lopdf::Object::Reference(r) => doc.get_dictionary(*r).ok(),
                            lopdf::Object::Dictionary(d) => Some(d),
                            _ => None,
                        };
                        if let Some(ad) = annot_dict {
                            if let Ok(action_obj) = ad.get(b"A") {
                                let action_dict = match action_obj {
                                    lopdf::Object::Reference(r) => doc.get_dictionary(*r).ok(),
                                    lopdf::Object::Dictionary(d) => Some(d),
                                    _ => None,
                                };
                                if let Some(act) = action_dict {
                                    if let Ok(lopdf::Object::String(bytes, _)) = act.get(b"URI") {
                                        let url = String::from_utf8_lossy(bytes).trim().to_string();
                                        if !url.is_empty() && seen.insert((p, url.clone())) {
                                            hits.push(crate::settings::PdfLinkHit {
                                                page: p,
                                                url,
                                                source: "annotation".into(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Scan extracted page text for plain-text URLs
        if let Ok(text) = doc.extract_text(&[page_num]) {
            for token in text.split_whitespace() {
                let cleaned = token.trim_matches(|c: char| {
                    matches!(
                        c,
                        '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | ';' | '.'
                    )
                });
                if cleaned.starts_with("https://")
                    || cleaned.starts_with("http://")
                    || cleaned.starts_with("mailto:")
                {
                    let url = cleaned.to_string();
                    if seen.insert((p, url.clone())) {
                        hits.push(crate::settings::PdfLinkHit {
                            page: p,
                            url,
                            source: "text".into(),
                        });
                    }
                }
            }
        }
    }

    Ok(hits)
}

/// A clickable PDF outline / Table of Contents bookmark entry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfBookmark {
    pub level: u8,
    pub title: String,
    pub page: usize,
}

fn resolve_bookmark_page(
    doc: &lopdf::Document,
    item: &lopdf::Dictionary,
    page_id_to_num: &std::collections::HashMap<lopdf::ObjectId, usize>,
) -> Option<usize> {
    let dest_obj = if let Ok(d) = item.get(b"Dest") {
        Some(d)
    } else if let Ok(act_raw) = item.get(b"A") {
        let act_dict = match act_raw {
            lopdf::Object::Dictionary(d) => Some(d),
            lopdf::Object::Reference(r) => doc.get_object(*r).ok().and_then(|o| o.as_dict().ok()),
            _ => None,
        };
        act_dict.and_then(|d| d.get(b"D").ok())
    } else {
        None
    };

    let dest_resolved = match dest_obj? {
        lopdf::Object::Reference(r) => doc.get_object(*r).ok()?,
        other => other,
    };
    let arr = dest_resolved.as_array().ok()?;
    let first = arr.first()?;
    if let Ok(page_ref) = first.as_reference() {
        return page_id_to_num.get(&page_ref).copied();
    }
    if let Ok(idx) = first.as_i64() {
        return Some((idx.max(0) as usize) + 1);
    }
    None
}

fn walk_outline_node(
    doc: &lopdf::Document,
    node_id: lopdf::ObjectId,
    level: u8,
    page_id_to_num: &std::collections::HashMap<lopdf::ObjectId, usize>,
    visited: &mut std::collections::HashSet<lopdf::ObjectId>,
    out: &mut Vec<PdfBookmark>,
) {
    let mut current = Some(node_id);
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        let title = dict
            .get(b"Title")
            .ok()
            .and_then(|o| match o {
                lopdf::Object::String(bytes, _) => {
                    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
                        let u16s: Vec<u16> = bytes[2..]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|c| u16::from_be_bytes([c[0], c[1]]))
                            .collect();
                        Some(String::from_utf16_lossy(&u16s))
                    } else {
                        Some(String::from_utf8_lossy(bytes).into_owned())
                    }
                }
                _ => None,
            })
            .unwrap_or_default()
            .trim()
            .to_string();
        if !title.is_empty() {
            let page = resolve_bookmark_page(doc, dict, page_id_to_num).unwrap_or(1);
            out.push(PdfBookmark { level, title, page });
        }
        if let Ok(first_child) = dict.get(b"First").and_then(|o| o.as_reference()) {
            walk_outline_node(
                doc,
                first_child,
                level.saturating_add(1),
                page_id_to_num,
                visited,
                out,
            );
        }
        current = dict.get(b"Next").and_then(|o| o.as_reference()).ok();
    }
}

/// Extract all outline / Table of Contents bookmarks from a PDF offline in pure Rust.
pub fn extract_pdf_bookmarks(input: &Path) -> Result<Vec<PdfBookmark>> {
    let doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;

    let mut page_id_to_num = std::collections::HashMap::new();
    for (num, id) in doc.get_pages() {
        page_id_to_num.insert(id, num as usize);
    }

    let catalog = doc
        .catalog()
        .map_err(|e| WandelError::ImageDecode(format!("Missing PDF catalog: {}", e)))?;
    let Ok(outlines_ref) = catalog.get(b"Outlines").and_then(|o| o.as_reference()) else {
        return Ok(Vec::new());
    };
    let Ok(outlines_dict) = doc.get_object(outlines_ref).and_then(|o| o.as_dict()) else {
        return Ok(Vec::new());
    };
    let Ok(first_id) = outlines_dict.get(b"First").and_then(|o| o.as_reference()) else {
        return Ok(Vec::new());
    };

    let mut visited = std::collections::HashSet::new();
    let mut bookmarks = Vec::new();
    walk_outline_node(
        &doc,
        first_id,
        0,
        &page_id_to_num,
        &mut visited,
        &mut bookmarks,
    );
    Ok(bookmarks)
}

/// Losslessly write or replace the PDF `/Outlines` Table of Contents bookmarks without re-encoding pages.
/// Returns `(bookmark_count, output_bytes)`.
pub fn set_pdf_bookmarks(
    input: &Path,
    output: &Path,
    bookmarks: &[PdfBookmark],
) -> Result<(usize, u64)> {
    use lopdf::{Dictionary, Object, StringFormat};

    let mut doc = lopdf::Document::load(input)
        .map_err(|e| WandelError::ImageDecode(format!("Failed to load PDF: {}", e)))?;
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err(WandelError::ImageDecode("PDF has no pages".into()));
    }
    let page_count = pages.len();

    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|e| WandelError::ImageDecode(format!("Missing PDF Root catalog: {}", e)))?;

    if bookmarks.is_empty() {
        if let Ok(Object::Dictionary(cat)) = doc.get_object_mut(catalog_id) {
            cat.remove(b"Outlines");
        }
    } else {
        let outlines_id = doc.new_object_id();
        let mut item_ids = Vec::with_capacity(bookmarks.len());
        for _ in bookmarks {
            item_ids.push(doc.new_object_id());
        }

        for (i, bm) in bookmarks.iter().enumerate() {
            let target_page_num = (bm.page.clamp(1, page_count)) as u32;
            let page_id = *pages
                .get(&target_page_num)
                .or_else(|| pages.values().next())
                .unwrap();

            let mut item = Dictionary::new();
            item.set(
                "Title",
                Object::String(bm.title.as_bytes().to_vec(), StringFormat::Literal),
            );
            item.set("Parent", Object::Reference(outlines_id));
            if i > 0 {
                item.set("Prev", Object::Reference(item_ids[i - 1]));
            }
            if i + 1 < bookmarks.len() {
                item.set("Next", Object::Reference(item_ids[i + 1]));
            }
            item.set(
                "Dest",
                Object::Array(vec![
                    Object::Reference(page_id),
                    Object::Name(b"Fit".to_vec()),
                ]),
            );
            doc.objects.insert(item_ids[i], Object::Dictionary(item));
        }

        let mut outlines_dict = Dictionary::new();
        outlines_dict.set("Type", Object::Name(b"Outlines".to_vec()));
        outlines_dict.set("First", Object::Reference(item_ids[0]));
        outlines_dict.set("Last", Object::Reference(*item_ids.last().unwrap()));
        outlines_dict.set("Count", Object::Integer(bookmarks.len() as i64));
        doc.objects
            .insert(outlines_id, Object::Dictionary(outlines_dict));

        if let Ok(Object::Dictionary(cat)) = doc.get_object_mut(catalog_id) {
            cat.set("Outlines", Object::Reference(outlines_id));
            cat.set("PageMode", Object::Name(b"UseOutlines".to_vec()));
        }
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(output)
        .map_err(|e| WandelError::ImageEncode(format!("Failed to save bookmarked PDF: {}", e)))?;
    let bytes = std::fs::metadata(output)?.len();
    Ok((bookmarks.len(), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_page_ranges_and_ordered_specs() {
        assert_eq!(parse_page_range("", 4), vec![0, 1, 2, 3]);
        assert_eq!(parse_page_range("1-2,4", 5), vec![0, 1, 3]);
        assert_eq!(parse_page_range("all", 3), vec![0, 1, 2]);
        assert_eq!(parse_page_range("1", 0), Vec::<usize>::new());

        assert_eq!(parse_ordered_page_spec("3,1-2", 4), vec![2, 0, 1]);
        assert_eq!(parse_ordered_page_spec("3-1,2", 4), vec![2, 1, 0]);
        assert_eq!(parse_ordered_page_spec("all", 2), vec![0, 1]);
        assert_eq!(parse_ordered_page_spec("1", 0), Vec::<usize>::new());
    }
}
