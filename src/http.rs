use std::time::{Duration, SystemTime};

use anyhow::{anyhow, Context, Result};

pub const API_KEY_HEADER: &str = "x-api-key";

#[derive(Clone, Copy, Debug)]
pub struct HttpConfig {
    pub timeout_secs: u64,
    pub retries: u32,
    pub retry_backoff_ms: u64,
    pub max_retry_delay_ms: u64,
}

pub struct HttpResponse {
    pub response: reqwest::Response,
    pub attempts: u32,
}

pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(concat!("jup-cli/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("building HTTP client")
}

pub async fn send_with_retries<F>(mut build_req: F, cfg: &HttpConfig) -> Result<HttpResponse>
where
    F: FnMut() -> reqwest::RequestBuilder,
{
    let mut attempt: u32 = 0;
    loop {
        let resp = build_req().send().await;
        match resp {
            Ok(r) if r.status().is_success() => {
                return Ok(HttpResponse {
                    response: r,
                    attempts: attempt + 1,
                });
            }
            Ok(r) => {
                let status = r.status();
                if attempt < cfg.retries && should_retry_status(status) {
                    let delay = retry_delay_for_response(attempt, cfg, &r);
                    attempt += 1;
                    drop(r);
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Ok(HttpResponse {
                    response: r,
                    attempts: attempt + 1,
                });
            }
            Err(e) => {
                if attempt < cfg.retries && is_retryable_reqwest_error(&e) {
                    let delay = retry_delay(attempt, cfg);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(anyhow!(e)).context("HTTP request failed");
            }
        }
    }
}

pub fn should_retry_status(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

pub fn is_retryable_reqwest_error(e: &reqwest::Error) -> bool {
    e.is_timeout() || e.is_connect() || e.is_request() || e.is_body() || e.is_decode()
}

fn retry_delay(attempt: u32, cfg: &HttpConfig) -> Duration {
    // attempt=0 -> base, 1 -> 2x, 2 -> 4x...
    let exp = 1u64 << attempt.min(16);
    let ms = cfg
        .retry_backoff_ms
        .saturating_mul(exp)
        .min(cfg.max_retry_delay_ms);
    add_jitter(Duration::from_millis(ms))
}

fn retry_delay_for_response(attempt: u32, cfg: &HttpConfig, resp: &reqwest::Response) -> Duration {
    if resp.status().as_u16() == 429 {
        if let Some(v) = resp.headers().get(reqwest::header::RETRY_AFTER) {
            if let Ok(s) = v.to_str() {
                if let Ok(secs) = s.parse::<u64>() {
                    return add_jitter(Duration::from_secs(secs.min(60)));
                }
                if let Ok(dt) = httpdate::parse_http_date(s) {
                    if let Ok(delta) = dt.duration_since(SystemTime::now()) {
                        return add_jitter(delta.min(Duration::from_secs(60)));
                    }
                }
            }
        }
    }
    retry_delay(attempt, cfg)
}

fn add_jitter(d: Duration) -> Duration {
    // Tiny jitter to avoid synchronized retries.
    let jitter_ms = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| (d.subsec_micros() as u64) % 100)
        .unwrap_or(0);
    d + Duration::from_millis(jitter_ms)
}

pub async fn deserialize_or_error<T: serde::de::DeserializeOwned>(
    resp: reqwest::Response,
) -> Result<T> {
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let hint = if status.as_u16() == 401 {
            " (hint: set JUPITER_API_KEY)"
        } else {
            ""
        };
        return Err(anyhow!(
            "request failed with status {status}{hint}: {}",
            compact_http_error_body(&body)
        ));
    }
    resp.json::<T>().await.context("deserializing response")
}

pub fn compact_http_error_body(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "(empty body)".to_string();
    }

    if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
            return m.to_string();
        }
        if let Some(m) = v.get("error").and_then(|x| x.as_str()) {
            return m.to_string();
        }
    }

    let squished = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    const MAX: usize = 500;
    if squished.len() > MAX {
        format!("{}...", &squished[..MAX])
    } else {
        squished
    }
}
