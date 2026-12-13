//! The one `tracing` subscriber `spook` installs: the log, the span file beside it, and the
//! OTLP exporter when `OTEL_EXPORTER_OTLP_ENDPOINT` asks for one. One `RUST_LOG` filter
//! serves every layer.

use std::fs;
use std::path::{Path, PathBuf};

use tracing_subscriber::layer::{Layered, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter, Layer, Registry};

/// A layer on the registry under the one `RUST_LOG` filter.
type BoxedLayer = Box<dyn Layer<Layered<EnvFilter, Registry>> + Send + Sync>;

/// Installs the subscriber. With a `command_id`, logs go to a new
/// `logs/<command_id>-<time>-<pid>.log`, whose path this returns, and otherwise to stderr.
/// With a `command_id`, `has_spans` adds a `.spans.jsonl` file beside the log, one JSON line
/// per closed span, and the OTLP exporter when `OTEL_EXPORTER_OTLP_ENDPOINT` is set. An
/// exporter that cannot start logs one warning. `default_directives` stand in for an unset or
/// empty `RUST_LOG`, and a `RUST_LOG` whose directives are all invalid logs warnings.
pub(crate) fn init(
    command_id: Option<&str>,
    default_directives: &str,
    has_spans: bool,
) -> Result<(Option<PathBuf>, Flush), String> {
    let directives = std::env::var("RUST_LOG")
        .ok()
        .filter(|text| !text.is_empty());
    let filter = EnvFilter::builder()
        .with_default_directive(tracing_subscriber::filter::LevelFilter::WARN.into())
        .parse_lossy(directives.as_deref().unwrap_or(default_directives));
    let Some(command_id) = command_id else {
        tracing_subscriber::registry()
            .with(filter)
            .with(fmt::layer().with_writer(std::io::stderr))
            .init();
        return Ok((None, Flush::default()));
    };
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
    let stem = format!("{command_id}-{stamp}-{}", std::process::id());
    let log_path = std::path::absolute(Path::new("logs").join(format!("{stem}.log")))
        .map_err(|err| err.to_string())?;
    fs::create_dir_all("logs").map_err(|err| format!("logs: {err}"))?;
    let mut layers = vec![fmt::layer().with_writer(open_append(&log_path)?).boxed()];
    let mut otlp_error = None;
    let mut flush = Flush::default();
    if has_spans {
        let spans_file = open_append(&log_path.with_file_name(format!("{stem}.spans.jsonl")))?;
        layers.push(
            fmt::layer()
                .json()
                .with_span_events(fmt::format::FmtSpan::CLOSE)
                .with_writer(spans_file)
                .with_filter(tracing_subscriber::filter::filter_fn(|metadata| {
                    metadata.is_span()
                }))
                .boxed(),
        );
        match build_otlp_layer() {
            Ok(Some((otlp_layer, otlp_flush))) => {
                layers.push(otlp_layer);
                flush = otlp_flush;
            }
            Ok(None) => {}
            Err(error) => otlp_error = Some(error),
        }
    }
    tracing_subscriber::registry()
        .with(filter)
        .with(layers)
        .init();
    if let Some(error) = otlp_error {
        tracing::warn!(%error, "OTEL_EXPORTER_OTLP_ENDPOINT is unusable; spans are not exported");
    }
    Ok((Some(log_path), flush))
}

/// Opens `path` to append to, creating it when missing.
fn open_append(path: &Path) -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|err| format!("{}: {err}", path.display()))
}

/// The longest the last OTLP batch may hold up the exit.
#[cfg(feature = "client")]
const FLUSH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// Sends the last OTLP batch and shuts the exporter down when dropped. Holds nothing when no
/// exporter runs.
#[derive(Default)]
pub(crate) struct Flush {
    #[cfg(feature = "client")]
    provider: Option<opentelemetry_sdk::trace::SdkTracerProvider>,
}

#[cfg(feature = "client")]
impl Drop for Flush {
    fn drop(&mut self) {
        if let Some(provider) = &self.provider {
            if let Err(error) = provider.shutdown_with_timeout(FLUSH_TIMEOUT) {
                tracing::warn!(%error, "OTLP exporter shutdown failed");
            }
        }
    }
}

/// Builds the OTLP layer over HTTP and protobuf, with its `Flush`, when
/// `OTEL_EXPORTER_OTLP_ENDPOINT` is set and not empty. The standard `OTEL_*` variables set the
/// endpoint, headers and timeouts.
#[cfg(feature = "client")]
fn build_otlp_layer() -> Result<Option<(BoxedLayer, Flush)>, String> {
    use opentelemetry::trace::TracerProvider as _;
    if std::env::var_os("OTEL_EXPORTER_OTLP_ENDPOINT").is_none_or(|endpoint| endpoint.is_empty()) {
        return Ok(None);
    }
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .build()
        .map_err(|err| err.to_string())?;
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(
            opentelemetry_sdk::Resource::builder()
                .with_service_name("spook")
                .build(),
        )
        .build();
    let otlp_layer = tracing_opentelemetry::layer()
        .with_tracer(provider.tracer("spook"))
        .boxed();
    Ok(Some((
        otlp_layer,
        Flush {
            provider: Some(provider),
        },
    )))
}

/// Returns no OTLP layer, because the host-only build has no exporter.
#[cfg(not(feature = "client"))]
fn build_otlp_layer() -> Result<Option<(BoxedLayer, Flush)>, String> {
    Ok(None)
}
