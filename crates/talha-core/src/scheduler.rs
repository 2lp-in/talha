use crate::domain::preset::ResourceClass;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

/// Semáforos independentes por classe de peso (`light` vs `heavy`).
#[derive(Clone)]
pub struct ResourceScheduler {
    light: Arc<Semaphore>,
    heavy: Arc<Semaphore>,
}

impl ResourceScheduler {
    #[must_use]
    pub fn new(light_concurrency: usize, heavy_concurrency: usize) -> Self {
        Self {
            light: Arc::new(Semaphore::new(light_concurrency.max(1))),
            heavy: Arc::new(Semaphore::new(heavy_concurrency.max(1))),
        }
    }

    pub async fn acquire(&self, class: ResourceClass) -> OwnedSemaphorePermit {
        let sem = match class {
            ResourceClass::Light => self.light.clone(),
            ResourceClass::Heavy => self.heavy.clone(),
        };
        sem.acquire_owned()
            .await
            .expect("semáforo de concorrência não deve ser fechado")
    }
}

/// Diretório temporário isolado por job com limpeza garantida em `Drop`.
pub struct JobWorkDir {
    path: PathBuf,
}

impl JobWorkDir {
    pub fn create(base_dir: &Path) -> std::io::Result<Self> {
        let path = base_dir.join(Uuid::new_v4().to_string());
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for JobWorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
