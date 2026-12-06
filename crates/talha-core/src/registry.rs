use crate::domain::job::ConversionOutput;
use crate::domain::ports::{BackendError, ConversionBackend};
use crate::domain::preset::{BackendKind, Preset};
use crate::scheduler::ResourceScheduler;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Default)]
pub struct BackendRegistry {
    backends: BTreeMap<BackendKind, Arc<dyn ConversionBackend>>,
}

impl BackendRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, backend: Arc<dyn ConversionBackend>) {
        self.backends.insert(backend.kind(), backend);
    }

    #[must_use]
    pub fn registered_kinds(&self) -> Vec<&'static str> {
        self.backends.keys().map(BackendKind::as_str).collect()
    }

    pub async fn execute(
        &self,
        preset: &Preset,
        input_path: &Path,
        work_dir: &Path,
        scheduler: &ResourceScheduler,
    ) -> Result<ConversionOutput, BackendError> {
        let backend = self.backends.get(&preset.backend).ok_or_else(|| {
            BackendError::ToolUnavailable(format!(
                "backend '{}' não habilitado nesta compilação",
                preset.backend.as_str()
            ))
        })?;
        let _permit = scheduler.acquire(preset.resource_class).await;
        backend.convert(preset, input_path, work_dir).await
    }
}
