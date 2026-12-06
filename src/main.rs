use clap::Parser;
use talha::build_default_registry;
use talha_core::cli::{Cli, run_cli};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let registry = build_default_registry();
    if let Err(err) = run_cli(cli, registry).await {
        eprintln!("Erro: {err}");
        std::process::exit(1);
    }
}
