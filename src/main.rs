//! fastbin server entry point: configuration, logging, storage, listener.

use std::sync::Arc;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use fastbin::{AppState, Config, build_app};

#[tokio::main]
async fn main() {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("fastbin configuration error: {error}");
            std::process::exit(1);
        }
    };

    let _log_guard = init_logging(&config);

    tracing::info!(
        version = fastbin::VERSION,
        bind_addr = %config.bind_addr,
        port = config.port,
        storage = config.storage.name(),
        "starting fastbin"
    );

    let index_file = config.dist_dir.join("index.html");
    if !index_file.is_file() {
        tracing::warn!(
            path = %index_file.display(),
            "dist/index.html is missing; the API still works but the SPA will not be served"
        );
    }

    let storage = match config.storage.build() {
        Ok(storage) => storage,
        Err(error) => {
            tracing::error!(error = %error, "failed to initialize storage backend");
            eprintln!("fastbin storage initialization error: {error}");
            std::process::exit(1);
        }
    };

    let captcha = AppState::captcha_from_config(&config);
    if captcha.is_some() {
        tracing::info!("proof-of-work captcha enabled");
    }

    let about = fastbin::http::load_about(&config);
    let state = AppState::new(Arc::new(config), storage, captcha, about);
    let address = format!("{}:{}", state.config.bind_addr, state.config.port);
    let app = build_app(state);

    let listener = match tokio::net::TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::error!(%address, error = %error, "failed to bind listener");
            eprintln!("fastbin could not bind {address}: {error}");
            std::process::exit(1);
        }
    };

    tracing::info!(%address, "fastbin listening");

    if let Err(error) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        tracing::error!(error = %error, "server error");
        std::process::exit(1);
    }
}

/// Configure stdout logging plus a daily rolling file in `LOG_DIR`.
///
/// The returned [`WorkerGuard`] must stay alive for the whole process so the
/// non-blocking file writer flushes on shutdown.
fn init_logging(config: &Config) -> Option<WorkerGuard> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("")
        // tracing-appender inserts the dot before the suffix itself; passing
        // ".log" would produce `YYYY-MM-DD..log`.
        .filename_suffix("log")
        .build(&config.log_dir);

    match appender {
        Ok(appender) => {
            let (file_writer, guard) = tracing_appender::non_blocking(appender);
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt::layer().with_writer(std::io::stdout))
                .with(fmt::layer().with_writer(file_writer).with_ansi(false))
                .init();
            Some(guard)
        }
        Err(error) => {
            eprintln!(
                "fastbin warning: could not create log files in {}: {error}",
                config.log_dir.display()
            );
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt::layer().with_writer(std::io::stdout))
                .init();
            None
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("shutdown signal received; stopping gracefully");
}
