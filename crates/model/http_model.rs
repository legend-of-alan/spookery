//! The HTTP client that calls the model.

use std::time::{Duration, Instant};

use serde_json::Value;
use spookery_agent::{model, CompletionError, Model, ToolCall, TOOLS};
use tracing::Instrument;

use crate::chat_completions;

/// The longest one try at a model call may take, connect to last byte.
pub const MODEL_CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// The longest the connect may take within one try.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The pause before the one retry of a try that failed in a way worth retrying.
pub const RETRY_BACKOFF: Duration = Duration::from_secs(2);
/// Longest provider error text kept on the error line, in characters.
const MAX_DETAIL_CHARS: usize = 200;

pub struct Settings {
    api_key: String,
    model_id: String,
    url: String,
}

pub struct HttpModel {
    settings: Settings,
    client: reqwest::Client,
}

fn read_env_var(var: &str) -> Result<String, String> {
    std::env::var(var).map_err(|_| format!("{var} is unset"))
}

impl Settings {
    pub fn from_env() -> Result<Self, String> {
        let api_key = read_env_var("SPOOK_GM_KEY")?;
        let url = read_env_var("SPOOK_GM_URL")?;
        let model_id = read_env_var("SPOOK_GM_MODEL")?;
        Ok(Settings::new(api_key, url, model_id))
    }

    pub fn new(
        api_key: impl Into<String>,
        url: impl Into<String>,
        model_id: impl Into<String>,
    ) -> Self {
        Self {
            api_key: api_key.into(),
            model_id: model_id.into(),
            url: url.into().trim_end_matches('/').to_string(),
        }
    }
}

/// How a model call failed on the transport.
#[derive(Clone, Copy, Debug)]
enum TransportFailure {
    Timeout,
    Connect,
    Status(u16),
    Other,
}

impl TransportFailure {
    /// A timeout, a failed connect, 429 and 5xx are worth one more try.
    fn is_retryable(self) -> bool {
        match self {
            TransportFailure::Timeout | TransportFailure::Connect => true,
            TransportFailure::Status(code) => matches!(code, 429 | 500..=599),
            TransportFailure::Other => false,
        }
    }

    /// The error line for a model call that failed this way, with the provider's `detail`.
    fn to_error(self, detail: &str) -> CompletionError {
        let message = match self {
            TransportFailure::Timeout => {
                format!(
                    "model call timed out after {}s",
                    MODEL_CALL_TIMEOUT.as_secs()
                )
            }
            TransportFailure::Connect => "model call failed to connect".to_string(),
            TransportFailure::Status(code) if detail.is_empty() => {
                format!("model call returned {code}")
            }
            TransportFailure::Status(code) => format!("model call returned {code}: {detail}"),
            TransportFailure::Other => format!("model call failed: {detail}"),
        };
        CompletionError::Transport(message)
    }
}

impl From<&reqwest::Error> for TransportFailure {
    fn from(err: &reqwest::Error) -> Self {
        if err.is_timeout() {
            TransportFailure::Timeout
        } else if err.is_connect() {
            TransportFailure::Connect
        } else {
            TransportFailure::Other
        }
    }
}

/// The provider's error body as one short line. The API key is replaced before the
/// cut so no part of it can survive, and control characters and runs of
/// whitespace collapse to single spaces.
fn redact_error_body(body: &str, api_key: &str) -> String {
    let redacted = if api_key.is_empty() {
        body.to_string()
    } else {
        body.replace(api_key, "[key]")
    };
    let line = redacted
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if line.chars().count() <= MAX_DETAIL_CHARS {
        return line;
    }
    let mut cut: String = line.chars().take(MAX_DETAIL_CHARS).collect();
    cut.push_str("...");
    cut
}

struct CallOutcome {
    retry: bool,
    result: Result<chat_completions::Reply, CompletionError>,
}

impl CallOutcome {
    fn from_failure(failure: TransportFailure, detail: &str) -> Self {
        CallOutcome {
            retry: failure.is_retryable(),
            result: Err(failure.to_error(detail)),
        }
    }
}

impl HttpModel {
    /// Builds the model client. It follows no redirect, so its API key reaches only the model endpoint.
    pub fn new(settings: Settings) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| err.to_string())?;
        Ok(Self { settings, client })
    }

    async fn post_chat_completion(
        &self,
        messages: &[model::Message],
        tools: &Value,
        forced_tool_id: Option<&str>,
    ) -> CallOutcome {
        let body = chat_completions::render_request(
            &self.settings.model_id,
            messages,
            tools,
            forced_tool_id,
        );
        let url = format!("{}/chat/completions", self.settings.url);
        let response = match self
            .client
            .post(url)
            .bearer_auth(&self.settings.api_key)
            .json(&body)
            .send()
            .await
        {
            Ok(response) => response,
            Err(err) => {
                return CallOutcome::from_failure(TransportFailure::from(&err), &err.to_string())
            }
        };
        let status = response.status();
        if !status.is_success() {
            let failure = TransportFailure::Status(status.as_u16());
            let body = response.text().await.unwrap_or_default();
            let detail = redact_error_body(&body, &self.settings.api_key);
            return CallOutcome::from_failure(failure, &detail);
        }
        let text = match response.text().await {
            Ok(text) => text,
            Err(err) => {
                return CallOutcome::from_failure(TransportFailure::from(&err), &err.to_string())
            }
        };
        CallOutcome {
            retry: false,
            result: chat_completions::parse_reply(&text),
        }
    }

    async fn call_with_timeout(
        &self,
        messages: &[model::Message],
        tools: &Value,
        forced_tool_id: Option<&str>,
    ) -> CallOutcome {
        let call = self.post_chat_completion(messages, tools, forced_tool_id);
        match tokio::time::timeout(MODEL_CALL_TIMEOUT, call).await {
            Ok(outcome) => outcome,
            Err(_) => CallOutcome::from_failure(TransportFailure::Timeout, ""),
        }
    }

    /// Calls the model with `tools`, forcing the one whose id is `forced_tool_id` when given, inside a
    /// `chat` span that names the model and, once it answers, the reply's token counts. A try
    /// that fails in a way worth retrying is retried once.
    pub async fn request_with_tools(
        &self,
        messages: &[model::Message],
        tools: &Value,
        forced_tool_id: Option<&str>,
    ) -> Result<Vec<ToolCall>, CompletionError> {
        let span = tracing::info_span!(
            "chat",
            gen_ai.operation.name = "chat",
            gen_ai.request.model = self.settings.model_id.as_str(),
            gen_ai.usage.input_tokens = tracing::field::Empty,
            gen_ai.usage.output_tokens = tracing::field::Empty,
            gen_ai.usage.cache_read.input_tokens = tracing::field::Empty,
            gen_ai.usage.reasoning.output_tokens = tracing::field::Empty,
        );
        async {
            let start = Instant::now();
            let mut try_count = 1;
            let mut outcome = self
                .call_with_timeout(messages, tools, forced_tool_id)
                .await;
            if let (true, Err(error)) = (outcome.retry, &outcome.result) {
                let elapsed_ms = start.elapsed().as_millis();
                tracing::warn!(%error, elapsed_ms, "model call failed; retrying once");
                tokio::time::sleep(RETRY_BACKOFF).await;
                try_count = 2;
                outcome = self
                    .call_with_timeout(messages, tools, forced_tool_id)
                    .await;
            }
            let elapsed_ms = start.elapsed().as_millis();
            match &outcome.result {
                Ok(chat_completions::Reply { tool_calls, usage }) => {
                    span.record("gen_ai.usage.input_tokens", usage.prompt_tokens);
                    span.record("gen_ai.usage.output_tokens", usage.completion_tokens);
                    span.record("gen_ai.usage.cache_read.input_tokens", usage.cached_tokens);
                    span.record(
                        "gen_ai.usage.reasoning.output_tokens",
                        usage.reasoning_tokens,
                    );
                    tracing::info!(
                        try_count,
                        elapsed_ms,
                        tool_call_count = tool_calls.len(),
                        "model call answered"
                    );
                }
                Err(error) => {
                    tracing::info!(try_count, elapsed_ms, %error, "model call failed");
                }
            }
            outcome.result.map(|reply| reply.tool_calls)
        }
        .instrument(span.clone())
        .await
    }
}

impl Model for HttpModel {
    /// Calls the model with the GM's tools, none forced.
    async fn request_tool_calls(
        &self,
        messages: &[model::Message],
    ) -> Result<Vec<ToolCall>, CompletionError> {
        self.request_with_tools(messages, &TOOLS, None).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Connect failures, 429 and 5xx are retried, 401, 404 and other failures are not, and each
    /// failure has its own line.
    #[test]
    fn only_connect_429_and_5xx_retry_and_each_failure_has_its_line() {
        let retried = [
            TransportFailure::Connect,
            TransportFailure::Status(429),
            TransportFailure::Status(599),
        ];
        for failure in retried {
            assert!(failure.is_retryable(), "{failure:?}");
        }
        let not_retried = [
            TransportFailure::Status(401),
            TransportFailure::Status(404),
            TransportFailure::Other,
        ];
        for failure in not_retried {
            assert!(!failure.is_retryable(), "{failure:?}");
        }
        let line = |failure: TransportFailure, detail| failure.to_error(detail).to_string();
        assert_eq!(
            line(TransportFailure::Connect, ""),
            "model call failed to connect"
        );
        assert_eq!(
            line(TransportFailure::Status(429), ""),
            "model call returned 429"
        );
        assert_eq!(
            line(TransportFailure::Status(404), "gone"),
            "model call returned 404: gone"
        );
        assert_eq!(
            line(TransportFailure::Other, "body"),
            "model call failed: body"
        );
    }

    #[test]
    fn a_long_error_body_is_cut_after_the_key_is_replaced() {
        let api_key = "xai-SECRETKEY123";
        let long = format!("{}{api_key}{}", "a".repeat(195), "b".repeat(300));
        let detail = redact_error_body(&long, api_key);
        assert!(!detail.contains("xai-"), "{detail}");
        assert_eq!(detail.chars().count(), MAX_DETAIL_CHARS + 3, "{detail}");
        assert!(detail.ends_with("..."), "{detail}");
    }
}
