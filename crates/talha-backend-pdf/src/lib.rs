use std::path::Path;
use std::time::Duration;
use talha_core::domain::job::{ConversionOutput, OutputFile, output_stem};
use talha_core::domain::ports::{BackendError, BackendFuture, ConversionBackend};
use talha_core::domain::preset::{BackendKind, Preset};
use tokio::process::Command;

#[derive(Debug, Default, Clone, Copy)]
pub struct PdfBackend;

impl ConversionBackend for PdfBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Pdf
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
            match preset.params.mode.as_deref().unwrap_or("") {
                "rasterize" => rasterize_pdf(&preset, &input, &out_dir).await,
                "compress" => compress_pdf(&preset, &input, &out_dir).await,
                other => Err(BackendError::InvalidPreset(format!(
                    "modo PDF '{other}' desconhecido"
                ))),
            }
        })
    }
}

async fn rasterize_pdf(
    preset: &Preset,
    input_path: &Path,
    work_dir: &Path,
) -> Result<ConversionOutput, BackendError> {
    let fmt = preset
        .params
        .output_format
        .as_deref()
        .unwrap_or("jpg")
        .to_ascii_lowercase();
    let dpi = preset.params.dpi.unwrap_or(150).clamp(36, 600);
    let quality = preset.params.quality.unwrap_or(88).clamp(1, 100);
    let prefix = work_dir.join("pagina");

    let mut cmd = Command::new("pdftoppm");
    cmd.args(["-r", &dpi.to_string()]);
    match fmt.as_str() {
        "jpg" | "jpeg" => {
            cmd.args(["-jpeg", "-jpegopt", &format!("quality={quality}")]);
        }
        "png" => {
            cmd.arg("-png");
        }
        other => {
            return Err(BackendError::InvalidPreset(format!(
                "formato de saída '{other}' não suportado no pdf-rasterize"
            )));
        }
    }
    cmd.arg(input_path).arg(&prefix);

    let output = run_with_timeout(cmd, "pdftoppm").await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BackendError::InvalidInput(if stderr.is_empty() {
            "pdftoppm falhou ao rasterizar PDF".to_string()
        } else {
            stderr
        }));
    }

    let mut entries: Vec<_> = std::fs::read_dir(work_dir)
        .map_err(|e| BackendError::ExecutionFailed(e.to_string()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    entries.sort();

    if entries.is_empty() {
        return Err(BackendError::InvalidInput(
            "PDF não gerou páginas ao rasterizar".to_string(),
        ));
    }

    let files = entries
        .into_iter()
        .map(|path| {
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "pagina.jpg".to_string());
            let mime_type = mime_guess::from_path(&path)
                .first_or_octet_stream()
                .to_string();
            OutputFile {
                file_name,
                path,
                mime_type,
            }
        })
        .collect();

    Ok(ConversionOutput { files })
}

async fn compress_pdf(
    preset: &Preset,
    input_path: &Path,
    work_dir: &Path,
) -> Result<ConversionOutput, BackendError> {
    let setting = preset.params.pdf_setting.as_deref().unwrap_or("ebook");
    let orig_name = input_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "documento.pdf".to_string());
    let out_name = format!("{}.pdf", output_stem(&orig_name));
    let out_path = work_dir.join(&out_name);

    let mut cmd = Command::new("gs");
    cmd.args([
        "-sDEVICE=pdfwrite",
        "-dCompatibilityLevel=1.4",
        &format!("-dPDFSETTINGS=/{setting}"),
        "-dNOPAUSE",
        "-dQUIET",
        "-dBATCH",
        &format!("-sOutputFile={}", out_path.display()),
    ])
    .arg(input_path);

    let output = run_with_timeout(cmd, "gs").await?;
    if !output.status.success() || !out_path.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BackendError::InvalidInput(if stderr.is_empty() {
            "Ghostscript falhou ao comprimir PDF".to_string()
        } else {
            stderr
        }));
    }

    Ok(ConversionOutput {
        files: vec![OutputFile {
            file_name: out_name,
            path: out_path,
            mime_type: "application/pdf".to_string(),
        }],
    })
}

async fn run_with_timeout(
    mut cmd: Command,
    tool_name: &str,
) -> Result<std::process::Output, BackendError> {
    match tokio::time::timeout(Duration::from_secs(180), cmd.output()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Err(
            BackendError::ToolUnavailable(format!("{tool_name} não encontrado no sistema")),
        ),
        Ok(Err(e)) => Err(BackendError::ExecutionFailed(format!(
            "falha ao executar {tool_name}: {e}"
        ))),
        Err(_) => Err(BackendError::ExecutionFailed(format!(
            "tempo limite excedido ao executar {tool_name}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use talha_core::domain::preset::{PresetParams, ResourceClass};
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_pdf_backend_rejects_corrupted_pdf() {
        let temp = TempDir::new().unwrap();
        let bad_pdf = temp.path().join("corrupted.pdf");
        let work_dir = temp.path().join("out");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(&bad_pdf, b"not-a-pdf").unwrap();

        let preset = Preset {
            id: "pdf-to-jpg".to_string(),
            backend: BackendKind::Pdf,
            resource_class: ResourceClass::Heavy,
            folder: None,
            params: PresetParams {
                mode: Some("rasterize".to_string()),
                dpi: Some(72),
                output_format: Some("jpg".to_string()),
                ..Default::default()
            },
        };

        let err = PdfBackend
            .convert(&preset, &bad_pdf, &work_dir)
            .await
            .unwrap_err();
        assert!(matches!(err, BackendError::InvalidInput(_)));
    }
}
