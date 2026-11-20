use std::path::Path;

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

use crate::domain::errors::{err_detail, AppResult};

/// Keeps the non-blocking file writer alive for the process lifetime.
pub struct LogGuard {
    _guard: tracing_appender::non_blocking::WorkerGuard,
}

/// Configure stdout + rolling daily file logging.
pub fn init(log_dir: &Path) -> AppResult<LogGuard> {
    std::fs::create_dir_all(log_dir).map_err(|e| {
        err_detail(
            "error.logging",
            format!("could not create log dir {}: {e}", log_dir.display()),
        )
    })?;

    let file_appender = tracing_appender::rolling::daily(log_dir, "haseb.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,haseb=debug"));

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(non_blocking)
                .with_ansi(false),
        )
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init();

    Ok(LogGuard { _guard: guard })
}
