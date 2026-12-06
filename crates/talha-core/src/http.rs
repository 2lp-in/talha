use crate::archive::pack_outputs_as_tar;
use crate::config::AppConfig;
use crate::domain::job::{OutputMode, output_stem, sanitize_filename};
use crate::domain::ports::BackendError;
use crate::registry::BackendRegistry;
use crate::scheduler::{JobWorkDir, ResourceScheduler};
use axum::Router;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::json;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

#[derive(Clone)]
pub struct HttpState {
    pub config: Arc<AppConfig>,
    pub registry: Arc<BackendRegistry>,
    pub scheduler: ResourceScheduler,
}

#[derive(Debug, Deserialize)]
pub struct ConvertQuery {
    pub preset: String,
    pub filename: String,
}

struct CleanupStream {
    inner: ReaderStream<tokio::fs::File>,
    _guard: JobWorkDir,
}

impl Stream for CleanupStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx)
    }
}

pub fn build_router(config: AppConfig, registry: Arc<BackendRegistry>) -> Router {
    let scheduler = ResourceScheduler::new(
        config.server.light_concurrency,
        config.server.heavy_concurrency,
    );
    let state = HttpState {
        config: Arc::new(config),
        registry,
        scheduler,
    };

    Router::new()
        .route("/healthz", get(healthz_handler))
        .route("/v1/presets", get(presets_handler))
        .route("/v1/convert", post(convert_handler))
        .with_state(state)
}

async fn healthz_handler(State(state): State<HttpState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "version": env!("CARGO_PKG_VERSION"),
            "backends": state.registry.registered_kinds(),
        })),
    )
}

async fn presets_handler(State(state): State<HttpState>) -> impl IntoResponse {
    let list: Vec<_> = state
        .config
        .presets
        .values()
        .map(|p| {
            json!({
                "id": p.id,
                "backend": p.backend,
                "resource_class": p.resource_class,
                "folder": p.folder,
            })
        })
        .collect();
    (StatusCode::OK, Json(json!({ "presets": list })))
}

async fn convert_handler(
    State(state): State<HttpState>,
    headers: HeaderMap,
    Query(query): Query<ConvertQuery>,
    body: Body,
) -> Response {
    if let Some(expected) = state
        .config
        .server
        .auth_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let provided = headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .map(str::trim);
        let Some(tok) = provided else {
            return (StatusCode::UNAUTHORIZED, "Authorization Bearer obrigatório").into_response();
        };
        if !constant_time_eq(tok.as_bytes(), expected.as_bytes()) {
            return (StatusCode::UNAUTHORIZED, "Token inválido").into_response();
        }
    }

    let Some(preset) = state.config.presets.get(query.preset.trim()) else {
        return (
            StatusCode::NOT_FOUND,
            format!("Preset '{}' não encontrado", query.preset),
        )
            .into_response();
    };

    let Some(clean_filename) = sanitize_filename(&query.filename) else {
        return (StatusCode::BAD_REQUEST, "Parâmetro filename inválido").into_response();
    };

    let job_dir = match JobWorkDir::create(&state.config.server.work_dir) {
        Ok(d) => d,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Erro ao criar diretório temporário: {e}"),
            )
                .into_response();
        }
    };

    let input_path = job_dir.path().join(&clean_filename);
    match stream_body_to_file(body, &input_path, state.config.server.max_input_bytes).await {
        Ok(0) => {
            return (StatusCode::BAD_REQUEST, "Corpo da requisição vazio").into_response();
        }
        Ok(_) => {}
        Err(BodyReadError::TooLarge) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                "Arquivo excede o tamanho máximo permitido",
            )
                .into_response();
        }
        Err(BodyReadError::Io(e)) => {
            return (
                StatusCode::BAD_REQUEST,
                format!("Falha ao receber stream de entrada: {e}"),
            )
                .into_response();
        }
    }

    let out_work_dir = job_dir.path().join("out");
    if let Err(e) = std::fs::create_dir_all(&out_work_dir) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Erro ao preparar saída temporária: {e}"),
        )
            .into_response();
    }

    let result = match state
        .registry
        .execute(preset, &input_path, &out_work_dir, &state.scheduler)
        .await
    {
        Ok(r) => r,
        Err(err) => return backend_error_response(err),
    };

    if result.files.is_empty() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Backend não produziu arquivos de saída",
        )
            .into_response();
    }

    let (send_path, mode, out_name, content_type) = match result.mode() {
        OutputMode::Single => {
            let f = &result.files[0];
            (
                f.path.clone(),
                OutputMode::Single,
                f.file_name.clone(),
                f.mime_type.clone(),
            )
        }
        OutputMode::Tar => {
            let tar_name = format!("{}.tar", output_stem(&clean_filename));
            let tar_path = job_dir.path().join(&tar_name);
            if let Err(e) = pack_outputs_as_tar(&result.files, &tar_path) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Falha ao empacotar saída tar: {e}"),
                )
                    .into_response();
            }
            (
                tar_path,
                OutputMode::Tar,
                tar_name,
                "application/x-tar".to_string(),
            )
        }
    };

    let file = match tokio::fs::File::open(&send_path).await {
        Ok(f) => f,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Falha ao abrir arquivo convertido: {e}"),
            )
                .into_response();
        }
    };

    let stream = CleanupStream {
        inner: ReaderStream::new(file),
        _guard: job_dir,
    };

    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&content_type) {
        resp_headers.insert(CONTENT_TYPE, v);
    }
    resp_headers.insert("x-output-mode", HeaderValue::from_static(mode.as_str()));
    if let Ok(v) = HeaderValue::from_str(&out_name) {
        resp_headers.insert("x-output-filename", v);
    }

    (StatusCode::OK, resp_headers, Body::from_stream(stream)).into_response()
}

enum BodyReadError {
    TooLarge,
    Io(String),
}

async fn stream_body_to_file(
    body: Body,
    dest: &std::path::Path,
    max_bytes: usize,
) -> Result<usize, BodyReadError> {
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| BodyReadError::Io(e.to_string()))?;
    let mut stream = body.into_data_stream();
    let mut total = 0usize;
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| BodyReadError::Io(e.to_string()))?;
        total = total.saturating_add(chunk.len());
        if total > max_bytes {
            return Err(BodyReadError::TooLarge);
        }
        file.write_all(&chunk)
            .await
            .map_err(|e| BodyReadError::Io(e.to_string()))?;
    }
    file.flush()
        .await
        .map_err(|e| BodyReadError::Io(e.to_string()))?;
    Ok(total)
}

fn backend_error_response(err: BackendError) -> Response {
    let status = match &err {
        BackendError::InvalidPreset(_) => StatusCode::BAD_REQUEST,
        BackendError::UnsupportedFormat(_) => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        BackendError::InvalidInput(_) => StatusCode::UNPROCESSABLE_ENTITY,
        BackendError::ToolUnavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
        BackendError::ExecutionFailed(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, err.to_string()).into_response()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
