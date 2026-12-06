use std::path::Path;
use std::time::Duration;
use talha_core::domain::job::{ConversionOutput, OutputFile, output_stem};
use talha_core::domain::ports::{BackendError, BackendFuture, ConversionBackend};
use talha_core::domain::preset::{BackendKind, Preset};
use tokio::process::Command;

#[derive(Debug, Default, Clone, Copy)]
pub struct MediaBackend;

impl ConversionBackend for MediaBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Media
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
        Box::pin(async move { convert_async(&preset, &input, &out_dir).await })
    }
}

async fn convert_async(
    preset: &Preset,
    input_path: &Path,
    work_dir: &Path,
) -> Result<ConversionOutput, BackendError> {
    let ext = preset
        .params
        .output_ext
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BackendError::InvalidPreset("output_ext ausente".to_string()))?;

    let orig_name = input_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "media".to_string());
    let out_name = format!("{}.{}", output_stem(&orig_name), ext);
    let out_path = work_dir.join(&out_name);

    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(input_path);
    if let Some(args) = &preset.params.ffmpeg_args {
        cmd.args(args);
    }
    cmd.arg(&out_path);

    let output = match tokio::time::timeout(Duration::from_secs(300), cmd.output()).await {
        Ok(Ok(out)) => out,
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(BackendError::ToolUnavailable(
                "ffmpeg não encontrado no sistema".to_string(),
            ));
        }
        Ok(Err(e)) => {
            return Err(BackendError::ExecutionFailed(format!(
                "falha ao executar ffmpeg: {e}"
            )));
        }
        Err(_) => {
            return Err(BackendError::ExecutionFailed(
                "tempo limite excedido ao executar ffmpeg".to_string(),
            ));
        }
    };

    if !output.status.success() || !out_path.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BackendError::InvalidInput(if stderr.is_empty() {
            "ffmpeg falhou ao converter mídia".to_string()
        } else {
            stderr
        }));
    }

    let mime = mime_guess::from_path(&out_path)
        .first_or_octet_stream()
        .to_string();

    Ok(ConversionOutput {
        files: vec![OutputFile {
            file_name: out_name,
            path: out_path,
            mime_type: mime,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use talha_core::domain::preset::{PresetParams, ResourceClass};
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_media_backend_invalid_input_returns_422_variant() {
        let temp = TempDir::new().unwrap();
        let bad_file = temp.path().join("broken.wav");
        let work_dir = temp.path().join("out");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(&bad_file, b"not-a-valid-audio-file").unwrap();

        let preset = Preset {
            id: "to-mp3".to_string(),
            backend: BackendKind::Media,
            resource_class: ResourceClass::Heavy,
            folder: None,
            params: PresetParams {
                ffmpeg_args: Some(vec!["-vn".into(), "-c:a".into(), "libmp3lame".into()]),
                output_ext: Some("mp3".to_string()),
                ..Default::default()
            },
        };

        let err = MediaBackend
            .convert(&preset, &bad_file, &work_dir)
            .await
            .unwrap_err();
        assert!(matches!(err, BackendError::InvalidInput(_)));
    }
}
