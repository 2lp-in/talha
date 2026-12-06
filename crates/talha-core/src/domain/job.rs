use std::path::PathBuf;

/// Modo de resposta devolvido ao chamador HTTP (`X-Output-Mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Single,
    Tar,
}

impl OutputMode {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            OutputMode::Single => "single",
            OutputMode::Tar => "tar",
        }
    }
}

/// Arquivo produzido por um backend dentro do diretório isolado do job.
#[derive(Debug, Clone)]
pub struct OutputFile {
    pub file_name: String,
    pub path: PathBuf,
    pub mime_type: String,
}

/// Resultado de uma execução de conversão (`1 -> 1` ou `1 -> N`).
#[derive(Debug, Clone)]
pub struct ConversionOutput {
    pub files: Vec<OutputFile>,
}

impl ConversionOutput {
    #[must_use]
    pub fn mode(&self) -> OutputMode {
        if self.files.len() > 1 {
            OutputMode::Tar
        } else {
            OutputMode::Single
        }
    }
}

/// Sanitiza um nome de arquivo recebido em query/header impedindo path traversal.
#[must_use]
pub fn sanitize_filename(raw: &str) -> Option<String> {
    let base = raw
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .map(str::trim)
        .unwrap_or("");
    if base.is_empty() || base == "." || base == ".." || base.contains('\0') {
        return None;
    }
    Some(base.to_string())
}

/// Extrai o radical do nome de arquivo para compor nomes de saída.
#[must_use]
pub fn output_stem(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => filename.to_string(),
    }
}
