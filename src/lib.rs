use axum::Router;
use std::sync::Arc;
use talha_core::config::AppConfig;
use talha_core::registry::BackendRegistry;

#[must_use]
pub fn build_default_registry() -> Arc<BackendRegistry> {
    let mut registry = BackendRegistry::new();

    #[cfg(feature = "backend-image")]
    registry.register(Arc::new(talha_backend_image::ImageBackend));

    #[cfg(feature = "backend-media")]
    registry.register(Arc::new(talha_backend_media::MediaBackend));

    #[cfg(feature = "backend-pdf")]
    registry.register(Arc::new(talha_backend_pdf::PdfBackend));

    Arc::new(registry)
}

pub fn build_app(config: AppConfig) -> Result<Router, String> {
    let registry = build_default_registry();
    Ok(talha_core::http::build_router(config, registry))
}
