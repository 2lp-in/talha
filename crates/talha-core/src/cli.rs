use crate::archive::pack_outputs_as_tar;
use crate::config::AppConfig;
use crate::domain::job::{OutputMode, output_stem};
use crate::registry::BackendRegistry;
use crate::scheduler::{JobWorkDir, ResourceScheduler};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Parser)]
#[command(
    name = "talha",
    version,
    about = "Conversor modular de arquivos headless"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Inicia o servidor HTTP interno
    Serve {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Converte um arquivo localmente usando um preset
    Convert {
        #[arg(long)]
        preset: String,
        input: PathBuf,
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Lista os presets carregados
    Presets {
        #[arg(long)]
        config: Option<PathBuf>,
    },
}

pub async fn run_cli(cli: Cli, registry: Arc<BackendRegistry>) -> Result<(), String> {
    match cli.command {
        Commands::Serve { config } => {
            let cfg = AppConfig::load_with_overrides(config.as_deref())?;
            let bind_addr = cfg.server.bind_addr.clone();
            let app = crate::http::build_router(cfg, registry);
            let listener = tokio::net::TcpListener::bind(&bind_addr)
                .await
                .map_err(|e| format!("falha ao abrir {bind_addr}: {e}"))?;
            tracing::info!("Talha rodando em http://{}", bind_addr);
            axum::serve(listener, app)
                .await
                .map_err(|e| format!("erro no servidor HTTP: {e}"))?;
            Ok(())
        }
        Commands::Presets { config } => {
            let cfg = AppConfig::load_with_overrides(config.as_deref())?;
            for p in cfg.presets.values() {
                println!(
                    "{}\tbackend={}\tclass={:?}",
                    p.id,
                    p.backend.as_str(),
                    p.resource_class
                );
            }
            Ok(())
        }
        Commands::Convert {
            preset,
            input,
            output,
            config,
        } => {
            let cfg = AppConfig::load_with_overrides(config.as_deref())?;
            let preset_cfg = cfg
                .presets
                .get(&preset)
                .ok_or_else(|| format!("preset '{preset}' não encontrado"))?;
            if !input.is_file() {
                return Err(format!("arquivo não encontrado: {}", input.display()));
            }
            let job_dir = JobWorkDir::create(&cfg.server.work_dir)
                .map_err(|e| format!("falha ao criar work_dir: {e}"))?;
            let out_work = job_dir.path().join("out");
            std::fs::create_dir_all(&out_work)
                .map_err(|e| format!("falha ao criar pasta out: {e}"))?;
            let scheduler =
                ResourceScheduler::new(cfg.server.light_concurrency, cfg.server.heavy_concurrency);
            let result = registry
                .execute(preset_cfg, &input, &out_work, &scheduler)
                .await
                .map_err(|e| e.to_string())?;

            match result.mode() {
                OutputMode::Single => {
                    let f = &result.files[0];
                    let dest = output.unwrap_or_else(|| PathBuf::from(&f.file_name));
                    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    std::fs::copy(&f.path, &dest).map_err(|e| e.to_string())?;
                    println!("{}", dest.display());
                }
                OutputMode::Tar => {
                    let stem = input
                        .file_name()
                        .map(|n| output_stem(&n.to_string_lossy()))
                        .unwrap_or_else(|| "saida".to_string());
                    let dest = output.unwrap_or_else(|| PathBuf::from(format!("{stem}.tar")));
                    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    pack_outputs_as_tar(&result.files, &dest).map_err(|e| e.to_string())?;
                    println!("{}", dest.display());
                }
            }
            Ok(())
        }
    }
}
