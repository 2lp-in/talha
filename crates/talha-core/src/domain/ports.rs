use crate::domain::job::ConversionOutput;
use crate::domain::preset::{BackendKind, Preset};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use thiserror::Error;

pub type BackendFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Erros de execução retornados pelos backends de conversão.
#[derive(Debug, Error)]
pub enum BackendError {
    #[error("formato não suportado: {0}")]
    UnsupportedFormat(String),
    #[error("entrada inválida ou corrompida: {0}")]
    InvalidInput(String),
    #[error("preset inválido: {0}")]
    InvalidPreset(String),
    #[error("ferramenta externa indisponível: {0}")]
    ToolUnavailable(String),
    #[error("falha interna na conversão: {0}")]
    ExecutionFailed(String),
}

/// Contrato implementado por cada família de conversão (`image`, `media`, `pdf`).
pub trait ConversionBackend: Send + Sync {
    fn kind(&self) -> BackendKind;

    fn convert<'a>(
        &'a self,
        preset: &'a Preset,
        input_path: &'a Path,
        work_dir: &'a Path,
    ) -> BackendFuture<'a, Result<ConversionOutput, BackendError>>;
}
