use image::{DynamicImage, ImageBuffer, Rgba};
use serde_json::{json, Value};
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use wandel_mcp::McpServer;

struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn mcp_handshake_and_parallel_tool_calls() {
    let dir = tempdir().unwrap();
    let img_a = dir.path().join("a.png");
    let img_b = dir.path().join("b.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(64, 48, Rgba([100, 150, 220, 255])))
        .save(&img_a)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(64, 48, Rgba([220, 100, 120, 255])))
        .save(&img_b)
        .unwrap();
    let out_dir = dir.path().join("out");
    let pdf_out = dir.path().join("merged.pdf");
    let qr_out = dir.path().join("qr.svg");

    let requests = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"wandel://capabilities"}}),
        json!({"jsonrpc":"2.0","id":4,"method":"prompts/list"}),
        // Burst of 5 concurrent tool calls in parallel:
        json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"wandel_info","arguments":{}}}),
        json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"wandel_inspect","arguments":{"inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()]}}}),
        json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"wandel_convert","arguments":{"inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()],"to":"webp","outputDir":out_dir.to_string_lossy()},"_meta":{"progressToken":"tok-1"}}}),
        json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"wandel_pdf_ops","arguments":{"action":"merge_images","inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()],"output":pdf_out.to_string_lossy()}}}),
        json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"wandel_image_tools","arguments":{"action":"qr","content":"https://wandel.app","output":qr_out.to_string_lossy()}}}),
        // Structured error check for unknown tool
        json!({"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"nonexistent_tool","arguments":{}}}),
    ];

    let input_stream = requests
        .into_iter()
        .map(|v| serde_json::to_string(&v).unwrap())
        .collect::<Vec<_>>()
        .join("\n");

    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let server = McpServer::new(None, None);
    server
        .run_io(
            Cursor::new(input_stream.into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();

    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let messages: Vec<Value> = raw_out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("Every MCP stdout line must be valid JSON"))
        .collect();

    let by_id = |id: i64| -> Value {
        messages
            .iter()
            .find(|m| m.get("id").and_then(|v| v.as_i64()) == Some(id))
            .cloned()
            .unwrap_or_else(|| panic!("Missing MCP response for id={}", id))
    };

    // Handshake & discovery
    assert_eq!(by_id(1)["result"]["serverInfo"]["name"], "wandel-mcp");
    assert_eq!(by_id(2)["result"]["tools"].as_array().unwrap().len(), 12);
    assert!(by_id(3)["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("pdfPureRust"));
    assert_eq!(by_id(4)["result"]["prompts"].as_array().unwrap().len(), 3);

    // Parallel tool call outputs
    assert_eq!(by_id(10)["result"]["isError"], false);
    assert_eq!(by_id(11)["result"]["structuredContent"]["count"], 2);
    assert_eq!(by_id(12)["result"]["isError"], false);
    assert_eq!(
        by_id(12)["result"]["structuredContent"]["summary"]["completed"],
        2
    );
    assert_eq!(by_id(13)["result"]["isError"], false);
    assert!(pdf_out.exists());
    assert_eq!(by_id(14)["result"]["isError"], false);
    assert!(qr_out.exists());

    // Progress notifications emitted for progressToken "tok-1"
    assert!(messages.iter().any(
        |m| m["method"] == "notifications/progress" && m["params"]["progressToken"] == "tok-1"
    ));

    // Structured error response
    assert_eq!(by_id(15)["result"]["isError"], true);
}

#[test]
fn mcp_pipeline_sandbox_and_dry_run() {
    let allowed = tempdir().unwrap();
    let outside = tempdir().unwrap();

    let img_a = allowed.path().join("one.png");
    let img_b = allowed.path().join("two.png");
    let forbidden = outside.path().join("secret.png");

    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(80, 60, Rgba([40, 120, 220, 255])))
        .save(&img_a)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(80, 60, Rgba([220, 90, 60, 255])))
        .save(&img_b)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(32, 32, Rgba([10, 10, 10, 255])))
        .save(&forbidden)
        .unwrap();

    let conv_dir = allowed.path().join("conv");
    let merged_pdf = allowed.path().join("album.pdf");
    let stamped_pdf = allowed.path().join("album_stamped.pdf");
    let dry_dir = allowed.path().join("dry_out");

    let requests = vec![
        // 1. Dry-run convert: should plan outputs without creating dry_dir
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "wandel_convert",
                "arguments": {
                    "inputs": [img_a.to_string_lossy()],
                    "to": "webp",
                    "outputDir": dry_dir.to_string_lossy(),
                    "dryRun": true
                }
            }
        }),
        // 2. Sandbox block: reading outside allowed_dir must fail
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "wandel_inspect",
                "arguments": {
                    "inputs": [forbidden.to_string_lossy()]
                }
            }
        }),
        // 3. 3-step wandel_pipeline using $prev chaining inside allowed_dir
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "wandel_pipeline",
                "arguments": {
                    "steps": [
                        {
                            "tool": "wandel_convert",
                            "arguments": {
                                "inputs": [img_a.to_string_lossy(), img_b.to_string_lossy()],
                                "to": "png",
                                "autoLevels": true,
                                "textWatermark": "DRAFT",
                                "tiledWatermark": true,
                                "outputDir": conv_dir.to_string_lossy()
                            }
                        },
                        {
                            "tool": "wandel_pdf_ops",
                            "arguments": {
                                "action": "merge_images",
                                "inputs": "$prev",
                                "output": merged_pdf.to_string_lossy(),
                                "pageFit": "a4"
                            }
                        },
                        {
                            "tool": "wandel_pdf_ops",
                            "arguments": {
                                "action": "stamp",
                                "input": "$prev",
                                "output": stamped_pdf.to_string_lossy(),
                                "text": "CONFIDENTIAL"
                            }
                        }
                    ]
                }
            }
        }),
    ];

    let input_stream = requests
        .into_iter()
        .map(|v| serde_json::to_string(&v).unwrap())
        .collect::<Vec<_>>()
        .join("\n");

    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let server = McpServer::with_allowed_dirs(None, None, vec![allowed.path().to_path_buf()]);
    server
        .run_io(
            Cursor::new(input_stream.into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();

    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let messages: Vec<Value> = raw_out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let by_id = |id: i64| -> Value {
        messages
            .iter()
            .find(|m| m.get("id").and_then(|v| v.as_i64()) == Some(id))
            .cloned()
            .unwrap()
    };

    // Dry-run succeeded with 0 files written
    assert_eq!(by_id(1)["result"]["isError"], false);
    assert_eq!(by_id(1)["result"]["structuredContent"]["dryRun"], true);
    assert_eq!(by_id(1)["result"]["structuredContent"]["count"], 1);
    assert!(!dry_dir.exists(), "dryRun must not write output files");

    // Sandbox blocked forbidden path
    assert_eq!(by_id(2)["result"]["isError"], true);
    assert!(by_id(2)["result"]["structuredContent"]["error"]
        .as_str()
        .unwrap()
        .contains("Sandbox violation"));

    // 3-step pipeline succeeded and produced final stamped PDF
    assert_eq!(by_id(3)["result"]["isError"], false);
    assert_eq!(by_id(3)["result"]["structuredContent"]["completedSteps"], 3);
    assert!(stamped_pdf.exists());
}

#[test]
fn mcp_exhaustive_protocol_and_error_paths() {
    let dir = tempdir().unwrap();
    let img_a = dir.path().join("p1.png");
    let img_b = dir.path().join("p2.png");
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(64, 64, Rgba([50, 100, 200, 255])))
        .save(&img_a)
        .unwrap();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(64, 64, Rgba([200, 100, 50, 255])))
        .save(&img_b)
        .unwrap();

    let cmp_out = dir.path().join("cmp.png");
    let slice_dir = dir.path().join("slice");
    let sprite_out = dir.path().join("sprites.png");

    let lines = vec![
        "not valid json".to_string(),
        json!({"jsonrpc":"2.0","id":1,"method":"ping"}).to_string(),
        json!({"jsonrpc":"2.0","id":2,"method":"resources/list"}).to_string(),
        json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"wandel://unknown"}}).to_string(),
        json!({"jsonrpc":"2.0","id":4,"method":"prompts/get","params":{"name":"optimize-for-web","arguments":{"path":"/tmp/x"}}}).to_string(),
        json!({"jsonrpc":"2.0","id":5,"method":"prompts/get","params":{"name":"prepare-social-video","arguments":{"path":"/tmp/v.mp4"}}}).to_string(),
        json!({"jsonrpc":"2.0","id":6,"method":"prompts/get","params":{"name":"clean-pdf-for-sharing","arguments":{"path":"/tmp/d.pdf"}}}).to_string(),
        json!({"jsonrpc":"2.0","id":7,"method":"prompts/get","params":{"name":"missing-prompt","arguments":{}}}).to_string(),
        json!({"jsonrpc":"2.0","id":8,"method":"unknown/method"}).to_string(),
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":999}}).to_string(),
        json!({"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"wandel_image_tools","arguments":{"action":"compare","inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()],"output":cmp_out.to_string_lossy()}}}).to_string(),
        json!({"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"wandel_image_tools","arguments":{"action":"slice","input":img_a.to_string_lossy(),"output":slice_dir.to_string_lossy(),"cols":2,"rows":2}}}).to_string(),
        json!({"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"wandel_image_tools","arguments":{"action":"sprite_sheet","inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()],"output":sprite_out.to_string_lossy()}}}).to_string(),
        json!({"jsonrpc":"2.0","id":23,"method":"tools/call","params":{"name":"wandel_image_tools","arguments":{"action":"palette","input":img_a.to_string_lossy(),"count":3}}}).to_string(),
        json!({"jsonrpc":"2.0","id":24,"method":"tools/call","params":{"name":"wandel_image_tools","arguments":{"action":"data_url","input":img_a.to_string_lossy(),"format":"webp"}}}).to_string(),
        json!({"jsonrpc":"2.0","id":25,"method":"tools/call","params":{"name":"wandel_image_tools","arguments":{"action":"dedupe","inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()]}}}).to_string(),
        json!({"jsonrpc":"2.0","id":26,"method":"tools/call","params":{"name":"wandel_pipeline","arguments":{"steps":[{"tool":"wandel_pipeline","arguments":{}}]}}}).to_string(),
    ];

    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let server = McpServer::new(None, None);
    server
        .run_io(
            Cursor::new(lines.join("\n").into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();

    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let messages: Vec<Value> = raw_out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let by_id = |id: i64| -> Value {
        messages
            .iter()
            .find(|m| m.get("id").and_then(|v| v.as_i64()) == Some(id))
            .cloned()
            .unwrap()
    };

    assert!(messages.iter().any(|m| m["error"]["code"] == -32700));
    assert!(by_id(1)["result"].is_object());
    assert_eq!(by_id(2)["result"]["resources"].as_array().unwrap().len(), 1);
    assert_eq!(by_id(3)["error"]["code"], -32602);
    assert!(by_id(4)["result"]["messages"].is_array());
    assert!(by_id(5)["result"]["messages"].is_array());
    assert!(by_id(6)["result"]["messages"].is_array());
    assert_eq!(by_id(7)["error"]["code"], -32602);
    assert_eq!(by_id(8)["error"]["code"], -32601);

    assert_eq!(by_id(20)["result"]["isError"], false);
    assert_eq!(by_id(21)["result"]["structuredContent"]["count"], 4);
    assert_eq!(by_id(22)["result"]["structuredContent"]["count"], 2);
    assert_eq!(by_id(23)["result"]["isError"], false);
    assert_eq!(by_id(24)["result"]["isError"], false);
    assert_eq!(by_id(25)["result"]["isError"], false);
    assert_eq!(by_id(26)["result"]["isError"], true);
}

#[test]
fn mcp_http_transport_and_auth() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use wandel_mcp::serve_http_on_listener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_srv = Arc::clone(&shutdown);
    let server = Arc::new(McpServer::new(None, None));

    let handle = std::thread::spawn(move || {
        serve_http_on_listener(
            server,
            listener,
            Some("secret-token-24".into()),
            shutdown_srv,
        )
        .unwrap();
    });

    let send_raw = |req: &str| -> String {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        resp
    };

    // 1. GET /health
    let health = send_raw("GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(health.starts_with("HTTP/1.1 200 OK"));
    assert!(health.contains("\"transport\":\"http\""));

    // 2. Unauthorized POST /mcp rejected with 401
    let init_body = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}).to_string();
    let unauth = send_raw(&format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        init_body.len(),
        init_body
    ));
    assert!(unauth.starts_with("HTTP/1.1 401 Unauthorized"));

    // 3. Authorized POST /mcp initialize
    let auth_init = send_raw(&format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer secret-token-24\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        init_body.len(),
        init_body
    ));
    assert!(auth_init.starts_with("HTTP/1.1 200 OK"));
    let body_json: Value =
        serde_json::from_str(auth_init.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body_json["result"]["serverInfo"]["name"], "wandel-mcp");

    // 4. Authorized POST /mcp tools/call -> wandel_info
    let info_body = json!({
        "jsonrpc":"2.0",
        "id":2,
        "method":"tools/call",
        "params":{"name":"wandel_info","arguments":{}}
    })
    .to_string();
    let auth_info = send_raw(&format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer secret-token-24\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        info_body.len(),
        info_body
    ));
    assert!(auth_info.starts_with("HTTP/1.1 200 OK"));
    let info_json: Value =
        serde_json::from_str(auth_info.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(info_json["result"]["isError"], false);

    shutdown.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn v35_mcp_full_engine_parity_and_schema() {
    let dir = tempdir().unwrap();
    let img_a = dir.path().join("a.png");
    let img_b = dir.path().join("b.png");
    image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(
        32,
        32,
        image::Rgba([60, 120, 200, 255]),
    ))
    .save(&img_a)
    .unwrap();
    image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(
        32,
        32,
        image::Rgba([200, 80, 60, 255]),
    ))
    .save(&img_b)
    .unwrap();

    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let pdf_path = dir.path().join("doc.pdf");
    let org_pdf = dir.path().join("org.pdf");
    let meta_pdf = dir.path().join("meta.pdf");
    let diff_png = dir.path().join("diff.png");

    let reqs = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}),
        json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{
                "name":"wandel_convert",
                "arguments":{
                    "inputs":[img_a.to_string_lossy()],
                    "to":"png",
                    "outputDir": out_dir.to_string_lossy(),
                    "grayscale": true,
                    "blurSigma": 1.2,
                    "brightness": 8,
                    "cornerRadiusPercent": 15,
                    "namingTemplate": "{name}_styled"
                }
            }
        }),
        json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{
                "name":"wandel_pdf_ops",
                "arguments":{
                    "action":"merge_images",
                    "inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()],
                    "output": pdf_path.to_string_lossy()
                }
            }
        }),
        json!({
            "jsonrpc":"2.0","id":4,"method":"tools/call",
            "params":{
                "name":"wandel_pdf_ops",
                "arguments":{
                    "action":"organize",
                    "input": pdf_path.to_string_lossy(),
                    "output": org_pdf.to_string_lossy(),
                    "plan":[{"sourcePage":2,"rotate":90},{"sourcePage":1,"rotate":0}]
                }
            }
        }),
        json!({
            "jsonrpc":"2.0","id":5,"method":"tools/call",
            "params":{
                "name":"wandel_pdf_ops",
                "arguments":{
                    "action":"set_metadata",
                    "input": org_pdf.to_string_lossy(),
                    "output": meta_pdf.to_string_lossy(),
                    "title":"Wandel v35",
                    "author":"CLI"
                }
            }
        }),
        json!({
            "jsonrpc":"2.0","id":6,"method":"tools/call",
            "params":{
                "name":"wandel_image_tools",
                "arguments":{
                    "action":"diff",
                    "inputs":[img_a.to_string_lossy(), img_b.to_string_lossy()],
                    "output": diff_png.to_string_lossy(),
                    "threshold": 10
                }
            }
        }),
    ];

    let server = McpServer::new(None, None);
    let mut responses = Vec::with_capacity(reqs.len());
    for req in reqs {
        let out_buf = Arc::new(Mutex::new(Vec::new()));
        let line = serde_json::to_string(&req).unwrap();
        server
            .run_io(
                Cursor::new(line.into_bytes()),
                SharedBuf(Arc::clone(&out_buf)),
            )
            .unwrap();
        let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
        let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
        responses.push(resp);
    }
    assert_eq!(responses.len(), 6);

    // 1. Verify schema declarations
    let tools = responses[0]["result"]["tools"].as_array().unwrap();
    let convert_props = &tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap()["inputSchema"]["properties"];
    for key in [
        "blurSigma",
        "brightness",
        "grayscale",
        "cornerRadiusPercent",
        "pdfDpi",
        "audioBitrateKbps",
        "namingTemplate",
        "textWatermarkMarginPx",
        "textWatermarkX",
        "textWatermarkY",
        "frameStyle",
        "filterIntensity",
        "lutPath",
        "videoFilter",
        "temperature",
        "tint",
        "exposure",
        "shadows",
        "highlights",
        "clarity",
        "grainStrength",
        "hueShift",
        "splitTone",
        "stabilize",
        "reframeCrop",
        "videoFade",
        "autoCropBlack",
        "audioPitchSemitones",
        "videoVignette",
        "audioEq",
        "videoTextWatermark",
        "watermarkStartSecs",
        "watermarkEndSecs",
        "halationStrength",
        "chromaticAberrationPx",
        "videoCaption",
        "videoBrightness",
        "videoContrast",
        "videoSaturation",
        "dehaze",
        "borderPx",
        "borderHex",
        "audioCompress",
        "videoGrayscale",
        "videoBlur",
        "fineRotateDeg",
        "tiltShift",
        "loopCount",
        "videoGrain",
        "audioHighpass",
        "colorSplashHue",
        "colorSplashTolerance",
        "posterizeLevels",
        "videoDenoise",
        "cinemaBars",
        "audioStereoWiden",
        "ortonGlow",
        "sketchStrength",
        "videoGamma",
        "videoDeflicker",
        "audioLimiter",
        "customCrop",
        "videoCrop",
        "halftoneDotPx",
        "radialBlur",
        "videoTemperature",
        "videoPixelate",
        "audioReverb",
        "solarizeThreshold",
        "embossStrength",
        "audioGate",
        "videoNegate",
        "videoEdgeDetect",
        "replaceBgImage",
    ] {
        assert!(
            convert_props.get(key).is_some(),
            "Missing wandel_convert schema key: {}",
            key
        );
    }

    let pdf_props = &tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap()["inputSchema"]["properties"];
    let pdf_actions = pdf_props["action"]["enum"].as_array().unwrap();
    assert!(
        pdf_actions.iter().any(|v| v == "booklet"),
        "Missing 'booklet' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "normalize_size"),
        "Missing 'normalize_size' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "poster_tile"),
        "Missing 'poster_tile' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "header_footer"),
        "Missing 'header_footer' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "grayscale"),
        "Missing 'grayscale' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "bates_number"),
        "Missing 'bates_number' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "stamp_logo"),
        "Missing 'stamp_logo' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "add_margins"),
        "Missing 'add_margins' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "stamp_qr"),
        "Missing 'stamp_qr' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "strip_annotations"),
        "Missing 'strip_annotations' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "crop_box"),
        "Missing 'crop_box' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "split_odd_even"),
        "Missing 'split_odd_even' action in wandel_pdf_ops"
    );
    assert!(
        pdf_actions.iter().any(|v| v == "duplicate_pages"),
        "Missing 'duplicate_pages' action in wandel_pdf_ops"
    );
    for key in [
        "plan",
        "title",
        "author",
        "subject",
        "keywords",
        "threshold",
        "marginPt",
    ] {
        assert!(
            pdf_props.get(key).is_some(),
            "Missing wandel_pdf_ops schema key: {}",
            key
        );
    }

    // 2-6. Verify all tool calls succeeded without error
    for (idx, resp) in responses.iter().enumerate().skip(1) {
        assert_eq!(
            resp["result"]["isError"],
            false,
            "Tool call {} failed: {}",
            idx + 1,
            resp
        );
    }
    assert!(out_dir.join("a_styled.png").exists());
    assert!(org_pdf.exists());
    assert!(meta_pdf.exists());
    assert!(diff_png.exists());
}

#[test]
fn v35_mcp_inline_base64_conversion() {
    use base64::Engine as _;

    // Encode a small 24x24 PNG in memory (simulating a chat-attached image with zero disk path)
    let img = DynamicImage::ImageRgba8(ImageBuffer::from_pixel(24, 24, Rgba([79, 70, 229, 255])));
    let mut png_bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .unwrap();
    let data_url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&png_bytes)
    );

    let req = json!({
        "jsonrpc":"2.0",
        "id":1,
        "method":"tools/call",
        "params":{
            "name":"wandel_convert",
            "arguments":{
                "inputBase64": data_url,
                "inputName": "chat_screenshot.png",
                "to": "webp",
                "quality": 85
            }
        }
    });

    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();

    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    assert_eq!(resp["result"]["isError"], false, "Response: {}", resp);

    let payload_text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let payload: Value = serde_json::from_str(payload_text).unwrap();
    let first = &payload["completed"][0];
    assert_eq!(first["mimeType"], "image/webp");
    let out_b64 = first["base64"].as_str().unwrap();
    let out_url = first["dataUrl"].as_str().unwrap();
    assert!(out_url.starts_with("data:image/webp;base64,"));

    let decoded = base64::engine::general_purpose::STANDARD
        .decode(out_b64.as_bytes())
        .unwrap();
    let loaded = image::load_from_memory(&decoded).unwrap();
    assert_eq!((loaded.width(), loaded.height()), (24, 24));
}

#[test]
fn v56_mcp_subtitle_studio_schema() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let props = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in [
        "subtitlePath",
        "subtitlePosition",
        "subtitleStyle",
        "subtitleSizePercent",
        "subtitleOffsetSecs",
        "subtitleSoftMux",
    ] {
        assert!(props.contains_key(key), "Missing MCP schema key {}", key);
    }
}

#[test]
fn v57_mcp_schema_and_pdf_chunks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in ["oilPaintRadius", "thermalStrength", "mixAudioVolume"] {
        assert!(
            cprops.contains_key(key),
            "Missing wandel_convert key {}",
            key
        );
    }

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    let actions = pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap();
    assert!(
        actions.iter().any(|a| a.as_str() == Some("split_chunks")),
        "Missing split_chunks action"
    );
    assert!(
        pdf_ops["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .contains_key("pagesPerChunk"),
        "Missing pagesPerChunk schema property"
    );
}

#[test]
fn v58_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in [
        "ditherLevels",
        "cyanotypeStrength",
        "videoHueDeg",
        "videoMotionBlur",
        "audioChorus",
    ] {
        assert!(
            cprops.contains_key(key),
            "Missing wandel_convert key {}",
            key
        );
    }

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("four_up")));

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    assert!(media_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("convert_subtitles")));
}

#[test]
fn v59_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in [
        "anaglyphPx",
        "neonEdges",
        "videoRgbShift",
        "videoNoir",
        "audioMuffle",
    ] {
        assert!(
            cprops.contains_key(key),
            "Missing wandel_convert key {}",
            key
        );
    }

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("insert_blanks")));

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    assert!(media_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("script_to_subtitles")));
}

#[test]
fn v60_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in [
        "kaleidoscope",
        "stencilThreshold",
        "subtitleKaraoke",
        "subtitleAccentHex",
        "progressBarHex",
    ] {
        assert!(
            cprops.contains_key(key),
            "Missing wandel_convert key {}",
            key
        );
    }

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("add_cover")));
}

#[test]
fn v61_mcp_qr_studio_schema() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let img_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_image_tools")
        .unwrap();
    let actions = img_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap();
    for act in ["qr", "qr_scan", "qr_batch"] {
        assert!(
            actions.iter().any(|a| a.as_str() == Some(act)),
            "Missing wandel_image_tools action {}",
            act
        );
    }
    let props = img_tools["inputSchema"]["properties"].as_object().unwrap();
    for key in [
        "gradientHex",
        "eyeHex",
        "transparentBg",
        "qrStyle",
        "qrEyeStyle",
        "qrEcLevel",
        "logoPath",
        "frameLabel",
        "entries",
    ] {
        assert!(
            props.contains_key(key),
            "Missing wandel_image_tools QR property {}",
            key
        );
    }
}

#[test]
fn v62_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    assert!(cprops.contains_key("scanlines"));
    assert!(cprops.contains_key("channelSwap"));

    let img_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_image_tools")
        .unwrap();
    assert!(img_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("qr_sheet")));

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    assert!(media_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("compare_videos")));

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("to_long_image")));
}

#[test]
fn v63_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in ["autoWhiteBalance", "lightLeak", "qrOverlay"] {
        assert!(
            cprops.contains_key(key),
            "Missing wandel_convert key {}",
            key
        );
    }

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    assert!(media_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("pip_video")));

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("scan_qr")));
}

#[test]
fn v64_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in ["lensDistortion", "reflectionPercent", "audioWaveHex"] {
        assert!(
            cprops.contains_key(key),
            "Missing wandel_convert key {}",
            key
        );
    }

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    assert!(media_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("video_grid")));

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("diff")));
}

#[test]
fn v65_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    for key in ["padBlur", "lowerThird"] {
        assert!(
            cprops.contains_key(key),
            "Missing wandel_convert key {}",
            key
        );
    }
    assert!(cprops["frameStyle"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str() == Some("film_strip")));

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    assert!(media_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("xfade_videos")));

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("redact")));
}

#[test]
fn v66_mcp_audio_tags_schema() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let audio_tags = tools
        .iter()
        .find(|t| t["name"] == "wandel_audio_tags")
        .expect("Missing wandel_audio_tags MCP tool");
    let actions = audio_tags["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap();
    for act in [
        "read",
        "write",
        "from_filename",
        "rename_from_tags",
        "extract_cover",
        "strip",
    ] {
        assert!(
            actions.iter().any(|a| a.as_str() == Some(act)),
            "Missing wandel_audio_tags action {}",
            act
        );
    }
    let props = audio_tags["inputSchema"]["properties"].as_object().unwrap();
    for key in [
        "inputs",
        "title",
        "artist",
        "album",
        "coverPath",
        "autoNumber",
        "pattern",
        "textTransform",
    ] {
        assert!(
            props.contains_key(key),
            "Missing wandel_audio_tags property {}",
            key
        );
    }
}

#[test]
fn v68_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    assert!(cprops.contains_key("bloomStrength"));
    assert!(cprops.contains_key("perspectiveTilt"));

    let audio_tags = tools
        .iter()
        .find(|t| t["name"] == "wandel_audio_tags")
        .unwrap();
    let at_actions = audio_tags["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap();
    assert!(at_actions.iter().any(|a| a.as_str() == Some("export_csv")));
    assert!(at_actions.iter().any(|a| a.as_str() == Some("import_csv")));

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    assert!(media_tools["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("title_card")));

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    assert!(pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str() == Some("extract_links")));
}

#[test]
fn v69_mcp_image_meta_schema() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);

    let img_meta = tools
        .iter()
        .find(|t| t["name"] == "wandel_image_meta")
        .expect("Missing wandel_image_meta tool");
    let props = img_meta["inputSchema"]["properties"].as_object().unwrap();
    let actions = props["action"]["enum"].as_array().unwrap();
    for expected in [
        "read",
        "write",
        "strip_gps",
        "strip_all",
        "export_csv",
        "import_csv",
    ] {
        assert!(
            actions.iter().any(|a| a.as_str() == Some(expected)),
            "Missing wandel_image_meta action '{}'",
            expected
        );
    }
    for key in [
        "digitalSourceType",
        "aiGenerator",
        "aiModel",
        "aiPrompt",
        "aiSeed",
        "allowAiTraining",
        "stripExifGps",
        "keywords",
        "copyright",
    ] {
        assert!(
            props.contains_key(key),
            "Missing wandel_image_meta property '{}'",
            key
        );
    }
}

#[test]
fn v70_mcp_schema_and_video_meta_tool() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);

    let vid_meta = tools
        .iter()
        .find(|t| t["name"] == "wandel_video_meta")
        .expect("Missing wandel_video_meta tool");
    let vprops = vid_meta["inputSchema"]["properties"].as_object().unwrap();
    let vactions = vprops["action"]["enum"].as_array().unwrap();
    for expected in [
        "read",
        "write",
        "set_chapters",
        "strip_all",
        "export_csv",
        "import_csv",
    ] {
        assert!(
            vactions.iter().any(|a| a.as_str() == Some(expected)),
            "Missing wandel_video_meta action '{}'",
            expected
        );
    }
    assert!(vprops.contains_key("chaptersText"));
    assert!(vprops.contains_key("digitalSourceType"));

    let convert = tools
        .iter()
        .find(|t| t["name"] == "wandel_convert")
        .unwrap();
    let cprops = convert["inputSchema"]["properties"].as_object().unwrap();
    assert!(cprops.contains_key("mistStrength"));
    assert!(cprops.contains_key("detailEnhance"));

    let pdf_ops = tools
        .iter()
        .find(|t| t["name"] == "wandel_pdf_ops")
        .unwrap();
    let pdf_actions = pdf_ops["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap();
    assert!(pdf_actions
        .iter()
        .any(|a| a.as_str() == Some("extract_bookmarks")));
    assert!(pdf_actions
        .iter()
        .any(|a| a.as_str() == Some("set_bookmarks")));
}

#[test]
fn v71_mcp_schema_checks() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();

    let media_tools = tools
        .iter()
        .find(|t| t["name"] == "wandel_media_tools")
        .unwrap();
    let mprops = media_tools["inputSchema"]["properties"]
        .as_object()
        .unwrap();
    let mactions = mprops["action"]["enum"].as_array().unwrap();
    assert!(mactions
        .iter()
        .any(|a| a.as_str() == Some("preview_frame_fx")));
    assert!(mprops.contains_key("videoFilter"));
    assert!(mprops.contains_key("cinemaBars"));
}

#[test]
fn v72_mcp_video_editor_schema() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);

    let editor = tools
        .iter()
        .find(|t| t["name"] == "wandel_video_editor")
        .expect("Missing wandel_video_editor tool");
    let props = editor["inputSchema"]["properties"].as_object().unwrap();
    let actions = props["action"]["enum"].as_array().unwrap();
    for expected in ["list_transitions", "render_project", "extract_clip_audio"] {
        assert!(
            actions.iter().any(|a| a.as_str() == Some(expected)),
            "Missing wandel_video_editor action '{}'",
            expected
        );
    }
    assert!(props.contains_key("project"));
}

#[test]
fn v79_mcp_tts_schema() {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let server = McpServer::new(None, None);
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    server
        .run_io(
            Cursor::new(serde_json::to_string(&req).unwrap().into_bytes()),
            SharedBuf(Arc::clone(&out_buf)),
        )
        .unwrap();
    let raw_out = String::from_utf8(out_buf.lock().unwrap().clone()).unwrap();
    let resp: Value = serde_json::from_str(raw_out.trim()).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);

    let tts = tools
        .iter()
        .find(|t| t["name"] == "wandel_tts")
        .expect("Missing wandel_tts tool");
    let props = tts["inputSchema"]["properties"].as_object().unwrap();
    let actions = props["action"]["enum"].as_array().unwrap();
    for expected in [
        "list_voices",
        "list_models",
        "download_model",
        "delete_model",
        "synthesize",
        "pdf_to_audiobook",
        "transcribe",
    ] {
        assert!(
            actions.iter().any(|a| a.as_str() == Some(expected)),
            "Missing wandel_tts action '{}'",
            expected
        );
    }
    assert!(props.contains_key("modelId"));
    assert!(props.contains_key("generateSrt"));
    let engines = props["engine"]["enum"].as_array().unwrap();
    assert!(engines.iter().any(|e| e.as_str() == Some("kokoro")));
}
