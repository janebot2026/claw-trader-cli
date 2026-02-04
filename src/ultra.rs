use anyhow::{Context, Result};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{
    cache::Cache,
    cli::RouterArg,
    http::{deserialize_or_error, send_with_retries, HttpConfig, HttpResponse, API_KEY_HEADER},
};

#[derive(Clone, Debug)]
pub struct UltraOrderReq {
    pub input_mint: String,
    pub output_mint: String,
    pub amount: u64,
    pub taker: Option<String>,
    pub receiver: Option<String>,
    pub payer: Option<String>,
    pub close_authority: Option<String>,
    pub referral_account: Option<String>,
    pub referral_fee: Option<u16>,
    pub exclude_router: Option<RouterArg>,
    pub exclude_dexes: Option<String>,
}

#[derive(Clone)]
pub struct UltraClient {
    pub base_url: String,
    pub api_key: Option<String>,
    pub http: reqwest::Client,
    pub http_cfg: HttpConfig,
    pub cache: Arc<Mutex<Cache>>,
}

impl UltraClient {
    pub async fn order(&self, cmd: &UltraOrderReq) -> Result<(serde_json::Value, u32)> {
        let url = format!("{}/order", self.base_url);

        let input_mint = cmd.input_mint.clone();
        let output_mint = cmd.output_mint.clone();
        let amount = cmd.amount.to_string();
        let taker = cmd.taker.clone();
        let receiver = cmd.receiver.clone();
        let payer = cmd.payer.clone();
        let close_authority = cmd.close_authority.clone();
        let referral_account = cmd.referral_account.clone();
        let referral_fee = cmd.referral_fee;
        let exclude_router = cmd.exclude_router.map(|r| r.as_str().to_string());
        let exclude_dexes = cmd.exclude_dexes.clone();

        let HttpResponse { response, attempts } = send_with_retries(
            || {
                let mut req = self.http.get(&url).query(&[
                    ("inputMint", input_mint.clone()),
                    ("outputMint", output_mint.clone()),
                    ("amount", amount.clone()),
                ]);
                if let Some(t) = taker.as_deref() {
                    req = req.query(&[("taker", t.to_string())]);
                }
                if let Some(r) = receiver.as_deref() {
                    req = req.query(&[("receiver", r.to_string())]);
                }
                if let Some(p) = payer.as_deref() {
                    req = req.query(&[("payer", p.to_string())]);
                }
                if let Some(ca) = close_authority.as_deref() {
                    req = req.query(&[("closeAuthority", ca.to_string())]);
                }
                if let Some(ra) = referral_account.as_deref() {
                    req = req.query(&[("referralAccount", ra.to_string())]);
                }
                if let Some(rf) = referral_fee {
                    req = req.query(&[("referralFee", rf.to_string())]);
                }
                if let Some(ex) = exclude_router.as_deref() {
                    req = req.query(&[("excludeRouters", ex.to_string())]);
                }
                if let Some(ex) = exclude_dexes.as_deref() {
                    req = req.query(&[("excludeDexes", ex.to_string())]);
                }
                self.authed(req)
            },
            &self.http_cfg,
        )
        .await
        .context("sending request")?;

        let v: serde_json::Value = deserialize_or_error(response).await?;
        Ok((v, attempts))
    }

    pub async fn execute(
        &self,
        signed_transaction: String,
        request_id: String,
    ) -> Result<(serde_json::Value, u32)> {
        let url = format!("{}/execute", self.base_url);
        let HttpResponse { response, attempts } = send_with_retries(
            || {
                let body = serde_json::json!({
                    "signedTransaction": signed_transaction,
                    "requestId": request_id,
                });
                let req = self.http.post(&url).json(&body);
                self.authed(req)
            },
            &self.http_cfg,
        )
        .await
        .context("sending request")?;

        let v: serde_json::Value = deserialize_or_error(response).await?;
        Ok((v, attempts))
    }

    pub async fn search(&self, query: String) -> Result<(serde_json::Value, u32)> {
        let cache_key = format!("search:{}", query);

        // Check cache first
        {
            let cache = self.cache.lock().map_err(|e| anyhow::anyhow!("cache lock poisoned: {}", e))?;
            if let Some(cached) = cache.get(&cache_key) {
                return Ok((cached.clone(), 0));
            }
        } // Lock released here before async call

        // Fetch from API on cache miss
        let url = format!("{}/search", self.base_url);
        let HttpResponse { response, attempts } = send_with_retries(
            || {
                let req = self.http.get(&url).query(&[("query", query.clone())]);
                self.authed(req)
            },
            &self.http_cfg,
        )
        .await
        .context("sending request")?;

        let v: serde_json::Value = deserialize_or_error(response).await?;

        // Store in cache with 5-minute TTL
        {
            let mut cache = self.cache.lock().map_err(|e| anyhow::anyhow!("cache lock poisoned: {}", e))?;
            cache.insert(cache_key, v.clone(), Duration::from_secs(300));
        }

        Ok((v, attempts))
    }

    pub async fn holdings(&self, address: String) -> Result<(serde_json::Value, u32)> {
        let url = format!("{}/holdings/{address}", self.base_url);
        let HttpResponse { response, attempts } = send_with_retries(
            || {
                let req = self.http.get(&url);
                self.authed(req)
            },
            &self.http_cfg,
        )
        .await
        .context("sending request")?;

        let v: serde_json::Value = deserialize_or_error(response).await?;
        Ok((v, attempts))
    }

    pub async fn holdings_native(&self, address: String) -> Result<(serde_json::Value, u32)> {
        let url = format!("{}/holdings/{address}/native", self.base_url);
        let HttpResponse { response, attempts } = send_with_retries(
            || {
                let req = self.http.get(&url);
                self.authed(req)
            },
            &self.http_cfg,
        )
        .await
        .context("sending request")?;

        let v: serde_json::Value = deserialize_or_error(response).await?;
        Ok((v, attempts))
    }

    pub async fn shield(&self, mints: String) -> Result<(serde_json::Value, u32)> {
        let url = format!("{}/shield", self.base_url);
        let HttpResponse { response, attempts } = send_with_retries(
            || {
                let req = self.http.get(&url).query(&[("mints", mints.clone())]);
                self.authed(req)
            },
            &self.http_cfg,
        )
        .await
        .context("sending request")?;

        let v: serde_json::Value = deserialize_or_error(response).await?;
        Ok((v, attempts))
    }

    fn authed(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self.api_key.as_deref() {
            Some(k) if !k.is_empty() => req.header(API_KEY_HEADER, k),
            _ => req,
        }
    }
}
