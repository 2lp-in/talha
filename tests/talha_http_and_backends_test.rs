use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::Value;
use std::io::Cursor;
use std::process::Command;
use tempfile::TempDir;
use tower::ServiceExt;

fn make_synthetic_png(width: u32, height: u32) -> Vec<u8> {
    let mut img = RgbaImage::new(width, height);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = Rgba([(x * 7) as u8, (y * 13) as u8, 180, 255]);
    }
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .unwrap();
    out
}

fn make_synthetic_wav() -> Vec<u8> {
    let sample_rate: u32 = 8000;
    let num_samples: u32 = 1600; // 0.2s
    let data_bytes = num_samples * 2;
    let riff_size = 36 + data_bytes;
    let mut wav = Vec::with_capacity((44 + data_bytes) as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..num_samples {
        let sample: i16 = if (i / 20) % 2 == 0 { 1200 } else { -1200 };
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

fn make_synthetic_two_page_pdf() -> Vec<u8> {
    let objects = [
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>\nendobj\n",
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << >> /Contents 5 0 R >>\nendobj\n",
        "4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << >> /Contents 6 0 R >>\nendobj\n",
        "5 0 obj\n<< /Length 25 >>\nstream\n0.2 0.3 0.8 rg 10 10 80 80 re f\nendstream\nendobj\n",
        "6 0 obj\n<< /Length 25 >>\nstream\n0.8 0.2 0.3 rg 20 20 80 80 re f\nendstream\nendobj\n",
    ];
    let mut buf = Vec::from(b"%PDF-1.4\n".as_slice());
    let mut offsets = Vec::with_capacity(objects.len());
    for obj in &objects {
        offsets.push(buf.len());
        buf.extend_from_slice(obj.as_bytes());
    }
    let xref_offset = buf.len();
    buf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    buf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets {
        buf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            xref_offset
        )
        .as_bytes(),
    );
    buf
}

#[tokio::test]
async fn test_healthz_presets_auth_and_error_codes() {
    let temp = TempDir::new().unwrap();
    let mut cfg = talha_core::config::AppConfig::default_embedded();
    cfg.server.work_dir = temp.path().join("jobs");
    cfg.server.auth_token = Some("segredo-talha".to_string());
    cfg.server.max_input_bytes = 64;

    let app = talha::build_app(cfg).unwrap();

    // 1. /healthz
    let res_health = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_health.status(), StatusCode::OK);
    let health_json: Value =
        serde_json::from_slice(&to_bytes(res_health.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(health_json["status"], "ok");
    let backends = health_json["backends"].as_array().unwrap();
    assert!(backends.iter().any(|b| b == "image"));
    assert!(backends.iter().any(|b| b == "media"));
    assert!(backends.iter().any(|b| b == "pdf"));

    // 2. /v1/presets
    let res_presets = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/presets")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_presets.status(), StatusCode::OK);
    let presets_json: Value =
        serde_json::from_slice(&to_bytes(res_presets.into_body(), 16 * 1024).await.unwrap())
            .unwrap();
    let list = presets_json["presets"].as_array().unwrap();
    for expected in [
        "to-jpg",
        "to-webp",
        "to-mp3",
        "video-compact",
        "pdf-to-jpg",
        "pdf-compress",
    ] {
        assert!(
            list.iter().any(|p| p["id"] == expected),
            "preset {expected} deve estar listado"
        );
    }

    // 3. Sem token ou token errado -> 401
    let res_no_auth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=to-jpg&filename=foto.png")
                .body(Body::from("abc"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_no_auth.status(), StatusCode::UNAUTHORIZED);

    let res_bad_auth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=to-jpg&filename=foto.png")
                .header("Authorization", "Bearer errado")
                .body(Body::from("abc"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_bad_auth.status(), StatusCode::UNAUTHORIZED);

    // 4. Preset inexistente -> 404
    let res_404 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=inexistente&filename=foto.png")
                .header("Authorization", "Bearer segredo-talha")
                .body(Body::from("abc"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_404.status(), StatusCode::NOT_FOUND);

    // 5. Payload acima de max_input_bytes -> 413
    let big_body = vec![b'x'; 128];
    let res_413 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=to-jpg&filename=foto.png")
                .header("Authorization", "Bearer segredo-talha")
                .body(Body::from(big_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_413.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 6. Imagem corrompida -> 422
    let res_422 = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=to-jpg&filename=corrompida.png")
                .header("Authorization", "Bearer segredo-talha")
                .body(Body::from("nao-eh-uma-imagem"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_422.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn test_convert_image_resize_and_temp_cleanup() {
    let temp = TempDir::new().unwrap();
    let work_dir = temp.path().join("jobs");
    let mut cfg = talha_core::config::AppConfig::default_embedded();
    cfg.server.work_dir = work_dir.clone();
    cfg.presets.get_mut("to-jpg").unwrap().params.max_dimension = Some(16);

    let app = talha::build_app(cfg).unwrap();
    let png = make_synthetic_png(32, 16);

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=to-jpg&filename=foto.png")
                .body(Body::from(png))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()
            .get("x-output-mode")
            .and_then(|v| v.to_str().ok()),
        Some("single")
    );
    assert_eq!(
        res.headers()
            .get("x-output-filename")
            .and_then(|v| v.to_str().ok()),
        Some("foto.jpg")
    );

    let jpeg_bytes = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    assert!(jpeg_bytes.starts_with(&[0xFF, 0xD8]));
    let decoded = image::load_from_memory(&jpeg_bytes).unwrap();
    assert_eq!(decoded.width(), 16);
    assert_eq!(decoded.height(), 8);

    // Após consumir o stream, a pasta temporária do job deve ter sido limpa
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let remaining = std::fs::read_dir(&work_dir)
        .map(|it| it.count())
        .unwrap_or(0);
    assert_eq!(
        remaining, 0,
        "work_dir deve ficar vazio após conclusão do stream"
    );
}

#[tokio::test]
async fn test_convert_media_audio_and_pdf_backends() {
    let temp = TempDir::new().unwrap();
    let mut cfg = talha_core::config::AppConfig::default_embedded();
    cfg.server.work_dir = temp.path().join("jobs");
    let app = talha::build_app(cfg).unwrap();

    // 1. Áudio WAV -> MP3 (ffmpeg)
    let wav = make_synthetic_wav();
    let res_mp3 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=to-mp3&filename=voz.wav")
                .body(Body::from(wav))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_mp3.status(), StatusCode::OK);
    assert_eq!(
        res_mp3
            .headers()
            .get("x-output-mode")
            .and_then(|v| v.to_str().ok()),
        Some("single")
    );
    assert_eq!(
        res_mp3
            .headers()
            .get("x-output-filename")
            .and_then(|v| v.to_str().ok()),
        Some("voz.mp3")
    );
    let mp3_bytes = to_bytes(res_mp3.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    assert!(mp3_bytes.len() > 100);

    // 2. PDF 2 páginas -> tar com 2 JPGs (pdftoppm)
    let pdf = make_synthetic_two_page_pdf();
    let res_tar = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=pdf-to-jpg&filename=apostila.pdf")
                .body(Body::from(pdf.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_tar.status(), StatusCode::OK);
    assert_eq!(
        res_tar
            .headers()
            .get("x-output-mode")
            .and_then(|v| v.to_str().ok()),
        Some("tar")
    );
    let tar_bytes = to_bytes(res_tar.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let mut archive = tar::Archive::new(Cursor::new(tar_bytes));
    let mut entry_names = Vec::new();
    for entry in archive.entries().unwrap() {
        let mut e = entry.unwrap();
        let name = e.path().unwrap().to_string_lossy().to_string();
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut e, &mut data).unwrap();
        assert!(
            data.starts_with(&[0xFF, 0xD8]),
            "entrada {name} deve ser JPEG"
        );
        entry_names.push(name);
    }
    assert_eq!(entry_names.len(), 2);

    // 3. Compressão de PDF (gs)
    let res_pdf = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/convert?preset=pdf-compress&filename=apostila.pdf")
                .body(Body::from(pdf))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_pdf.status(), StatusCode::OK);
    assert_eq!(
        res_pdf
            .headers()
            .get("x-output-mode")
            .and_then(|v| v.to_str().ok()),
        Some("single")
    );
    let compressed_pdf = to_bytes(res_pdf.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    assert!(compressed_pdf.starts_with(b"%PDF-"));
}

#[test]
fn test_cli_convert_command() {
    let temp = TempDir::new().unwrap();
    let in_path = temp.path().join("entrada.png");
    let out_path = temp.path().join("saida.jpg");
    std::fs::write(&in_path, make_synthetic_png(24, 24)).unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_talha"))
        .args([
            "convert",
            "--preset",
            "to-jpg",
            in_path.to_str().unwrap(),
            "-o",
            out_path.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&out_path).unwrap();
    assert!(bytes.starts_with(&[0xFF, 0xD8]));
}
