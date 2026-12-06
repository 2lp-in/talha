use crate::domain::preset::Preset;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const EMBEDDED_PRESETS_TOML: &str = include_str!("../../../presets.toml");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_bind_addr")]
    pub bind_addr: String,
    #[serde(default = "default_work_dir")]
    pub work_dir: PathBuf,
    #[serde(default = "default_light_concurrency")]
    pub light_concurrency: usize,
    #[serde(default = "default_heavy_concurrency")]
    pub heavy_concurrency: usize,
    #[serde(default = "default_max_input_bytes")]
    pub max_input_bytes: usize,
    #[serde(default)]
    pub auth_token: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: default_bind_addr(),
            work_dir: default_work_dir(),
            light_concurrency: default_light_concurrency(),
            heavy_concurrency: default_heavy_concurrency(),
            max_input_bytes: default_max_input_bytes(),
            auth_token: None,
        }
    }
}

fn default_bind_addr() -> String {
    "0.0.0.0:7910".to_string()
}

fn default_work_dir() -> PathBuf {
    PathBuf::from("/tmp/talha-jobs")
}

fn default_light_concurrency() -> usize {
    4
}

fn default_heavy_concurrency() -> usize {
    1
}

fn default_max_input_bytes() -> usize {
    2 * 1024 * 1024 * 1024
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub presets: BTreeMap<String, Preset>,
}

impl AppConfig {
    pub fn from_toml_str(raw: &str) -> Result<Self, String> {
        let mut cfg: Self = toml::from_str(raw).map_err(|e| format!("TOML inválido: {e}"))?;
        for (id, preset) in &mut cfg.presets {
            preset.id = id.clone();
            preset.validate()?;
        }
        Ok(cfg)
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("falha ao ler {}: {e}", path.display()))?;
        Self::from_toml_str(&raw)
    }

    pub fn default_embedded() -> Self {
        Self::from_toml_str(EMBEDDED_PRESETS_TOML)
            .expect("presets.toml embutido deve ser sempre válido")
    }

    pub fn load_with_overrides(config_path: Option<&Path>) -> Result<Self, String> {
        let env_cfg = std::env::var("TALHA_CONFIG")
            .ok()
            .map(PathBuf::from)
            .filter(|p| p.is_file());
        let mut cfg = if let Some(path) = config_path {
            Self::from_file(path)?
        } else if let Some(path) = env_cfg {
            Self::from_file(&path)?
        } else {
            Self::default_embedded()
        };

        if let Ok(addr) = std::env::var("TALHA_BIND_ADDR") {
            let trimmed = addr.trim();
            if !trimmed.is_empty() {
                cfg.server.bind_addr = trimmed.to_string();
            }
        }
        if let Ok(work) = std::env::var("TALHA_WORK_DIR") {
            let trimmed = work.trim();
            if !trimmed.is_empty() {
                cfg.server.work_dir = PathBuf::from(trimmed);
            }
        }
        if let Ok(token) = std::env::var("TALHA_INTERNAL_TOKEN") {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                cfg.server.auth_token = Some(trimmed.to_string());
            }
        }
        Ok(cfg)
    }
}
