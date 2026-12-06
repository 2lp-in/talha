use serde::{Deserialize, Serialize};

/// Família de backend responsável pela conversão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    Image,
    Media,
    Pdf,
}

impl BackendKind {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            BackendKind::Image => "image",
            BackendKind::Media => "media",
            BackendKind::Pdf => "pdf",
        }
    }
}

/// Classe de consumo de recursos para controle de concorrência.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceClass {
    #[default]
    Light,
    Heavy,
}

/// Parâmetros específicos do preset conforme a família de backend.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PresetParams {
    pub output_format: Option<String>,
    pub quality: Option<u8>,
    pub max_dimension: Option<u32>,
    pub strip_metadata: Option<bool>,
    pub ffmpeg_args: Option<Vec<String>>,
    pub output_ext: Option<String>,
    pub mode: Option<String>,
    pub dpi: Option<u32>,
    pub pdf_setting: Option<String>,
}

/// Definição declarativa de um preset de conversão.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    #[serde(default)]
    pub id: String,
    pub backend: BackendKind,
    #[serde(default)]
    pub resource_class: ResourceClass,
    pub folder: Option<String>,
    #[serde(flatten)]
    pub params: PresetParams,
}

impl Preset {
    /// Valida invariantes puras do preset sem acesso a I/O.
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("id do preset não pode ser vazio".to_string());
        }
        match self.backend {
            BackendKind::Image => {
                let fmt = self
                    .params
                    .output_format
                    .as_deref()
                    .unwrap_or("jpg")
                    .to_ascii_lowercase();
                if !matches!(fmt.as_str(), "jpg" | "jpeg" | "png" | "webp") {
                    return Err(format!("formato de imagem não suportado: {fmt}"));
                }
            }
            BackendKind::Media => {
                if self
                    .params
                    .output_ext
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err(format!("preset de mídia '{}' exige output_ext", self.id));
                }
            }
            BackendKind::Pdf => {
                let mode = self.params.mode.as_deref().unwrap_or("");
                if !matches!(mode, "rasterize" | "compress") {
                    return Err(format!(
                        "preset PDF '{}' deve usar mode = 'rasterize' ou 'compress'",
                        self.id
                    ));
                }
            }
        }
        Ok(())
    }
}
