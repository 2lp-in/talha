use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::process::Command;
use talha_core::domain::job::{ConversionOutput, OutputFile, output_stem};
use talha_core::domain::ports::{BackendError, BackendFuture, ConversionBackend};
use talha_core::domain::preset::{BackendKind, Preset};

#[derive(Debug, Default, Clone, Copy)]
pub struct ImageBackend;

impl ConversionBackend for ImageBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Image
    }

    fn convert<'a>(
        &'a self,
        preset: &'a Preset,
        input_path: &'a Path,
        work_dir: &'a Path,
    ) -> BackendFuture<'a, Result<ConversionOutput, BackendError>> {
        let preset = preset.clone();
        let input = input_path.to_path_buf();
        let out_dir = work_dir.to_path_buf();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || convert_sync(&preset, &input, &out_dir))
                .await
                .map_err(|e| BackendError::ExecutionFailed(format!("join error: {e}")))?
        })
    }
}

fn convert_sync(
    preset: &Preset,
    input_path: &Path,
    work_dir: &Path,
) -> Result<ConversionOutput, BackendError> {
    let fmt_str = preset
        .params
        .output_format
        .as_deref()
        .unwrap_or("jpg")
        .to_ascii_lowercase();
    let (ext, mime, target_fmt) = match fmt_str.as_str() {
        "jpg" | "jpeg" => ("jpg", "image/jpeg", ImageFormat::Jpeg),
        "png" => ("png", "image/png", ImageFormat::Png),
        "webp" => ("webp", "image/webp", ImageFormat::WebP),
        other => {
            return Err(BackendError::InvalidPreset(format!(
                "formato de saída '{other}' não suportado"
            )));
        }
    };

    let mut img = decode_image_with_heif_fallback(input_path, work_dir)?;

    if let Some(max_dim) = preset.params.max_dimension.filter(|&d| d > 0) {
        let w = img.width();
        let h = img.height();
        if w > max_dim || h > max_dim {
            img = img.resize(max_dim, max_dim, FilterType::Lanczos3);
        }
    }

    let orig_name = input_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "imagem".to_string());
    let out_name = format!("{}.{}", output_stem(&orig_name), ext);
    let out_path = work_dir.join(&out_name);

    match target_fmt {
        ImageFormat::Jpeg => {
            let quality = preset.params.quality.unwrap_or(88).clamp(1, 100);
            let rgb = img.to_rgb8();
            let file = File::create(&out_path)
                .map_err(|e| BackendError::ExecutionFailed(format!("erro ao criar saída: {e}")))?;
            let writer = BufWriter::new(file);
            let mut encoder = JpegEncoder::new_with_quality(writer, quality);
            encoder
                .encode_image(&rgb)
                .map_err(|e| BackendError::ExecutionFailed(format!("erro ao gravar JPEG: {e}")))?;
        }
        ImageFormat::Png | ImageFormat::WebP => {
            img.save_with_format(&out_path, target_fmt).map_err(|e| {
                BackendError::ExecutionFailed(format!("erro ao gravar imagem: {e}"))
            })?;
        }
        _ => unreachable!(),
    }

    Ok(ConversionOutput {
        files: vec![OutputFile {
            file_name: out_name,
            path: out_path,
            mime_type: mime.to_string(),
        }],
    })
}

fn decode_image_with_heif_fallback(
    input_path: &Path,
    work_dir: &Path,
) -> Result<DynamicImage, BackendError> {
    let reader_res = ImageReader::open(input_path)
        .map_err(|e| BackendError::InvalidInput(format!("erro ao abrir imagem: {e}")))?
        .with_guessed_format()
        .map_err(|e| BackendError::InvalidInput(format!("formato inválido: {e}")))?;

    if let Ok(img) = reader_res.decode() {
        return Ok(img);
    }

    let is_heif_or_avif = input_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "heic" | "heif" | "avif"));

    if is_heif_or_avif {
        let tmp_png = work_dir.join(".fallback_decoded.png");
        if let Ok(status) = Command::new("ffmpeg")
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(input_path)
            .arg(&tmp_png)
            .status()
            && status.success()
            && tmp_png.is_file()
            && let Ok(img) = image::open(&tmp_png)
        {
            let _ = std::fs::remove_file(&tmp_png);
            return Ok(img);
        }
    }

    Err(BackendError::InvalidInput(
        "não foi possível decodificar a imagem de entrada".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use talha_core::domain::preset::{PresetParams, ResourceClass};
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_image_backend_png_to_jpg_and_webp() {
        let temp = TempDir::new().unwrap();
        let in_path = temp.path().join("sample.png");
        let work_dir = temp.path().join("out");
        std::fs::create_dir_all(&work_dir).unwrap();

        let img = RgbaImage::from_pixel(40, 20, Rgba([10, 120, 220, 255]));
        img.save_with_format(&in_path, ImageFormat::Png).unwrap();

        let preset = Preset {
            id: "to-jpg".to_string(),
            backend: BackendKind::Image,
            resource_class: ResourceClass::Light,
            folder: None,
            params: PresetParams {
                output_format: Some("jpg".to_string()),
                quality: Some(85),
                max_dimension: Some(20),
                ..Default::default()
            },
        };

        let out = ImageBackend
            .convert(&preset, &in_path, &work_dir)
            .await
            .unwrap();
        assert_eq!(out.files.len(), 1);
        assert_eq!(out.files[0].file_name, "sample.jpg");
        let decoded = image::open(&out.files[0].path).unwrap();
        assert_eq!(decoded.width(), 20);
        assert_eq!(decoded.height(), 10);

        let webp_preset = Preset {
            id: "to-webp".to_string(),
            backend: BackendKind::Image,
            resource_class: ResourceClass::Light,
            folder: None,
            params: PresetParams {
                output_format: Some("webp".to_string()),
                ..Default::default()
            },
        };
        let out_webp = ImageBackend
            .convert(&webp_preset, &in_path, &work_dir)
            .await
            .unwrap();
        assert_eq!(out_webp.files[0].file_name, "sample.webp");
        assert!(out_webp.files[0].path.is_file());
    }
}
