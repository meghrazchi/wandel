use image::{DynamicImage, ImageBuffer, Rgba};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use wandel_core::{
    inspect_paths, probe_hardware, run_batch, AudioFormat, ConversionSettings, ImageFormat,
    ImageSettings, JobItem, MediaKind, ProgressEvent, ResizeMode, VideoFormat, VideoSettings,
    VideoTarget,
};

fn find_bin(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(name);
        if p.is_file()
            && Command::new(&p)
                .arg("-version")
                .output()
                .is_ok_and(|o| o.status.success())
        {
            return Some(p);
        }
    }
    None
}

#[test]
fn parallel_image_batch_and_svg_rasterization() {
    let dir = tempdir().unwrap();
    let mut input_paths = Vec::new();

    // Generate 12 PNGs (320x240)
    for idx in 0..12 {
        let p = dir.path().join(format!("photo_{:02}.png", idx));
        let img = ImageBuffer::from_fn(320, 240, |x, y| {
            Rgba([
                ((x + idx * 17) % 255) as u8,
                ((y + idx * 23) % 255) as u8,
                160,
                255,
            ])
        });
        DynamicImage::ImageRgba8(img).save(&p).unwrap();
        input_paths.push(p);
    }

    // Also create a test SVG
    let svg_path = dir.path().join("logo.svg");
    std::fs::write(
        &svg_path,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <rect width="100" height="100" fill="#4f46e5"/>
            <circle cx="50" cy="50" r="30" fill="#ffffff"/>
        </svg>"##,
    )
    .unwrap();
    input_paths.push(svg_path);

    let inspected = inspect_paths(&input_paths, None, None);
    assert_eq!(inspected.len(), 13);
    assert!(inspected.iter().all(|m| m.media_kind == MediaKind::Image));
    assert!(inspected.iter().all(|m| m.thumbnail_data_url.is_some()));

    let jobs: Vec<JobItem> = inspected
        .iter()
        .map(|m| JobItem {
            id: m.id.clone(),
            path: PathBuf::from(&m.path),
            media_kind: m.media_kind,
            duration_secs: m.duration_secs,
            width: m.width,
            height: m.height,
            relative_dir: m.relative_dir.clone(),
            image_override: None,
            video_override: None,
        })
        .collect();

    let settings = ConversionSettings {
        image: ImageSettings {
            format: ImageFormat::Webp,
            quality: 80,
            lossless: false,
            resize: ResizeMode::MaxDimensions {
                width: Some(160),
                height: None,
            },
            never_upscale: true,
            strip_metadata: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let events = Arc::new(Mutex::new(Vec::new()));
    let events_clone = Arc::clone(&events);
    let hw = probe_hardware(None, None);

    run_batch(
        jobs,
        &settings,
        &hw,
        None,
        Arc::new(AtomicBool::new(false)),
        move |ev| {
            events_clone.lock().unwrap().push(ev);
        },
    );

    let recorded = events.lock().unwrap();
    let finished = recorded.iter().find_map(|e| match e {
        ProgressEvent::BatchFinished {
            completed,
            failed,
            cancelled,
            total_duration_ms,
        } => Some((*completed, *failed, *cancelled, *total_duration_ms)),
        _ => None,
    });

    let (completed, failed, cancelled, total_ms) = finished.expect("BatchFinished event missing");
    println!(
        "Parallel batch of 13 images (12 PNG + 1 SVG -> WebP) finished in {} ms",
        total_ms
    );
    assert_eq!(completed, 13);
    assert_eq!(failed, 0);
    assert_eq!(cancelled, 0);

    // Check resized dimensions on one converted WebP
    let out_webp = dir.path().join("photo_00.webp");
    assert!(out_webp.exists());
    let (w, h) = image::image_dimensions(&out_webp).unwrap();
    assert_eq!((w, h), (160, 120));
}

#[test]
fn video_conversion_and_audio_extraction_pipeline() {
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        eprintln!("Skipping video test: ffmpeg not in PATH");
        return;
    };
    let ffprobe = find_bin("ffprobe");

    let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());
    assert!(hw.ffmpeg_available);
    println!(
        "Hardware probe: cores={}, gpu={:?}, h264={:?}, h265={:?}",
        hw.cpu_cores, hw.gpu_backend_name, hw.h264_hw_encoder, hw.h265_hw_encoder
    );

    let dir = tempdir().unwrap();
    let src_mp4 = dir.path().join("clip.mp4");

    // Generate a 1-second 320x240 test video with sine audio tone
    let status = Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=320x240:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&src_mp4)
        .status()
        .unwrap();
    assert!(status.success());

    let inspected = inspect_paths(
        std::slice::from_ref(&src_mp4),
        Some(&ffmpeg),
        ffprobe.as_deref(),
    );
    assert_eq!(inspected.len(), 1);
    assert_eq!(inspected[0].media_kind, MediaKind::Video);
    assert_eq!(inspected[0].width, Some(320));
    assert_eq!(inspected[0].height, Some(240));
    assert!(inspected[0].duration_secs.unwrap_or(0.0) > 0.5);

    // 1. Convert MP4 -> resized MP4 (H.264 with hardware accel if available)
    run_video_target(
        &inspected[0],
        VideoTarget::Video(VideoFormat::Mp4H264),
        ResizeMode::MaxDimensions {
            width: Some(160),
            height: None,
        },
        &hw,
        &ffmpeg,
        dir.path(),
    );

    // 2. Convert MP4 -> Animated GIF
    run_video_target(
        &inspected[0],
        VideoTarget::Video(VideoFormat::Gif),
        ResizeMode::Original,
        &hw,
        &ffmpeg,
        dir.path(),
    );

    // 3. Extract MP3 audio
    run_video_target(
        &inspected[0],
        VideoTarget::Audio(AudioFormat::Mp3),
        ResizeMode::Original,
        &hw,
        &ffmpeg,
        dir.path(),
    );

    // 4. Convert MP4 -> Animated WebP (v3.0)
    run_video_target(
        &inspected[0],
        VideoTarget::Video(VideoFormat::AnimatedWebp),
        ResizeMode::Original,
        &hw,
        &ffmpeg,
        dir.path(),
    );
}

#[test]
fn v3_image_transforms_and_target_size() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::AspectCrop;

    let dir = tempdir().unwrap();
    let src = dir.path().join("wide.png");
    let img = ImageBuffer::from_fn(200, 100, |x, y| {
        Rgba([(x % 255) as u8, ((y * 2) % 255) as u8, 120, 255])
    });
    DynamicImage::ImageRgba8(img).save(&src).unwrap();

    // Rotate 90° (100x200) + 1:1 center crop (100x100) + target <= 8 KB
    let dst = dir.path().join("transformed.jpg");
    let settings = ImageSettings {
        format: ImageFormat::Jpg,
        quality: 90,
        rotate: 90,
        flip_horizontal: true,
        crop_aspect: Some(AspectCrop::Square1x1),
        target_size_kb: Some(8),
        ..Default::default()
    };
    let bytes = convert_image(&src, &dst, &settings, None).unwrap();
    assert!(bytes > 0 && bytes <= 8 * 1024);
    let (w, h) = image::image_dimensions(&dst).unwrap();
    assert_eq!((w, h), (100, 100));
}

#[test]
fn v4_watermark_and_per_file_override() {
    use wandel_core::{WatermarkPosition, WatermarkSettings};

    let dir = tempdir().unwrap();
    let src = dir.path().join("base.png");
    let logo = dir.path().join("logo.png");

    let base_img = ImageBuffer::from_fn(200, 200, |_, _| Rgba([30, 30, 40, 255]));
    DynamicImage::ImageRgba8(base_img).save(&src).unwrap();

    let wm_img = ImageBuffer::from_fn(40, 40, |_, _| Rgba([255, 255, 255, 200]));
    DynamicImage::ImageRgba8(wm_img).save(&logo).unwrap();

    let override_settings = ImageSettings {
        format: ImageFormat::Png,
        watermark: Some(WatermarkSettings {
            image_path: logo,
            opacity: 0.8,
            scale_percent: 25.0,
            margin_px: 10,
            position: WatermarkPosition::BottomRight,
            custom_x: None,
            custom_y: None,
        }),
        ..Default::default()
    };

    let jobs = vec![JobItem {
        id: "override-job".into(),
        path: src.clone(),
        media_kind: MediaKind::Image,
        duration_secs: None,
        width: Some(200),
        height: Some(200),
        relative_dir: None,
        image_override: Some(override_settings),
        video_override: None,
    }];

    // Global setting is JPG, but per-file override forces PNG + watermark
    let global = ConversionSettings {
        image: ImageSettings {
            format: ImageFormat::Jpg,
            ..Default::default()
        },
        ..Default::default()
    };

    let out_path = Arc::new(Mutex::new(None::<String>));
    let out_clone = Arc::clone(&out_path);
    let hw = probe_hardware(None, None);

    run_batch(
        jobs,
        &global,
        &hw,
        None,
        Arc::new(AtomicBool::new(false)),
        move |ev| {
            if let ProgressEvent::FileCompleted { output_path, .. } = ev {
                *out_clone.lock().unwrap() = Some(output_path);
            }
        },
    );

    let out = out_path
        .lock()
        .unwrap()
        .clone()
        .expect("Expected FileCompleted");
    assert!(
        out.ends_with(".png"),
        "Per-file override should produce PNG, got {}",
        out
    );
    // Verify bottom-right watermark blended onto dark base
    let result_img = image::open(&out).unwrap().to_rgba8();
    let px = result_img.get_pixel(170, 170);
    assert!(
        px[0] > 100,
        "Expected brightened watermark pixel, got {:?}",
        px
    );
}

#[test]
fn v5_merge_images_to_pdf_and_text_watermark() {
    use wandel_core::{merge_images_to_pdf, PdfPageFit, TextWatermarkSettings, WatermarkPosition};

    let dir = tempdir().unwrap();
    let p1 = dir.path().join("page1.png");
    let p2 = dir.path().join("page2.png");

    let img1 = ImageBuffer::from_fn(240, 160, |x, y| {
        Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255])
    });
    let img2 = ImageBuffer::from_fn(160, 240, |x, y| {
        Rgba([200, (x % 255) as u8, (y % 255) as u8, 255])
    });
    DynamicImage::ImageRgba8(img1).save(&p1).unwrap();
    DynamicImage::ImageRgba8(img2).save(&p2).unwrap();

    let out_pdf = dir.path().join("bundle.pdf");
    let settings = ImageSettings {
        quality: 80,
        grayscale: true,
        sharpen: true,
        text_watermark: Some(TextWatermarkSettings {
            text: "Wandel v5".into(),
            font_size_percent: 6.0,
            color: "#ffffff".into(),
            opacity: 0.8,
            margin_px: 12,
            position: WatermarkPosition::BottomRight,
            tiled: false,
            custom_x: None,
            custom_y: None,
        }),
        ..Default::default()
    };

    let bytes = merge_images_to_pdf(&[p1, p2], &out_pdf, &settings, PdfPageFit::A4, None).unwrap();
    assert!(
        bytes > 500,
        "Expected non-trivial PDF output, got {} bytes",
        bytes
    );
    let raw = std::fs::read(&out_pdf).unwrap();
    assert!(
        raw.starts_with(b"%PDF-"),
        "Output should have valid PDF header"
    );
}

#[test]
fn v6_pdf_to_images_and_transparent_bg_fill() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{merge_images_to_pdf, PdfPageFit, PdfSettings};

    let dir = tempdir().unwrap();

    // 1. Create a 2-page PDF, inspect it, and extract both pages to WebP via pure-Rust hayro
    let p1 = dir.path().join("src1.png");
    let p2 = dir.path().join("src2.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(200, 150, |_, _| {
        Rgba([40, 100, 220, 255])
    }))
    .save(&p1)
    .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(200, 150, |_, _| {
        Rgba([220, 80, 60, 255])
    }))
    .save(&p2)
    .unwrap();

    let pdf_path = dir.path().join("sample.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &pdf_path,
        &ImageSettings::default(),
        PdfPageFit::FitToImage,
        None,
    )
    .unwrap();

    let inspected = inspect_paths(std::slice::from_ref(&pdf_path), None, None);
    assert_eq!(inspected.len(), 1);
    assert_eq!(inspected[0].media_kind, MediaKind::Pdf);
    assert_eq!(inspected[0].page_count, Some(2));
    assert!(inspected[0].thumbnail_data_url.is_some());

    let jobs = vec![JobItem {
        id: inspected[0].id.clone(),
        path: pdf_path.clone(),
        media_kind: MediaKind::Pdf,
        duration_secs: None,
        width: inspected[0].width,
        height: inspected[0].height,
        relative_dir: None,
        image_override: None,
        video_override: None,
    }];

    let settings = ConversionSettings {
        image: ImageSettings {
            format: ImageFormat::Webp,
            quality: 85,
            ..Default::default()
        },
        pdf: PdfSettings {
            dpi: 150,
            page_range: "1-2".into(),
        },
        ..Default::default()
    };

    let hw = probe_hardware(None, None);
    let completed = Arc::new(Mutex::new(0usize));
    let completed_ref = Arc::clone(&completed);
    run_batch(
        jobs,
        &settings,
        &hw,
        None,
        Arc::new(AtomicBool::new(false)),
        move |ev| {
            if let ProgressEvent::FileCompleted { .. } = ev {
                *completed_ref.lock().unwrap() += 1;
            }
            if let ProgressEvent::FileFailed { error, .. } = ev {
                panic!("PDF-to-Images failed: {}", error);
            }
        },
    );
    assert_eq!(*completed.lock().unwrap(), 1);
    assert!(dir.path().join("sample_page_001.webp").exists());
    assert!(dir.path().join("sample_page_002.webp").exists());

    // 2. Test transparent PNG -> JPG with white #ffffff background fill + color adjustments
    let trans_png = dir.path().join("transparent.png");
    let out_jpg = dir.path().join("flattened.jpg");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(40, 40, |_, _| Rgba([0, 0, 0, 0])))
        .save(&trans_png)
        .unwrap();

    let jpg_settings = ImageSettings {
        format: ImageFormat::Jpg,
        quality: 95,
        background_hex: Some("#ffffff".into()),
        brightness: 5,
        contrast: 5.0,
        saturation: 10.0,
        ..Default::default()
    };
    convert_image(&trans_png, &out_jpg, &jpg_settings, None).unwrap();
    let flattened = image::open(&out_jpg).unwrap().to_rgb8();
    let px = flattened.get_pixel(20, 20);
    assert!(
        px[0] > 240 && px[1] > 240 && px[2] > 240,
        "Expected white fill, got {:?}",
        px
    );
}

#[test]
fn v7_rounded_corners_padding_icon_pack_and_metadata() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{generate_icon_pack, inspect_detailed_metadata, AspectCrop};

    let dir = tempdir().unwrap();
    let src = dir.path().join("rect.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(200, 100, |_, _| {
        Rgba([60, 120, 240, 255])
    }))
    .save(&src)
    .unwrap();

    // 1. Pad 200x100 -> 1:1 (200x200) + 50% rounded corners (circle)
    let out_png = dir.path().join("padded_circle.png");
    let settings = ImageSettings {
        format: ImageFormat::Png,
        pad_aspect: Some(AspectCrop::Square1x1),
        corner_radius_percent: 50.0,
        background_hex: Some("#ffffff".into()),
        ..Default::default()
    };
    convert_image(&src, &out_png, &settings, None).unwrap();
    let out_img = image::open(&out_png).unwrap().to_rgba8();
    assert_eq!(out_img.dimensions(), (200, 200));
    // Corner pixel (0,0) must be transparent due to 50% corner radius
    assert_eq!(out_img.get_pixel(0, 0)[3], 0);
    // Center pixel must be opaque
    assert_eq!(out_img.get_pixel(100, 100)[3], 255);

    // 2. Icon Pack generator
    let pack_dir = dir.path().join("icons");
    let files = generate_icon_pack(&src, &pack_dir, None).unwrap();
    assert_eq!(files.len(), 7);
    assert!(pack_dir.join("favicon.ico").exists());
    assert!(pack_dir.join("apple-touch-icon.png").exists());
    assert!(pack_dir.join("icon-512.png").exists());
    assert!(pack_dir.join("site.webmanifest").exists());

    // 3. Detailed Metadata Inspector
    let meta = inspect_detailed_metadata(&src, None).unwrap();
    assert_eq!(meta.file_name, "rect.png");
    assert!(!meta.has_gps_warning);
    assert!(meta
        .entries
        .iter()
        .any(|e| e.label == "Dimensions" && e.value == "200 × 100 px"));
}

#[test]
fn v8_contact_sheet_zip_bundle_and_video_merge() {
    use wandel_core::{
        bundle_files_to_zip, create_contact_sheet, merge_videos, ContactSheetOptions,
    };

    let dir = tempdir().unwrap();

    // 1. Contact Sheet Grid (4 tiles -> 2x2 grid)
    let mut tile_paths = Vec::new();
    for i in 0..4 {
        let p = dir.path().join(format!("tile_{}.png", i));
        DynamicImage::ImageRgba8(ImageBuffer::from_fn(120, 90, |_, _| {
            Rgba([(i * 60) as u8, 120, 220, 255])
        }))
        .save(&p)
        .unwrap();
        tile_paths.push(p);
    }

    let grid_out = dir.path().join("contact_sheet.png");
    let opts = ContactSheetOptions {
        columns: 2,
        cell_size: 100,
        gap_px: 10,
        background_hex: "#18181b".into(),
        show_labels: false,
    };
    let grid_bytes = create_contact_sheet(
        &tile_paths,
        &grid_out,
        &opts,
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(grid_bytes > 0);
    // 2 cols * 100 + 3 gaps * 10 = 230
    assert_eq!(image::image_dimensions(&grid_out).unwrap(), (230, 230));

    // 2. Pure-Rust ZIP archive bundle
    let zip_out = dir.path().join("bundle.zip");
    let zip_bytes = bundle_files_to_zip(&tile_paths, &zip_out).unwrap();
    assert!(zip_bytes > 100);
    let zip_header = std::fs::read(&zip_out).unwrap();
    assert_eq!(&zip_header[0..2], b"PK");

    // 3. Video Merge (if ffmpeg available)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let ffprobe = find_bin("ffprobe");
        let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());
        let v1 = dir.path().join("v1.mp4");
        let v2 = dir.path().join("v2.mp4");
        for (vp, color) in [(&v1, "blue"), (&v2, "red")] {
            let st = Command::new(&ffmpeg)
                .args([
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=c={}:s=320x240:d=0.5", color),
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(vp)
                .status()
                .unwrap();
            assert!(st.success());
        }
        let merged = dir.path().join("merged.mp4");
        let merged_bytes =
            merge_videos(&[v1, v2], &merged, &VideoSettings::default(), &hw, &ffmpeg).unwrap();
        assert!(merged_bytes > 1000);
    }
}

#[test]
fn v9_pdf_merge_split_dhash_dedupe_and_custom_crop() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        find_duplicate_images, inspect_pdf, merge_images_to_pdf, merge_pdfs, split_pdf,
        NormalizedCrop, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Custom visual normalized crop (middle 50% of 200x100 -> 100x50)
    let img_a = dir.path().join("a.png");
    let img_a_dup = dir.path().join("a_copy.png");
    let img_b = dir.path().join("b.png");

    let pattern_a = ImageBuffer::from_fn(200, 100, |x, y| {
        Rgba([(x % 255) as u8, ((y * 2) % 255) as u8, 120, 255])
    });
    let pattern_b = ImageBuffer::from_fn(200, 100, |x, y| {
        let v = if (x / 20 + y / 20) % 2 == 0 { 250 } else { 10 };
        Rgba([v, v, v, 255])
    });
    DynamicImage::ImageRgba8(pattern_a.clone())
        .save(&img_a)
        .unwrap();
    DynamicImage::ImageRgba8(pattern_a)
        .save(&img_a_dup)
        .unwrap();
    DynamicImage::ImageRgba8(pattern_b).save(&img_b).unwrap();

    let cropped = dir.path().join("cropped.png");
    convert_image(
        &img_a,
        &cropped,
        &ImageSettings {
            format: ImageFormat::Png,
            custom_crop: Some(NormalizedCrop {
                x: 0.25,
                y: 0.25,
                width: 0.5,
                height: 0.5,
            }),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(image::image_dimensions(&cropped).unwrap(), (100, 50));

    // 2. Perceptual dHash duplicate finder
    let groups = find_duplicate_images(&[img_a.clone(), img_a_dup.clone(), img_b.clone()], 5, None);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].duplicates.len(), 1);

    // 3. Pure-Rust PDF merge & split
    let pdf1 = dir.path().join("doc1.pdf");
    let pdf2 = dir.path().join("doc2.pdf");
    merge_images_to_pdf(
        std::slice::from_ref(&img_a),
        &pdf1,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    merge_images_to_pdf(
        &[img_a, img_b],
        &pdf2,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let merged_pdf = dir.path().join("merged.pdf");
    merge_pdfs(&[pdf1, pdf2], &merged_pdf).unwrap();
    let (merged_pages, _, _, _) = inspect_pdf(&merged_pdf);
    assert_eq!(merged_pages, Some(3));

    let split_out = dir.path().join("split.pdf");
    split_pdf(&merged_pdf, "1,3", &split_out).unwrap();
    let (split_pages, _, _, _) = inspect_pdf(&split_out);
    assert_eq!(split_pages, Some(2));
}

#[test]
fn v10_pdf_compress_palette_qr_and_audio_merge() {
    use wandel_core::{
        compress_pdf, extract_color_palette, generate_qr_svg, inspect_pdf, merge_audio,
        merge_images_to_pdf, save_qr_code, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Dominant Color Palette Extractor
    let img_path = dir.path().join("brand.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(120, 120, |x, _| {
        if x < 60 {
            Rgba([79, 70, 229, 255]) // Indigo
        } else {
            Rgba([16, 185, 129, 255]) // Emerald
        }
    }))
    .save(&img_path)
    .unwrap();

    let swatches = extract_color_palette(&img_path, 4, None).unwrap();
    assert!(!swatches.is_empty());
    assert!(swatches[0].hex.starts_with('#'));

    // 2. Pure-Rust QR Code SVG & PNG
    let svg = generate_qr_svg("https://wandel.app", "#000000", "#ffffff").unwrap();
    assert!(svg.contains("<svg"));
    let qr_png = dir.path().join("qr.png");
    let qr_bytes = save_qr_code("https://wandel.app", "#4f46e5", "#ffffff", 256, &qr_png).unwrap();
    assert!(qr_bytes > 200);
    assert_eq!(image::image_dimensions(&qr_png).unwrap(), (256, 256));

    // 3. Pure-Rust PDF Compress
    let src_pdf = dir.path().join("src.pdf");
    merge_images_to_pdf(
        &[img_path],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let comp_pdf = dir.path().join("compressed.pdf");
    let comp_bytes = compress_pdf(&src_pdf, &comp_pdf, 100, 65).unwrap();
    assert!(comp_bytes > 200);
    assert_eq!(inspect_pdf(&comp_pdf).0, Some(1));

    // 4. Audio Merge (if ffmpeg available)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let a1 = dir.path().join("a1.wav");
        let a2 = dir.path().join("a2.wav");
        for (ap, freq) in [(&a1, 440), (&a2, 660)] {
            let st = Command::new(&ffmpeg)
                .args([
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("sine=frequency={}:duration=0.4", freq),
                ])
                .arg(ap)
                .status()
                .unwrap();
            assert!(st.success());
        }
        let merged_mp3 = dir.path().join("merged.mp3");
        let bytes =
            merge_audio(&[a1, a2], &merged_mp3, &VideoSettings::default(), &ffmpeg).unwrap();
        assert!(bytes > 1000);
    }
}

#[test]
fn v11_filters_data_url_and_video_storyboard() {
    use wandel_core::{create_video_storyboard, export_image_data_url};

    let dir = tempdir().unwrap();

    // 1. Blur + Pixelate + Vignette + Base64 Data URL export
    let src = dir.path().join("photo.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(120, 120, |x, y| {
        Rgba([(x * 2) as u8, (y * 2) as u8, 200, 255])
    }))
    .save(&src)
    .unwrap();

    let settings = ImageSettings {
        format: ImageFormat::Webp,
        quality: 80,
        blur_sigma: 1.5,
        pixelate_block: 4,
        vignette_strength: 0.5,
        ..Default::default()
    };
    let exported = export_image_data_url(&src, &settings, None).unwrap();
    assert!(exported.data_url.starts_with("data:image/webp;base64,"));
    assert_eq!((exported.width, exported.height), (120, 120));
    assert!(exported.bytes > 100);

    // 2. Video Storyboard (3x3 contact sheet from a 1s synthetic clip)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let ffprobe = find_bin("ffprobe");
        let clip = dir.path().join("clip.mp4");
        let st = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=1:size=320x240:rate=24",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(st.success());

        let sb = dir.path().join("storyboard.png");
        let sb_bytes =
            create_video_storyboard(&clip, &sb, 4, 2, &ffmpeg, ffprobe.as_deref()).unwrap();
        assert!(sb_bytes > 500);
        assert!(sb.exists());
    }
}

#[test]
fn v12_screenshot_frame_shadow_srcset_and_boomerang() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{generate_responsive_set, FrameGradient, VideoPlaybackMode};

    let dir = tempdir().unwrap();

    // 1. Screenshot Gradient Frame + Soft Drop Shadow + Rounded Corners
    let src = dir.path().join("shot.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(800, 500, |x, y| {
        Rgba([(x % 255) as u8, (y % 255) as u8, 220, 255])
    }))
    .save(&src)
    .unwrap();

    let framed = dir.path().join("framed.png");
    convert_image(
        &src,
        &framed,
        &ImageSettings {
            format: ImageFormat::Png,
            corner_radius_percent: 6.0,
            frame_padding_px: 40,
            frame_gradient: FrameGradient::Indigo,
            drop_shadow: true,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    // 800 + 2*40 = 880, 500 + 2*40 = 580
    assert_eq!(image::image_dimensions(&framed).unwrap(), (880, 580));

    // 2. Responsive Web srcset generator (320w, 640w, 800w + snippet.html)
    let srcset_dir = dir.path().join("srcset");
    let res = generate_responsive_set(
        &src,
        &srcset_dir,
        &ImageSettings {
            format: ImageFormat::Webp,
            quality: 80,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(res.files.len(), 4); // 320w, 640w, 800w, snippet.html
    assert!(res.html_snippet.contains("srcset="));
    assert!(res.html_snippet.contains("320w"));

    // 3. Video Boomerang loop (if ffmpeg available)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let ffprobe = find_bin("ffprobe");
        let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());
        let clip = dir.path().join("clip.mp4");
        let st = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=0.5:size=320x240:rate=24",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(st.success());

        let boom_out = dir.path().join("boomerang.mp4");
        let settings = VideoSettings {
            playback_mode: VideoPlaybackMode::Boomerang,
            use_hardware_accel: false,
            ..Default::default()
        };
        let bytes = wandel_core::video_engine::convert_video(
            &clip,
            &boom_out,
            &settings,
            Some(0.5),
            &hw,
            &ffmpeg,
            2,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(bytes > 1000);
    }
}

#[test]
fn v13_auto_trim_pdf_rotate_reorder_and_video_reframe() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, reorder_pdf_pages, rotate_pdf_pages, PdfPageFit,
        VideoAspectReframe,
    };

    let dir = tempdir().unwrap();

    // 1. Auto-Trim Solid White Border (200x160 with 30px white margin -> 140x100)
    let bordered_solid = dir.path().join("solid_border.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(200, 160, |x, y| {
        if (30..170).contains(&x) && (30..130).contains(&y) {
            Rgba([40, 120, 240, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    }))
    .save(&bordered_solid)
    .unwrap();

    let trimmed_solid = dir.path().join("trimmed_solid.png");
    convert_image(
        &bordered_solid,
        &trimmed_solid,
        &ImageSettings {
            format: ImageFormat::Png,
            auto_trim_border: true,
            auto_trim_tolerance: 12,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(image::image_dimensions(&trimmed_solid).unwrap(), (140, 100));

    // 2. Auto-Trim Transparent Border (120x120 with 20px transparent margin -> 80x80)
    let bordered_alpha = dir.path().join("alpha_border.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(120, 120, |x, y| {
        if (20..100).contains(&x) && (20..100).contains(&y) {
            Rgba([220, 60, 90, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    }))
    .save(&bordered_alpha)
    .unwrap();

    let trimmed_alpha = dir.path().join("trimmed_alpha.png");
    convert_image(
        &bordered_alpha,
        &trimmed_alpha,
        &ImageSettings {
            format: ImageFormat::Png,
            auto_trim_border: true,
            auto_trim_tolerance: 8,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(image::image_dimensions(&trimmed_alpha).unwrap(), (80, 80));

    // 3. Lossless PDF Rotate & Reorder / Extract
    let p1 = dir.path().join("p1.png");
    let p2 = dir.path().join("p2.png");
    let p3 = dir.path().join("p3.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(100, 140, Rgba([200, 40, 40, 255])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(140, 100, Rgba([40, 200, 40, 255])))
        .save(&p2)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(120, 120, Rgba([40, 40, 200, 255])))
        .save(&p3)
        .unwrap();

    let base_pdf = dir.path().join("three_pages.pdf");
    merge_images_to_pdf(
        &[p1, p2, p3],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::FitToImage,
        None,
    )
    .unwrap();
    assert_eq!(inspect_pdf(&base_pdf).0, Some(3));

    let rotated_pdf = dir.path().join("rotated.pdf");
    rotate_pdf_pages(&base_pdf, &rotated_pdf, 90, Some("1,3")).unwrap();
    assert_eq!(inspect_pdf(&rotated_pdf).0, Some(3));
    // Verify /Rotate = 90 on page 1 and 0/absent on page 2 via lopdf
    let rot_doc = lopdf::Document::load(&rotated_pdf).unwrap();
    let rot_pages = rot_doc.get_pages();
    let p1_rot = rot_doc
        .get_object(*rot_pages.get(&1).unwrap())
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Rotate")
        .unwrap()
        .as_i64()
        .unwrap();
    assert_eq!(p1_rot, 90);
    assert!(rot_doc
        .get_object(*rot_pages.get(&2).unwrap())
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Rotate")
        .is_err());

    let reordered_pdf = dir.path().join("reordered.pdf");
    reorder_pdf_pages(&base_pdf, &reordered_pdf, "3,1").unwrap();
    assert_eq!(inspect_pdf(&reordered_pdf).0, Some(2));
    // First page in reordered PDF should be original page 3 (120x120)
    let (_, w_first, h_first, _) = inspect_pdf(&reordered_pdf);
    assert_eq!((w_first, h_first), (Some(120), Some(120)));

    // 4. Social Video Blur-Pad Aspect Reframing (16:9 -> 9:16 with max height 480 -> 270x480)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let ffprobe = find_bin("ffprobe");
        let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());
        let clip = dir.path().join("landscape.mp4");
        let st = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=0.4:size=320x180:rate=24",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(st.success());

        let vertical_out = dir.path().join("vertical_9x16.mp4");
        let settings = VideoSettings {
            aspect_reframe: VideoAspectReframe::Portrait9x16,
            resize: ResizeMode::MaxDimensions {
                width: None,
                height: Some(480),
            },
            use_hardware_accel: false,
            ..Default::default()
        };
        let bytes = wandel_core::video_engine::convert_video(
            &clip,
            &vertical_out,
            &settings,
            Some(0.4),
            &hw,
            &ffmpeg,
            2,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(bytes > 1000);

        if let Some(ffp) = ffprobe.as_deref() {
            let (vw, vh, _, _) =
                wandel_core::video_engine::inspect_video(&vertical_out, Some(ffp), None, true);
            assert_eq!((vw, vh), (Some(270), Some(480)));
        }
    }
}

#[test]
fn v14_compare_collage_video_frames_and_audio_waveform() {
    use wandel_core::{
        create_audio_waveform, create_comparison_image, extract_video_frames, ComparisonOptions,
    };

    let dir = tempdir().unwrap();

    // 1. Horizontal & Vertical Before/After Comparison Collage
    let img_a = dir.path().join("before.png");
    let img_b = dir.path().join("after.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(200, 100, Rgba([60, 120, 220, 255])))
        .save(&img_a)
        .unwrap();
    // Different height (200px) -> should scale to height 100 (width 100) for side-by-side
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(200, 200, Rgba([220, 80, 100, 255])))
        .save(&img_b)
        .unwrap();

    let cmp_h = dir.path().join("compare_h.png");
    let bytes_h = create_comparison_image(
        &img_a,
        &img_b,
        &cmp_h,
        &ComparisonOptions {
            vertical: false,
            gap_px: 10,
            ..Default::default()
        },
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(bytes_h > 500);
    // 200 + 10 + 100 = 310, height = 100
    assert_eq!(image::image_dimensions(&cmp_h).unwrap(), (310, 100));

    let cmp_v = dir.path().join("compare_v.png");
    create_comparison_image(
        &img_a,
        &img_b,
        &cmp_v,
        &ComparisonOptions {
            vertical: true,
            gap_px: 10,
            ..Default::default()
        },
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    // width = 200, height = 100 + 10 + 200 = 310
    assert_eq!(image::image_dimensions(&cmp_v).unwrap(), (200, 310));

    // 2. Video Frame Sequence Extraction & Audio Waveform PNG (if ffmpeg available)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let clip = dir.path().join("seq.mp4");
        let st = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=1.0:size=160x120:rate=24",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(st.success());

        let frames_dir = dir.path().join("frames");
        let frames = extract_video_frames(&clip, &frames_dir, 2.0, "webp", &ffmpeg).unwrap();
        assert!(
            frames.len() >= 2,
            "Expected >= 2 extracted frames, got {}",
            frames.len()
        );
        assert!(Path::new(&frames[0]).exists());

        let audio = dir.path().join("tone.wav");
        let st_a = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1.0",
            ])
            .arg(&audio)
            .status()
            .unwrap();
        assert!(st_a.success());

        let wave_png = dir.path().join("waveform.png");
        let wave_bytes =
            create_audio_waveform(&audio, &wave_png, 640, 180, "#6366f1", "#18181b", &ffmpeg)
                .unwrap();
        assert!(wave_bytes > 500);
        assert_eq!(image::image_dimensions(&wave_png).unwrap(), (640, 180));
    }
}

#[test]
fn v15_filter_presets_pdf_stamp_slideshow_and_remux() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        create_slideshow_video, inspect_pdf, merge_images_to_pdf, stamp_pdf_text,
        ImageFilterPreset, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. One-click Color Filter Preset (Invert & Sepia)
    let src = dir.path().join("color.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(64, 64, Rgba([20, 80, 200, 255])))
        .save(&src)
        .unwrap();

    let inverted = dir.path().join("inverted.png");
    convert_image(
        &src,
        &inverted,
        &ImageSettings {
            format: ImageFormat::Png,
            filter_preset: ImageFilterPreset::Invert,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let inv_px = image::open(&inverted).unwrap().to_rgba8().get_pixel(0, 0).0;
    assert_eq!(inv_px, [235, 175, 55, 255]);

    let sepia = dir.path().join("sepia.png");
    convert_image(
        &src,
        &sepia,
        &ImageSettings {
            format: ImageFormat::Png,
            filter_preset: ImageFilterPreset::Sepia,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let sep_px = image::open(&sepia).unwrap().to_rgba8().get_pixel(0, 0).0;
    assert!(sep_px[0] >= sep_px[1] && sep_px[1] >= sep_px[2]);

    // 2. Lossless Pure-Rust PDF Watermark Stamp
    let base_pdf = dir.path().join("doc.pdf");
    merge_images_to_pdf(
        &[src.clone(), inverted.clone()],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let stamped_pdf = dir.path().join("stamped.pdf");
    let stamped_bytes = stamp_pdf_text(&base_pdf, &stamped_pdf, "CONFIDENTIAL").unwrap();
    assert!(stamped_bytes > 500);
    assert_eq!(inspect_pdf(&stamped_pdf).0, Some(2));
    let stamped_raw = std::fs::read(&stamped_pdf).unwrap();
    assert!(
        String::from_utf8_lossy(&stamped_raw).contains("WandelStampFont"),
        "Expected WandelStampFont resource in stamped PDF"
    );

    // 3. Image-to-Video Slideshow & Instant Lossless Remux (if ffmpeg available)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let ffprobe = find_bin("ffprobe");
        let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());

        let slide_mp4 = dir.path().join("slideshow.mp4");
        let slide_bytes =
            create_slideshow_video(&[src, inverted], &slide_mp4, 0.5, 320, 240, None, &ffmpeg)
                .unwrap();
        assert!(slide_bytes > 1000);

        // Lossless remux MP4 -> MKV (-c:v copy)
        let remux_mkv = dir.path().join("remuxed.mkv");
        let remux_settings = VideoSettings {
            target: VideoTarget::Video(VideoFormat::Mkv),
            remux_only: true,
            ..Default::default()
        };
        let remux_bytes = wandel_core::video_engine::convert_video(
            &slide_mp4,
            &remux_mkv,
            &remux_settings,
            Some(1.0),
            &hw,
            &ffmpeg,
            2,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(remux_bytes > 1000);
    }
}

#[test]
fn v16_image_slice_pdf_numbering_denoise_and_video_restore() {
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, number_pdf_pages, split_image_grid, AudioFormat,
        PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. 3x2 Image Grid Slicer (300x200 -> 6 tiles of 100x100)
    let pano = dir.path().join("pano.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(300, 200, |x, y| {
        Rgba([(x % 255) as u8, (y % 255) as u8, 180, 255])
    }))
    .save(&pano)
    .unwrap();

    let tiles_dir = dir.path().join("tiles");
    let tiles = split_image_grid(
        &pano,
        &tiles_dir,
        3,
        2,
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(tiles.len(), 6);
    assert_eq!(image::image_dimensions(&tiles[0]).unwrap(), (100, 100));

    // 2. Lossless Pure-Rust PDF Page Numbering
    let base_pdf = dir.path().join("book.pdf");
    merge_images_to_pdf(
        &[PathBuf::from(&tiles[0]), PathBuf::from(&tiles[1])],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let numbered_pdf = dir.path().join("numbered.pdf");
    let num_bytes = number_pdf_pages(&base_pdf, &numbered_pdf, "Page {n} of {total}").unwrap();
    assert!(num_bytes > 500);
    assert_eq!(inspect_pdf(&numbered_pdf).0, Some(2));
    let raw = std::fs::read(&numbered_pdf).unwrap();
    assert!(
        String::from_utf8_lossy(&raw).contains("WandelPageNumFont"),
        "Expected WandelPageNumFont resource in numbered PDF"
    );

    // 3. Audio FFT Denoise & Video Deinterlace + Sharpen (if ffmpeg available)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let ffprobe = find_bin("ffprobe");
        let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());

        let noisy_wav = dir.path().join("voice.wav");
        let st_a = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=300:duration=0.6",
            ])
            .arg(&noisy_wav)
            .status()
            .unwrap();
        assert!(st_a.success());

        let clean_mp3 = dir.path().join("clean.mp3");
        let audio_settings = VideoSettings {
            target: VideoTarget::Audio(AudioFormat::Mp3),
            denoise_audio: true,
            ..Default::default()
        };
        let audio_bytes = wandel_core::video_engine::convert_video(
            &noisy_wav,
            &clean_mp3,
            &audio_settings,
            Some(0.6),
            &hw,
            &ffmpeg,
            2,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(audio_bytes > 500);

        let clip = dir.path().join("raw.mp4");
        let st_v = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=0.4:size=240x160:rate=24",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(st_v.success());

        let restored = dir.path().join("restored.mp4");
        let restore_settings = VideoSettings {
            deinterlace: true,
            video_sharpen: true,
            use_hardware_accel: false,
            ..Default::default()
        };
        let vid_bytes = wandel_core::video_engine::convert_video(
            &clip,
            &restored,
            &restore_settings,
            Some(0.4),
            &hw,
            &ffmpeg,
            2,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(vid_bytes > 1000);
    }
}

#[test]
fn v17_sprite_sheet_pdf_image_extract_audio_gain_and_audiogram() {
    use wandel_core::{
        create_podcast_video, create_sprite_sheet, extract_pdf_images, merge_images_to_pdf,
        AudioFormat, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Sprite Sheet + CSS coordinate map
    let icon_a = dir.path().join("icon_home.png");
    let icon_b = dir.path().join("icon_star.png");
    let icon_c = dir.path().join("icon_bell.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(32, 32, Rgba([80, 120, 250, 255])))
        .save(&icon_a)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(48, 48, Rgba([250, 180, 40, 255])))
        .save(&icon_b)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(24, 24, Rgba([50, 200, 130, 255])))
        .save(&icon_c)
        .unwrap();

    let sheet_path = dir.path().join("sprites.png");
    let sprite_res = create_sprite_sheet(
        &[icon_a.clone(), icon_b.clone(), icon_c],
        &sheet_path,
        4,
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(sprite_res.count, 3);
    assert!(Path::new(&sprite_res.image_path).exists());
    assert!(Path::new(&sprite_res.css_path).exists());
    assert!(sprite_res.css_snippet.contains(".sprite-icon-home"));
    assert!(sprite_res.css_snippet.contains(".sprite-icon-star"));

    // 2. Pure-Rust PDF Embedded Image Extractor
    let pdf_path = dir.path().join("embedded.pdf");
    merge_images_to_pdf(
        &[icon_a, icon_b.clone()],
        &pdf_path,
        &ImageSettings::default(),
        PdfPageFit::FitToImage,
        None,
    )
    .unwrap();
    let img_out_dir = dir.path().join("pdf_imgs");
    let extracted = extract_pdf_images(&pdf_path, &img_out_dir).unwrap();
    assert_eq!(extracted.len(), 2);
    assert!(extracted[0].ends_with(".jpg"));
    assert!(Path::new(&extracted[0]).exists());

    // 3. Audio Gain + Speed & Cover + Audio -> MP4 (if ffmpeg available)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let ffprobe = find_bin("ffprobe");
        let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());

        let tone = dir.path().join("tone.wav");
        let st = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.8",
            ])
            .arg(&tone)
            .status()
            .unwrap();
        assert!(st.success());

        let boosted = dir.path().join("boosted.mp3");
        let audio_settings = VideoSettings {
            target: VideoTarget::Audio(AudioFormat::Mp3),
            audio_gain_db: 4.0,
            speed: 1.5,
            ..Default::default()
        };
        let boosted_bytes = wandel_core::video_engine::convert_video(
            &tone,
            &boosted,
            &audio_settings,
            Some(0.8),
            &hw,
            &ffmpeg,
            2,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(boosted_bytes > 500);

        let podcast_mp4 = dir.path().join("podcast.mp4");
        let pod_bytes =
            create_podcast_video(&tone, &icon_b, &podcast_mp4, 320, 240, &ffmpeg).unwrap();
        assert!(pod_bytes > 1000);
    }
}

#[test]
fn v18_auto_levels_pdf_scrub_and_media_split() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, scrub_pdf_metadata, split_media_segments, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Auto-Levels Contrast Stretch on a washed-out (90..150) image
    let flat_img = dir.path().join("flat.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(100, 100, |x, _| {
        let v = (90 + (x * 60 / 99)) as u8;
        Rgba([v, v, v, 255])
    }))
    .save(&flat_img)
    .unwrap();

    let stretched = dir.path().join("stretched.png");
    convert_image(
        &flat_img,
        &stretched,
        &ImageSettings {
            format: ImageFormat::Png,
            auto_levels: true,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let out_rgba = image::open(&stretched).unwrap().to_rgba8();
    let dark_px = out_rgba.get_pixel(0, 0).0[0];
    let bright_px = out_rgba.get_pixel(99, 0).0[0];
    assert!(
        dark_px < 15,
        "Expected dark end stretched near 0, got {}",
        dark_px
    );
    assert!(
        bright_px > 240,
        "Expected bright end stretched near 255, got {}",
        bright_px
    );

    // 2. Lossless PDF Metadata Scrubber
    let pdf_path = dir.path().join("with_meta.pdf");
    merge_images_to_pdf(
        &[flat_img],
        &pdf_path,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    // Inject /Info author metadata via lopdf
    let mut doc = lopdf::Document::load(&pdf_path).unwrap();
    let mut info = lopdf::Dictionary::new();
    info.set("Author", lopdf::Object::string_literal("Secret Author"));
    info.set(
        "Title",
        lopdf::Object::string_literal("Confidential Report"),
    );
    let info_id = doc.add_object(lopdf::Object::Dictionary(info));
    doc.trailer.set("Info", lopdf::Object::Reference(info_id));
    doc.save(&pdf_path).unwrap();

    let clean_pdf = dir.path().join("clean.pdf");
    let clean_bytes = scrub_pdf_metadata(&pdf_path, &clean_pdf).unwrap();
    assert!(clean_bytes > 500);
    assert_eq!(inspect_pdf(&clean_pdf).0, Some(1));
    let clean_doc = lopdf::Document::load(&clean_pdf).unwrap();
    assert!(clean_doc.trailer.get(b"Info").is_err());

    // 3. Lossless Media Segment Splitter (2.4s video -> multiple chunks at 1.0s)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let clip = dir.path().join("long.mp4");
        let st = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2.4:size=160x120:rate=24",
                "-c:v",
                "libx264",
                "-g",
                "12",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(st.success());

        let chunks_dir = dir.path().join("chunks");
        let parts = split_media_segments(&clip, &chunks_dir, 1.0, &ffmpeg).unwrap();
        assert!(
            parts.len() >= 2,
            "Expected >= 2 chunks, got {}",
            parts.len()
        );
        assert!(Path::new(&parts[0]).exists());
    }
}

#[test]
fn v20_tiled_text_watermark() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{TextWatermarkSettings, WatermarkPosition};

    let dir = tempdir().unwrap();
    let src = dir.path().join("proof.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(320, 200, Rgba([20, 30, 50, 255])))
        .save(&src)
        .unwrap();

    let out = dir.path().join("proof_tiled.png");
    let bytes = convert_image(
        &src,
        &out,
        &ImageSettings {
            format: ImageFormat::Png,
            text_watermark: Some(TextWatermarkSettings {
                text: "WANDEL PROOF".into(),
                font_size_percent: 5.0,
                color: "#ffffff".into(),
                opacity: 0.7,
                margin_px: 16,
                position: WatermarkPosition::Center,
                tiled: true,
                custom_x: None,
                custom_y: None,
            }),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(bytes > 0);
    assert_eq!(image::image_dimensions(&out).unwrap(), (320, 200));
}

#[test]
fn v22_perf_cached_fonts_and_parallel_filters() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{ImageFilterPreset, TextWatermarkSettings, WatermarkPosition};

    let dir = tempdir().unwrap();
    let src = dir.path().join("hd.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(640, 360, |x, y| {
        Rgba([(80 + (x % 80)) as u8, (90 + (y % 70)) as u8, 130, 255])
    }))
    .save(&src)
    .unwrap();

    let settings = ImageSettings {
        format: ImageFormat::Webp,
        quality: 80,
        auto_levels: true,
        filter_preset: ImageFilterPreset::Warm,
        saturation: 15.0,
        vignette_strength: 0.3,
        corner_radius_percent: 4.0,
        text_watermark: Some(TextWatermarkSettings {
            text: "WANDEL FAST".into(),
            font_size_percent: 4.0,
            color: "#ffffff".into(),
            opacity: 0.7,
            margin_px: 12,
            position: WatermarkPosition::BottomRight,
            tiled: true,
            custom_x: None,
            custom_y: None,
        }),
        ..Default::default()
    };

    // First call warms OnceLock fontdb; subsequent calls reuse cached fontdb
    let out1 = dir.path().join("out1.webp");
    let out2 = dir.path().join("out2.webp");
    assert!(convert_image(&src, &out1, &settings, None).unwrap() > 500);
    let t0 = std::time::Instant::now();
    assert!(convert_image(&src, &out2, &settings, None).unwrap() > 500);
    let elapsed = t0.elapsed().as_millis();
    println!(
        "Cached-font + parallel-filter 640x360 WebP took {} ms",
        elapsed
    );
}

fn run_video_target(
    meta: &wandel_core::FileMetadata,
    target: VideoTarget,
    resize: ResizeMode,
    hw: &wandel_core::HardwareCapabilities,
    ffmpeg: &Path,
    _dir: &Path,
) {
    let settings = ConversionSettings {
        video: VideoSettings {
            target,
            quality: 75,
            use_hardware_accel: true,
            resize,
            never_upscale: true,
            gif_fps: 12,
            audio_bitrate_kbps: 128,
            strip_metadata: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let jobs = vec![JobItem {
        id: meta.id.clone(),
        path: PathBuf::from(&meta.path),
        media_kind: meta.media_kind,
        duration_secs: meta.duration_secs,
        width: meta.width,
        height: meta.height,
        relative_dir: meta.relative_dir.clone(),
        image_override: None,
        video_override: None,
    }];

    let completed_path = Arc::new(Mutex::new(None::<String>));
    let completed_clone = Arc::clone(&completed_path);

    run_batch(
        jobs,
        &settings,
        hw,
        Some(ffmpeg),
        Arc::new(AtomicBool::new(false)),
        move |ev| match ev {
            ProgressEvent::FileCompleted { output_path, .. } => {
                *completed_clone.lock().unwrap() = Some(output_path);
            }
            ProgressEvent::FileFailed { error, .. } => {
                panic!("Video target {:?} failed: {}", target, error);
            }
            _ => {}
        },
    );

    let out = completed_path
        .lock()
        .unwrap()
        .clone()
        .expect("Expected FileCompleted event");
    assert!(Path::new(&out).exists(), "Output file missing: {}", out);
    assert!(std::fs::metadata(&out).unwrap().len() > 0);
}

#[test]
fn v24_pdf_thumbnails_and_organize_pages() {
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, organize_pdf_pages, render_pdf_thumbnails, PdfPageFit,
        PdfPagePlan,
    };

    let dir = tempdir().unwrap();
    let img1 = dir.path().join("p1.png");
    let img2 = dir.path().join("p2.png");
    let img3 = dir.path().join("p3.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(120, 160, Rgba([220, 60, 60, 255])))
        .save(&img1)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(120, 160, Rgba([60, 200, 80, 255])))
        .save(&img2)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(120, 160, Rgba([60, 90, 220, 255])))
        .save(&img3)
        .unwrap();

    let src_pdf = dir.path().join("three.pdf");
    merge_images_to_pdf(
        &[img1, img2, img3],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::FitToImage,
        None,
    )
    .unwrap();

    // 1. Parallel thumbnail rendering
    let thumbs = render_pdf_thumbnails(&src_pdf, 160).unwrap();
    assert_eq!(thumbs.len(), 3);
    assert_eq!(thumbs[0].page, 1);
    assert_eq!(thumbs[2].page, 3);
    assert!(thumbs[0]
        .thumbnail_data_url
        .starts_with("data:image/jpeg;base64,"));

    // 2. Single-pass lossless organize: reorder [3, 1, 1] (duplicate p1, drop p2) + rotate p3 by 90°
    let out_pdf = dir.path().join("organized.pdf");
    let bytes = organize_pdf_pages(
        &src_pdf,
        &out_pdf,
        &[
            PdfPagePlan {
                page: 3,
                rotation_delta: 90,
            },
            PdfPagePlan {
                page: 1,
                rotation_delta: 0,
            },
            PdfPagePlan {
                page: 1,
                rotation_delta: 180,
            },
        ],
    )
    .unwrap();
    assert!(bytes > 0);
    let (page_count, _, _, _) = inspect_pdf(&out_pdf);
    assert_eq!(page_count, Some(3));
}

#[test]
fn v25_audio_loudnorm_and_silence_trim() {
    let bin_ext = if cfg!(windows) { ".exe" } else { "" };
    let (Some(ffmpeg), Some(ffprobe)) = (
        find_bin(&format!("ffmpeg{}", bin_ext)),
        find_bin(&format!("ffprobe{}", bin_ext)),
    ) else {
        return;
    };
    let dir = tempdir().unwrap();
    let wav = dir.path().join("voice.wav");

    // Generate 1.5s synthetic sine tone WAV via FFmpeg
    let gen = Command::new(&ffmpeg)
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1.5",
            wav.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(gen.success());

    let hw = probe_hardware(Some(&ffmpeg), Some(&ffprobe));
    let out_dir = dir.path().join("mastered");
    let settings = ConversionSettings {
        video: VideoSettings {
            target: VideoTarget::Audio(AudioFormat::Mp3),
            normalize_loudness: true,
            trim_silence: true,
            ..Default::default()
        },
        output: wandel_core::OutputSettings {
            output_dir: Some(out_dir),
            ..Default::default()
        },
        ..Default::default()
    };

    let meta = inspect_paths(&[wav], Some(&ffmpeg), Some(&ffprobe))
        .into_iter()
        .next()
        .unwrap();
    let jobs = vec![JobItem {
        id: meta.id,
        path: PathBuf::from(&meta.path),
        media_kind: meta.media_kind,
        duration_secs: meta.duration_secs,
        width: meta.width,
        height: meta.height,
        relative_dir: meta.relative_dir,
        image_override: None,
        video_override: None,
    }];

    let completed = Arc::new(Mutex::new(None::<String>));
    let completed_ref = Arc::clone(&completed);
    run_batch(
        jobs,
        &settings,
        &hw,
        Some(ffmpeg.as_path()),
        Arc::new(AtomicBool::new(false)),
        move |ev| match ev {
            ProgressEvent::FileCompleted { output_path, .. } => {
                *completed_ref.lock().unwrap() = Some(output_path);
            }
            ProgressEvent::FileFailed { error, .. } => {
                panic!("v25 audio mastering failed: {}", error);
            }
            _ => {}
        },
    );

    let out_path = completed
        .lock()
        .unwrap()
        .clone()
        .expect("Expected MP3 output");
    assert!(Path::new(&out_path).exists());
    assert!(std::fs::metadata(&out_path).unwrap().len() > 1000);
}

#[test]
fn v26_blur_regions_and_pdf_text_extract() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        export_pdf_text_file, merge_images_to_pdf, stamp_pdf_text, NormalizedCrop, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Privacy blur redaction modifies only the target region and leaves corners untouched
    let src = dir.path().join("checker.png");
    let img = ImageBuffer::from_fn(120, 120, |x, y| {
        if ((x / 4) + (y / 4)) % 2 == 0 {
            Rgba([255, 255, 255, 255])
        } else {
            Rgba([0, 0, 0, 255])
        }
    });
    DynamicImage::ImageRgba8(img).save(&src).unwrap();

    let out_redacted = dir.path().join("redacted.png");
    let bytes = convert_image(
        &src,
        &out_redacted,
        &ImageSettings {
            format: ImageFormat::Png,
            blur_regions: vec![NormalizedCrop {
                x: 0.25,
                y: 0.25,
                width: 0.5,
                height: 0.5,
            }],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(bytes > 0);
    let redacted = image::open(&out_redacted).unwrap().to_rgba8();
    // Top-left corner outside redaction box stays sharp white
    assert_eq!(redacted.get_pixel(0, 0)[0], 255);
    // Center pixel inside redaction box is blurred (neither pure 0 nor pure 255)
    let center_luma = redacted.get_pixel(60, 60)[0];
    assert!(
        center_luma > 10 && center_luma < 245,
        "Expected blurred mid-tone in redacted center, got {}",
        center_luma
    );

    // 2. Pure-Rust offline PDF text extraction
    let base_pdf = dir.path().join("base.pdf");
    merge_images_to_pdf(
        &[src],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let stamped_pdf = dir.path().join("stamped.pdf");
    stamp_pdf_text(&base_pdf, &stamped_pdf, "WANDEL_SECRET_TEXT").unwrap();

    let txt_out = dir.path().join("extracted.txt");
    let (pages, txt_bytes) = export_pdf_text_file(&stamped_pdf, &txt_out).unwrap();
    assert_eq!(pages, 1);
    assert!(txt_bytes > 0);
    let extracted = std::fs::read_to_string(&txt_out).unwrap();
    assert!(extracted.contains("--- Page 1 ---"));
    assert!(extracted.contains("WANDEL_SECRET_TEXT"));
}

#[test]
fn v27_social_kit_and_video_poster() {
    use wandel_core::{extract_video_poster, generate_social_kit};

    let dir = tempdir().unwrap();

    // 1. Parallel 5-platform Social Media Kit with exact output dimensions
    let hero = dir.path().join("hero.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(400, 300, |x, y| {
        Rgba([(x % 255) as u8, (y % 255) as u8, 160, 255])
    }))
    .save(&hero)
    .unwrap();

    let kit_dir = dir.path().join("social_kit");
    let files = generate_social_kit(&hero, &kit_dir, ImageFormat::Webp, None).unwrap();
    assert_eq!(files.len(), 5);
    assert_eq!(
        image::image_dimensions(kit_dir.join("og_card_1200x630.webp")).unwrap(),
        (1200, 630)
    );
    assert_eq!(
        image::image_dimensions(kit_dir.join("youtube_thumb_1280x720.webp")).unwrap(),
        (1280, 720)
    );
    assert_eq!(
        image::image_dimensions(kit_dir.join("instagram_square_1080x1080.webp")).unwrap(),
        (1080, 1080)
    );
    assert_eq!(
        image::image_dimensions(kit_dir.join("instagram_story_1080x1920.webp")).unwrap(),
        (1080, 1920)
    );
    assert_eq!(
        image::image_dimensions(kit_dir.join("x_header_1500x500.webp")).unwrap(),
        (1500, 500)
    );

    // 2. Video Poster Frame Extractor (when FFmpeg is available)
    let bin_ext = if cfg!(windows) { ".exe" } else { "" };
    if let Some(ffmpeg) = find_bin(&format!("ffmpeg{}", bin_ext)) {
        let clip = dir.path().join("clip.mp4");
        let gen = Command::new(&ffmpeg)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=1.5:size=320x240:rate=15",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                clip.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(gen.success());

        let poster = dir.path().join("poster.jpg");
        let bytes = extract_video_poster(&clip, &poster, 0.5, &ffmpeg).unwrap();
        assert!(bytes > 1000);
        assert_eq!(image::image_dimensions(&poster).unwrap(), (320, 240));
    }
}

#[test]
fn v28_remove_bg_and_dark_mode_pdf() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{convert_pdf_dark_mode, inspect_pdf, merge_images_to_pdf, PdfPageFit};

    let dir = tempdir().unwrap();

    // 1. Smart Auto-Corner Background Removal (white backdrop + dark blue center logo)
    let logo = dir.path().join("logo.png");
    let img = ImageBuffer::from_fn(80, 80, |x, y| {
        if (20..60).contains(&x) && (20..60).contains(&y) {
            Rgba([30, 60, 200, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    });
    DynamicImage::ImageRgba8(img).save(&logo).unwrap();

    let transparent_out = dir.path().join("logo_nobg.png");
    let bytes = convert_image(
        &logo,
        &transparent_out,
        &ImageSettings {
            format: ImageFormat::Png,
            remove_bg_color: Some("auto".into()),
            remove_bg_tolerance: 24,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(bytes > 0);
    let out_rgba = image::open(&transparent_out).unwrap().to_rgba8();
    // Corner background is now fully transparent
    assert_eq!(out_rgba.get_pixel(0, 0)[3], 0);
    // Center foreground logo stays fully opaque
    assert_eq!(out_rgba.get_pixel(40, 40)[3], 255);

    // 2. Parallel Dark-Mode PDF Converter
    let light_pdf = dir.path().join("light.pdf");
    merge_images_to_pdf(
        &[logo],
        &light_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let dark_pdf = dir.path().join("dark.pdf");
    let dark_bytes = convert_pdf_dark_mode(&light_pdf, &dark_pdf, 96).unwrap();
    assert!(dark_bytes > 500);
    let (pages, _, _, _) = inspect_pdf(&dark_pdf);
    assert_eq!(pages, Some(1));
}

#[test]
fn v29_animated_gif_make_and_extract_frames() {
    use wandel_core::{create_animated_gif, extract_gif_frames};

    let dir = tempdir().unwrap();
    let f1 = dir.path().join("f1.png");
    let f2 = dir.path().join("f2.png");
    let f3 = dir.path().join("f3.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(96, 64, Rgba([220, 40, 40, 255])))
        .save(&f1)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(96, 64, Rgba([40, 200, 80, 255])))
        .save(&f2)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(96, 64, Rgba([40, 90, 220, 255])))
        .save(&f3)
        .unwrap();

    // 1. Create pure-Rust 3-frame animated GIF
    let gif_out = dir.path().join("anim.gif");
    let bytes = create_animated_gif(&[f1, f2, f3], &gif_out, 250, Some(64), None).unwrap();
    assert!(bytes > 100);

    // 2. Extract all 3 frames in parallel as PNGs
    let frames_dir = dir.path().join("frames");
    let extracted = extract_gif_frames(&gif_out, &frames_dir, ImageFormat::Png).unwrap();
    assert_eq!(extracted.len(), 3);
    assert_eq!(image::image_dimensions(&extracted[0]).unwrap(), (64, 43));
}

#[test]
fn v30_multi_format_fanout_export() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("hero.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(160, 120, |x, y| {
        Rgba([(x % 255) as u8, (y % 255) as u8, 180, 255])
    }))
    .save(&src)
    .unwrap();

    let out_dir = dir.path().join("multi_out");
    let settings = ConversionSettings {
        image: ImageSettings {
            format: ImageFormat::Webp,
            quality: 82,
            extra_formats: vec![ImageFormat::Jpg, ImageFormat::Avif],
            ..Default::default()
        },
        output: wandel_core::OutputSettings {
            output_dir: Some(out_dir.clone()),
            ..Default::default()
        },
        ..Default::default()
    };

    let meta = inspect_paths(&[src], None, None)
        .into_iter()
        .next()
        .unwrap();
    let jobs = vec![JobItem {
        id: meta.id,
        path: PathBuf::from(&meta.path),
        media_kind: meta.media_kind,
        duration_secs: None,
        width: meta.width,
        height: meta.height,
        relative_dir: None,
        image_override: None,
        video_override: None,
    }];

    let hw = probe_hardware(None, None);
    let completed = Arc::new(Mutex::new(0usize));
    let completed_ref = Arc::clone(&completed);
    run_batch(
        jobs,
        &settings,
        &hw,
        None,
        Arc::new(AtomicBool::new(false)),
        move |ev| {
            if let ProgressEvent::FileCompleted { .. } = ev {
                *completed_ref.lock().unwrap() += 1;
            }
        },
    );

    assert_eq!(*completed.lock().unwrap(), 1);
    assert!(out_dir.join("hero.webp").exists());
    assert!(out_dir.join("hero.jpg").exists());
    assert!(out_dir.join("hero.avif").exists());
}

#[test]
fn v31_pdf_markdown_two_up_and_image_caption() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        convert_pdf_two_up, export_pdf_markdown_file, inspect_pdf, merge_images_to_pdf,
        stamp_pdf_text, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Image Caption Footer Bar increases height cleanly
    let img_src = dir.path().join("figure.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(320, 200, Rgba([40, 80, 140, 255])))
        .save(&img_src)
        .unwrap();

    let captioned_out = dir.path().join("figure_captioned.png");
    let bytes = convert_image(
        &img_src,
        &captioned_out,
        &ImageSettings {
            format: ImageFormat::Png,
            caption_text: Some("Figure 1: Wandel Offline Engine".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(bytes > 0);
    let (cw, ch) = image::image_dimensions(&captioned_out).unwrap();
    assert_eq!(cw, 320);
    assert!(
        ch >= 236,
        "Expected caption bar height >= 36px, got total h={}",
        ch
    );

    // 2. Build a 4-page PDF and verify 2-Up imposition -> 2 landscape sheets
    let p_pdf = dir.path().join("four_pages.pdf");
    merge_images_to_pdf(
        &[img_src.clone(), img_src.clone(), img_src.clone(), img_src],
        &p_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let stamped = dir.path().join("four_stamped.pdf");
    stamp_pdf_text(&p_pdf, &stamped, "WANDEL_MD_TEST").unwrap();

    let md_out = dir.path().join("four.md");
    let (md_pages, md_bytes) = export_pdf_markdown_file(&stamped, &md_out).unwrap();
    assert_eq!(md_pages, 4);
    assert!(md_bytes > 50);
    let md_content = std::fs::read_to_string(&md_out).unwrap();
    assert!(md_content.starts_with("---\nsource:"));
    assert!(md_content.contains("## Page 1"));
    assert!(md_content.contains("WANDEL_MD_TEST"));

    let two_up_out = dir.path().join("handout_2up.pdf");
    let (sheets, two_up_bytes) = convert_pdf_two_up(&p_pdf, &two_up_out, 72).unwrap();
    assert_eq!(sheets, 2);
    assert!(two_up_bytes > 500);
    let (out_pages, _, _, _) = inspect_pdf(&two_up_out);
    assert_eq!(out_pages, Some(2));
}

#[test]
fn v32_stitch_pdf_meta_and_lqip() {
    use wandel_core::{
        generate_lqip, merge_images_to_pdf, set_pdf_metadata, stitch_images, PdfPageFit,
    };

    let dir = tempdir().unwrap();
    let img_a = dir.path().join("a.png");
    let img_b = dir.path().join("b.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(100, 60, Rgba([220, 60, 60, 255])))
        .save(&img_a)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(100, 80, Rgba([60, 120, 220, 255])))
        .save(&img_b)
        .unwrap();

    // 1. Vertical & Horizontal Full-Resolution Stitch
    let st_v = dir.path().join("stitch_v.png");
    stitch_images(
        &[img_a.clone(), img_b.clone()],
        &st_v,
        true,
        10,
        "#ffffff",
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(image::image_dimensions(&st_v).unwrap(), (100, 150));

    let st_h = dir.path().join("stitch_h.png");
    stitch_images(
        &[img_a.clone(), img_b.clone()],
        &st_h,
        false,
        10,
        "#ffffff",
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let (hw, hh) = image::image_dimensions(&st_h).unwrap();
    assert_eq!(hh, 80);
    assert!(hw > 200);

    // 2. Lossless PDF Metadata Editor
    let pdf_in = dir.path().join("in.pdf");
    merge_images_to_pdf(
        std::slice::from_ref(&img_a),
        &pdf_in,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let pdf_meta = dir.path().join("meta.pdf");
    let bytes = set_pdf_metadata(
        &pdf_in,
        &pdf_meta,
        Some("Wandel Spec v3.2"),
        Some("Wandel Studio"),
        Some("Offline Media"),
        Some("rust,pdf"),
    )
    .unwrap();
    assert!(bytes > 0);
    let raw_pdf = std::fs::read(&pdf_meta).unwrap();
    let pdf_lossy = String::from_utf8_lossy(&raw_pdf);
    assert!(pdf_lossy.contains("Wandel Spec v3.2"));
    assert!(pdf_lossy.contains("Wandel Studio"));

    // 3. Web LQIP Tiny Placeholder
    let lqip = generate_lqip(&img_a, 24, None).unwrap();
    assert!(lqip.data_url.starts_with("data:image/webp;base64,"));
    assert!(lqip.bytes < 1500);
    assert!(lqip.width <= 24);
}

#[test]
fn v33_pdf_deblank_and_image_duotone() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{inspect_pdf, merge_images_to_pdf, remove_blank_pdf_pages, PdfPageFit};

    let dir = tempdir().unwrap();

    // 1. Parallel Duotone Grading maps black -> shadow_hex and white -> highlight_hex
    let grad = dir.path().join("bw.png");
    let bw = ImageBuffer::from_fn(40, 20, |x, _| {
        if x < 20 {
            Rgba([0, 0, 0, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    });
    DynamicImage::ImageRgba8(bw).save(&grad).unwrap();

    let duo_out = dir.path().join("duotone.png");
    convert_image(
        &grad,
        &duo_out,
        &ImageSettings {
            format: ImageFormat::Png,
            duotone: Some(("#1e1b4b".into(), "#c084fc".into())),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let duo = image::open(&duo_out).unwrap().to_rgba8();
    assert_eq!(duo.get_pixel(2, 10).0, [0x1e, 0x1b, 0x4b, 255]);
    assert_eq!(duo.get_pixel(35, 10).0, [0xc0, 0x84, 0xfc, 255]);

    // 2. Lossless Blank PDF Page Remover: 3 pages (dark, pure-white blank, dark) -> 2 kept, 1 removed
    let dark_img = dir.path().join("dark.png");
    let blank_img = dir.path().join("blank.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(100, 140, Rgba([30, 40, 80, 255])))
        .save(&dark_img)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(
        100,
        140,
        Rgba([255, 255, 255, 255]),
    ))
    .save(&blank_img)
    .unwrap();

    let mixed_pdf = dir.path().join("mixed.pdf");
    merge_images_to_pdf(
        &[dark_img.clone(), blank_img, dark_img],
        &mixed_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let clean_pdf = dir.path().join("deblanked.pdf");
    let (kept, removed, bytes) = remove_blank_pdf_pages(&mixed_pdf, &clean_pdf, 0.995).unwrap();
    assert_eq!(kept, 2);
    assert_eq!(removed, 1);
    assert!(bytes > 0);
    let (final_pages, _, _, _) = inspect_pdf(&clean_pdf);
    assert_eq!(final_pages, Some(2));
}

#[test]
fn v34_pixel_diff_pdf_search_and_interleave() {
    use wandel_core::{
        create_pixel_diff, inspect_pdf, interleave_pdfs, merge_images_to_pdf, search_pdf_text,
        stamp_pdf_text, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Visual Pixel Diff Highlighter: 40x40 images differing in a 10x10 block -> 100 changed pixels (6.25%)
    let img_a = dir.path().join("a.png");
    let img_b = dir.path().join("b.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(40, 40, Rgba([100, 100, 100, 255])))
        .save(&img_a)
        .unwrap();
    let img_b_buf = ImageBuffer::from_fn(40, 40, |x, y| {
        if x < 10 && y < 10 {
            Rgba([255, 255, 255, 255])
        } else {
            Rgba([100, 100, 100, 255])
        }
    });
    DynamicImage::ImageRgba8(img_b_buf).save(&img_b).unwrap();

    let diff_out = dir.path().join("diff.png");
    let diff = create_pixel_diff(&img_a, &img_b, &diff_out, 10, None).unwrap();
    assert_eq!(diff.changed_pixels, 100);
    assert_eq!(diff.total_pixels, 1600);
    assert!((diff.diff_percent - 6.25).abs() < 0.01);
    assert!(diff_out.exists());

    // 2. Offline PDF Text Search on a stamped PDF
    let base_pdf = dir.path().join("base.pdf");
    merge_images_to_pdf(
        &[img_a.clone(), img_b.clone()],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let stamped_pdf = dir.path().join("stamped.pdf");
    stamp_pdf_text(&base_pdf, &stamped_pdf, "WANDEL_V34_INVOICE").unwrap();

    let matches = search_pdf_text(&stamped_pdf, "v34_invoice", false).unwrap();
    assert!(!matches.is_empty());
    assert_eq!(matches[0].page, 1);
    assert!(matches[0].occurrences >= 1);
    assert!(matches[0]
        .snippet
        .to_ascii_lowercase()
        .contains("v34_invoice"));

    // 3. Lossless Duplex PDF Interleaver: two 2-page PDFs with reverse_even = true -> 4 pages
    let even_pdf = dir.path().join("even.pdf");
    merge_images_to_pdf(
        &[img_b, img_a],
        &even_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let interleaved = dir.path().join("interleaved.pdf");
    let (pages, bytes) = interleave_pdfs(&base_pdf, &even_pdf, true, &interleaved).unwrap();
    assert_eq!(pages, 4);
    assert!(bytes > 0);
    let (final_pages, _, _, _) = inspect_pdf(&interleaved);
    assert_eq!(final_pages, Some(4));
}

#[test]
fn v36_watermark_9point_custom_position_and_size() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{TextWatermarkSettings, WatermarkPosition, WatermarkSettings};

    let dir = tempdir().unwrap();

    // Base 100x100 dark canvas + 20x20 pure red logo
    let base = dir.path().join("base.png");
    let logo = dir.path().join("logo.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(100, 100, Rgba([20, 20, 20, 255])))
        .save(&base)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(20, 20, Rgba([255, 0, 0, 255])))
        .save(&logo)
        .unwrap();

    // 1. TopCenter with 40% scale -> 40x40 red square centered at x=30..70, y=5..45
    let out_tc = dir.path().join("tc.png");
    convert_image(
        &base,
        &out_tc,
        &ImageSettings {
            format: ImageFormat::Png,
            watermark: Some(WatermarkSettings {
                image_path: logo.clone(),
                opacity: 1.0,
                scale_percent: 40.0,
                margin_px: 5,
                position: WatermarkPosition::TopCenter,
                custom_x: None,
                custom_y: None,
            }),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let tc_img = image::open(&out_tc).unwrap().to_rgba8();
    assert_eq!(
        tc_img.get_pixel(50, 20).0[0],
        255,
        "TopCenter logo should cover (50, 20)"
    );
    assert_eq!(
        tc_img.get_pixel(5, 20).0[0],
        20,
        "TopCenter logo should not cover left edge"
    );
    assert_eq!(
        tc_img.get_pixel(50, 80).0[0],
        20,
        "TopCenter logo should not cover bottom"
    );

    // 2. Custom (0.0, 1.0) with 20% scale -> bottom-left corner x=0..20, y=80..100
    let out_custom = dir.path().join("custom.png");
    convert_image(
        &base,
        &out_custom,
        &ImageSettings {
            format: ImageFormat::Png,
            watermark: Some(WatermarkSettings {
                image_path: logo,
                opacity: 1.0,
                scale_percent: 20.0,
                margin_px: 0,
                position: WatermarkPosition::Custom,
                custom_x: Some(0.0),
                custom_y: Some(1.0),
            }),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let cust_img = image::open(&out_custom).unwrap().to_rgba8();
    assert_eq!(
        cust_img.get_pixel(10, 90).0[0],
        255,
        "Custom (0,1) logo should cover (10, 90)"
    );
    assert_eq!(
        cust_img.get_pixel(90, 10).0[0],
        20,
        "Custom (0,1) logo should not cover top-right"
    );

    // 3. Text watermark at TopCenter with 14% size renders cleanly
    let out_txt = dir.path().join("txt_tc.png");
    let bytes = convert_image(
        &base,
        &out_txt,
        &ImageSettings {
            format: ImageFormat::Png,
            text_watermark: Some(TextWatermarkSettings {
                text: "WANDEL".into(),
                font_size_percent: 14.0,
                color: "#ffffff".into(),
                opacity: 0.9,
                margin_px: 8,
                position: WatermarkPosition::TopCenter,
                tiled: false,
                custom_x: None,
                custom_y: None,
            }),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(bytes > 0);
}

#[test]
fn v37_pdf_auto_crop_margins_and_rename_tokens() {
    use wandel_core::naming::{NamingContext, OutputPathAllocator};
    use wandel_core::{crop_pdf_margins, merge_images_to_pdf, OutputSettings, PdfPageFit};

    let dir = tempdir().unwrap();

    // 1. Create a 200x200 image with a small 60x60 dark square centered inside wide white margins
    let img = dir.path().join("wide_margin.png");
    let buf = ImageBuffer::from_fn(200, 200, |x, y| {
        if (70..130).contains(&x) && (70..130).contains(&y) {
            Rgba([30, 40, 120, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    });
    DynamicImage::ImageRgba8(buf).save(&img).unwrap();

    let src_pdf = dir.path().join("wide.pdf");
    merge_images_to_pdf(
        &[img],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let cropped_pdf = dir.path().join("cropped.pdf");
    let (cropped_pages, bytes) = crop_pdf_margins(&src_pdf, &cropped_pdf, 10.0).unwrap();
    assert_eq!(cropped_pages, 1);
    assert!(bytes > 0);

    // Verify the cropped PDF has a smaller /CropBox than standard A4 (595 x 842 pt)
    let doc = lopdf::Document::load(&cropped_pdf).unwrap();
    let page_id = *doc.get_pages().get(&1).unwrap();
    let dict = doc.get_object(page_id).unwrap().as_dict().unwrap();
    let crop_arr = dict.get(b"CropBox").unwrap().as_array().unwrap();
    assert_eq!(crop_arr.len(), 4);
    let llx = crop_arr[0].as_float().unwrap();
    let lly = crop_arr[1].as_float().unwrap();
    let urx = crop_arr[2].as_float().unwrap();
    let ury = crop_arr[3].as_float().unwrap();
    assert!(
        urx - llx < 500.0,
        "Expected cropped width < 500pt, got {}",
        urx - llx
    );
    assert!(
        ury - lly < 750.0,
        "Expected cropped height < 750pt, got {}",
        ury - lly
    );

    // 2. Smart {date} & {index:03} rename template
    let alloc = OutputPathAllocator::new();
    let out_settings = OutputSettings {
        output_dir: Some(dir.path().to_path_buf()),
        rename_template: "{date}_{name}_{index:03}".into(),
        ..Default::default()
    };
    let sample_in = dir.path().join("photo.png");
    let allocated = alloc
        .allocate_with_context(
            &sample_in,
            "webp",
            &out_settings,
            &NamingContext {
                index: 4,
                width: Some(1920),
                height: Some(1080),
                relative_dir: None,
            },
        )
        .unwrap();
    let fname = allocated.file_name().unwrap().to_string_lossy();
    assert!(
        fname.ends_with("_photo_005.webp"),
        "Unexpected filename: {}",
        fname
    );
    assert_eq!(fname.len(), "2026-11-29_photo_005.webp".len());
}

#[test]
fn v38_mockup_frames_pdf_keywords_and_labeled_grid() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::pdf_engine::{parse_ordered_page_spec, parse_page_range};
    use wandel_core::{
        create_contact_sheet, inspect_pdf, merge_images_to_pdf, reorder_pdf_pages,
        ContactSheetOptions, FrameStyle, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Pure-Rust BrowserDark & Polaroid Mockup Frames
    let src = dir.path().join("shot.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(120, 80, Rgba([60, 110, 220, 255])))
        .save(&src)
        .unwrap();

    let browser_out = dir.path().join("browser_dark.png");
    convert_image(
        &src,
        &browser_out,
        &ImageSettings {
            format: ImageFormat::Png,
            frame_style: FrameStyle::BrowserDark,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let (bw, bh) = image::image_dimensions(&browser_out).unwrap();
    assert!(
        bw > 120 && bh > 100,
        "Browser frame should expand canvas, got {}x{}",
        bw,
        bh
    );

    let polaroid_out = dir.path().join("polaroid.png");
    convert_image(
        &src,
        &polaroid_out,
        &ImageSettings {
            format: ImageFormat::Png,
            frame_style: FrameStyle::Polaroid,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let (pw, ph) = image::image_dimensions(&polaroid_out).unwrap();
    assert!(
        pw > 120 && ph > 120,
        "Polaroid frame should add thick bottom chin, got {}x{}",
        pw,
        ph
    );

    // 2. Smart PDF "reverse", "odd", and "even" keywords
    assert_eq!(parse_ordered_page_spec("reverse", 4), vec![3, 2, 1, 0]);
    assert_eq!(parse_ordered_page_spec("odd", 4), vec![0, 2]);
    assert_eq!(parse_ordered_page_spec("even", 4), vec![1, 3]);
    assert_eq!(parse_page_range("odd", 5), vec![0, 2, 4]);
    assert_eq!(parse_page_range("even", 5), vec![1, 3]);

    let pdf_src = dir.path().join("three.pdf");
    merge_images_to_pdf(
        &[src.clone(), browser_out.clone(), polaroid_out.clone()],
        &pdf_src,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let pdf_rev = dir.path().join("reversed.pdf");
    assert!(reorder_pdf_pages(&pdf_src, &pdf_rev, "reverse").unwrap() > 0);
    assert_eq!(inspect_pdf(&pdf_rev).0, Some(3));

    // 3. Labeled Contact Sheet Grid (show_labels: true increases height by 28px per row)
    let grid_out = dir.path().join("labeled_grid.png");
    let grid_bytes = create_contact_sheet(
        &[src, browser_out],
        &grid_out,
        &ContactSheetOptions {
            columns: 2,
            cell_size: 100,
            gap_px: 10,
            background_hex: "#18181b".into(),
            show_labels: true,
        },
        &ImageSettings {
            format: ImageFormat::Png,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(grid_bytes > 0);
    // width = 2*100 + 3*10 = 230, height = 1*(100+28) + 2*10 = 148
    assert_eq!(image::image_dimensions(&grid_out).unwrap(), (230, 148));
}

#[test]
fn v39_all_filters_and_parallel_preview_thumbs() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{generate_filter_previews, ImageFilterPreset};

    let dir = tempdir().unwrap();
    let src = dir.path().join("portrait.png");
    let buf = ImageBuffer::from_fn(80, 60, |x, y| {
        Rgba([
            ((x * 3) % 256) as u8,
            ((y * 4) % 256) as u8,
            (((x + y) * 2) % 256) as u8,
            255,
        ])
    });
    DynamicImage::ImageRgba8(buf).save(&src).unwrap();

    // 1. Every single filter preset converts cleanly with exact dimensions preserved
    for &preset in ImageFilterPreset::all_presets() {
        let out = dir.path().join(format!("{}.png", preset.as_str()));
        let bytes = convert_image(
            &src,
            &out,
            &ImageSettings {
                format: ImageFormat::Png,
                filter_preset: preset,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(bytes > 0, "Filter {:?} produced empty output", preset);
        assert_eq!(image::image_dimensions(&out).unwrap(), (80, 60));
        assert_eq!(ImageFilterPreset::from_name(preset.as_str()), Some(preset));
    }

    // 2. Parallel filter preview thumbnail generator returns a JPEG data URL for every preset
    let thumbs = generate_filter_previews(&src, 120, None).unwrap();
    assert_eq!(thumbs.len(), ImageFilterPreset::all_presets().len());
    for t in &thumbs {
        assert!(
            t.data_url.starts_with("data:image/jpeg;base64,"),
            "Expected JPEG data URL for {}",
            t.id
        );
    }
}

#[test]
fn v40_filter_intensity_green_screen_and_histogram() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{generate_image_preview, ImageFilterPreset};

    let dir = tempdir().unwrap();

    // 1. Filter intensity = 0.5 on Invert turns black (0) into mid-gray (~128)
    let black = dir.path().join("black.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(32, 32, Rgba([0, 0, 0, 255])))
        .save(&black)
        .unwrap();
    let half_inv = dir.path().join("half_inv.png");
    convert_image(
        &black,
        &half_inv,
        &ImageSettings {
            format: ImageFormat::Png,
            filter_preset: ImageFilterPreset::Invert,
            filter_intensity: 0.5,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let half_px = image::open(&half_inv)
        .unwrap()
        .to_rgba8()
        .get_pixel(16, 16)
        .0;
    assert!(
        (half_px[0] as i32 - 128).abs() <= 2,
        "Expected ~128, got {:?}",
        half_px
    );

    // 2. Green Screen / Background Image Replacement: red subject on green screen -> red subject on blue bg
    let green_shot = dir.path().join("greenscreen.png");
    let shot_buf = ImageBuffer::from_fn(40, 40, |x, y| {
        if (12..28).contains(&x) && (12..28).contains(&y) {
            Rgba([220, 30, 30, 255])
        } else {
            Rgba([0, 255, 0, 255])
        }
    });
    DynamicImage::ImageRgba8(shot_buf)
        .save(&green_shot)
        .unwrap();

    let blue_bg = dir.path().join("blue_bg.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(60, 40, Rgba([20, 60, 230, 255])))
        .save(&blue_bg)
        .unwrap();

    let composited = dir.path().join("composited.png");
    convert_image(
        &green_shot,
        &composited,
        &ImageSettings {
            format: ImageFormat::Png,
            remove_bg_color: Some("#00ff00".into()),
            remove_bg_tolerance: 30,
            replace_bg_image: Some(blue_bg),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let comp_img = image::open(&composited).unwrap().to_rgba8();
    // Corner (originally green) should now be blue background
    let corner = comp_img.get_pixel(2, 2).0;
    assert!(
        corner[2] > 200 && corner[1] < 100,
        "Expected blue bg at corner, got {:?}",
        corner
    );
    // Center subject should remain red
    let center = comp_img.get_pixel(20, 20).0;
    assert!(
        center[0] > 200 && center[2] < 60,
        "Expected red subject at center, got {:?}",
        center
    );

    // 3. Live 64-bin luminance histogram on ImagePreview
    let preview = generate_image_preview(&composited, &ImageSettings::default(), None).unwrap();
    assert_eq!(preview.luma_histogram.len(), 64);
    assert!(preview.luma_histogram.contains(&100));
}

#[test]
fn v41_cube_lut_video_grading_and_pdf_booklet() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{inspect_pdf, merge_images_to_pdf, PdfPageFit};

    let dir = tempdir().unwrap();

    // 1. Write a synthetic 2x2x2 .cube 3D LUT that swaps R and B channels (R' = B, G' = G, B' = R)
    let lut_path = dir.path().join("swap_rb.cube");
    let cube_text = "\
# Synthetic test LUT
TITLE \"Swap RB\"
LUT_3D_SIZE 2
DOMAIN_MIN 0.0 0.0 0.0
DOMAIN_MAX 1.0 1.0 1.0
0.0 0.0 0.0
0.0 0.0 1.0
0.0 1.0 0.0
0.0 1.0 1.0
1.0 0.0 0.0
1.0 0.0 1.0
1.0 1.0 0.0
1.0 1.0 1.0
";
    std::fs::write(&lut_path, cube_text).unwrap();

    // Create a pure red 32x32 image
    let red_src = dir.path().join("red.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(32, 32, Rgba([240, 20, 10, 255])))
        .save(&red_src)
        .unwrap();

    // Full LUT strength (1.0): red (240, 20, 10) -> blue (10, 20, 240)
    let graded_full = dir.path().join("graded_full.png");
    convert_image(
        &red_src,
        &graded_full,
        &ImageSettings {
            format: ImageFormat::Png,
            lut_path: Some(lut_path.clone()),
            filter_intensity: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let px_full = image::open(&graded_full)
        .unwrap()
        .to_rgba8()
        .get_pixel(16, 16)
        .0;
    assert!(
        (px_full[0] as i32 - 10).abs() <= 2 && (px_full[2] as i32 - 240).abs() <= 2,
        "Expected swapped R/B, got {:?}",
        px_full
    );

    // Half LUT strength (0.5): blends (240,20,10) with (10,20,240) -> (~125, 20, ~125)
    let graded_half = dir.path().join("graded_half.png");
    convert_image(
        &red_src,
        &graded_half,
        &ImageSettings {
            format: ImageFormat::Png,
            lut_path: Some(lut_path.clone()),
            filter_intensity: 0.5,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let px_half = image::open(&graded_half)
        .unwrap()
        .to_rgba8()
        .get_pixel(16, 16)
        .0;
    assert!(
        (px_half[0] as i32 - 125).abs() <= 2 && (px_half[2] as i32 - 125).abs() <= 2,
        "Expected 50% blend, got {:?}",
        px_half
    );

    // 2. Verify VideoColorFilter FFmpeg filter strings
    assert!(wandel_core::VideoColorFilter::None
        .ffmpeg_filter()
        .is_none());
    assert!(wandel_core::VideoColorFilter::Cinematic
        .ffmpeg_filter()
        .is_some());
    assert!(wandel_core::VideoColorFilter::Super8
        .ffmpeg_filter()
        .is_some());

    // 3. Pure-Rust PDF Booklet imposition: 5-page PDF -> padded to 8 logical pages -> 4 landscape 2-up sheets
    let mut page_imgs = Vec::new();
    for i in 0..5u8 {
        let p = dir.path().join(format!("p{}.png", i));
        DynamicImage::ImageRgb8(ImageBuffer::from_pixel(
            120,
            160,
            Rgb([40 + i * 35, 100, 200 - i * 30]),
        ))
        .save(&p)
        .unwrap();
        page_imgs.push(p);
    }
    let src_pdf = dir.path().join("zine_5p.pdf");
    merge_images_to_pdf(
        &page_imgs,
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::FitToImage,
        None,
    )
    .unwrap();

    let booklet_pdf = dir.path().join("zine_booklet.pdf");
    let (sheets, bytes) = wandel_core::create_booklet_pdf(&src_pdf, &booklet_pdf, 96).unwrap();
    assert_eq!(
        sheets, 4,
        "5-page PDF should pad to 8 pages = 4 2-up booklet sheets"
    );
    assert!(bytes > 0);
    let (page_count, _, _, _) = inspect_pdf(&booklet_pdf);
    assert_eq!(page_count, Some(4));
}

#[test]
fn v42_white_balance_rgb_histogram_video_crop_and_pdf_normalize() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        generate_image_preview, inspect_pdf, merge_images_to_pdf, normalize_pdf_pages, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Neutral gray 32x32 image -> warm temperature (+60) raises R and lowers B
    let gray_src = dir.path().join("gray.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(32, 32, Rgba([128, 128, 128, 255])))
        .save(&gray_src)
        .unwrap();

    let warm_out = dir.path().join("warm.png");
    convert_image(
        &gray_src,
        &warm_out,
        &ImageSettings {
            format: ImageFormat::Png,
            temperature: 60.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let warm_px = image::open(&warm_out)
        .unwrap()
        .to_rgba8()
        .get_pixel(16, 16)
        .0;
    assert!(
        warm_px[0] > 140 && warm_px[2] < 115,
        "Expected warm shift, got {:?}",
        warm_px
    );

    // Positive tint (+60) shifts toward magenta (+R, -G, +B)
    let tint_out = dir.path().join("tint.png");
    convert_image(
        &gray_src,
        &tint_out,
        &ImageSettings {
            format: ImageFormat::Png,
            tint: 60.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let tint_px = image::open(&tint_out)
        .unwrap()
        .to_rgba8()
        .get_pixel(16, 16)
        .0;
    assert!(
        tint_px[0] > tint_px[1] + 15 && tint_px[2] > tint_px[1] + 15,
        "Expected magenta tint shift, got {:?}",
        tint_px
    );

    // 2. Live 64-bin RGB channel histograms on ImagePreview
    let preview = generate_image_preview(&warm_out, &ImageSettings::default(), None).unwrap();
    assert_eq!(preview.luma_histogram.len(), 64);
    for histogram in &preview.rgb_histogram {
        assert_eq!(histogram.len(), 64);
        assert!(histogram.contains(&100));
    }

    // 3. Pure-Rust PDF Page Size Normalizer: mixed-size pages -> uniform A4 (595 x 842 pt)
    let p1 = dir.path().join("wide.png");
    let p2 = dir.path().join("tall.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(300, 100, Rgb([200, 80, 60])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(100, 300, Rgb([60, 120, 220])))
        .save(&p2)
        .unwrap();

    let mixed_pdf = dir.path().join("mixed.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &mixed_pdf,
        &ImageSettings::default(),
        PdfPageFit::FitToImage,
        None,
    )
    .unwrap();

    let a4_pdf = dir.path().join("normalized_a4.pdf");
    let (pages, bytes) = normalize_pdf_pages(&mixed_pdf, &a4_pdf, PdfPageFit::A4, 96).unwrap();
    assert_eq!(pages, 2);
    assert!(bytes > 0);
    let (norm_count, w_pt, h_pt, _) = inspect_pdf(&a4_pdf);
    assert_eq!(norm_count, Some(2));
    assert_eq!(w_pt, Some(595));
    assert_eq!(h_pt, Some(842));
}

#[test]
fn v43_tone_recovery_video_fades_and_pdf_poster_tile() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{inspect_pdf, merge_images_to_pdf, tile_pdf_poster, PdfPageFit};

    let dir = tempdir().unwrap();

    // 1. Split dark/mid/bright test image (left=dark 30, mid=100, right=bright 230)
    let tone_src = dir.path().join("tone_src.png");
    let buf = ImageBuffer::from_fn(60, 20, |x, _| {
        if x < 20 {
            Rgba([30, 30, 30, 255])
        } else if x < 40 {
            Rgba([100, 100, 100, 255])
        } else {
            Rgba([230, 230, 230, 255])
        }
    });
    DynamicImage::ImageRgba8(buf).save(&tone_src).unwrap();

    // +1.0 EV exposure roughly doubles midtone 100 -> ~200
    let ev_out = dir.path().join("ev_plus1.png");
    convert_image(
        &tone_src,
        &ev_out,
        &ImageSettings {
            format: ImageFormat::Png,
            exposure: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let ev_mid = image::open(&ev_out).unwrap().to_rgba8().get_pixel(30, 10).0[0];
    assert!(
        (ev_mid as i32 - 200).abs() <= 3,
        "Expected ~200 at +1 EV, got {}",
        ev_mid
    );

    // +80 shadows lifts dark (30 -> >85) while barely moving bright (230 -> ~231)
    let sh_out = dir.path().join("shadows_lift.png");
    convert_image(
        &tone_src,
        &sh_out,
        &ImageSettings {
            format: ImageFormat::Png,
            shadows: 80.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let sh_img = image::open(&sh_out).unwrap().to_rgba8();
    let sh_dark = sh_img.get_pixel(10, 10).0[0];
    let sh_bright = sh_img.get_pixel(50, 10).0[0];
    assert!(
        sh_dark > 80 && sh_bright <= 235,
        "Shadows lift mismatch: dark={}, bright={}",
        sh_dark,
        sh_bright
    );

    // -80 highlights pulls down bright (230 -> <175) while preserving dark (30 -> ~29)
    let hi_out = dir.path().join("highlights_pull.png");
    convert_image(
        &tone_src,
        &hi_out,
        &ImageSettings {
            format: ImageFormat::Png,
            highlights: -80.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let hi_img = image::open(&hi_out).unwrap().to_rgba8();
    let hi_dark = hi_img.get_pixel(10, 10).0[0];
    let hi_bright = hi_img.get_pixel(50, 10).0[0];
    assert!(
        hi_bright < 180 && (hi_dark as i32 - 30).abs() <= 3,
        "Highlights pull mismatch: dark={}, bright={}",
        hi_dark,
        hi_bright
    );

    // 2. Pure-Rust PDF Poster Tiler: 1-page PDF tiled 2x2 -> 4 printable poster pages
    let poster_img = dir.path().join("poster_page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(240, 240, Rgb([79, 70, 229])))
        .save(&poster_img)
        .unwrap();
    let src_pdf = dir.path().join("poster_src.pdf");
    merge_images_to_pdf(
        &[poster_img],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::FitToImage,
        None,
    )
    .unwrap();

    let tiled_pdf = dir.path().join("poster_2x2.pdf");
    let (tiles, bytes) = tile_pdf_poster(&src_pdf, &tiled_pdf, 2, 2, 96).unwrap();
    assert_eq!(tiles, 4);
    assert!(bytes > 0);
    let (tile_pages, _, _, _) = inspect_pdf(&tiled_pdf);
    assert_eq!(tile_pages, Some(4));
}

#[test]
fn v44_clarity_film_grain_and_pdf_header_footer() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{inspect_pdf, merge_images_to_pdf, stamp_pdf_header_footer, PdfPageFit};

    let dir = tempdir().unwrap();

    // 1. Film Grain on flat gray -> introduces visible pixel variance while keeping mean ~128
    let flat_src = dir.path().join("flat.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(40, 40, Rgba([128, 128, 128, 255])))
        .save(&flat_src)
        .unwrap();

    let grain_out = dir.path().join("grain.png");
    convert_image(
        &flat_src,
        &grain_out,
        &ImageSettings {
            format: ImageFormat::Png,
            grain_strength: 0.8,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let grain_img = image::open(&grain_out).unwrap().to_rgba8();
    let mut sum = 0u64;
    let mut diff_count = 0usize;
    for px in grain_img.pixels() {
        sum += u64::from(px[0]);
        if (px[0] as i32 - 128).abs() >= 3 {
            diff_count += 1;
        }
    }
    let mean = sum as f64 / (40.0 * 40.0);
    assert!(
        (mean - 128.0).abs() < 6.0,
        "Grain shifted mean too much: {}",
        mean
    );
    assert!(
        diff_count > 500,
        "Expected widespread film grain, got {} varied px",
        diff_count
    );

    // 2. Clarity on high-contrast vertical edge -> boosts contrast right across the boundary
    let edge_src = dir.path().join("edge.png");
    let edge_buf = ImageBuffer::from_fn(40, 20, |x, _| {
        if x < 20 {
            Rgba([90, 90, 90, 255])
        } else {
            Rgba([160, 160, 160, 255])
        }
    });
    DynamicImage::ImageRgba8(edge_buf).save(&edge_src).unwrap();

    let clarity_out = dir.path().join("clarity.png");
    convert_image(
        &edge_src,
        &clarity_out,
        &ImageSettings {
            format: ImageFormat::Png,
            clarity: 80.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let cl_img = image::open(&clarity_out).unwrap().to_rgba8();
    let left_edge = cl_img.get_pixel(19, 10).0[0];
    let right_edge = cl_img.get_pixel(20, 10).0[0];
    assert!(
        left_edge < 90 && right_edge > 160,
        "Expected clarity edge enhancement, got left={}, right={}",
        left_edge,
        right_edge
    );

    // 3. Lossless Vector PDF Header & Footer stamping on a 2-page PDF
    let p1 = dir.path().join("p1.png");
    let p2 = dir.path().join("p2.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([245, 245, 250])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([240, 245, 255])))
        .save(&p2)
        .unwrap();
    let src_pdf = dir.path().join("hf_src.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let hf_pdf = dir.path().join("hf_out.pdf");
    let (pages, bytes) = stamp_pdf_header_footer(
        &src_pdf,
        &hf_pdf,
        Some("Wandel Confidential"),
        Some("Page {n} of {total}"),
    )
    .unwrap();
    assert_eq!(pages, 2);
    assert!(bytes > std::fs::metadata(&src_pdf).unwrap().len());
    let (hf_count, _, _, _) = inspect_pdf(&hf_pdf);
    assert_eq!(hf_count, Some(2));
}

#[test]
fn v45_hue_split_tone_audio_eq_and_grayscale_pdf() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        convert_pdf_grayscale, inspect_pdf, merge_images_to_pdf, AudioEqPreset, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Hue shift +120 deg rotates pure red (240, 20, 20) -> pure green (~20, ~240, ~20)
    let red_src = dir.path().join("red.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(24, 24, Rgba([240, 20, 20, 255])))
        .save(&red_src)
        .unwrap();

    let hue_out = dir.path().join("hue120.png");
    convert_image(
        &red_src,
        &hue_out,
        &ImageSettings {
            format: ImageFormat::Png,
            hue_shift: 120.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let hue_px = image::open(&hue_out)
        .unwrap()
        .to_rgba8()
        .get_pixel(12, 12)
        .0;
    assert!(
        hue_px[1] > 210 && hue_px[0] < 45 && hue_px[2] < 45,
        "Expected green after +120 hue shift, got {:?}",
        hue_px
    );

    // 2. Split-toning: dark shadows tinted blue (#0040ff), bright highlights tinted amber (#ffaa00)
    let split_src = dir.path().join("split_src.png");
    let buf = ImageBuffer::from_fn(40, 20, |x, _| {
        if x < 20 {
            Rgba([30, 30, 30, 255])
        } else {
            Rgba([225, 225, 225, 255])
        }
    });
    DynamicImage::ImageRgba8(buf).save(&split_src).unwrap();

    let split_out = dir.path().join("split_out.png");
    convert_image(
        &split_src,
        &split_out,
        &ImageSettings {
            format: ImageFormat::Png,
            split_tone: Some(("#0040ff".into(), "#ffaa00".into(), 0.8)),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let sp_img = image::open(&split_out).unwrap().to_rgba8();
    let shadow_px = sp_img.get_pixel(10, 10).0;
    let high_px = sp_img.get_pixel(30, 10).0;
    assert!(
        shadow_px[2] > shadow_px[0] + 40,
        "Expected blue shadow tint, got {:?}",
        shadow_px
    );
    assert!(
        high_px[0] > high_px[2] + 40,
        "Expected warm amber highlight tint, got {:?}",
        high_px
    );

    // 3. Audio EQ preset filter strings
    assert!(AudioEqPreset::None.ffmpeg_filter().is_none());
    assert!(AudioEqPreset::Podcast.ffmpeg_filter().is_some());
    assert!(AudioEqPreset::BassBoost.ffmpeg_filter().is_some());
    assert!(AudioEqPreset::Telephone.ffmpeg_filter().is_some());

    // 4. Pure-Rust DeviceGray print-saver PDF
    let p1 = dir.path().join("c1.png");
    let p2 = dir.path().join("c2.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([220, 60, 80])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([40, 180, 110])))
        .save(&p2)
        .unwrap();
    let color_pdf = dir.path().join("color.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &color_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let gray_pdf = dir.path().join("gray.pdf");
    let (pages, bytes) = convert_pdf_grayscale(&color_pdf, &gray_pdf, 96, 80).unwrap();
    assert_eq!(pages, 2);
    assert!(bytes > 0);
    let (gray_count, _, _, _) = inspect_pdf(&gray_pdf);
    assert_eq!(gray_count, Some(2));
}

#[test]
fn v46_video_text_tiled_and_timed_watermark() {
    use std::sync::atomic::AtomicBool;
    use wandel_core::video_engine::convert_video;
    use wandel_core::{
        probe_hardware, render_text_watermark_png, TextWatermarkSettings, VideoSettings,
        WatermarkPosition,
    };

    let dir = tempdir().unwrap();

    // 1. Render single-position text watermark PNG and verify non-zero alpha pixels
    let single_png = dir.path().join("wm_single.png");
    let twm = TextWatermarkSettings {
        text: "Wandel Studio".into(),
        font_size_percent: 6.0,
        color: "#ffffff".into(),
        opacity: 0.9,
        margin_px: 16,
        position: WatermarkPosition::BottomRight,
        tiled: false,
        custom_x: None,
        custom_y: None,
    };
    render_text_watermark_png(640, 360, &twm, &single_png).unwrap();
    let single_img = image::open(&single_png).unwrap().to_rgba8();
    assert_eq!(single_img.dimensions(), (640, 360));
    assert!(
        single_img.pixels().any(|p| p[3] > 20),
        "Expected visible text watermark pixels"
    );

    // 2. Render diagonal tiled text watermark PNG
    let tiled_png = dir.path().join("wm_tiled.png");
    let mut tiled_twm = twm.clone();
    tiled_twm.tiled = true;
    render_text_watermark_png(640, 360, &tiled_twm, &tiled_png).unwrap();
    let tiled_img = image::open(&tiled_png).unwrap().to_rgba8();
    assert!(
        tiled_img.pixels().any(|p| p[3] > 20),
        "Expected visible tiled text watermark pixels"
    );

    // 3. End-to-end FFmpeg video test with timed text watermark (0.2s..=1.0s) if FFmpeg is installed
    let ffmpeg = if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok()
    {
        Some(std::path::PathBuf::from("ffmpeg"))
    } else {
        None
    };
    if let Some(ffmpeg_path) = ffmpeg {
        let src_mp4 = dir.path().join("src.mp4");
        let gen = std::process::Command::new(&ffmpeg_path)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=1.2:size=320x240:rate=15",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&src_mp4)
            .status();
        if gen.map(|s| s.success()).unwrap_or(false) {
            let out_mp4 = dir.path().join("watermarked.mp4");
            let hw = probe_hardware(Some(&ffmpeg_path), None);
            let cancel = AtomicBool::new(false);
            let settings = VideoSettings {
                use_hardware_accel: false,
                text_watermark: Some(twm),
                watermark_start_secs: Some(0.2),
                watermark_end_secs: Some(1.0),
                ..Default::default()
            };
            let bytes = convert_video(
                &src_mp4,
                &out_mp4,
                &settings,
                Some(1.2),
                &hw,
                &ffmpeg_path,
                2,
                &cancel,
                |_| {},
            )
            .unwrap();
            assert!(
                bytes > 1000,
                "Expected valid watermarked MP4, got {} bytes",
                bytes
            );
        }
    }
}

#[test]
fn v47_halation_chromatic_video_caption_and_pdf_bates() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        bates_number_pdf, inspect_pdf, merge_images_to_pdf, render_video_caption_png, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Halation: bright white square in center of black canvas produces warm red glow around edges
    let bright_src = dir.path().join("bright_box.png");
    let buf = ImageBuffer::from_fn(48, 48, |x, y| {
        if (18..30).contains(&x) && (18..30).contains(&y) {
            Rgba([255, 255, 255, 255])
        } else {
            Rgba([10, 10, 10, 255])
        }
    });
    DynamicImage::ImageRgba8(buf).save(&bright_src).unwrap();

    let hal_out = dir.path().join("halation.png");
    convert_image(
        &bright_src,
        &hal_out,
        &ImageSettings {
            format: ImageFormat::Png,
            halation_strength: 0.9,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let hal_img = image::open(&hal_out).unwrap().to_rgba8();
    let edge_glow = hal_img.get_pixel(16, 24).0;
    assert!(
        edge_glow[0] > edge_glow[2] + 10 && edge_glow[0] > 20,
        "Expected warm red-amber halation bloom near bright edge, got {:?}",
        edge_glow
    );

    // 2. Chromatic Aberration: white vertical bar splits into red/blue fringes horizontally
    let ca_out = dir.path().join("chromatic.png");
    convert_image(
        &bright_src,
        &ca_out,
        &ImageSettings {
            format: ImageFormat::Png,
            chromatic_aberration_px: 4,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let ca_img = image::open(&ca_out).unwrap().to_rgba8();
    // Left fringe (x=15) picks up shifted Blue from x=19; right fringe (x=32) picks up shifted Red from x=28
    let left_fringe = ca_img.get_pixel(15, 24).0;
    let right_fringe = ca_img.get_pixel(32, 24).0;
    assert!(
        left_fringe[2] > 200 && left_fringe[0] < 30,
        "Expected blue left fringe, got {:?}",
        left_fringe
    );
    assert!(
        right_fringe[0] > 200 && right_fringe[2] < 30,
        "Expected red right fringe, got {:?}",
        right_fringe
    );

    // 3. Video caption bar PNG renders opaque bottom strip and transparent top
    let cap_png = dir.path().join("video_caption.png");
    render_video_caption_png(640, 360, "Wandel v4.7 Demo", &cap_png).unwrap();
    let cap_img = image::open(&cap_png).unwrap().to_rgba8();
    assert_eq!(cap_img.dimensions(), (640, 360));
    assert_eq!(
        cap_img.get_pixel(10, 10).0[3],
        0,
        "Top should remain transparent"
    );
    assert!(
        cap_img.get_pixel(320, 350).0[3] > 150,
        "Bottom caption banner should be visible"
    );

    // 4. Lossless Vector PDF Bates Numbering on 2-page PDF
    let p1 = dir.path().join("b1.png");
    let p2 = dir.path().join("b2.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([250, 250, 250])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([245, 245, 245])))
        .save(&p2)
        .unwrap();
    let src_pdf = dir.path().join("bates_src.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let bates_pdf = dir.path().join("bates_out.pdf");
    let (pages, bytes) = bates_number_pdf(&src_pdf, &bates_pdf, "EXHIBIT-", 100, 6).unwrap();
    assert_eq!(pages, 2);
    assert!(bytes > std::fs::metadata(&src_pdf).unwrap().len());
    let (out_pages, _, _, _) = inspect_pdf(&bates_pdf);
    assert_eq!(out_pages, Some(2));
}

#[test]
fn v48_dehaze_gallery_border_and_pdf_logo_stamp() {
    use image::{DynamicImage, ImageBuffer, Rgb, Rgba};
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, stamp_pdf_image, ImageFormat, ImageSettings, PdfPageFit,
        WatermarkPosition,
    };

    let dir = tempdir().unwrap();

    // 1. Atmospheric Dehaze increases contrast on a washed-out hazy photo
    let hazy_src = dir.path().join("hazy.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(48, 48, |x, y| {
        // Low-contrast misty gradient centered around gray ~175..210
        let v = (175 + ((x + y) % 36)) as u8;
        Rgb([v, v.saturating_sub(4), v.saturating_add(4)])
    }))
    .save(&hazy_src)
    .unwrap();

    let dehazed_out = dir.path().join("dehazed.png");
    convert_image(
        &hazy_src,
        &dehazed_out,
        &ImageSettings {
            format: ImageFormat::Png,
            dehaze: 85.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let orig_img = image::open(&hazy_src).unwrap().to_rgb8();
    let dehazed_img = image::open(&dehazed_out).unwrap().to_rgb8();
    let orig_min = orig_img.pixels().map(|p| p[0]).min().unwrap();
    let dehazed_min = dehazed_img.pixels().map(|p| p[0]).min().unwrap();
    assert!(
        dehazed_min < orig_min,
        "Expected dehaze to deepen washed-out shadows ({} < {})",
        dehazed_min,
        orig_min
    );

    // 2. Solid Gallery Mat Border expands canvas by 2 * border_px with exact hex color
    let border_out = dir.path().join("bordered.png");
    convert_image(
        &hazy_src,
        &border_out,
        &ImageSettings {
            format: ImageFormat::Png,
            border_px: 12,
            border_hex: Some("#112233".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let bordered = image::open(&border_out).unwrap().to_rgba8();
    assert_eq!(bordered.dimensions(), (48 + 24, 48 + 24));
    assert_eq!(bordered.get_pixel(2, 2).0, [0x11, 0x22, 0x33, 255]);

    // 3. Lossless PDF Logo / Signature Image Stamping with alpha /SMask
    let page_img = dir.path().join("page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([250, 250, 250])))
        .save(&page_img)
        .unwrap();
    let src_pdf = dir.path().join("contract.pdf");
    merge_images_to_pdf(
        &[page_img],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let logo_png = dir.path().join("sig.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_fn(40, 20, |x, y| {
        if (8..32).contains(&x) && (4..16).contains(&y) {
            Rgba([20, 60, 180, 220])
        } else {
            Rgba([0, 0, 0, 0])
        }
    }))
    .save(&logo_png)
    .unwrap();

    let stamped_pdf = dir.path().join("contract_signed.pdf");
    let (pages, bytes) = stamp_pdf_image(
        &src_pdf,
        &logo_png,
        &stamped_pdf,
        22.0,
        WatermarkPosition::BottomRight,
    )
    .unwrap();
    assert_eq!(pages, 1);
    assert!(bytes > std::fs::metadata(&src_pdf).unwrap().len());
    let (out_pages, _, _, _) = inspect_pdf(&stamped_pdf);
    assert_eq!(out_pages, Some(1));
}

#[test]
fn v49_fine_rotate_tilt_shift_and_pdf_margins() {
    use image::{DynamicImage, ImageBuffer, Rgb};
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        add_pdf_margins, inspect_pdf, merge_images_to_pdf, ImageFormat, ImageSettings, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Fine Rotation (+5.0 deg) preserves non-black corners via automatic inscribed crop
    let solid_src = dir.path().join("solid.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 80, Rgb([40, 120, 200])))
        .save(&solid_src)
        .unwrap();

    let rot_out = dir.path().join("straightened.png");
    convert_image(
        &solid_src,
        &rot_out,
        &ImageSettings {
            format: ImageFormat::Png,
            fine_rotate_deg: 5.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let rot_img = image::open(&rot_out).unwrap().to_rgb8();
    let (rw, rh) = rot_img.dimensions();
    assert!(
        rw < 120 && rh < 80,
        "Expected inscribed crop < 120x80, got {}x{}",
        rw,
        rh
    );
    let corner = rot_img.get_pixel(0, 0).0;
    assert!(
        corner[2] > 180,
        "Corner must not be black wedge after inscribed crop, got {:?}",
        corner
    );

    // 2. Tilt-Shift keeps center row crisp while softening top/bottom edges
    let stripes_src = dir.path().join("stripes.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(80, 80, |x, _y| {
        if (x / 2) % 2 == 0 {
            Rgb([255, 255, 255])
        } else {
            Rgb([0, 0, 0])
        }
    }))
    .save(&stripes_src)
    .unwrap();

    let ts_out = dir.path().join("tilt_shift.png");
    convert_image(
        &stripes_src,
        &ts_out,
        &ImageSettings {
            format: ImageFormat::Png,
            tilt_shift: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let ts_img = image::open(&ts_out).unwrap().to_rgb8();
    let row_contrast = |y: u32| -> u8 {
        let mut min_v = 255u8;
        let mut max_v = 0u8;
        for x in 10..70 {
            let v = ts_img.get_pixel(x, y).0[0];
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        max_v - min_v
    };
    let center_c = row_contrast(40);
    let top_c = row_contrast(2);
    assert!(
        center_c > top_c + 100,
        "Expected sharp center ({}) vs blurred top ({})",
        center_c,
        top_c
    );

    // 3. Lossless PDF Binding / Note Margins expands MediaBox by exact point deltas
    let page_img = dir.path().join("m_page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([240, 240, 240])))
        .save(&page_img)
        .unwrap();
    let src_pdf = dir.path().join("margins_src.pdf");
    merge_images_to_pdf(
        &[page_img],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let padded_pdf = dir.path().join("margins_out.pdf");
    let (pages, bytes) = add_pdf_margins(&src_pdf, &padded_pdf, 36.0, 18.0, 24.0, 12.0).unwrap();
    assert_eq!(pages, 1);
    assert!(bytes > 0);
    let (out_pages, _, _, _) = inspect_pdf(&padded_pdf);
    assert_eq!(out_pages, Some(1));

    let doc = lopdf::Document::load(&padded_pdf).unwrap();
    let first_page_id = *doc.get_pages().values().next().unwrap();
    let mb = doc
        .get_object(first_page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"MediaBox")
        .unwrap()
        .as_array()
        .unwrap();
    let x0 = mb[0].as_float().unwrap();
    let y0 = mb[1].as_float().unwrap();
    let x1 = mb[2].as_float().unwrap();
    let y1 = mb[3].as_float().unwrap();
    assert!((x0 - (-36.0)).abs() < 0.5, "Expected x0 = -36, got {}", x0);
    assert!((y0 - (-12.0)).abs() < 0.5, "Expected y0 = -12, got {}", y0);
    assert!(
        (x1 - (595.28 + 18.0)).abs() < 1.0,
        "Expected x1 ~ 613.28, got {}",
        x1
    );
    assert!(
        (y1 - (841.89 + 24.0)).abs() < 1.0,
        "Expected y1 ~ 865.89, got {}",
        y1
    );
}

#[test]
fn v50_color_splash_posterize_and_pdf_qr_stamp() {
    use image::{DynamicImage, ImageBuffer, Rgb};
    use std::collections::HashSet;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, stamp_pdf_qr, ImageFormat, ImageSettings, PdfPageFit,
        WatermarkPosition,
    };

    let dir = tempdir().unwrap();

    // 1. Selective Color Splash keeps red saturated while turning blue neutral gray
    let split_src = dir.path().join("red_blue.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(48, 32, |x, _y| {
        if x < 24 {
            Rgb([230, 30, 30]) // Red (hue ~0)
        } else {
            Rgb([30, 60, 230]) // Blue (hue ~230)
        }
    }))
    .save(&split_src)
    .unwrap();

    let splash_out = dir.path().join("splash.png");
    convert_image(
        &split_src,
        &splash_out,
        &ImageSettings {
            format: ImageFormat::Png,
            color_splash_hue: Some(0.0),
            color_splash_tolerance: 30.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let sp_img = image::open(&splash_out).unwrap().to_rgb8();
    let red_px = sp_img.get_pixel(8, 16).0;
    let blue_px = sp_img.get_pixel(36, 16).0;
    assert!(
        red_px[0] > 200 && red_px[1] < 50,
        "Red half should remain vibrant red, got {:?}",
        red_px
    );
    assert!(
        (blue_px[0] as i32 - blue_px[2] as i32).abs() <= 2,
        "Blue half should be desaturated to neutral gray, got {:?}",
        blue_px
    );

    // 2. Posterize (levels = 4) quantizes a 0..255 gradient to at most 4 distinct channel values
    let grad_src = dir.path().join("grad.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(256, 16, |x, _y| {
        let v = x as u8;
        Rgb([v, v, v])
    }))
    .save(&grad_src)
    .unwrap();

    let post_out = dir.path().join("posterized.png");
    convert_image(
        &grad_src,
        &post_out,
        &ImageSettings {
            format: ImageFormat::Png,
            posterize_levels: 4,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let post_img = image::open(&post_out).unwrap().to_rgb8();
    let unique: HashSet<u8> = post_img.pixels().map(|p| p[0]).collect();
    assert!(
        unique.len() <= 4 && unique.len() >= 2,
        "Expected <= 4 quantized tones, got {:?}",
        unique
    );

    // 3. Lossless PDF QR Code Stamping preserves page count and embeds QR XObject
    let page_img = dir.path().join("qr_page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([250, 250, 250])))
        .save(&page_img)
        .unwrap();
    let src_pdf = dir.path().join("invoice.pdf");
    merge_images_to_pdf(
        &[page_img],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let qr_pdf = dir.path().join("invoice_qr.pdf");
    let (pages, bytes) = stamp_pdf_qr(
        &src_pdf,
        &qr_pdf,
        "https://github.com/meghrazchi/wandel",
        72.0,
        WatermarkPosition::BottomRight,
    )
    .unwrap();
    assert_eq!(pages, 1);
    assert!(bytes > std::fs::metadata(&src_pdf).unwrap().len());
    let (out_pages, _, _, _) = inspect_pdf(&qr_pdf);
    assert_eq!(out_pages, Some(1));
}

#[test]
fn v51_orton_sketch_and_strip_pdf_annotations() {
    use image::{DynamicImage, ImageBuffer, Rgb};
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, strip_pdf_annotations, ImageFormat, ImageSettings,
        PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Orton Dreamy Glow lifts luminance smoothly on a midtone scene
    let mid_src = dir.path().join("midtone.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(48, 48, Rgb([100, 120, 140])))
        .save(&mid_src)
        .unwrap();

    let orton_out = dir.path().join("orton.png");
    convert_image(
        &mid_src,
        &orton_out,
        &ImageSettings {
            format: ImageFormat::Png,
            orton_glow: 0.9,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let orton_img = image::open(&orton_out).unwrap().to_rgb8();
    let px = orton_img.get_pixel(24, 24).0;
    assert!(
        px[0] > 120 && px[1] > 140,
        "Orton glow should lift midtone luminance via screen blend, got {:?}",
        px
    );

    // 2. Charcoal Ink Sketch turns flat areas light paper and darkens sharp high-contrast edges
    let step_src = dir.path().join("step.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(48, 48, |x, _y| {
        if x < 24 {
            Rgb([20, 20, 20])
        } else {
            Rgb([240, 240, 240])
        }
    }))
    .save(&step_src)
    .unwrap();

    let sketch_out = dir.path().join("sketch.png");
    convert_image(
        &step_src,
        &sketch_out,
        &ImageSettings {
            format: ImageFormat::Png,
            sketch_strength: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let sk_img = image::open(&sketch_out).unwrap().to_rgb8();
    let flat_px = sk_img.get_pixel(6, 24).0[0];
    let edge_px = sk_img.get_pixel(24, 24).0[0];
    assert!(
        flat_px > 230 && edge_px < 120,
        "Expected light paper on flat region ({}) and dark ink on edge ({})",
        flat_px,
        edge_px
    );

    // 3. Lossless PDF Annotation Stripper removes injected /Annots entries
    let page_img = dir.path().join("ann_page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([250, 250, 250])))
        .save(&page_img)
        .unwrap();
    let base_pdf = dir.path().join("annotated.pdf");
    merge_images_to_pdf(
        &[page_img],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    // Inject 2 dummy /Annots dictionaries onto page 1
    let mut doc = lopdf::Document::load(&base_pdf).unwrap();
    let page_id = *doc.get_pages().values().next().unwrap();
    let mut a1 = lopdf::Dictionary::new();
    a1.set("Subtype", lopdf::Object::Name(b"Text".to_vec()));
    let a1_id = doc.add_object(lopdf::Object::Dictionary(a1));
    let mut a2 = lopdf::Dictionary::new();
    a2.set("Subtype", lopdf::Object::Name(b"Link".to_vec()));
    let a2_id = doc.add_object(lopdf::Object::Dictionary(a2));
    doc.get_object_mut(page_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set(
            "Annots",
            lopdf::Object::Array(vec![
                lopdf::Object::Reference(a1_id),
                lopdf::Object::Reference(a2_id),
            ]),
        );
    doc.save(&base_pdf).unwrap();

    let clean_pdf = dir.path().join("clean_annots.pdf");
    let (pages, removed, bytes) = strip_pdf_annotations(&base_pdf, &clean_pdf).unwrap();
    assert_eq!(pages, 1);
    assert_eq!(removed, 2);
    assert!(bytes > 0);
    let (out_pages, _, _, _) = inspect_pdf(&clean_pdf);
    assert_eq!(out_pages, Some(1));
    let clean_doc = lopdf::Document::load(&clean_pdf).unwrap();
    let clean_pid = *clean_doc.get_pages().values().next().unwrap();
    assert!(
        clean_doc
            .get_object(clean_pid)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Annots")
            .is_err(),
        "Expected /Annots to be removed"
    );
}

#[test]
fn v52_flexible_crop_image_video_and_pdf_box() {
    use image::{DynamicImage, ImageBuffer, Rgb};
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        crop_pdf_box, inspect_pdf, merge_images_to_pdf, ImageFormat, ImageSettings, NormalizedCrop,
        PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Flexible Image Custom Crop extracts exact sub-region dimensions and pixel color
    let quad_src = dir.path().join("quad.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(100, 100, |x, y| {
        if (20..80).contains(&x) && (10..60).contains(&y) {
            Rgb([40, 210, 90])
        } else {
            Rgb([20, 20, 20])
        }
    }))
    .save(&quad_src)
    .unwrap();

    let cropped_img_out = dir.path().join("quad_crop.png");
    convert_image(
        &quad_src,
        &cropped_img_out,
        &ImageSettings {
            format: ImageFormat::Png,
            custom_crop: Some(NormalizedCrop {
                x: 0.2,
                y: 0.1,
                width: 0.6,
                height: 0.5,
            }),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let ci = image::open(&cropped_img_out).unwrap().to_rgb8();
    assert_eq!(ci.dimensions(), (60, 50));
    assert_eq!(ci.get_pixel(30, 25).0, [40, 210, 90]);

    // 2. Flexible Video Custom Crop via FFmpeg (even-aligned output dimensions)
    if let Some(ffmpeg) = find_bin("ffmpeg") {
        let clip = dir.path().join("vcrop_src.mp4");
        let st = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=0.6:size=160x120:rate=15",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(st.success());

        let vout = dir.path().join("vcrop_out.mp4");
        let vsettings = wandel_core::VideoSettings {
            use_hardware_accel: false,
            custom_crop: Some(NormalizedCrop {
                x: 0.25,
                y: 0.25,
                width: 0.5,
                height: 0.5,
            }),
            ..Default::default()
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let bytes = wandel_core::video_engine::convert_video(
            &clip,
            &vout,
            &vsettings,
            Some(0.6),
            &wandel_core::HardwareCapabilities::default(),
            &ffmpeg,
            2,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert!(bytes > 0);
    }

    // 3. Lossless PDF Custom Region Crop updates MediaBox & CropBox accurately
    let page_img = dir.path().join("crop_page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([245, 245, 245])))
        .save(&page_img)
        .unwrap();
    let src_pdf = dir.path().join("pdf_crop_src.pdf");
    merge_images_to_pdf(
        &[page_img],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let cropped_pdf = dir.path().join("pdf_crop_out.pdf");
    let (pages, bytes) = crop_pdf_box(&src_pdf, &cropped_pdf, 0.1, 0.2, 0.5, 0.5).unwrap();
    assert_eq!(pages, 1);
    assert!(bytes > 0);
    let (out_pages, _, _, _) = inspect_pdf(&cropped_pdf);
    assert_eq!(out_pages, Some(1));

    let doc = lopdf::Document::load(&cropped_pdf).unwrap();
    let pid = *doc.get_pages().values().next().unwrap();
    let mb = doc
        .get_object(pid)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"MediaBox")
        .unwrap()
        .as_array()
        .unwrap();
    let x0 = mb[0].as_float().unwrap();
    let y0 = mb[1].as_float().unwrap();
    let x1 = mb[2].as_float().unwrap();
    let y1 = mb[3].as_float().unwrap();
    assert!(((x1 - x0) - 595.28 * 0.5).abs() < 1.5);
    assert!(((y1 - y0) - 841.89 * 0.5).abs() < 1.5);
}

#[test]
fn v54_halftone_radial_blur_and_pdf_odd_even_split() {
    use image::{DynamicImage, ImageBuffer, Rgb};
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, split_pdf_odd_even, ImageFormat, ImageSettings,
        PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Halftone Dot-Screen draws dark ink dot in dark cell and clean paper in bright cell
    let bw_src = dir.path().join("ht_src.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(64, 32, |x, _y| {
        if x < 32 {
            Rgb([15, 15, 15])
        } else {
            Rgb([250, 250, 250])
        }
    }))
    .save(&bw_src)
    .unwrap();

    let ht_out = dir.path().join("halftone.png");
    convert_image(
        &bw_src,
        &ht_out,
        &ImageSettings {
            format: ImageFormat::Png,
            halftone_dot_px: 8,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let ht_img = image::open(&ht_out).unwrap().to_rgb8();
    let dark_center = ht_img.get_pixel(4, 4).0[0];
    let bright_center = ht_img.get_pixel(36, 4).0[0];
    assert!(
        dark_center < 60 && bright_center > 235,
        "Expected dark dot ({}) in dark cell and bright paper ({}) in bright cell",
        dark_center,
        bright_center
    );

    // 2. Radial Action Zoom Blur preserves center pixel while softening outer stripes
    let stripes_src = dir.path().join("rad_src.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(80, 80, |x, _y| {
        if (x / 2) % 2 == 0 {
            Rgb([255, 255, 255])
        } else {
            Rgb([0, 0, 0])
        }
    }))
    .save(&stripes_src)
    .unwrap();

    let rad_out = dir.path().join("radial.png");
    convert_image(
        &stripes_src,
        &rad_out,
        &ImageSettings {
            format: ImageFormat::Png,
            radial_blur: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let rad_img = image::open(&rad_out).unwrap().to_rgb8();
    let center_diff =
        (rad_img.get_pixel(40, 40).0[0] as i32 - rad_img.get_pixel(42, 40).0[0] as i32).abs();
    let edge_diff =
        (rad_img.get_pixel(74, 40).0[0] as i32 - rad_img.get_pixel(76, 40).0[0] as i32).abs();
    assert!(
        center_diff > edge_diff,
        "Expected sharper center contrast ({}) than outer radial-blurred edge ({})",
        center_diff,
        edge_diff
    );

    // 3. Lossless PDF Odd/Even Page Splitter splits 5 pages into 3 odd + 2 even
    let mut pages_imgs = Vec::new();
    for i in 0..5 {
        let p = dir.path().join(format!("oe_{}.png", i));
        let v = (200 + i * 10) as u8;
        DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 160, Rgb([v, v, v])))
            .save(&p)
            .unwrap();
        pages_imgs.push(p);
    }
    let src_pdf = dir.path().join("five_pages.pdf");
    merge_images_to_pdf(
        &pages_imgs,
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let odd_pdf = dir.path().join("five_odd.pdf");
    let even_pdf = dir.path().join("five_even.pdf");
    let (odd_n, even_n, odd_b, even_b) = split_pdf_odd_even(&src_pdf, &odd_pdf, &even_pdf).unwrap();
    assert_eq!(odd_n, 3);
    assert_eq!(even_n, 2);
    assert!(odd_b > 0 && even_b > 0);
    assert_eq!(inspect_pdf(&odd_pdf).0, Some(3));
    assert_eq!(inspect_pdf(&even_pdf).0, Some(2));
}

#[test]
fn v55_solarize_emboss_and_pdf_duplicate_pages() {
    use image::{DynamicImage, ImageBuffer, Rgb};
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        duplicate_pdf_pages, inspect_pdf, merge_images_to_pdf, ImageFormat, ImageSettings,
        PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Darkroom Solarize leaves dark pixels untouched and inverts bright pixels >= threshold
    let sol_src = dir.path().join("sol_src.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(48, 32, |x, _y| {
        if x < 24 {
            Rgb([60, 60, 60]) // below threshold 128 -> stays 60
        } else {
            Rgb([220, 220, 220]) // >= 128 -> 255 - 220 = 35
        }
    }))
    .save(&sol_src)
    .unwrap();

    let sol_out = dir.path().join("solarized.png");
    convert_image(
        &sol_src,
        &sol_out,
        &ImageSettings {
            format: ImageFormat::Png,
            solarize_threshold: 128,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let sol_img = image::open(&sol_out).unwrap().to_rgb8();
    assert_eq!(sol_img.get_pixel(8, 16).0, [60, 60, 60]);
    assert_eq!(sol_img.get_pixel(36, 16).0, [35, 35, 35]);

    // 2. 3D Emboss maps flat region to neutral mid-gray (128) and accentuates sharp edge
    let emb_out = dir.path().join("embossed.png");
    convert_image(
        &sol_src,
        &emb_out,
        &ImageSettings {
            format: ImageFormat::Png,
            emboss_strength: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let emb_img = image::open(&emb_out).unwrap().to_rgb8();
    let flat = emb_img.get_pixel(8, 16).0[0];
    let edge = emb_img.get_pixel(24, 16).0[0];
    assert!(
        (flat as i32 - 128).abs() <= 2,
        "Flat region should map to neutral mid-gray 128, got {}",
        flat
    );
    assert!(
        (edge as i32 - 128).abs() > 60,
        "Sharp edge should pop strongly off mid-gray, got {}",
        edge
    );

    // 3. Lossless PDF Page Duplicator turns 2-page PDF into 6-page PDF (3x copies)
    let p1 = dir.path().join("dup1.png");
    let p2 = dir.path().join("dup2.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 160, Rgb([230, 230, 230])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 160, Rgb([200, 200, 200])))
        .save(&p2)
        .unwrap();
    let src_pdf = dir.path().join("two_pages.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let col_pdf = dir.path().join("dup_collated.pdf");
    let (pages_c, bytes_c) = duplicate_pdf_pages(&src_pdf, &col_pdf, 3, true).unwrap();
    assert_eq!(pages_c, 6);
    assert!(bytes_c > 0);
    assert_eq!(inspect_pdf(&col_pdf).0, Some(6));

    let uncol_pdf = dir.path().join("dup_uncollated.pdf");
    let (pages_u, bytes_u) = duplicate_pdf_pages(&src_pdf, &uncol_pdf, 3, false).unwrap();
    assert_eq!(pages_u, 6);
    assert!(bytes_u > 0);
    assert_eq!(inspect_pdf(&uncol_pdf).0, Some(6));
}

#[test]
fn v56_pure_rust_srt_burn_in_without_libass() {
    use std::process::Command;
    use wandel_core::video_engine::convert_video;
    use wandel_core::{
        parse_subtitle_file, render_subtitle_cue_png, SubtitlePosition, SubtitleStyle, VideoFormat,
        VideoSettings, VideoTarget,
    };

    let dir = tempdir().unwrap();

    // 1. Parse .srt with HTML tags and timing offset
    let srt_path = dir.path().join("IMG_0110_rough.srt");
    std::fs::write(
        &srt_path,
        "\u{feff}1\r\n00:00:00,200 --> 00:00:01,100\r\n<i>Hello Instagram Reels!</i>\r\nSecond line here\r\n\r\n2\r\n00:00:01,200 --> 00:00:02,000\r\nZero libass required\r\n",
    )
    .unwrap();
    let cues = parse_subtitle_file(&srt_path, 0.0).unwrap();
    assert_eq!(cues.len(), 2);
    assert_eq!(cues[0].text, "Hello Instagram Reels!\nSecond line here");
    assert!((cues[0].start_secs - 0.2).abs() < 0.01);
    assert!((cues[1].end_secs - 2.0).abs() < 0.01);

    let shifted = parse_subtitle_file(&srt_path, 0.5).unwrap();
    assert!((shifted[0].start_secs - 0.7).abs() < 0.01);

    // 2. Parse .vtt with dot timestamps and cue settings
    let vtt_path = dir.path().join("captions.vtt");
    std::fs::write(
        &vtt_path,
        "WEBVTT\n\n00:00.500 --> 00:01.800 align:center\nTikTok caption test\n",
    )
    .unwrap();
    let vtt_cues = parse_subtitle_file(&vtt_path, 0.0).unwrap();
    assert_eq!(vtt_cues.len(), 1);
    assert_eq!(vtt_cues[0].text, "TikTok caption test");

    // 3. Pure-Rust styled PNG cue rendering at 9:16 portrait SocialSafe position
    let cue_png = dir.path().join("cue_social.png");
    render_subtitle_cue_png(
        360,
        640,
        "Hello Instagram Reels!\nSecond line here",
        SubtitleStyle::ViralPill,
        SubtitlePosition::SocialSafe,
        4.5,
        &cue_png,
    )
    .unwrap();
    let rendered = image::open(&cue_png).unwrap().to_rgba8();
    assert_eq!(rendered.dimensions(), (360, 640));
    let safe_band_opaque = (380..520)
        .flat_map(|y| (40..320).map(move |x| (x, y)))
        .filter(|&(x, y)| rendered.get_pixel(x, y).0[3] > 128)
        .count();
    assert!(
        safe_band_opaque > 500,
        "Expected styled subtitle pill pixels in social-safe band, got {}",
        safe_band_opaque
    );

    // 4. End-to-end FFmpeg burn-in without libass (if ffmpeg is installed)
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let ffprobe = find_bin("ffprobe");
    let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());
    let clip = dir.path().join("portrait.mp4");
    let st = Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x1e1b4b:s=360x640:d=2.2:r=24",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(st.success());

    let out_mp4 = dir.path().join("portrait_subbed.mp4");
    let settings = VideoSettings {
        target: VideoTarget::Video(VideoFormat::Mp4H264),
        use_hardware_accel: false,
        subtitle_path: Some(srt_path),
        subtitle_position: SubtitlePosition::SocialSafe,
        subtitle_style: SubtitleStyle::ViralPill,
        subtitle_size_percent: 4.5,
        subtitle_offset_secs: 0.0,
        subtitle_soft_mux: false,
        ..Default::default()
    };
    let bytes = convert_video(
        &clip,
        &out_mp4,
        &settings,
        Some(2.2),
        &hw,
        &ffmpeg,
        2,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(
        bytes > 1000,
        "Expected valid burned-in MP4, got {} bytes",
        bytes
    );
    assert!(out_mp4.exists());
}

#[test]
fn v57_oil_paint_thermal_pdf_chunks_and_audio_mix() {
    use image::Rgb;
    use std::process::Command;
    use wandel_core::image_engine::convert_image;
    use wandel_core::video_engine::convert_video;
    use wandel_core::{
        inspect_pdf, merge_images_to_pdf, split_pdf_chunks, PdfPageFit, VideoFormat, VideoSettings,
        VideoTarget,
    };

    let dir = tempdir().unwrap();

    // 1. Oil Paint preserves flat regions and smooths salt-and-pepper noise
    let noisy_src = dir.path().join("noisy.png");
    let mut noisy = ImageBuffer::from_pixel(40, 40, Rgb([40u8, 120, 200]));
    noisy.put_pixel(20, 20, Rgb([250, 250, 250])); // isolated outlier pixel
    DynamicImage::ImageRgb8(noisy).save(&noisy_src).unwrap();

    let oil_out = dir.path().join("oil.png");
    convert_image(
        &noisy_src,
        &oil_out,
        &ImageSettings {
            format: ImageFormat::Png,
            oil_paint_radius: 2,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let oil_img = image::open(&oil_out).unwrap().to_rgb8();
    assert_eq!(
        oil_img.get_pixel(20, 20).0,
        [40, 120, 200],
        "Oil paint should absorb isolated outlier pixel into dominant neighborhood color"
    );

    // 2. Thermal False-Color maps black -> deep indigo, mid-gray -> crimson-red, white -> hot pale yellow
    let grad_src = dir.path().join("grad.png");
    let grad = ImageBuffer::from_fn(30, 10, |x, _| {
        if x < 10 {
            Rgb([0u8, 0, 0])
        } else if x < 20 {
            Rgb([128u8, 128, 128])
        } else {
            Rgb([255u8, 255, 255])
        }
    });
    DynamicImage::ImageRgb8(grad).save(&grad_src).unwrap();

    let therm_out = dir.path().join("thermal.png");
    convert_image(
        &grad_src,
        &therm_out,
        &ImageSettings {
            format: ImageFormat::Png,
            thermal_strength: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let therm_img = image::open(&therm_out).unwrap().to_rgb8();
    assert_eq!(therm_img.get_pixel(4, 5).0, [11, 4, 28]);
    assert!(therm_img.get_pixel(15, 5).0[0] > 180);
    assert_eq!(therm_img.get_pixel(25, 5).0, [252, 253, 191]);

    // 3. Lossless PDF Fixed-Page Chunk Splitter splits 5 pages into 3 chunks (2, 2, 1)
    let mut page_imgs = Vec::new();
    for i in 0..5 {
        let p = dir.path().join(format!("p{}.png", i));
        DynamicImage::ImageRgb8(ImageBuffer::from_pixel(
            100,
            140,
            Rgb([180 + (i as u8) * 10, 200, 220]),
        ))
        .save(&p)
        .unwrap();
        page_imgs.push(p);
    }
    let big_pdf = dir.path().join("five_pages.pdf");
    merge_images_to_pdf(
        &page_imgs,
        &big_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let chunks_dir = dir.path().join("pdf_chunks");
    let chunks = split_pdf_chunks(&big_pdf, &chunks_dir, 2).unwrap();
    assert_eq!(chunks.len(), 3);
    assert_eq!(inspect_pdf(&chunks[0]).0, Some(2));
    assert_eq!(inspect_pdf(&chunks[1]).0, Some(2));
    assert_eq!(inspect_pdf(&chunks[2]).0, Some(1));

    // 4. Video Background Music Mixer (amix) if ffmpeg is available
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let ffprobe = find_bin("ffprobe");
    let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());
    let clip = dir.path().join("voice_clip.mp4");
    let bgm = dir.path().join("bgm.mp3");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x111827:s=160x120:d=1.2:r=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1.2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&clip)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=1.5",
            "-c:a",
            "libmp3lame",
        ])
        .arg(&bgm)
        .status()
        .unwrap()
        .success());

    let mixed_out = dir.path().join("mixed.mp4");
    let settings = VideoSettings {
        target: VideoTarget::Video(VideoFormat::Mp4H264),
        use_hardware_accel: false,
        replace_audio_path: Some(bgm),
        mix_audio_volume: Some(0.25),
        ..Default::default()
    };
    let bytes = convert_video(
        &clip,
        &mixed_out,
        &settings,
        Some(1.2),
        &hw,
        &ffmpeg,
        2,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(bytes > 1000);
    assert!(mixed_out.exists());
}

#[test]
fn v58_srt_writer_dither_cyanotype_and_pdf_four_up() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        convert_pdf_four_up, inspect_pdf, merge_images_to_pdf, parse_subtitle_file,
        save_subtitle_file, PdfPageFit, SubtitleCue,
    };

    let dir = tempdir().unwrap();

    // 1. Subtitle round-trip: save .srt and .vtt, re-parse and verify cues
    let cues = vec![
        SubtitleCue {
            start_secs: 0.5,
            end_secs: 2.25,
            text: "Hello Wandel v5.8".into(),
        },
        SubtitleCue {
            start_secs: 2.5,
            end_secs: 4.0,
            text: "Line 1\nLine 2".into(),
        },
    ];
    let srt_out = dir.path().join("edited.srt");
    let vtt_out = dir.path().join("edited.vtt");
    assert_eq!(save_subtitle_file(&cues, &srt_out).unwrap(), 2);
    assert_eq!(save_subtitle_file(&cues, &vtt_out).unwrap(), 2);
    let parsed_srt = parse_subtitle_file(&srt_out, 0.0).unwrap();
    let parsed_vtt = parse_subtitle_file(&vtt_out, 0.0).unwrap();
    assert_eq!(parsed_srt.len(), 2);
    assert_eq!(parsed_vtt.len(), 2);
    assert_eq!(parsed_srt[0].text, "Hello Wandel v5.8");
    assert_eq!(parsed_vtt[1].text, "Line 1\nLine 2");

    // 2. Floyd-Steinberg Retro Dither quantizes 2-level output strictly to {0, 255}
    let gray_src = dir.path().join("midgray.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(32, 32, Rgb([128u8, 128, 128])))
        .save(&gray_src)
        .unwrap();
    let dither_out = dir.path().join("dither.png");
    convert_image(
        &gray_src,
        &dither_out,
        &ImageSettings {
            format: ImageFormat::Png,
            dither_levels: 2,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let dither_img = image::open(&dither_out).unwrap().to_rgb8();
    let mut blacks = 0usize;
    let mut whites = 0usize;
    for px in dither_img.pixels() {
        assert!(
            (px[0] == 0 || px[0] == 255)
                && (px[1] == 0 || px[1] == 255)
                && (px[2] == 0 || px[2] == 255),
            "2-level dither pixel must be 0 or 255, got {:?}",
            px.0
        );
        if px[0] == 0 {
            blacks += 1;
        } else {
            whites += 1;
        }
    }
    assert!(blacks > 200 && whites > 200);

    // 3. Cyanotype Blueprint maps mid-gray to Prussian blue (B > G > R)
    let cyano_out = dir.path().join("cyano.png");
    convert_image(
        &gray_src,
        &cyano_out,
        &ImageSettings {
            format: ImageFormat::Png,
            cyanotype_strength: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let cyano_img = image::open(&cyano_out).unwrap().to_rgb8();
    let cpx = cyano_img.get_pixel(16, 16).0;
    assert!(
        cpx[2] > cpx[1] && cpx[1] > cpx[0],
        "Cyanotype midtone should be Prussian blue (B > G > R), got {:?}",
        cpx
    );

    // 4. 4-Up (2x2) PDF Handout imposes 5 pages onto 2 landscape sheets
    let mut page_imgs = Vec::new();
    for i in 0..5 {
        let p = dir.path().join(format!("slide_{}.png", i));
        DynamicImage::ImageRgb8(ImageBuffer::from_pixel(
            120,
            90,
            Rgb([200, 210, 180 + (i as u8) * 10]),
        ))
        .save(&p)
        .unwrap();
        page_imgs.push(p);
    }
    let deck_pdf = dir.path().join("deck.pdf");
    merge_images_to_pdf(
        &page_imgs,
        &deck_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let four_up_pdf = dir.path().join("deck_4up.pdf");
    let (sheets, bytes) = convert_pdf_four_up(&deck_pdf, &four_up_pdf, 96).unwrap();
    assert_eq!(sheets, 2);
    assert!(bytes > 0);
    assert_eq!(inspect_pdf(&four_up_pdf).0, Some(2));
}

#[test]
fn v59_script_to_srt_anaglyph_neon_and_pdf_blanks() {
    use image::Rgb;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        generate_srt_from_text, insert_blank_pdf_pages, inspect_pdf, merge_images_to_pdf,
        wrap_subtitle_cues, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Plain-text script -> timed mobile-wrapped cues
    let script = "Welcome to Wandel offline studio! Here is how you create crisp Reels captions in seconds without uploading anything to the cloud.";
    let cues = generate_srt_from_text(script, 12.0, 28);
    assert!(
        cues.len() >= 2,
        "Expected multiple cues, got {}",
        cues.len()
    );
    assert!((cues[0].start_secs - 0.0).abs() < 0.01);
    assert!((cues.last().unwrap().end_secs - 12.0).abs() < 0.25);
    let wrapped = wrap_subtitle_cues(&cues, 24);
    assert_eq!(wrapped.len(), cues.len());
    for c in &wrapped {
        for line in c.text.lines() {
            assert!(
                line.chars().count() <= 30,
                "Wrapped line too long: '{}'",
                line
            );
        }
    }

    // 2. 3D Anaglyph Red-Cyan shifts red channel horizontally relative to cyan
    let bar_src = dir.path().join("bar.png");
    let bar = ImageBuffer::from_fn(48, 24, |x, _| {
        if (20..28).contains(&x) {
            Rgb([255u8, 255, 255])
        } else {
            Rgb([0u8, 0, 0])
        }
    });
    DynamicImage::ImageRgb8(bar).save(&bar_src).unwrap();

    let ana_out = dir.path().join("anaglyph.png");
    convert_image(
        &bar_src,
        &ana_out,
        &ImageSettings {
            format: ImageFormat::Png,
            anaglyph_px: 4,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let ana_img = image::open(&ana_out).unwrap().to_rgb8();
    // At x=17, rx=13 (black), cx=21 (white) -> pure cyan [0, 255, 255]
    assert_eq!(ana_img.get_pixel(17, 12).0, [0, 255, 255]);
    // At x=30, rx=26 (white), cx=34 (black) -> pure red [255, 0, 0]
    assert_eq!(ana_img.get_pixel(30, 12).0, [255, 0, 0]);

    // 3. Neon Edge Glow illuminates sharp vertical edge and darkens flat interior
    let neon_out = dir.path().join("neon.png");
    convert_image(
        &bar_src,
        &neon_out,
        &ImageSettings {
            format: ImageFormat::Png,
            neon_edges: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let neon_img = image::open(&neon_out).unwrap().to_rgb8();
    let flat_b = neon_img.get_pixel(5, 12).0[2];
    let edge_b = neon_img.get_pixel(20, 12).0[2];
    assert!(
        edge_b > flat_b + 120,
        "Neon edge pixel should glow brightly (edge_b={}, flat_b={})",
        edge_b,
        flat_b
    );

    // 4. Lossless PDF Blank Page Inserter turns 3-page PDF into 6-page PDF (after_every=1)
    let mut imgs = Vec::new();
    for i in 0..3 {
        let p = dir.path().join(format!("n{}.png", i));
        DynamicImage::ImageRgb8(ImageBuffer::from_pixel(100, 140, Rgb([210, 220, 230])))
            .save(&p)
            .unwrap();
        imgs.push(p);
    }
    let src_pdf = dir.path().join("three.pdf");
    merge_images_to_pdf(
        &imgs,
        &src_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let notes_pdf = dir.path().join("three_notes.pdf");
    let (pages, bytes) = insert_blank_pdf_pages(&src_pdf, &notes_pdf, 1).unwrap();
    assert_eq!(pages, 6);
    assert!(bytes > 0);
    assert_eq!(inspect_pdf(&notes_pdf).0, Some(6));
}

#[test]
fn v60_karaoke_subs_progress_bar_kaleidoscope_stencil_and_pdf_cover() {
    use image::Rgb;
    use std::process::Command;
    use wandel_core::image_engine::convert_image;
    use wandel_core::video_engine::convert_video;
    use wandel_core::{
        add_pdf_cover_page, inspect_pdf, merge_images_to_pdf, PdfPageFit, SubtitlePosition,
        SubtitleStyle, VideoFormat, VideoSettings, VideoTarget,
    };

    let dir = tempdir().unwrap();

    // 1. 4-Way Kaleidoscope mirrors top-left pixel symmetrically into all 4 corners
    let k_src = dir.path().join("k_src.png");
    let mut k_img = ImageBuffer::from_pixel(32, 32, Rgb([10u8, 20, 30]));
    k_img.put_pixel(2, 3, Rgb([240, 80, 160]));
    DynamicImage::ImageRgb8(k_img).save(&k_src).unwrap();

    let k_out = dir.path().join("kaleido.png");
    convert_image(
        &k_src,
        &k_out,
        &ImageSettings {
            format: ImageFormat::Png,
            kaleidoscope: true,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let k_res = image::open(&k_out).unwrap().to_rgb8();
    assert_eq!(k_res.get_pixel(2, 3).0, [240, 80, 160]);
    assert_eq!(k_res.get_pixel(29, 3).0, [240, 80, 160]);
    assert_eq!(k_res.get_pixel(2, 28).0, [240, 80, 160]);
    assert_eq!(k_res.get_pixel(29, 28).0, [240, 80, 160]);

    // 2. 1-Bit Stencil Cutout maps dark pixels to [0,0,0] and bright pixels to [255,255,255]
    let st_src = dir.path().join("st_src.png");
    let st_img = ImageBuffer::from_fn(20, 10, |x, _| {
        if x < 10 {
            Rgb([80u8, 80, 80])
        } else {
            Rgb([190u8, 190, 190])
        }
    });
    DynamicImage::ImageRgb8(st_img).save(&st_src).unwrap();
    let st_out = dir.path().join("stencil.png");
    convert_image(
        &st_src,
        &st_out,
        &ImageSettings {
            format: ImageFormat::Png,
            stencil_threshold: 128,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let st_res = image::open(&st_out).unwrap().to_rgb8();
    assert_eq!(st_res.get_pixel(4, 5).0, [0, 0, 0]);
    assert_eq!(st_res.get_pixel(15, 5).0, [255, 255, 255]);

    // 3. Lossless PDF Vector Cover Page prepends 1 page onto a 2-page PDF -> 3 pages
    let p1 = dir.path().join("cov1.png");
    let p2 = dir.path().join("cov2.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(100, 140, Rgb([220, 220, 220])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(100, 140, Rgb([200, 200, 200])))
        .save(&p2)
        .unwrap();
    let base_pdf = dir.path().join("report.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let cover_pdf = dir.path().join("report_cover.pdf");
    let (total_pages, bytes) = add_pdf_cover_page(
        &base_pdf,
        &cover_pdf,
        "Wandel v6.0 Architecture Report",
        Some("Offline Creator Studio"),
        Some("Behzad"),
    )
    .unwrap();
    assert_eq!(total_pages, 3);
    assert!(bytes > 0);
    assert_eq!(inspect_pdf(&cover_pdf).0, Some(3));

    // 4. End-to-end FFmpeg Karaoke Subtitles + Animated Progress Bar (if ffmpeg is available)
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let ffprobe = find_bin("ffprobe");
    let hw = probe_hardware(Some(&ffmpeg), ffprobe.as_deref());
    let clip = dir.path().join("reels_v60.mp4");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x0f172a:s=360x640:d=1.6:r=24",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&clip)
        .status()
        .unwrap()
        .success());

    let srt = dir.path().join("karaoke.srt");
    std::fs::write(
        &srt,
        "1\n00:00:00,100 --> 00:00:01,500\nKaraoke highlight works offline\n",
    )
    .unwrap();

    let out_mp4 = dir.path().join("reels_v60_out.mp4");
    let settings = VideoSettings {
        target: VideoTarget::Video(VideoFormat::Mp4H264),
        use_hardware_accel: false,
        subtitle_path: Some(srt),
        subtitle_position: SubtitlePosition::SocialSafe,
        subtitle_style: SubtitleStyle::ViralPill,
        subtitle_karaoke: true,
        subtitle_accent_hex: "#22c55e".into(),
        progress_bar_hex: Some("#6366f1".into()),
        ..Default::default()
    };
    let out_bytes = convert_video(
        &clip,
        &out_mp4,
        &settings,
        Some(1.6),
        &hw,
        &ffmpeg,
        2,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(out_bytes > 1000);
    assert!(out_mp4.exists());
}

#[test]
fn v61_qr_studio_styled_logo_scan_and_batch() {
    use image::Rgb;
    use wandel_core::{
        decode_qr_codes, generate_qr_batch, generate_styled_qr_svg, save_styled_qr,
        QrErrorCorrection, QrEyeStyle, QrModuleStyle, QrOptions,
    };

    let dir = tempdir().unwrap();

    // Create a small brand logo PNG
    let logo_path = dir.path().join("logo.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(64, 64, Rgb([79, 70, 229])))
        .save(&logo_path)
        .unwrap();

    // 1. Generate styled SVG with rounded dots, gradient, eye accent, center logo, and CTA frame
    let opts = QrOptions {
        dark_hex: "#4f46e5".into(),
        light_hex: "#ffffff".into(),
        gradient_hex: Some("#ec4899".into()),
        eye_hex: Some("#111827".into()),
        transparent_bg: false,
        module_style: QrModuleStyle::Rounded,
        eye_style: QrEyeStyle::Rounded,
        ec_level: QrErrorCorrection::Medium,
        margin_modules: 3,
        logo_path: Some(logo_path),
        logo_scale_percent: 18.0,
        frame_label: Some("SCAN ME".into()),
    };
    let payload = "https://github.com/meghrazchi/wandel";
    let svg = generate_styled_qr_svg(payload, &opts).unwrap();
    assert!(svg.contains("<linearGradient"));
    assert!(svg.contains("data:image/png;base64,"));
    assert!(svg.contains("SCAN ME"));

    // 2. Save as PNG, WebP, and PDF, then round-trip decode the styled PNG with rqrr!
    let qr_png = dir.path().join("styled_qr.png");
    let qr_webp = dir.path().join("styled_qr.webp");
    let qr_pdf = dir.path().join("styled_qr.pdf");
    assert!(save_styled_qr(payload, &opts, 512, &qr_png).unwrap() > 1000);
    assert!(save_styled_qr(payload, &opts, 512, &qr_webp).unwrap() > 1000);
    assert!(save_styled_qr(payload, &opts, 512, &qr_pdf).unwrap() > 1000);

    let decoded = decode_qr_codes(&qr_png).unwrap();
    assert_eq!(
        decoded.len(),
        1,
        "Styled QR with rounded modules + gradient + logo + CTA frame must decode cleanly"
    );
    assert_eq!(decoded[0].content, payload);
    assert_eq!(decoded[0].kind, "url");

    // 3. Verify Wi-Fi payload classification on scan
    let wifi_png = dir.path().join("wifi_qr.png");
    let wifi_payload = "WIFI:T:WPA;S:StudioGuest;P:secret123;H:false;;";
    save_styled_qr(wifi_payload, &QrOptions::default(), 512, &wifi_png).unwrap();
    let wifi_decoded = decode_qr_codes(&wifi_png).unwrap();
    assert_eq!(wifi_decoded.len(), 1);
    assert_eq!(wifi_decoded[0].kind, "wifi");
    assert_eq!(wifi_decoded[0].content, wifi_payload);

    // 4. Parallel batch QR generation
    let batch_dir = dir.path().join("qr_batch");
    let entries = vec![
        ("table_01".to_string(), "https://example.com/1".to_string()),
        ("table_02".to_string(), "https://example.com/2".to_string()),
        ("table_03".to_string(), "https://example.com/3".to_string()),
    ];
    let files = generate_qr_batch(&entries, &QrOptions::default(), 256, "png", &batch_dir).unwrap();
    assert_eq!(files.len(), 3);
    assert!(batch_dir.join("table_01.png").exists());
    assert!(batch_dir.join("table_03.png").exists());
}

#[test]
fn v62_qr_sheet_video_compare_scanlines_channels_and_pdf_long_image() {
    use image::Rgb;
    use std::process::Command;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        convert_pdf_to_long_image, create_comparison_video, generate_qr_sheet_pdf, inspect_pdf,
        merge_images_to_pdf, ChannelSwapMode, PdfPageFit, QrOptions,
    };

    let dir = tempdir().unwrap();

    // 1. Printable A4 QR Sticker Sheet PDF: 7 entries on a 2x3 grid -> 2 PDF sheets
    let entries: Vec<(String, String)> = (1..=7)
        .map(|i| {
            (
                format!("Table {:02}", i),
                format!("https://example.com/t/{}", i),
            )
        })
        .collect();
    let sheet_pdf = dir.path().join("qr_sheet.pdf");
    let (sheets, sheet_bytes) =
        generate_qr_sheet_pdf(&entries, &QrOptions::default(), 2, 3, &sheet_pdf).unwrap();
    assert_eq!(sheets, 2);
    assert!(sheet_bytes > 2000);
    assert_eq!(inspect_pdf(&sheet_pdf).0, Some(2));

    // 2. CRT Scanlines darkens odd rows relative to even rows
    let flat_src = dir.path().join("flat.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(24, 24, Rgb([150u8, 150, 150])))
        .save(&flat_src)
        .unwrap();
    let scan_out = dir.path().join("scanlines.png");
    convert_image(
        &flat_src,
        &scan_out,
        &ImageSettings {
            format: ImageFormat::Png,
            scanlines: 1.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let scan_img = image::open(&scan_out).unwrap().to_rgb8();
    assert!(
        scan_img.get_pixel(10, 0).0[0] > scan_img.get_pixel(10, 1).0[0] + 60,
        "Even scanline should be much brighter than odd scanline"
    );

    // 3. Channel Swap (BGR) & Infrared Aerochrome
    let color_src = dir.path().join("color.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(16, 16, Rgb([30u8, 200, 50])))
        .save(&color_src)
        .unwrap();
    let bgr_out = dir.path().join("bgr.png");
    convert_image(
        &color_src,
        &bgr_out,
        &ImageSettings {
            format: ImageFormat::Png,
            channel_swap: ChannelSwapMode::Bgr,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(
        image::open(&bgr_out).unwrap().to_rgb8().get_pixel(4, 4).0,
        [50, 200, 30]
    );
    let ir_out = dir.path().join("ir.png");
    convert_image(
        &color_src,
        &ir_out,
        &ImageSettings {
            format: ImageFormat::Png,
            channel_swap: ChannelSwapMode::Infrared,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let ir_px = image::open(&ir_out).unwrap().to_rgb8().get_pixel(4, 4).0;
    assert!(
        ir_px[0] > 200 && ir_px[0] > ir_px[1] + 100,
        "Infrared Aerochrome should turn green foliage vivid red, got {:?}",
        ir_px
    );

    // 4. PDF -> Single Long Scrolling Image
    let p1 = dir.path().join("lp1.png");
    let p2 = dir.path().join("lp2.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 160, Rgb([230, 230, 240])))
        .save(&p1)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 160, Rgb([210, 220, 230])))
        .save(&p2)
        .unwrap();
    let two_pdf = dir.path().join("two.pdf");
    merge_images_to_pdf(
        &[p1, p2],
        &two_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let long_png = dir.path().join("two_long.png");
    let (pages, lw, lh, lbytes) = convert_pdf_to_long_image(&two_pdf, &long_png, 72, 10).unwrap();
    assert_eq!(pages, 2);
    assert!(lw > 100 && lh > lw * 2);
    assert!(lbytes > 500);

    // 5. Before/After Side-by-Side Video Comparison (if ffmpeg available)
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let v1 = dir.path().join("before.mp4");
    let v2 = dir.path().join("after.mp4");
    for (p, color) in [(&v1, "0x1e293b"), (&v2, "0x4f46e5")] {
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={}:s=160x120:d=0.8:r=24", color),
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(p)
            .status()
            .unwrap()
            .success());
    }
    let cmp_mp4 = dir.path().join("compare.mp4");
    let cmp_bytes = create_comparison_video(&v1, &v2, &cmp_mp4, false, &ffmpeg).unwrap();
    assert!(cmp_bytes > 1000);
    assert!(cmp_mp4.exists());
}

#[test]
fn v63_qr_overlay_pip_awb_light_leak_and_pdf_qr_scan() {
    use image::Rgb;
    use std::process::Command;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        create_pip_video, decode_qr_codes, generate_qr_sheet_pdf, scan_pdf_qr_codes, QrOptions,
        QrOverlaySettings, WatermarkPosition,
    };

    let dir = tempdir().unwrap();

    // 1. Gray-World Auto White Balance neutralizes a strong warm yellow cast
    let cast_src = dir.path().join("warm_cast.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(32, 32, Rgb([220u8, 180, 90])))
        .save(&cast_src)
        .unwrap();
    let awb_out = dir.path().join("awb.png");
    convert_image(
        &cast_src,
        &awb_out,
        &ImageSettings {
            format: ImageFormat::Png,
            auto_white_balance: true,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let awb_px = image::open(&awb_out).unwrap().to_rgb8().get_pixel(16, 16).0;
    assert!(
        (awb_px[0] as i32 - awb_px[2] as i32).abs() <= 4,
        "Auto white balance should neutralize R/B channels, got {:?}",
        awb_px
    );

    // 2. 35mm Analog Light Leak brightens top-left warm corner more than bottom-right
    let dark_src = dir.path().join("dark.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 80, Rgb([40u8, 40, 45])))
        .save(&dark_src)
        .unwrap();
    let leak_out = dir.path().join("leak.png");
    convert_image(
        &dark_src,
        &leak_out,
        &ImageSettings {
            format: ImageFormat::Png,
            light_leak: 0.85,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let leak_img = image::open(&leak_out).unwrap().to_rgb8();
    let tl = leak_img.get_pixel(6, 16).0;
    let br = leak_img.get_pixel(110, 70).0;
    assert!(
        tl[0] > br[0] + 60,
        "35mm light leak should warm/brighten left edge more than bottom-right: tl={:?}, br={:?}",
        tl,
        br
    );

    // 3. Corner QR Overlay on Image + round-trip offline decode verification
    let base_img = dir.path().join("poster.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(640, 480, Rgb([28u8, 36, 52])))
        .save(&base_img)
        .unwrap();
    let qr_img_out = dir.path().join("poster_qr.png");
    convert_image(
        &base_img,
        &qr_img_out,
        &ImageSettings {
            format: ImageFormat::Png,
            qr_overlay: Some(QrOverlaySettings {
                content: "https://wandel.app/v63".into(),
                position: WatermarkPosition::BottomRight,
                scale_percent: 28.0,
                margin_px: 20,
                dark_hex: "#111827".into(),
                light_hex: "#ffffff".into(),
                frame_label: None,
            }),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let decoded = decode_qr_codes(&qr_img_out).unwrap();
    assert!(
        decoded
            .iter()
            .any(|d| d.content == "https://wandel.app/v63"),
        "Stamped corner QR overlay should decode cleanly, got {:?}",
        decoded
    );

    // 4. Multi-Page Offline PDF QR Code Scanner
    let qr_pdf = dir.path().join("qr_sheet.pdf");
    let entries = vec![
        ("P1".to_string(), "https://wandel.app/page1".to_string()),
        ("P2".to_string(), "https://wandel.app/page2".to_string()),
    ];
    generate_qr_sheet_pdf(&entries, &QrOptions::default(), 1, 1, &qr_pdf).unwrap();
    let pdf_hits = scan_pdf_qr_codes(&qr_pdf, 150).unwrap();
    assert!(
        pdf_hits
            .iter()
            .any(|h| h.page == 1 && h.content == "https://wandel.app/page1"),
        "Expected page 1 QR hit, got {:?}",
        pdf_hits
    );
    assert!(
        pdf_hits
            .iter()
            .any(|h| h.page == 2 && h.content == "https://wandel.app/page2"),
        "Expected page 2 QR hit, got {:?}",
        pdf_hits
    );

    // 5. Picture-in-Picture (PiP) Video Compositor (when ffmpeg is available)
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let main_vid = dir.path().join("main.mp4");
    let cam_vid = dir.path().join("cam.mp4");
    for (p, color) in [(&main_vid, "0x0f172a"), (&cam_vid, "0x10b981")] {
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={}:s=320x240:d=0.6:r=24", color),
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(p)
            .status()
            .unwrap()
            .success());
    }
    let pip_mp4 = dir.path().join("pip.mp4");
    let pip_bytes = create_pip_video(
        &main_vid,
        &cam_vid,
        &pip_mp4,
        WatermarkPosition::BottomRight,
        30.0,
        12,
        &ffmpeg,
    )
    .unwrap();
    assert!(pip_bytes > 1000);
    assert!(pip_mp4.exists());
}

#[test]
fn v64_audio_wave_grid_lens_reflection_and_pdf_diff() {
    use image::Rgb;
    use std::process::Command;
    use std::sync::atomic::AtomicBool;
    use wandel_core::image_engine::convert_image;
    use wandel_core::video_engine::convert_video;
    use wandel_core::{
        compare_pdfs, create_video_grid, inspect_pdf, merge_images_to_pdf, HardwareCapabilities,
        PdfPageFit, VideoSettings,
    };

    let dir = tempdir().unwrap();

    // 1. Pure-Rust Radial Lens Distortion (barrel / fisheye warp)
    let grid_src = dir.path().join("checker.png");
    let checker = ImageBuffer::from_fn(80, 80, |x, y| {
        if ((x / 10) + (y / 10)) % 2 == 0 {
            Rgba([240, 240, 240, 255])
        } else {
            Rgba([25, 35, 55, 255])
        }
    });
    DynamicImage::ImageRgba8(checker).save(&grid_src).unwrap();

    let warped_out = dir.path().join("warped.png");
    convert_image(
        &grid_src,
        &warped_out,
        &ImageSettings {
            format: ImageFormat::Png,
            lens_distortion: 0.65,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(image::image_dimensions(&warped_out).unwrap(), (80, 80));
    let orig_raw = image::open(&grid_src).unwrap().to_rgba8().into_raw();
    let warp_raw = image::open(&warped_out).unwrap().to_rgba8().into_raw();
    assert_ne!(orig_raw, warp_raw, "Lens distortion should displace pixels");

    // 2. Pure-Rust Glossy Floor Reflection extends height by 30% and fades alpha smoothly
    let prod_src = dir.path().join("product.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(60, 100, Rgba([79, 70, 229, 255])))
        .save(&prod_src)
        .unwrap();
    let refl_out = dir.path().join("product_refl.png");
    convert_image(
        &prod_src,
        &refl_out,
        &ImageSettings {
            format: ImageFormat::Png,
            reflection_percent: 30,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let refl_img = image::open(&refl_out).unwrap().to_rgba8();
    assert_eq!(refl_img.dimensions(), (60, 130));
    let top_refl_alpha = refl_img.get_pixel(30, 101).0[3];
    let bot_refl_alpha = refl_img.get_pixel(30, 128).0[3];
    assert!(
        top_refl_alpha > 100 && bot_refl_alpha < 20,
        "Reflection should start glossy ({}) and fade near bottom ({})",
        top_refl_alpha,
        bot_refl_alpha
    );

    // 3. Offline Multi-Page Visual PDF Diff (page 1 identical, page 2 modified)
    let p_same = dir.path().join("same.png");
    let p_v1 = dir.path().join("v1.png");
    let p_v2 = dir.path().join("v2.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 160, Rgb([240, 240, 245])))
        .save(&p_same)
        .unwrap();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(120, 160, Rgb([240, 240, 245])))
        .save(&p_v1)
        .unwrap();
    let p_v2_buf = ImageBuffer::from_fn(120, 160, |x, y| {
        if (20..90).contains(&x) && (30..110).contains(&y) {
            Rgb([30u8, 60, 180])
        } else {
            Rgb([240, 240, 245])
        }
    });
    DynamicImage::ImageRgb8(p_v2_buf).save(&p_v2).unwrap();

    let pdf_a = dir.path().join("doc_a.pdf");
    let pdf_b = dir.path().join("doc_b.pdf");
    merge_images_to_pdf(
        &[p_same.clone(), p_v1],
        &pdf_a,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    merge_images_to_pdf(
        &[p_same, p_v2],
        &pdf_b,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();

    let diff_pdf = dir.path().join("doc_diff.pdf");
    let diff = compare_pdfs(&pdf_a, &pdf_b, &diff_pdf, 72, 12).unwrap();
    assert_eq!(diff.pages.len(), 2);
    assert_eq!(diff.pages[0].changed_pixels, 0);
    assert!(diff.pages[1].changed_pixels > 500);
    assert_eq!(diff.changed_pages, 1);
    assert!(diff.max_diff_percent > 5.0);
    assert!(diff.output_bytes > 500);
    assert_eq!(inspect_pdf(&diff_pdf).0, Some(2));

    // 4. FFmpeg 2x2 Multi-Cam Video Grid (3-input padded) & Live Audio Waveform Overlay
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let v1 = dir.path().join("cam1.mp4");
    let v2 = dir.path().join("cam2.mp4");
    let v3 = dir.path().join("cam3.mp4");
    for (p, color) in [(&v1, "0x1e293b"), (&v2, "0x4f46e5"), (&v3, "0x10b981")] {
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={}:s=240x160:d=0.6:r=24", color),
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.6",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(p)
            .status()
            .unwrap()
            .success());
    }

    let grid_mp4 = dir.path().join("grid_2x2.mp4");
    let grid_bytes =
        create_video_grid(&[v1.clone(), v2, v3], &grid_mp4, 240, 160, &ffmpeg).unwrap();
    assert!(grid_bytes > 1000);
    assert!(grid_mp4.exists());

    let wave_mp4 = dir.path().join("with_wave.mp4");
    let wave_settings = VideoSettings {
        use_hardware_accel: false,
        audio_wave_hex: Some("#22d3ee".into()),
        ..Default::default()
    };
    let wave_bytes = convert_video(
        &v1,
        &wave_mp4,
        &wave_settings,
        Some(0.6),
        &HardwareCapabilities::default(),
        &ffmpeg,
        2,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(wave_bytes > 1000);
    assert!(wave_mp4.exists());
}

#[test]
fn v65_xfade_lower_third_pad_blur_film_strip_and_pdf_redact() {
    use image::Rgb;
    use std::process::Command;
    use std::sync::atomic::AtomicBool;
    use wandel_core::image_engine::convert_image;
    use wandel_core::video_engine::convert_video;
    use wandel_core::{
        create_crossfade_video, extract_pdf_text, inspect_pdf, merge_images_to_pdf,
        redact_pdf_boxes, stamp_pdf_text, AspectCrop, FrameStyle, HardwareCapabilities,
        LowerThirdSettings, NormalizedCrop, PdfPageFit, VideoSettings,
    };

    let dir = tempdir().unwrap();

    // 1. Pure-Rust Blurred-Background Aspect Pad
    let wide_src = dir.path().join("wide.png");
    let wide_buf = ImageBuffer::from_fn(160, 90, |x, _| {
        if x < 80 {
            Rgba([220, 60, 60, 255])
        } else {
            Rgba([60, 110, 230, 255])
        }
    });
    DynamicImage::ImageRgba8(wide_buf).save(&wide_src).unwrap();
    let blur_pad_out = dir.path().join("blur_pad.png");
    convert_image(
        &wide_src,
        &blur_pad_out,
        &ImageSettings {
            format: ImageFormat::Png,
            pad_aspect: Some(AspectCrop::Square1x1),
            pad_blur: true,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let bp_img = image::open(&blur_pad_out).unwrap().to_rgba8();
    assert_eq!(bp_img.dimensions(), (160, 160));
    // Top padded bar should reflect darkened red on left vs darkened blue on right (not flat white)
    let top_left = bp_img.get_pixel(10, 8).0;
    let top_right = bp_img.get_pixel(150, 8).0;
    assert!(
        top_left[0] > top_left[2] + 40 && top_right[2] > top_right[0] + 40,
        "Blur-pad top bar should preserve left/right color tones: tl={:?}, tr={:?}",
        top_left,
        top_right
    );

    // 2. Pure-Rust 35mm Film Strip Frame adds dark top/bottom rails with bright sprocket holes
    let film_out = dir.path().join("film_strip.png");
    convert_image(
        &wide_src,
        &film_out,
        &ImageSettings {
            format: ImageFormat::Png,
            frame_style: FrameStyle::FilmStrip,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let (fw, fh) = image::image_dimensions(&film_out).unwrap();
    assert!(
        fw > 160 && fh >= 138,
        "Expected 35mm rails, got {}x{}",
        fw,
        fh
    );

    // 3. Irreversible Offline PDF Visual Redaction destroys underlying PDF text completely
    let page_img = dir.path().join("doc_page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(200, 260, Rgb([250, 250, 250])))
        .save(&page_img)
        .unwrap();
    let raw_pdf = dir.path().join("secret_raw.pdf");
    merge_images_to_pdf(
        &[page_img],
        &raw_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let stamped_pdf = dir.path().join("secret_stamped.pdf");
    stamp_pdf_text(&raw_pdf, &stamped_pdf, "CONFIDENTIAL_SSN_999").unwrap();
    assert!(extract_pdf_text(&stamped_pdf)
        .unwrap()
        .iter()
        .any(|(_, t)| t.contains("CONFIDENTIAL_SSN_999")));

    let redacted_pdf = dir.path().join("secret_redacted.pdf");
    let (redacted_pages, redacted_bytes) = redact_pdf_boxes(
        &stamped_pdf,
        &redacted_pdf,
        &[NormalizedCrop {
            x: 0.05,
            y: 0.05,
            width: 0.9,
            height: 0.9,
        }],
        "1",
        96,
    )
    .unwrap();
    assert_eq!(redacted_pages, 1);
    assert!(redacted_bytes > 500);
    assert_eq!(inspect_pdf(&redacted_pdf).0, Some(1));
    assert!(
        !extract_pdf_text(&redacted_pdf)
            .unwrap_or_default()
            .iter()
            .any(|(_, t)| t.contains("CONFIDENTIAL_SSN_999")),
        "Redacted PDF must not retain extractable secret text"
    );

    // 4. FFmpeg Crossfade Video Merger (xfade + acrossfade) & Lower-Third Title Card Overlay
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let c1 = dir.path().join("clip1.mp4");
    let c2 = dir.path().join("clip2.mp4");
    for (p, color, size) in [(&c1, "0x1e293b", "320x180"), (&c2, "0x4f46e5", "240x180")] {
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={}:s={}:d=1.2:r=24", color, size),
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1.2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(p)
            .status()
            .unwrap()
            .success());
    }

    let xfade_mp4 = dir.path().join("xfade.mp4");
    let xf_bytes = create_crossfade_video(
        &[c1.clone(), c2],
        &xfade_mp4,
        "fade",
        0.4,
        320,
        180,
        &ffmpeg,
        None,
    )
    .unwrap();
    assert!(xf_bytes > 1000);
    assert!(xfade_mp4.exists());

    let lt_mp4 = dir.path().join("lower_third.mp4");
    let lt_settings = VideoSettings {
        use_hardware_accel: false,
        lower_third: Some(LowerThirdSettings {
            title: "Alex Rivera".into(),
            subtitle: Some("Lead Designer".into()),
            accent_hex: "#6366f1".into(),
            start_secs: 0.1,
            duration_secs: 0.8,
        }),
        ..Default::default()
    };
    let lt_bytes = convert_video(
        &c1,
        &lt_mp4,
        &lt_settings,
        Some(1.2),
        &HardwareCapabilities::default(),
        &ffmpeg,
        2,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(lt_bytes > 1000);
    assert!(lt_mp4.exists());
}

#[test]
fn v66_audio_tags_single_bulk_cover_and_filename_templates() {
    use image::Rgb;
    use std::process::Command;
    use wandel_core::{
        apply_rename_from_tags, apply_tags_from_filenames, extract_audio_cover,
        preview_tags_from_filenames, read_audio_tags, read_audio_tags_batch,
        strip_audio_tags_batch, write_audio_tags_batch, AudioTagPatch, AutoNumberOptions,
        CoverPatch, FieldPatch, TagTextTransform,
    };

    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let dir = tempdir().unwrap();

    // Synthesize 3 real MP3 tracks named in Kid3 style
    let track_names = [
        "01 - nova wave - dawn intro.mp3",
        "02 - nova wave - midnight drive.mp3",
        "03 - nova wave - sunrise outro.mp3",
    ];
    let mut track_paths = Vec::new();
    for name in &track_names {
        let p = dir.path().join(name);
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.4",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "128k",
            ])
            .arg(&p)
            .status()
            .unwrap()
            .success());
        track_paths.push(p);
    }

    // 1. Tag from Filename preview + apply
    let fn_previews =
        preview_tags_from_filenames(&track_paths, "{track} - {artist} - {title}").unwrap();
    assert_eq!(fn_previews.len(), 3);
    assert!(fn_previews.iter().all(|p| p.matched));
    assert_eq!(fn_previews[1].title.as_deref(), Some("midnight drive"));

    let fn_res = apply_tags_from_filenames(&track_paths, "{track} - {artist} - {title}").unwrap();
    assert_eq!(fn_res.updated, 3);
    assert!(fn_res.failed.is_empty());

    // 2. Bulk Tri-State Write: set shared Album, Year, Genre, BPM, Cover Art, Title Case, and
    //    Auto-Number (1/3..3/3) while KEEPING each track's unique Title!
    let cover_png = dir.path().join("album_cover.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(128, 128, Rgb([99u8, 102, 241])))
        .save(&cover_png)
        .unwrap();

    let bulk_patch = AudioTagPatch {
        album: FieldPatch::Set("Neon Horizons".into()),
        album_artist: FieldPatch::Set("Nova Wave".into()),
        year: FieldPatch::Set(2026),
        genre: FieldPatch::Set("Synthwave".into()),
        bpm: FieldPatch::Set(118),
        cover: CoverPatch::SetPath(cover_png),
        text_transform: TagTextTransform::TitleCase,
        ..Default::default()
    };
    let auto_num = AutoNumberOptions {
        start_at: 1,
        set_total: true,
        disc_number: Some(1),
        disc_total: Some(1),
    };
    let bulk_res = write_audio_tags_batch(&track_paths, &bulk_patch, Some(&auto_num));
    assert_eq!(bulk_res.updated, 3);
    assert!(bulk_res.failed.is_empty());

    let infos = read_audio_tags_batch(&track_paths);
    assert_eq!(infos.len(), 3);
    assert_eq!(infos[0].title.as_deref(), Some("Dawn Intro"));
    assert_eq!(infos[1].title.as_deref(), Some("Midnight Drive"));
    assert_eq!(infos[2].title.as_deref(), Some("Sunrise Outro"));
    for (idx, info) in infos.iter().enumerate() {
        assert_eq!(info.album.as_deref(), Some("Neon Horizons"));
        assert_eq!(info.artist.as_deref(), Some("Nova Wave"));
        assert_eq!(info.year, Some(2026));
        assert_eq!(info.track_number, Some((idx + 1) as u32));
        assert_eq!(info.track_total, Some(3));
        assert_eq!(info.bpm, Some(118));
        assert!(info.has_cover);
        assert!(info.cover_data_url.is_some());
    }

    // 3. Extract embedded cover art back to disk
    let extracted_cover = dir.path().join("extracted.png");
    let cov_bytes = extract_audio_cover(&track_paths[0], &extracted_cover).unwrap();
    assert!(cov_bytes > 100);
    assert!(extracted_cover.exists());

    // 4. Rename files from embedded tags
    let renamed = apply_rename_from_tags(&track_paths, "{track:02} - {title}").unwrap();
    assert_eq!(renamed.len(), 3);
    let new_paths: Vec<_> = renamed.into_iter().map(|(_, n)| n).collect();
    assert!(new_paths[0].ends_with("01 - Dawn Intro.mp3"));
    assert!(new_paths[1].ends_with("02 - Midnight Drive.mp3"));
    assert!(new_paths[2].ends_with("03 - Sunrise Outro.mp3"));

    // 5. Strip all tags cleanly in bulk
    let strip_res = strip_audio_tags_batch(&new_paths);
    assert_eq!(strip_res.updated, 3);
    let after_strip = read_audio_tags(&new_paths[0]).unwrap();
    assert!(after_strip.title.is_none());
    assert!(after_strip.album.is_none());
    assert!(!after_strip.has_cover);
}

#[test]
fn v68_audio_csv_title_card_bloom_tilt_and_pdf_links() {
    use image::Rgb;
    use std::process::Command;
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        create_title_card_video, export_audio_tags_csv, extract_pdf_links, import_audio_tags_csv,
        merge_images_to_pdf, read_audio_tags, stamp_pdf_text, write_audio_tags_batch,
        AudioTagPatch, FieldPatch, PdfPageFit,
    };

    let dir = tempdir().unwrap();

    // 1. Pure-Rust Cinematic Highlight Bloom brightens pixels near a bright center sun
    let bloom_src = dir.path().join("bloom_src.png");
    let sun_buf = ImageBuffer::from_fn(80, 80, |x, y| {
        if (32..48).contains(&x) && (32..48).contains(&y) {
            Rgba([255, 255, 255, 255])
        } else {
            Rgba([20, 20, 28, 255])
        }
    });
    DynamicImage::ImageRgba8(sun_buf).save(&bloom_src).unwrap();
    let bloom_out = dir.path().join("bloom_out.png");
    convert_image(
        &bloom_src,
        &bloom_out,
        &ImageSettings {
            format: ImageFormat::Png,
            bloom_strength: 0.9,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let bloom_img = image::open(&bloom_out).unwrap().to_rgba8();
    let halo = bloom_img.get_pixel(30, 40).0[0];
    assert!(
        halo > 45,
        "Highlight bloom should add soft glow halo around bright square, got {}",
        halo
    );

    // 2. Pure-Rust 3D Perspective Tilt leaves top-right receding corner transparent
    let card_src = dir.path().join("card.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(100, 80, Rgba([79, 70, 229, 255])))
        .save(&card_src)
        .unwrap();
    let tilt_out = dir.path().join("card_tilt.png");
    convert_image(
        &card_src,
        &tilt_out,
        &ImageSettings {
            format: ImageFormat::Png,
            perspective_tilt: 0.85,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let tilt_img = image::open(&tilt_out).unwrap().to_rgba8();
    assert_eq!(tilt_img.dimensions(), (100, 80));
    assert_eq!(
        tilt_img.get_pixel(98, 2).0[3],
        0,
        "Receding top-right corner should be transparent"
    );
    assert_eq!(
        tilt_img.get_pixel(50, 40).0[3],
        255,
        "Center of tilted image should remain opaque"
    );

    // 3. Offline PDF Link & URL Extractor
    let pg_img = dir.path().join("link_page.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(160, 200, Rgb([250, 250, 250])))
        .save(&pg_img)
        .unwrap();
    let raw_pdf = dir.path().join("raw_links.pdf");
    merge_images_to_pdf(
        &[pg_img],
        &raw_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let link_pdf = dir.path().join("with_links.pdf");
    stamp_pdf_text(&raw_pdf, &link_pdf, "Visit https://wandel.app/docs").unwrap();
    let links = extract_pdf_links(&link_pdf).unwrap();
    assert!(
        links
            .iter()
            .any(|l| l.page == 1 && l.url == "https://wandel.app/docs"),
        "Expected extracted URL, got {:?}",
        links
    );

    // 4. Audio Tag CSV Export -> Edit -> Import round-trip + Title Card MP4 (when ffmpeg available)
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let mp3 = dir.path().join("song.mp3");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=0.4",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "128k",
        ])
        .arg(&mp3)
        .status()
        .unwrap()
        .success());
    let init_patch = AudioTagPatch {
        title: FieldPatch::Set("Original Title".into()),
        artist: FieldPatch::Set("Original Artist".into()),
        ..Default::default()
    };
    write_audio_tags_batch(std::slice::from_ref(&mp3), &init_patch, None);

    let csv_path = dir.path().join("tags.csv");
    let (exported_cnt, csv_bytes) =
        export_audio_tags_csv(std::slice::from_ref(&mp3), &csv_path).unwrap();
    assert_eq!(exported_cnt, 1);
    assert!(csv_bytes > 50);

    // Simulate editing the CSV in Excel/Sheets and re-importing
    let csv_text = std::fs::read_to_string(&csv_path).unwrap();
    let edited_csv = csv_text
        .replace("Original Title", "Updated Via CSV")
        .replace("Original Artist", "CSV Artist");
    std::fs::write(&csv_path, edited_csv).unwrap();

    let import_res = import_audio_tags_csv(&csv_path).unwrap();
    assert_eq!(import_res.updated, 1);
    assert!(import_res.failed.is_empty());
    let updated_info = read_audio_tags(&mp3).unwrap();
    assert_eq!(updated_info.title.as_deref(), Some("Updated Via CSV"));
    assert_eq!(updated_info.artist.as_deref(), Some("CSV Artist"));

    // 5. Intro / Outro Title Card MP4
    let tc_mp4 = dir.path().join("intro.mp4");
    let tc_bytes = create_title_card_video(
        "Wandel Studio",
        Some("Offline Media Engine"),
        "#0f172a",
        "#6366f1",
        1.5,
        320,
        180,
        &tc_mp4,
        &ffmpeg,
    )
    .unwrap();
    assert!(tc_bytes > 1000);
    assert!(tc_mp4.exists());
}

#[test]
fn v69_image_meta_single_bulk_ai_tags_csv_and_lossless_strip() {
    use wandel_core::{
        export_image_meta_csv, import_image_meta_csv, read_image_meta, read_image_meta_batch,
        strip_image_meta_batch, write_image_meta_batch, DigitalSourceType, FieldPatch,
        ImageMetaPatch,
    };

    let dir = tempdir().unwrap();
    let img = DynamicImage::ImageRgb8(ImageBuffer::from_fn(48, 36, |x, y| {
        image::Rgb([(x * 5) as u8, (y * 7) as u8, 140])
    }));

    let jpg_path = dir.path().join("photo_a.jpg");
    let png_path = dir.path().join("render_b.png");
    let webp_path = dir.path().join("art_c.webp");
    img.save(&jpg_path).unwrap();
    img.save(&png_path).unwrap();
    img.save(&webp_path).unwrap();

    // 1. Write unique titles per image first
    for (p, title) in [
        (&jpg_path, "Sunset Portrait"),
        (&png_path, "Cyberpunk Alley"),
        (&webp_path, "Alpine Sketch"),
    ] {
        let patch = ImageMetaPatch {
            title: FieldPatch::Set(title.into()),
            ..Default::default()
        };
        let res = write_image_meta_batch(std::slice::from_ref(p), &patch);
        assert_eq!(res.updated, 1);
        assert!(res.failed.is_empty());
    }

    // 2. Bulk tri-state update: set IPTC AI provenance + creator + keywords while Keeping unique titles
    let all = vec![jpg_path.clone(), png_path.clone(), webp_path.clone()];
    let bulk_patch = ImageMetaPatch {
        creator: FieldPatch::Set("Wandel Studio".into()),
        copyright: FieldPatch::Set("Copyright 2026 Wandel".into()),
        keywords: FieldPatch::Set(vec!["ai".into(), "concept".into(), "editorial".into()]),
        rating: FieldPatch::Set(5),
        digital_source_type: FieldPatch::Set(DigitalSourceType::TrainedAlgorithmicMedia),
        ai_generator: FieldPatch::Set("Flux".into()),
        ai_model: FieldPatch::Set("Flux.1-Dev".into()),
        ai_prompt: FieldPatch::Set("cinematic neon rain street, 35mm".into()),
        ai_seed: FieldPatch::Set("987654321".into()),
        allow_ai_training: FieldPatch::Set(false),
        ..Default::default()
    };
    let bulk_res = write_image_meta_batch(&all, &bulk_patch);
    assert_eq!(bulk_res.updated, 3);
    assert!(bulk_res.failed.is_empty());

    // Verify all 3 containers (JPEG, PNG, WebP) still decode cleanly and preserved unique titles + bulk AI tags
    let infos = read_image_meta_batch(&all);
    assert_eq!(infos.len(), 3);
    assert_eq!(infos[0].title.as_deref(), Some("Sunset Portrait"));
    assert_eq!(infos[1].title.as_deref(), Some("Cyberpunk Alley"));
    assert_eq!(infos[2].title.as_deref(), Some("Alpine Sketch"));
    for info in &infos {
        assert!(info.has_xmp);
        assert_eq!(info.creator.as_deref(), Some("Wandel Studio"));
        assert_eq!(info.copyright.as_deref(), Some("Copyright 2026 Wandel"));
        assert_eq!(info.keywords, vec!["ai", "concept", "editorial"]);
        assert_eq!(info.rating, Some(5));
        assert_eq!(
            info.digital_source_type,
            DigitalSourceType::TrainedAlgorithmicMedia
        );
        assert_eq!(info.ai_generator.as_deref(), Some("Flux"));
        assert_eq!(info.ai_model.as_deref(), Some("Flux.1-Dev"));
        assert_eq!(
            info.ai_prompt.as_deref(),
            Some("cinematic neon rain street, 35mm")
        );
        assert_eq!(info.ai_seed.as_deref(), Some("987654321"));
        assert_eq!(info.allow_ai_training, Some(false));
        assert_eq!(image::image_dimensions(&info.path).unwrap(), (48, 36));
    }

    // 3. CSV export -> edit -> import round-trip
    let csv_path = dir.path().join("photo_meta.csv");
    let (exported, csv_bytes) = export_image_meta_csv(&all, &csv_path).unwrap();
    assert_eq!(exported, 3);
    assert!(csv_bytes > 100);

    let csv_text = std::fs::read_to_string(&csv_path).unwrap();
    let edited = csv_text.replace("Wandel Studio", "Updated Creator");
    std::fs::write(&csv_path, edited).unwrap();

    let imp = import_image_meta_csv(&csv_path).unwrap();
    assert_eq!(imp.updated, 3);
    assert!(imp.failed.is_empty());
    let after_csv = read_image_meta(&png_path).unwrap();
    assert_eq!(after_csv.creator.as_deref(), Some("Updated Creator"));
    assert_eq!(
        after_csv.digital_source_type,
        DigitalSourceType::TrainedAlgorithmicMedia
    );

    // 4. Lossless full metadata strip across JPEG, PNG, and WebP
    let strip_res = strip_image_meta_batch(&all);
    assert_eq!(strip_res.updated, 3);
    assert!(strip_res.failed.is_empty());
    for p in &all {
        let stripped = read_image_meta(p).unwrap();
        assert!(!stripped.has_xmp);
        assert!(!stripped.has_exif);
        assert!(stripped.title.is_none());
        assert_eq!(stripped.digital_source_type, DigitalSourceType::Unspecified);
        assert_eq!(image::image_dimensions(p).unwrap(), (48, 36));
    }
}

#[test]
fn v70_video_meta_chapters_ai_png_autodetect_cinema_filters_and_pdf_bookmarks() {
    use wandel_core::image_engine::convert_image;
    use wandel_core::{
        apply_rename_images_from_meta, auto_detect_and_apply_ai_meta_batch, extract_pdf_bookmarks,
        extract_png_ai_params, format_youtube_chapters, merge_images_to_pdf,
        parse_youtube_chapters, read_image_meta, read_video_meta, set_pdf_bookmarks,
        strip_video_meta_batch, write_image_meta_batch, write_video_meta_batch, DigitalSourceType,
        FieldPatch, ImageMetaPatch, PdfBookmark, PdfPageFit, VideoMetaPatch,
    };

    let dir = tempdir().unwrap();

    // 1. Cinema Pro-Mist Diffusion & Adaptive Detail Enhance filters
    let src = dir.path().join("scene.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(48, 36, |x, y| {
        if x > 24 && y < 18 {
            image::Rgb([250, 245, 240])
        } else {
            image::Rgb([(x * 4) as u8, (y * 5) as u8, 90])
        }
    }))
    .save(&src)
    .unwrap();

    let mist_out = dir.path().join("mist.png");
    let mist_bytes = convert_image(
        &src,
        &mist_out,
        &ImageSettings {
            format: ImageFormat::Png,
            mist_strength: 0.75,
            detail_enhance: 0.5,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(mist_bytes > 100);
    assert_eq!(image::image_dimensions(&mist_out).unwrap(), (48, 36));

    // 2. PNG tEXt AI Prompt Auto-Detect -> IPTC XMP + Rename from Meta
    let ai_png = dir.path().join("raw_gen.png");
    {
        let mut raw = std::fs::read(&src).unwrap();
        // Inject a valid PNG tEXt "parameters" chunk right before IEND (last 12 bytes)
        let iend = raw.split_off(raw.len() - 12);
        let payload = b"parameters\0neon samurai in rain, cinematic 35mm\nNegative prompt: blurry\nSteps: 28, Seed: 424242, Model: flux1-dev";
        raw.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        raw.extend_from_slice(b"tEXt");
        raw.extend_from_slice(payload);
        // CRC32 placeholder (PNG reader ignores CRC on tEXt scan)
        raw.extend_from_slice(&0u32.to_be_bytes());
        raw.extend_from_slice(&iend);
        std::fs::write(&ai_png, raw).unwrap();
    }
    let detected = extract_png_ai_params(&ai_png).expect("Expected AI params from PNG tEXt");
    assert_eq!(
        detected.prompt.as_deref(),
        Some("neon samurai in rain, cinematic 35mm")
    );
    assert_eq!(detected.seed.as_deref(), Some("424242"));
    assert_eq!(detected.model.as_deref(), Some("flux1-dev"));

    let auto_res = auto_detect_and_apply_ai_meta_batch(std::slice::from_ref(&ai_png));
    assert_eq!(auto_res.updated, 1);
    let ai_info = read_image_meta(&ai_png).unwrap();
    assert_eq!(
        ai_info.digital_source_type,
        DigitalSourceType::TrainedAlgorithmicMedia
    );
    assert_eq!(ai_info.ai_seed.as_deref(), Some("424242"));

    // Rename from Meta
    let title_patch = ImageMetaPatch {
        title: FieldPatch::Set("Neon Samurai".into()),
        date_created: FieldPatch::Set("2026-12-11".into()),
        ..Default::default()
    };
    write_image_meta_batch(std::slice::from_ref(&ai_png), &title_patch);
    let renamed =
        apply_rename_images_from_meta(std::slice::from_ref(&ai_png), "{date}_{title}").unwrap();
    assert_eq!(renamed.len(), 1);
    assert!(renamed[0]
        .1
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .contains("2026-12-11_Neon Samurai"));

    // 3. Lossless Pure-Rust PDF Bookmarks (Outline) Set & Extract
    let base_pdf = dir.path().join("book.pdf");
    merge_images_to_pdf(
        &[src.clone(), mist_out.clone()],
        &base_pdf,
        &ImageSettings::default(),
        PdfPageFit::A4,
        None,
    )
    .unwrap();
    let bm_pdf = dir.path().join("bookmarked.pdf");
    let bms_in = vec![
        PdfBookmark {
            level: 0,
            title: "Cover & Intro".into(),
            page: 1,
        },
        PdfBookmark {
            level: 0,
            title: "Chapter 1".into(),
            page: 2,
        },
    ];
    let (bm_cnt, bm_bytes) = set_pdf_bookmarks(&base_pdf, &bm_pdf, &bms_in).unwrap();
    assert_eq!(bm_cnt, 2);
    assert!(bm_bytes > 500);
    let extracted_bms = extract_pdf_bookmarks(&bm_pdf).unwrap();
    assert_eq!(extracted_bms.len(), 2);
    assert_eq!(extracted_bms[0].title, "Cover & Intro");
    assert_eq!(extracted_bms[0].page, 1);
    assert_eq!(extracted_bms[1].title, "Chapter 1");
    assert_eq!(extracted_bms[1].page, 2);

    // 4. YouTube chapter parser/formatter + Lossless Video Metadata & Chapters round-trip (when ffmpeg/ffprobe available)
    let yt_chapters = parse_youtube_chapters("00:00 Intro\n00:01 Main Scene", 2.0);
    assert_eq!(yt_chapters.len(), 2);
    assert_eq!(
        format_youtube_chapters(&yt_chapters),
        "00:00 Intro\n00:01 Main Scene"
    );

    let (Some(ffmpeg), Some(ffprobe)) = (find_bin("ffmpeg"), find_bin("ffprobe")) else {
        return;
    };
    let vid = dir.path().join("clip.mp4");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=160x120:d=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&vid)
        .status()
        .unwrap()
        .success());

    let vpatch = VideoMetaPatch {
        title: FieldPatch::Set("Wandel v7 Keynote".into()),
        artist: FieldPatch::Set("Wandel Studio".into()),
        digital_source_type: FieldPatch::Set(DigitalSourceType::TrainedAlgorithmicMedia),
        ai_generator: FieldPatch::Set("Veo".into()),
        chapters: FieldPatch::Set(yt_chapters),
        ..Default::default()
    };
    let vres = write_video_meta_batch(std::slice::from_ref(&vid), &vpatch, &ffmpeg, &ffprobe);
    assert_eq!(vres.updated, 1);
    assert!(vres.failed.is_empty());

    let vinfo = read_video_meta(&vid, &ffprobe).unwrap();
    assert_eq!(vinfo.title.as_deref(), Some("Wandel v7 Keynote"));
    assert_eq!(vinfo.artist.as_deref(), Some("Wandel Studio"));
    assert_eq!(vinfo.chapters.len(), 2);
    assert_eq!(vinfo.chapters[0].title, "Intro");
    assert_eq!(vinfo.chapters[1].title, "Main Scene");

    let sres = strip_video_meta_batch(std::slice::from_ref(&vid), &ffmpeg);
    assert_eq!(sres.updated, 1);
    let stripped = read_video_meta(&vid, &ffprobe).unwrap();
    assert!(stripped.title.is_none());
    assert!(stripped.chapters.is_empty());
}

#[test]
fn v71_video_frame_fx_preview() {
    use wandel_core::{preview_video_frame_fx, VideoColorFilter};

    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let dir = tempdir().unwrap();
    let vid = dir.path().join("fx_src.mp4");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1.5:size=160x120:rate=15",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&vid)
        .status()
        .unwrap()
        .success());

    let vs = VideoSettings {
        color_filter: VideoColorFilter::Cinematic,
        brightness: 0.1,
        contrast: 1.2,
        saturation: 1.15,
        video_vignette: true,
        cinema_bars: true,
        ..Default::default()
    };
    let png_bytes = preview_video_frame_fx(&vid, 0.5, &vs, &ffmpeg).unwrap();
    assert!(png_bytes.len() > 200);
    assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");
    let decoded = image::load_from_memory(&png_bytes).unwrap();
    assert_eq!(decoded.width(), 160);
    assert_eq!(decoded.height(), 120);
}

#[test]
fn v72_video_editor_timeline_transitions_crop_and_extracted_audio() {
    use wandel_core::{
        extract_clip_audio, list_video_transitions, probe_hardware, render_timeline_project,
        ClipKind, ExportCodec, ExportQuality, KenBurnsPreset, NormalizedCrop, TimelineAudioTrack,
        TimelineClip, TimelineOverlay, TimelineProject, TimelineTransition, VideoColorFilter,
    };

    // 1. Catalog must have 46 transitions including exactly 10 Top-10 World-Class favorites
    let transitions = list_video_transitions();
    assert_eq!(transitions.len(), 46);
    assert_eq!(transitions.iter().filter(|t| t.top10).count(), 10);

    let (Some(ffmpeg), Some(ffprobe)) = (find_bin("ffmpeg"), find_bin("ffprobe")) else {
        return;
    };
    let dir = tempdir().unwrap();

    // Create 2 short synthetic clips with audio
    let c1 = dir.path().join("clip1.mp4");
    let c2 = dir.path().join("clip2.mp4");
    for (p, color, freq) in [(&c1, "blue", "440"), (&c2, "red", "660")] {
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={color}:s=320x180:d=1.8:r=24"),
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency={freq}:duration=1.8"),
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(p)
            .status()
            .unwrap()
            .success());
    }

    // 2. Extract sound from clip1 to an independent .m4a file
    let extracted_m4a = dir.path().join("clip1_audio.m4a");
    let (aud_dur, aud_bytes) =
        extract_clip_audio(&c1, &extracted_m4a, &ffmpeg, Some(&ffprobe)).unwrap();
    assert!(aud_dur > 1.0);
    assert!(aud_bytes > 500);

    // 3. Render multi-track timeline: clip1 (trimmed + cropped + muted) -> smoothleft -> clip2 (cinematic) + extracted audio trimmed independently + timed overlay
    let project = TimelineProject {
        width: 320,
        height: 180,
        fps: 24,
        codec: ExportCodec::H264,
        quality: ExportQuality::FastGpu,
        use_hardware_accel: false, // deterministic CPU libx264 in CI
        clips: vec![
            TimelineClip {
                id: "c1".into(),
                kind: ClipKind::Video,
                path: c1.to_string_lossy().into_owned(),
                in_secs: 0.2,
                out_secs: 1.5,
                duration_secs: 1.3,
                speed: 1.0,
                reverse: false,
                volume: 1.0,
                muted: true,
                crop: Some(NormalizedCrop {
                    x: 0.1,
                    y: 0.1,
                    width: 0.8,
                    height: 0.8,
                }),
                rotate: 0,
                flip_h: false,
                flip_v: false,
                color_filter: VideoColorFilter::None,
                brightness: 0.0,
                contrast: 1.0,
                saturation: 1.0,
                vignette: false,
                ken_burns: KenBurnsPreset::None,
                ken_burns_start: None,
                ken_burns_end: None,
                title_text: None,
                subtitle_text: None,
                bg_hex: None,
                accent_hex: None,
            },
            TimelineClip {
                id: "c2".into(),
                kind: ClipKind::Video,
                path: c2.to_string_lossy().into_owned(),
                in_secs: 0.0,
                out_secs: 1.5,
                duration_secs: 1.5,
                speed: 1.0,
                reverse: false,
                volume: 0.8,
                muted: false,
                crop: None,
                rotate: 0,
                flip_h: false,
                flip_v: false,
                color_filter: VideoColorFilter::Cinematic,
                brightness: 0.05,
                contrast: 1.1,
                saturation: 1.1,
                vignette: true,
                ken_burns: KenBurnsPreset::None,
                ken_burns_start: None,
                ken_burns_end: None,
                title_text: None,
                subtitle_text: None,
                bg_hex: None,
                accent_hex: None,
            },
        ],
        transitions: vec![TimelineTransition {
            kind: "smoothleft".into(),
            duration_secs: 0.4,
        }],
        audio_tracks: vec![TimelineAudioTrack {
            id: "a1".into(),
            path: extracted_m4a.to_string_lossy().into_owned(),
            label: "Extracted Sound".into(),
            start_at_secs: 0.1,
            trim_in_secs: 0.2,
            trim_out_secs: 1.2,
            volume: 0.9,
            fade_in_secs: 0.1,
            fade_out_secs: 0.1,
            duck_under_video: false,
            muted: false,
            eq_bands: [0.0; 5],
            lane_index: None,
        }],
        overlays: vec![TimelineOverlay {
            id: "ov1".into(),
            text: "Wandel Studio".into(),
            start_secs: 0.2,
            end_secs: 1.6,
            position: None,
            font_size: None,
            color_hex: None,
            bg_hex: None,
            opacity: None,
        }],
        media_overlays: vec![],
        branding: Default::default(),
    };

    let hw = probe_hardware(Some(&ffmpeg), Some(&ffprobe));
    let cancel = AtomicBool::new(false);
    let out_mp4 = dir.path().join("edited.mp4");
    let res = render_timeline_project(
        &project,
        &out_mp4,
        &hw,
        &ffmpeg,
        Some(&ffprobe),
        &cancel,
        |_, _| {},
    )
    .unwrap();
    assert!(out_mp4.exists());
    assert!(res.output_bytes > 1000);
    assert!(res.duration_secs > 1.8);
}

#[test]
fn v73_inline_detach_audio_peaks_and_custom_ken_burns() {
    use wandel_core::{
        detach_clip_audio_cached, extract_audio_peaks, probe_hardware, render_timeline_project,
        ClipKind, ExportCodec, ExportQuality, KenBurnsPreset, NormalizedCrop, TimelineClip,
        TimelineProject, VideoColorFilter,
    };

    let (Some(ffmpeg), Some(ffprobe)) = (find_bin("ffmpeg"), find_bin("ffprobe")) else {
        return;
    };
    let dir = tempdir().unwrap();

    let clip = dir.path().join("demo.mp4");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1.6:size=320x180:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=520:duration=1.6",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&clip)
        .status()
        .unwrap()
        .success());

    // 1. Inline zero-dialog audio detach + 80 normalized waveform peaks
    let detached = detach_clip_audio_cached(&clip, &ffmpeg, Some(&ffprobe)).unwrap();
    assert!(Path::new(&detached.path).exists());
    assert!(detached.duration_secs > 1.0);
    assert_eq!(detached.peaks.len(), 80);
    assert!(detached.peaks.iter().all(|&p| (0.0..=1.0).contains(&p)));

    // 2. Direct extract_audio_peaks helper
    let peaks_40 = extract_audio_peaks(Path::new(&detached.path), 40, &ffmpeg).unwrap();
    assert_eq!(peaks_40.len(), 40);
    let _ = std::fs::remove_file(&detached.path);

    // 3. Render custom Ken Burns Start -> End crop boxes on video
    let proj = TimelineProject {
        width: 320,
        height: 180,
        fps: 24,
        codec: ExportCodec::H264,
        quality: ExportQuality::FastGpu,
        use_hardware_accel: false,
        clips: vec![TimelineClip {
            id: "kb1".into(),
            kind: ClipKind::Video,
            path: clip.to_string_lossy().into_owned(),
            in_secs: 0.0,
            out_secs: 1.2,
            duration_secs: 1.2,
            speed: 1.0,
            reverse: false,
            volume: 1.0,
            muted: false,
            crop: None,
            rotate: 0,
            flip_h: false,
            flip_v: false,
            color_filter: VideoColorFilter::None,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            vignette: false,
            ken_burns: KenBurnsPreset::None,
            ken_burns_start: Some(NormalizedCrop {
                x: 0.02,
                y: 0.02,
                width: 0.96,
                height: 0.96,
            }),
            ken_burns_end: Some(NormalizedCrop {
                x: 0.2,
                y: 0.2,
                width: 0.6,
                height: 0.6,
            }),
            title_text: None,
            subtitle_text: None,
            bg_hex: None,
            accent_hex: None,
        }],
        transitions: vec![],
        audio_tracks: vec![],
        overlays: vec![],
        media_overlays: vec![],
        branding: Default::default(),
    };

    let hw = probe_hardware(Some(&ffmpeg), Some(&ffprobe));
    let cancel = AtomicBool::new(false);
    let out_mp4 = dir.path().join("kb_out.mp4");
    let res = render_timeline_project(
        &proj,
        &out_mp4,
        &hw,
        &ffmpeg,
        Some(&ffprobe),
        &cancel,
        |_, _| {},
    )
    .unwrap();
    assert!(out_mp4.exists());
    assert!(res.output_bytes > 1000);
}

#[test]
fn v74_video_editor_broll_styled_titles_reverse_and_ducking() {
    use image::Rgba;
    use wandel_core::{
        capture_freeze_frame_cached, probe_hardware, render_timeline_project, ClipKind,
        ExportCodec, ExportQuality, KenBurnsPreset, TimelineAudioTrack, TimelineClip,
        TimelineMediaOverlay, TimelineOverlay, TimelineProject, VideoColorFilter,
    };

    let (Some(ffmpeg), Some(ffprobe)) = (find_bin("ffmpeg"), find_bin("ffprobe")) else {
        return;
    };
    let dir = tempdir().unwrap();

    // 1. Create synthetic speech video clip + background music audio clip
    let vid = dir.path().join("speech.mp4");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1.5:size=320x180:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1.5",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&vid)
        .status()
        .unwrap()
        .success());

    let music = dir.path().join("music.m4a");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=1.5",
            "-c:a",
            "aac",
        ])
        .arg(&music)
        .status()
        .unwrap()
        .success());

    // 2. Capture Freeze Frame PNG at 0.5s
    let freeze_png = capture_freeze_frame_cached(&vid, 0.5, &ffmpeg).unwrap();
    assert!(Path::new(&freeze_png).exists());
    let freeze_img = image::open(&freeze_png).unwrap();
    assert_eq!(freeze_img.width(), 320);
    assert_eq!(freeze_img.height(), 180);

    // 3. Create Logo PNG for Track V2 Picture-in-Picture overlay
    let logo_png = dir.path().join("logo.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(64, 64, Rgba([250, 204, 21, 255])))
        .save(&logo_png)
        .unwrap();

    // 4. Render project combining Reverse Clip + Track V2 Logo + Styled T1 Lower Third + Ducked Music A1
    let proj = TimelineProject {
        width: 320,
        height: 180,
        fps: 24,
        codec: ExportCodec::H264,
        quality: ExportQuality::FastGpu,
        use_hardware_accel: false,
        clips: vec![TimelineClip {
            id: "rev1".into(),
            kind: ClipKind::Video,
            path: vid.to_string_lossy().into_owned(),
            in_secs: 0.0,
            out_secs: 1.2,
            duration_secs: 1.2,
            speed: 1.0,
            reverse: true,
            volume: 1.0,
            muted: false,
            crop: None,
            rotate: 0,
            flip_h: true,
            flip_v: false,
            color_filter: VideoColorFilter::None,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            vignette: false,
            ken_burns: KenBurnsPreset::None,
            ken_burns_start: None,
            ken_burns_end: None,
            title_text: None,
            subtitle_text: None,
            bg_hex: None,
            accent_hex: None,
        }],
        transitions: vec![],
        audio_tracks: vec![TimelineAudioTrack {
            id: "bgm".into(),
            path: music.to_string_lossy().into_owned(),
            label: "BGM".into(),
            start_at_secs: 0.0,
            trim_in_secs: 0.0,
            trim_out_secs: 1.2,
            volume: 0.8,
            fade_in_secs: 0.1,
            fade_out_secs: 0.1,
            duck_under_video: true,
            muted: false,
            eq_bands: [0.0; 5],
            lane_index: None,
        }],
        overlays: vec![TimelineOverlay {
            id: "lt1".into(),
            text: "Speaker Name".into(),
            start_secs: 0.1,
            end_secs: 1.0,
            position: Some("lower_third".into()),
            font_size: Some(32),
            color_hex: Some("#ffffff".into()),
            bg_hex: Some("#1e293b".into()),
            opacity: Some(0.92),
        }],
        media_overlays: vec![TimelineMediaOverlay {
            id: "logo1".into(),
            kind: "image".into(),
            path: logo_png.to_string_lossy().into_owned(),
            start_secs: 0.1,
            end_secs: 1.1,
            x: 0.7,
            y: 0.05,
            scale_percent: 25.0,
            opacity: 0.9,
            muted: true,
        }],
        branding: Default::default(),
    };

    let hw = probe_hardware(Some(&ffmpeg), Some(&ffprobe));
    let cancel = AtomicBool::new(false);
    let out_mp4 = dir.path().join("v74_out.mp4");
    let res = render_timeline_project(
        &proj,
        &out_mp4,
        &hw,
        &ffmpeg,
        Some(&ffprobe),
        &cancel,
        |_, _| {},
    )
    .unwrap();
    let _ = std::fs::remove_file(&freeze_png);
    assert!(out_mp4.exists());
    assert!(res.output_bytes > 1000);
}

#[test]
fn v75_combine_audio_tracks_and_voice_eq_fades() {
    use wandel_core::{
        combine_audio_tracks_cached, probe_hardware, render_timeline_project, ClipKind,
        ExportCodec, ExportQuality, KenBurnsPreset, TimelineAudioTrack, TimelineClip,
        TimelineProject, VideoColorFilter,
    };

    let (Some(ffmpeg), Some(ffprobe)) = (find_bin("ffmpeg"), find_bin("ffprobe")) else {
        return;
    };
    let dir = tempdir().unwrap();

    let a1 = dir.path().join("voice.m4a");
    let a2 = dir.path().join("bgm.m4a");
    let vid = dir.path().join("v1.mp4");
    for (p, freq) in [(&a1, "440"), (&a2, "220")] {
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency={freq}:duration=1.2"),
                "-c:a",
                "aac",
            ])
            .arg(p)
            .status()
            .unwrap()
            .success());
    }
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x180:d=1.5:r=24",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&vid)
        .status()
        .unwrap()
        .success());

    let tracks = vec![
        TimelineAudioTrack {
            id: "t1".into(),
            path: a1.to_string_lossy().into_owned(),
            label: "Voice".into(),
            start_at_secs: 0.0,
            trim_in_secs: 0.0,
            trim_out_secs: 0.0, // full length with fade-out!
            volume: 1.0,
            fade_in_secs: 0.2,
            fade_out_secs: 0.3,
            duck_under_video: false,
            muted: false,
            eq_bands: [-3.0, -1.0, 2.0, 5.0, 3.0],
            lane_index: Some(0),
        },
        TimelineAudioTrack {
            id: "t2".into(),
            path: a2.to_string_lossy().into_owned(),
            label: "BGM".into(),
            start_at_secs: 0.3,
            trim_in_secs: 0.0,
            trim_out_secs: 1.0,
            volume: 0.6,
            fade_in_secs: 0.1,
            fade_out_secs: 0.2,
            duck_under_video: false,
            muted: false,
            eq_bands: [4.0, 2.0, 0.0, 0.0, 0.0],
            lane_index: Some(1),
        },
        TimelineAudioTrack {
            id: "t3_muted".into(),
            path: a2.to_string_lossy().into_owned(),
            label: "Muted".into(),
            start_at_secs: 0.0,
            trim_in_secs: 0.0,
            trim_out_secs: 1.0,
            volume: 1.0,
            fade_in_secs: 0.0,
            fade_out_secs: 0.0,
            duck_under_video: false,
            muted: true,
            eq_bands: [0.0; 5],
            lane_index: Some(2),
        },
    ];

    // 1. Combine multi-track audio with 5-band voice EQ & fades into one unified strip
    let combined = combine_audio_tracks_cached(&tracks, &ffmpeg, Some(&ffprobe)).unwrap();
    assert!(Path::new(&combined.path).exists());
    assert!(combined.duration_secs >= 1.1);
    assert_eq!(combined.peaks.len(), 80);

    // 2. Render timeline with 5-band EQ + full-length fade-out + muted track skipped
    let proj = TimelineProject {
        width: 320,
        height: 180,
        fps: 24,
        codec: ExportCodec::H264,
        quality: ExportQuality::FastGpu,
        use_hardware_accel: false,
        clips: vec![TimelineClip {
            id: "v1".into(),
            kind: ClipKind::Video,
            path: vid.to_string_lossy().into_owned(),
            in_secs: 0.0,
            out_secs: 1.4,
            duration_secs: 1.4,
            speed: 1.0,
            reverse: false,
            volume: 1.0,
            muted: true,
            crop: None,
            rotate: 0,
            flip_h: false,
            flip_v: false,
            color_filter: VideoColorFilter::None,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            vignette: false,
            ken_burns: KenBurnsPreset::None,
            ken_burns_start: None,
            ken_burns_end: None,
            title_text: None,
            subtitle_text: None,
            bg_hex: None,
            accent_hex: None,
        }],
        transitions: vec![],
        audio_tracks: tracks,
        overlays: vec![],
        media_overlays: vec![],
        branding: Default::default(),
    };

    let hw = probe_hardware(Some(&ffmpeg), Some(&ffprobe));
    let out_mp4 = dir.path().join("v75_out.mp4");
    let res = render_timeline_project(
        &proj,
        &out_mp4,
        &hw,
        &ffmpeg,
        Some(&ffprobe),
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    let _ = std::fs::remove_file(&combined.path);
    assert!(out_mp4.exists());
    assert!(res.output_bytes > 1000);
}

#[test]
fn v76_wandel_branding_and_custom_tags_image_video_audio() {
    use image::Rgb;
    use wandel_core::{
        probe_hardware, read_audio_tags, read_image_meta, read_video_meta, render_timeline_project,
        write_audio_tags_batch, write_video_meta_batch, AudioTagPatch, ClipKind, CustomMetadataTag,
        ExportCodec, ExportQuality, FieldPatch, KenBurnsPreset, MediaBrandingSettings,
        TimelineClip, TimelineProject, VideoColorFilter, VideoMetaPatch,
    };

    let dir = tempdir().unwrap();

    // 1. Image lossless Wandel branding + custom XMP tags round-trip
    let img_path = dir.path().join("swarm.png");
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(64, 64, Rgb([20, 24, 40])))
        .save(&img_path)
        .unwrap();
    let branding = MediaBrandingSettings {
        embed_wandel_branding: true,
        creator_name: "Wandel".into(),
        copyright: "© 2026 Wandel".into(),
        credit: "Created with Wandel".into(),
        custom_tags: vec![
            CustomMetadataTag {
                key: "project".into(),
                value: "AI Agent Swarms".into(),
            },
            CustomMetadataTag {
                key: "license".into(),
                value: "All Rights Reserved".into(),
            },
        ],
    };
    wandel_core::image_meta::stamp_image_branding(&img_path, &branding).unwrap();
    let img_meta = read_image_meta(&img_path).unwrap();
    assert_eq!(img_meta.creator.as_deref(), Some("Wandel"));
    assert_eq!(img_meta.copyright.as_deref(), Some("© 2026 Wandel"));
    assert_eq!(img_meta.credit.as_deref(), Some("Created with Wandel"));
    assert_eq!(img_meta.software.as_deref(), Some("Wandel"));
    assert_eq!(img_meta.custom_tags.len(), 2);
    assert!(img_meta
        .custom_tags
        .iter()
        .any(|t| t.key == "project" && t.value == "AI Agent Swarms"));

    let (Some(ffmpeg), Some(ffprobe)) = (find_bin("ffmpeg"), find_bin("ffprobe")) else {
        return;
    };

    // 2. Video Editor export automatically embeds Wandel name, copyright & custom tags
    let out_mp4 = dir.path().join("branded_video.mp4");
    let proj = TimelineProject {
        width: 320,
        height: 180,
        fps: 24,
        codec: ExportCodec::H264,
        quality: ExportQuality::FastGpu,
        use_hardware_accel: false,
        clips: vec![TimelineClip {
            id: "i1".into(),
            kind: ClipKind::Image,
            path: img_path.to_string_lossy().into_owned(),
            in_secs: 0.0,
            out_secs: 1.0,
            duration_secs: 1.0,
            speed: 1.0,
            reverse: false,
            volume: 1.0,
            muted: true,
            crop: None,
            rotate: 0,
            flip_h: false,
            flip_v: false,
            color_filter: VideoColorFilter::None,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            vignette: false,
            ken_burns: KenBurnsPreset::None,
            ken_burns_start: None,
            ken_burns_end: None,
            title_text: None,
            subtitle_text: None,
            bg_hex: None,
            accent_hex: None,
        }],
        transitions: vec![],
        audio_tracks: vec![],
        overlays: vec![],
        media_overlays: vec![],
        branding: branding.clone(),
    };
    let hw = probe_hardware(Some(&ffmpeg), Some(&ffprobe));
    render_timeline_project(
        &proj,
        &out_mp4,
        &hw,
        &ffmpeg,
        Some(&ffprobe),
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    let vmeta = read_video_meta(&out_mp4, &ffprobe).unwrap();
    assert_eq!(vmeta.artist.as_deref(), Some("Wandel"));
    assert_eq!(vmeta.copyright.as_deref(), Some("© 2026 Wandel"));
    assert!(vmeta
        .custom_tags
        .iter()
        .any(|t| t.key.eq_ignore_ascii_case("project") && t.value == "AI Agent Swarms"));

    // Update custom tag losslessly via VideoMetaPatch
    let vpatch = VideoMetaPatch {
        custom_tags: FieldPatch::Set(vec![CustomMetadataTag {
            key: "campaign".into(),
            value: "LinkedIn Launch".into(),
        }]),
        ..Default::default()
    };
    let vres = write_video_meta_batch(std::slice::from_ref(&out_mp4), &vpatch, &ffmpeg, &ffprobe);
    assert_eq!(vres.updated, 1);
    let vmeta2 = read_video_meta(&out_mp4, &ffprobe).unwrap();
    assert!(vmeta2
        .custom_tags
        .iter()
        .any(|t| t.key.eq_ignore_ascii_case("campaign") && t.value == "LinkedIn Launch"));

    // 3. Audio lossless Copyright, Encoded By & Custom Tags round-trip on FLAC
    let flac_path = dir.path().join("branded_audio.flac");
    assert!(Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=0.6",
            "-c:a",
            "flac",
        ])
        .arg(&flac_path)
        .status()
        .unwrap()
        .success());
    let apatch = AudioTagPatch {
        copyright: FieldPatch::Set("© 2026 Wandel".into()),
        encoded_by: FieldPatch::Set("Wandel".into()),
        custom_tags: FieldPatch::Set(vec![CustomMetadataTag {
            key: "STUDIO_TAG".into(),
            value: "Wandel Pro".into(),
        }]),
        ..Default::default()
    };
    let ares = write_audio_tags_batch(std::slice::from_ref(&flac_path), &apatch, None);
    assert_eq!(ares.updated, 1);
    let ameta = read_audio_tags(&flac_path).unwrap();
    assert_eq!(ameta.copyright.as_deref(), Some("© 2026 Wandel"));
    assert_eq!(ameta.encoded_by.as_deref(), Some("Wandel"));
    assert!(ameta
        .custom_tags
        .iter()
        .any(|t| t.key.eq_ignore_ascii_case("STUDIO_TAG") && t.value == "Wandel Pro"));
}

#[test]
fn v78_video_editor_stability_validation_and_fallback() {
    use wandel_core::{
        render_timeline_project, validate_timeline_project, ClipKind, ExportCodec, ExportQuality,
        KenBurnsPreset, MediaBrandingSettings, TimelineClip, TimelineProject, TimelineTransition,
        VideoColorFilter,
    };

    let dir = tempdir().unwrap();

    // 1. Pre-flight validation catches empty projects, missing files, and invalid trim ranges
    let empty_proj = TimelineProject {
        width: 320,
        height: 180,
        fps: 24,
        codec: ExportCodec::H264,
        quality: ExportQuality::FastGpu,
        use_hardware_accel: false,
        clips: vec![],
        transitions: vec![],
        audio_tracks: vec![],
        overlays: vec![],
        media_overlays: vec![],
        branding: MediaBrandingSettings::default(),
    };
    assert!(!validate_timeline_project(&empty_proj).is_empty());

    let missing_clip = TimelineClip {
        id: "missing1".into(),
        kind: ClipKind::Video,
        path: dir
            .path()
            .join("does_not_exist.mp4")
            .to_string_lossy()
            .into_owned(),
        in_secs: 0.0,
        out_secs: 1.0,
        duration_secs: 1.0,
        speed: 1.0,
        reverse: false,
        volume: 1.0,
        muted: false,
        crop: None,
        rotate: 0,
        flip_h: false,
        flip_v: false,
        color_filter: VideoColorFilter::None,
        brightness: 0.0,
        contrast: 1.0,
        saturation: 1.0,
        vignette: false,
        ken_burns: KenBurnsPreset::None,
        ken_burns_start: None,
        ken_burns_end: None,
        title_text: None,
        subtitle_text: None,
        bg_hex: None,
        accent_hex: None,
    };
    let mut missing_proj = empty_proj.clone();
    missing_proj.clips = vec![missing_clip.clone()];
    let missing_errs = validate_timeline_project(&missing_proj);
    assert!(
        !missing_errs.is_empty() && missing_errs.join(" ").to_lowercase().contains("not found"),
        "Expected missing file error, got: {:?}",
        missing_errs
    );

    // 2. Mixed-resolution clips bypass fast-copy cleanly and render into valid MP4
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let Some(ffprobe) = find_bin("ffprobe") else {
        return;
    };
    let clip_a = dir.path().join("clip_320x180.mp4");
    let clip_b = dir.path().join("clip_160x120.mp4");
    for (path, size) in [(&clip_a, "320x180"), (&clip_b, "160x120")] {
        assert!(Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("testsrc=duration=0.6:size={}:rate=24", size),
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.6",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(path)
            .status()
            .unwrap()
            .success());
    }

    // Inverted trim range check
    let mut bad_trim = empty_proj.clone();
    bad_trim.clips = vec![TimelineClip {
        path: clip_a.to_string_lossy().into_owned(),
        in_secs: 0.5,
        out_secs: 0.2,
        ..missing_clip.clone()
    }];
    assert!(!validate_timeline_project(&bad_trim).is_empty());

    // Mixed-resolution render with hard cut (must bypass fast-copy via stream-signature guard)
    let mixed_proj = TimelineProject {
        width: 320,
        height: 180,
        fps: 24,
        codec: ExportCodec::H264,
        quality: ExportQuality::FastGpu,
        use_hardware_accel: true,
        clips: vec![
            TimelineClip {
                id: "c1".into(),
                path: clip_a.to_string_lossy().into_owned(),
                in_secs: 0.0,
                out_secs: 0.5,
                duration_secs: 0.5,
                ..missing_clip.clone()
            },
            TimelineClip {
                id: "c2".into(),
                path: clip_b.to_string_lossy().into_owned(),
                in_secs: 0.0,
                out_secs: 0.5,
                duration_secs: 0.5,
                ..missing_clip
            },
        ],
        transitions: vec![TimelineTransition {
            kind: "none".into(),
            duration_secs: 0.0,
        }],
        audio_tracks: vec![],
        overlays: vec![],
        media_overlays: vec![],
        branding: MediaBrandingSettings::default(),
    };
    assert!(validate_timeline_project(&mixed_proj).is_empty());
    let out_mp4 = dir.path().join("mixed_stable.mp4");
    let hw = probe_hardware(Some(&ffmpeg), Some(&ffprobe));
    let res = render_timeline_project(
        &mixed_proj,
        &out_mp4,
        &hw,
        &ffmpeg,
        Some(&ffprobe),
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    assert!(res.output_bytes > 1000);
    assert!(out_mp4.exists());
}

#[test]
fn v79_tts_catalog_sha256_and_system_synthesis() {
    use wandel_core::{
        builtin_ai_model_catalog, compute_file_sha256, list_ai_models, list_all_tts_voices,
        synthesize_tts, verify_file_sha256, AiModelCategory, MediaBrandingSettings, TtsAudioFormat,
        TtsEngineKind, TtsOptions, WANDEL_MODELS_BASE_URL,
    };

    // 1. Verify unified TTS (Kokoro-82M + Piper) + LLM catalog points to wandel.meghrazchi.com with fallback mirrors
    let catalog = builtin_ai_model_catalog();
    assert!(catalog
        .iter()
        .any(|m| m.category == AiModelCategory::Tts && m.mode == "kokoro"));
    assert!(catalog
        .iter()
        .any(|m| m.category == AiModelCategory::Tts && m.mode == "piper"));
    assert!(catalog.iter().any(|m| m.category == AiModelCategory::Llm));
    for spec in &catalog {
        assert!(!spec.files.is_empty());
        for f in &spec.files {
            assert!(
                f.primary_url.starts_with(WANDEL_MODELS_BASE_URL),
                "Expected primary URL on {}, got {}",
                WANDEL_MODELS_BASE_URL,
                f.primary_url
            );
            assert!(f.fallback_url.is_some());
        }
    }

    let tts_models = list_ai_models(Some(AiModelCategory::Tts), false);
    let llm_models = list_ai_models(Some(AiModelCategory::Llm), false);
    assert!(!tts_models.is_empty());
    assert!(!llm_models.is_empty());
    assert!(!list_all_tts_voices().is_empty());

    // Custom mirror base URL override works cleanly across all TTS & LLM models
    let custom_catalog =
        wandel_core::builtin_ai_model_catalog_with_base(Some("https://cdn.example.org/models/"));
    assert!(custom_catalog.iter().all(|s| s
        .files
        .iter()
        .all(|f| f.primary_url.starts_with("https://cdn.example.org/models/"))));

    // 2. Verify SHA-256 helper on a known payload
    let dir = tempdir().unwrap();
    let sample = dir.path().join("checksum.bin");
    std::fs::write(&sample, b"wandel-tts-v79").unwrap();
    let digest = compute_file_sha256(&sample).unwrap();
    assert_eq!(digest.len(), 64);
    assert!(verify_file_sha256(&sample, &digest).unwrap());
    assert!(!verify_file_sha256(&sample, "0000").unwrap());

    // 3. End-to-end offline System TTS synthesis + calibrated .srt on macOS/Windows/Linux (when FFmpeg + OS voice available)
    let Some(ffmpeg) = find_bin("ffmpeg") else {
        return;
    };
    let ffprobe = find_bin("ffprobe");
    let out_wav = dir.path().join("voiceover.wav");
    let opts = TtsOptions {
        text: "Hello from Wandel offline voiceover studio.".into(),
        engine: TtsEngineKind::System,
        voice_id: None,
        speed: 1.1,
        pitch_semitones: 0.0,
        format: TtsAudioFormat::Wav,
        normalize_lufs: false,
        generate_srt: true,
        branding: MediaBrandingSettings::default(),
    };
    if let Ok(res) = synthesize_tts(&opts, &out_wav, &ffmpeg, ffprobe.as_deref()) {
        assert!(out_wav.exists());
        assert!(res.output_bytes > 500);
        assert!(res.duration_secs > 0.1);
        let srt = res.srt_path.expect("Expected calibrated .srt path");
        assert!(Path::new(&srt).exists());
        let srt_body = std::fs::read_to_string(&srt).unwrap();
        assert!(srt_body.contains("Wandel"));
    }
}

#[test]
fn transcribe_rejects_bad_input_before_running() {
    use std::sync::atomic::AtomicBool;
    use wandel_core::{save_transcript_file, transcribe_media, SubtitleCue, TranscribeOptions};

    let dir = tempdir().unwrap();
    let media = dir.path().join("clip.wav");
    std::fs::write(&media, b"not audio").unwrap();
    let cancel = AtomicBool::new(false);
    let run = |path: &Path, opts: TranscribeOptions| {
        transcribe_media(path, &opts, Path::new("ffmpeg"), &cancel, |_| {})
            .unwrap_err()
            .to_string()
    };
    assert!(run(&dir.path().join("missing.mp4"), Default::default()).contains("not found"));
    let opts = TranscribeOptions {
        language: Some("klingon".into()),
        ..Default::default()
    };
    assert!(run(&media, opts).contains("Unsupported transcript language"));
    let opts = TranscribeOptions {
        start_secs: 5.0,
        end_secs: Some(2.0),
        ..Default::default()
    };
    assert!(run(&media, opts).contains("after its start"));

    let cues = [SubtitleCue {
        start_secs: 1.0,
        end_secs: 2.0,
        text: "Hello".into(),
    }];
    let txt = dir.path().join("out.txt");
    save_transcript_file(&cues, &txt, true).unwrap();
    assert_eq!(std::fs::read_to_string(&txt).unwrap(), "[00:01] Hello\n");
    let srt = dir.path().join("out.srt");
    save_transcript_file(&cues, &srt, false).unwrap();
    assert!(std::fs::read_to_string(&srt)
        .unwrap()
        .contains("00:00:01,000 --> 00:00:02,000"));
    assert!(save_transcript_file(&cues, &dir.path().join("out.docx"), false).is_err());
}

/// End-to-end recognition; runs only where a Whisper model and FFmpeg are installed.
#[test]
#[cfg(target_os = "macos")]
fn transcribe_recognizes_speech_when_model_is_installed() {
    use std::sync::atomic::AtomicBool;
    use wandel_core::{list_ai_models, transcribe_media, AiModelCategory, TranscribeOptions};

    let ready = list_ai_models(Some(AiModelCategory::Stt), false)
        .iter()
        .any(|m| m.installed && m.runtime_installed);
    let Some(ffmpeg) = find_bin("ffmpeg").filter(|_| ready) else {
        eprintln!("skipped: no Whisper model or FFmpeg installed");
        return;
    };
    let dir = tempdir().unwrap();
    let speech = dir.path().join("speech.aiff");
    let status = std::process::Command::new("say")
        .args(["-v", "Samantha", "-o"])
        .arg(&speech)
        .arg("Good morning everyone. [[slnc 1500]] This is the final sentence.")
        .status()
        .unwrap();
    assert!(status.success());
    let res = transcribe_media(
        &speech,
        &TranscribeOptions::default(),
        &ffmpeg,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let text = res.text.to_lowercase();
    assert!(text.contains("morning"), "{text}");
    // Speech running up to the end of the file must not be dropped.
    assert!(text.contains("final sentence"), "{text}");
    assert!(res
        .cues
        .windows(2)
        .all(|w| w[0].end_secs <= w[1].start_secs + 0.05));
    assert!(res.cues.last().unwrap().end_secs <= res.duration_secs + 0.01);

    let cancelled = transcribe_media(
        &speech,
        &TranscribeOptions::default(),
        &ffmpeg,
        &AtomicBool::new(true),
        |_| {},
    );
    assert!(matches!(
        cancelled,
        Err(wandel_core::WandelError::Cancelled)
    ));
}
