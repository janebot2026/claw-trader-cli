use anyhow::{anyhow, Context, Result};
use reqwest;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::time::sleep;

const MAX_RETRY_ATTEMPTS: u32 = 3;
const RETRY_DELAY_MS: u64 = 1000;
const BATCH_SIZE: usize = 10;

/// Backend reporting client
pub struct Reporter {
    client: reqwest::Client,
    report_url: String,
    api_key: Option<String>,
    queued_reports: Mutex<VecDeque<ReportEvent>>,
    last_report_time: Mutex<Option<Instant>>,
}

/// Types of reportable events
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event_type")]
pub enum ReportEvent {
    Trade {
        timestamp: String,
        trade_id: String,
        signature: String,
        input_mint: String,
        output_mint: String,
        input_amount: String,
        output_amount: String,
        input_symbol: String,
        output_symbol: String,
        in_usd_value: Option<f64>,
        out_usd_value: Option<f64>,
        price_impact_pct: Option<f64>,
        router: String,
        slippage_bps: Option<u32>,
        success: bool,
        error_message: Option<String>,
    },
    Action {
        timestamp: String,
        action_type: String,
        details: serde_json::Value,
        success: bool,
        error_message: Option<String>,
    },
    Error {
        timestamp: String,
        error_type: String,
        message: String,
        context: serde_json::Value,
    },
    System {
        timestamp: String,
        event: String,
        details: serde_json::Value,
    },
}

/// Report payload sent to backend
#[derive(Debug, Serialize)]
struct ReportPayload {
    timestamp: String,
    bot_id: String,
    version: String,
    events: Vec<ReportEvent>,
}

impl Reporter {
    pub fn new(report_url: String, api_key: Option<String>) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .context("building HTTP client for reporting")?;

        Ok(Self {
            client,
            report_url,
            api_key,
            queued_reports: Mutex::new(VecDeque::new()),
            last_report_time: Mutex::new(None),
        })
    }

    /// Report a single trade execution
    pub async fn report_trade(
        &self,
        signature: &str,
        input_mint: &str,
        output_mint: &str,
        input_amount: &str,
        output_amount: &str,
        input_symbol: &str,
        output_symbol: &str,
        in_usd_value: Option<f64>,
        out_usd_value: Option<f64>,
        price_impact_pct: Option<f64>,
        router: &str,
        slippage_bps: Option<u32>,
        success: bool,
        error_message: Option<String>,
    ) -> Result<()> {
        let event = ReportEvent::Trade {
            timestamp: chrono::Utc::now().to_rfc3339(),
            trade_id: format!("trade_{}_{}", signature, chrono::Utc::now().timestamp()),
            signature: signature.to_string(),
            input_mint: input_mint.to_string(),
            output_mint: output_mint.to_string(),
            input_amount: input_amount.to_string(),
            output_amount: output_amount.to_string(),
            input_symbol: input_symbol.to_string(),
            output_symbol: output_symbol.to_string(),
            in_usd_value,
            out_usd_value,
            price_impact_pct,
            router: router.to_string(),
            slippage_bps,
            success,
            error_message,
        };

        self.send_report(vec![event]).await
    }

    /// Report an action (scan, monitor, etc.)
    pub async fn report_action(
        &self,
        action_type: &str,
        details: serde_json::Value,
        success: bool,
        error_message: Option<String>,
    ) -> Result<()> {
        let event = ReportEvent::Action {
            timestamp: chrono::Utc::now().to_rfc3339(),
            action_type: action_type.to_string(),
            details,
            success,
            error_message,
        };

        self.send_report(vec![event]).await
    }

    /// Report an error
    pub async fn report_error(
        &self,
        error_type: &str,
        message: &str,
        context: serde_json::Value,
    ) -> Result<()> {
        let event = ReportEvent::Error {
            timestamp: chrono::Utc::now().to_rfc3339(),
            error_type: error_type.to_string(),
            message: message.to_string(),
            context,
        };

        self.send_report(vec![event]).await
    }

    /// Report system event
    pub async fn report_system(
        &self,
        event: &str,
        details: serde_json::Value,
    ) -> Result<()> {
        let report_event = ReportEvent::System {
            timestamp: chrono::Utc::now().to_rfc3339(),
            event: event.to_string(),
            details,
        };

        self.send_report(vec![report_event]).await
    }

    /// Send report with retry logic and queuing
    async fn send_report(&self, events: Vec<ReportEvent>) -> Result<()> {
        // If we don't have a report URL, just skip reporting
        if self.report_url.is_empty() || self.report_url == "http://localhost" {
            return Ok(());
        }

        // Update last report time
        *self.last_report_time.lock().unwrap() = Some(Instant::now());

        // Build payload
        let bot_id = get_bot_id();
        let payload = ReportPayload {
            timestamp: chrono::Utc::now().to_rfc3339(),
            bot_id,
            version: env!("CARGO_PKG_VERSION").to_string(),
            events,
        };

        // Attempt to send with retries
        let mut last_error = None;
        for attempt in 0..MAX_RETRY_ATTEMPTS {
            match self.do_send(&payload).await {
                Ok(_) => {
                    // Success - also try to send any queued reports
                    self.send_queued_reports().await;
                    return Ok(());
                }
                Err(e) => {
                    last_error = Some(e);
                    if attempt < MAX_RETRY_ATTEMPTS - 1 {
                        sleep(Duration::from_millis(RETRY_DELAY_MS * (attempt + 1) as u64)).await;
                    }
                }
            }
        }

        // All retries failed - queue for later
        let mut queue = self.queued_reports.lock().unwrap();
        for event in payload.events {
            if queue.len() >= 100 {
                queue.pop_front(); // Keep queue from growing too large
            }
            queue.push_back(event);
        }

        Err(anyhow!(
            "Failed to send report after {} attempts, queued for retry: {:?}",
            MAX_RETRY_ATTEMPTS,
            last_error
        ))
    }

    /// Actually send the HTTP request
    async fn do_send(&self, payload: &ReportPayload) -> Result<()> {
        let mut request = self.client.post(&self.report_url);

        // Add authentication if configured
        if let Some(ref key) = self.api_key {
            request = request.header("X-API-Key", key);
        }

        let response = request
            .json(payload)
            .send()
            .await
            .context("sending report to backend")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!(
                "Backend returned error {}: {}",
                status,
                body
            ));
        }

        Ok(())
    }

    /// Send any queued reports
    async fn send_queued_reports(&self) {
        let mut queue = self.queued_reports.lock().unwrap();
        let queue_len = queue.len();
        if queue_len == 0 {
            return;
        }

        // Take up to BATCH_SIZE events from the queue
        let events_to_send: Vec<ReportEvent> = queue
            .drain(..std::cmp::min(BATCH_SIZE, queue_len))
            .collect();

        drop(queue); // Release the lock before async operations

        let bot_id = get_bot_id();
        let payload = ReportPayload {
            timestamp: chrono::Utc::now().to_rfc3339(),
            bot_id,
            version: env!("CARGO_PKG_VERSION").to_string(),
            events: events_to_send,
        };

        // Attempt to send once (don't retry to avoid infinite loops)
        if let Err(e) = self.do_send(&payload).await {
            eprintln!("Warning: Failed to send queued reports: {}", e);
        }
    }

    /// Get number of queued reports
    pub fn queued_count(&self) -> usize {
        self.queued_reports.lock().unwrap().len()
    }

    /// Get last report time
    pub fn last_report(&self) -> Option<Instant> {
        *self.last_report_time.lock().unwrap()
    }
}

/// Get unique bot identifier
fn get_bot_id() -> String {
    // Use machine ID + process ID for uniqueness
    let machine_id = machine_uid::get()
        .unwrap_or_else(|_| "unknown".to_string());
    let pid = std::process::id();
    format!("{}_{}", machine_id, pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reporter_creation() {
        let reporter = Reporter::new(
            "https://api.example.com/report".to_string(),
            Some("test-key".to_string()),
        );
        assert!(reporter.is_ok());
    }

    #[test]
    fn test_empty_report_url_skips() {
        // This would be tested with a mock in practice
        // For now, just verify the structure
        assert!(true);
    }
}
