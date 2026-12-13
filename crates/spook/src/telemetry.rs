//! The one `tracing` subscriber `spook` installs: the log, the span file beside it, and the
//! OTLP exporter when `OTEL_EXPORTER_OTLP_ENDPOINT` asks for one. One `RUST_LOG` filter
//! serves every layer.

use std::fs;
use std::path::{Path, PathBuf};

use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::{Layered, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter, Layer, Registry};

/// A layer on the registry under the one `RUST_LOG` filter.
type BoxedLayer = Box<dyn Layer<Layered<EnvFilter, Registry>> + Send + Sync>;

/// Installs the subscriber. With a `file_prefix`, logs go to a new
/// `logs/<file_prefix>-<time>-<pid>.log`, whose path this returns, and otherwise to stderr.
/// With a `file_prefix`, `writes_spans` adds a `.spans.jsonl` file beside the log, one JSON line
/// per closed span, and the OTLP exporter when `OTEL_EXPORTER_OTLP_ENDPOINT` is set. An
/// exporter that cannot start logs one warning that never echoes the variable's value.
/// `default_directives` stand in for an unset or empty `RUST_LOG`, and a `RUST_LOG` whose
/// directives are all invalid logs warnings.
pub(crate) fn init(
    file_prefix: Option<&str>,
    default_directives: &str,
    writes_spans: bool,
) -> Result<(Option<PathBuf>, Exporter), String> {
    let directives = std::env::var("RUST_LOG")
        .ok()
        .filter(|text| !text.is_empty());
    let filter = EnvFilter::builder()
        .with_default_directive(tracing_subscriber::filter::LevelFilter::WARN.into())
        .parse_lossy(directives.as_deref().unwrap_or(default_directives));
    let mut layers = Vec::new();
    let mut exporter = Exporter::default();
    let mut is_otlp_unusable = false;
    let log_path = match file_prefix {
        None => {
            layers.push(fmt::layer().with_writer(std::io::stderr).boxed());
            None
        }
        Some(file_prefix) => {
            let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
            let file_name = format!("{file_prefix}-{stamp}-{}.log", std::process::id());
            let log_path = std::path::absolute(Path::new("logs").join(file_name))
                .map_err(|err| err.to_string())?;
            fs::create_dir_all("logs").map_err(|err| format!("logs: {err}"))?;
            layers.push(fmt::layer().with_writer(open_append(&log_path)?).boxed());
            if writes_spans {
                let spans_file = open_append(&log_path.with_extension("spans.jsonl"))?;
                layers.push(
                    fmt::layer()
                        .json()
                        .with_span_events(fmt::format::FmtSpan::CLOSE)
                        .with_writer(spans_file)
                        .with_filter(filter_fn(|metadata| metadata.is_span()))
                        .boxed(),
                );
                match build_otlp_layer() {
                    Ok(Some((otlp_layer, otlp_exporter))) => {
                        layers.push(otlp_layer);
                        exporter = otlp_exporter;
                    }
                    Ok(None) => {}
                    Err(()) => is_otlp_unusable = true,
                }
            }
            Some(log_path)
        }
    };
    tracing_subscriber::registry()
        .with(filter)
        .with(layers)
        .init();
    if is_otlp_unusable {
        tracing::warn!("OTEL_EXPORTER_OTLP_ENDPOINT or another OTEL_EXPORTER_OTLP variable is unusable; spans are not exported");
    }
    Ok((log_path, exporter))
}

/// Opens `path` to append to, creating it when missing.
fn open_append(path: &Path) -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|err| format!("{}: {err}", path.display()))
}

/// The running OTLP exporter, which sends its last batch and shuts down when dropped. Holds
/// nothing when no exporter runs.
#[derive(Default)]
pub(crate) struct Exporter(Option<Box<dyn FnOnce() + Send>>);

impl Drop for Exporter {
    fn drop(&mut self) {
        if let Some(shut_down) = self.0.take() {
            shut_down();
        }
    }
}

/// Builds the OTLP layer over HTTP and protobuf, with its `Exporter`, when
/// `OTEL_EXPORTER_OTLP_ENDPOINT` is set and not empty. The layer exports spans only, never the
/// events inside them. The standard `OTEL_*` variables set the endpoint, headers and timeouts,
/// and the exporter follows no redirect, so its headers reach only that endpoint.
#[cfg(feature = "client")]
fn build_otlp_layer() -> Result<Option<(BoxedLayer, Exporter)>, ()> {
    use opentelemetry::trace::TracerProvider as _;
    /// The longest the last OTLP batch may hold up the exit.
    const FLUSH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
    if std::env::var_os("OTEL_EXPORTER_OTLP_ENDPOINT").is_none_or(|endpoint| endpoint.is_empty()) {
        return Ok(None);
    }
    let span_exporter = std::thread::spawn(build_otlp_exporter)
        .join()
        .map_err(|_| ())??;
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_batch_exporter(span_exporter)
        .with_resource(
            opentelemetry_sdk::Resource::builder()
                .with_service_name("spook")
                .build(),
        )
        .build();
    let otlp_layer = tracing_opentelemetry::layer()
        .with_tracer(provider.tracer("spook"))
        .with_filter(filter_fn(|metadata| metadata.is_span()))
        .boxed();
    let shut_down = move || {
        if provider.shutdown_with_timeout(FLUSH_TIMEOUT).is_err() {
            tracing::warn!("OTLP exporter shutdown failed");
        }
    };
    Ok(Some((otlp_layer, Exporter(Some(Box::new(shut_down))))))
}

/// Builds the span exporter on a blocking HTTP client that follows no redirect and times a
/// request out as `OTEL_EXPORTER_OTLP_TRACES_TIMEOUT` or `OTEL_EXPORTER_OTLP_TIMEOUT` says, in
/// milliseconds, or after 10 seconds. It runs on its own thread, because the blocking client
/// may not be built or dropped on the runtime.
#[cfg(feature = "client")]
fn build_otlp_exporter() -> Result<opentelemetry_otlp::SpanExporter, ()> {
    use opentelemetry_otlp::WithHttpConfig as _;
    let request_timeout = [
        "OTEL_EXPORTER_OTLP_TRACES_TIMEOUT",
        "OTEL_EXPORTER_OTLP_TIMEOUT",
    ]
    .iter()
    .find_map(|var| std::env::var(var).ok()?.parse().ok())
    .map_or(
        std::time::Duration::from_secs(10),
        std::time::Duration::from_millis,
    );
    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(request_timeout)
        .build()
        .map_err(|_| ())?;
    opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_http_client(client)
        .build()
        .map_err(|_| ())
}

/// In the host-only build, returns no OTLP layer.
#[cfg(not(feature = "client"))]
fn build_otlp_layer() -> Result<Option<(BoxedLayer, Exporter)>, ()> {
    Ok(None)
}
