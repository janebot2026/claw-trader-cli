use anyhow::{anyhow, Context, Result};
use reqwest;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

const GECKOTERMINAL_BASE_URL: &str = "https://api.geckoterminal.com/api/v2";

/// GeckoTerminal API client for token discovery and pool data
#[derive(Clone)]
pub struct GeckoTerminalClient {
    http: reqwest::Client,
}

impl GeckoTerminalClient {
    pub fn new() -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("jup-cli/0.1.0")
            .build()
            .context("building GeckoTerminal HTTP client")?;

        Ok(Self { http })
    }

    /// Get trending pools on Solana
    pub async fn get_trending_pools(&self, limit: usize) -> Result<Vec<Pool>> {
        let url = format!(
            "{}/networks/solana/trending_pools?page=1",
            GECKOTERMINAL_BASE_URL
        );

        let response = self.http.get(&url).send().await
            .context("GeckoTerminal trending pools request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("GeckoTerminal API error {}: {}", status, body));
        }

        let data: TrendingPoolsResponse = response.json().await
            .context("parsing GeckoTerminal trending pools response")?;

        let mut pools: Vec<Pool> = data.data.into_iter().take(limit).collect();

        // Fetch additional metadata for each pool
        for pool in &mut pools {
            if let Ok(info) = self.get_pool_info(&pool.id).await {
                pool.detailed_info = Some(info);
            }
        }

        Ok(pools)
    }

    /// Get new pools on Solana (recently created)
    pub async fn get_new_pools(&self, limit: usize) -> Result<Vec<Pool>> {
        let url = format!(
            "{}/networks/solana/new_pools?page=1",
            GECKOTERMINAL_BASE_URL
        );

        let response = self.http.get(&url).send().await
            .context("GeckoTerminal new pools request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("GeckoTerminal API error {}: {}", status, body));
        }

        let data: NewPoolsResponse = response.json().await
            .context("parsing GeckoTerminal new pools response")?;

        let mut pools: Vec<Pool> = data.data.into_iter().take(limit).collect();

        // Fetch additional metadata for each pool
        for pool in &mut pools {
            if let Ok(info) = self.get_pool_info(&pool.id).await {
                pool.detailed_info = Some(info);
            }
        }

        Ok(pools)
    }

    /// Get detailed information about a specific pool
    pub async fn get_pool_info(&self, pool_id: &str) -> Result<PoolInfo> {
        let url = format!(
            "{}/networks/solana/pools/{}",
            GECKOTERMINAL_BASE_URL, pool_id
        );

        let response = self.http.get(&url).send().await
            .context("GeckoTerminal pool info request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("GeckoTerminal API error {}: {}", status, body));
        }

        let data: PoolInfoResponse = response.json().await
            .context("parsing GeckoTerminal pool info response")?;

        Ok(data.data)
    }

    /// Search for pools by token address
    pub async fn search_by_token(&self, token_address: &str) -> Result<Vec<Pool>> {
        let url = format!(
            "{}/networks/solana/tokens/{}/pools?page=1",
            GECKOTERMINAL_BASE_URL, token_address
        );

        let response = self.http.get(&url).send().await
            .context("GeckoTerminal token search request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("GeckoTerminal API error {}: {}", status, body));
        }

        let data: TokenPoolsResponse = response.json().await
            .context("parsing GeckoTerminal token pools response")?;

        Ok(data.data)
    }

    /// Combined scan: trending + new pools
    pub async fn scan_opportunities(&self, trending_limit: usize, new_limit: usize) -> Result<ScanResult> {
        let (trending, new_pools) = tokio::join!(
            self.get_trending_pools(trending_limit),
            self.get_new_pools(new_limit)
        );

        Ok(ScanResult {
            trending: trending.unwrap_or_default(),
            new_pools: new_pools.unwrap_or_default(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub trending: Vec<Pool>,
    pub new_pools: Vec<Pool>,
}

// API Response Types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendingPoolsResponse {
    pub data: Vec<Pool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewPoolsResponse {
    pub data: Vec<Pool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolInfoResponse {
    pub data: PoolInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenPoolsResponse {
    pub data: Vec<Pool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pool {
    pub id: String,
    #[serde(rename = "type")]
    pub pool_type: String,
    pub attributes: PoolAttributes,
    pub relationships: Option<PoolRelationships>,
    #[serde(skip)]
    pub detailed_info: Option<PoolInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolAttributes {
    pub name: String,
    pub address: String,
    #[serde(rename = "base_token_price_usd")]
    pub base_token_price_usd: String,
    #[serde(rename = "quote_token_price_usd")]
    pub quote_token_price_usd: String,
    #[serde(rename = "base_token_price_native_currency")]
    pub base_token_price_native: String,
    #[serde(rename = "quote_token_price_native_currency")]
    pub quote_token_price_native: String,
    #[serde(rename = "base_token_price_percent_change")]
    pub base_token_price_change: Option<HashMap<String, String>>,
    #[serde(rename = "quote_token_price_percent_change")]
    pub quote_token_price_change: Option<HashMap<String, String>>,
    pub volume_usd: Option<HashMap<String, String>>,
    pub reserve_in_usd: String,
    pub fdv_usd: Option<String>,
    #[serde(rename = "market_cap_usd")]
    pub market_cap_usd: Option<String>,
    pub transactions: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolRelationships {
    #[serde(rename = "base_token")]
    pub base_token: TokenRelationship,
    #[serde(rename = "quote_token")]
    pub quote_token: TokenRelationship,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenRelationship {
    pub data: TokenData,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenData {
    pub id: String,
    #[serde(rename = "type")]
    pub token_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolInfo {
    pub id: String,
    #[serde(rename = "type")]
    pub info_type: String,
    pub attributes: PoolInfoAttributes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolInfoAttributes {
    pub name: String,
    pub address: String,
    #[serde(rename = "pool_created_at")]
    pub pool_created_at: String,
    #[serde(rename = "token_price_usd")]
    pub token_price_usd: String,
    #[serde(rename = "fdv_usd")]
    pub fdv_usd: Option<String>,
    pub market_cap_usd: Option<String>,
    pub price_change_percentage: Option<HashMap<String, String>>,
    pub transactions: Option<HashMap<String, serde_json::Value>>,
}

/// Calculate enhanced momentum score using GeckoTerminal data
pub fn calculate_gecko_score(pool: &Pool) -> GeckoScore {
    let attrs = &pool.attributes;
    let mut score = 0.0;
    let mut components = Vec::new();

    // 1. Early Stage Bonus (30 pts max) - based on FDV
    let fdv = attrs.fdv_usd.as_ref()
        .and_then(|f| f.parse::<f64>().ok())
        .unwrap_or(0.0);

    let early_stage_score = if fdv > 0.0 && fdv < 500_000.0 {
        30.0 // Micro cap FDV < $500k
    } else if fdv < 2_000_000.0 {
        20.0 // Small cap FDV < $2M
    } else if fdv < 10_000_000.0 {
        10.0 // Mid cap FDV < $10M
    } else {
        0.0
    };
    score += early_stage_score;
    components.push(("early_stage", early_stage_score));

    // 2. Momentum Score (45 pts max)
    let price_change = &attrs.base_token_price_change;
    let change_m5 = price_change.as_ref()
        .and_then(|p| p.get("m5"))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    let change_h1 = price_change.as_ref()
        .and_then(|p| p.get("h1"))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);

    let momentum_score = if change_m5 > 0.0 && change_m5 <= 15.0 {
        (change_m5 / 15.0) * 45.0 * 0.6 + // 5m component (60%)
        if change_h1 > 5.0 { 15.0 } else { 0.0 } // Acceleration bonus
    } else if change_m5 > 15.0 && change_m5 <= 30.0 {
        27.0 + // Max 5m component
        ((change_m5 - 15.0) / 15.0) * 18.0 // 1h component (40%)
    } else {
        0.0
    };
    score += momentum_score.min(45.0);
    components.push(("momentum", momentum_score.min(45.0)));

    // 3. Volume/Liquidity Ratio (35 pts max)
    let reserve_usd = attrs.reserve_in_usd.parse::<f64>().unwrap_or(0.0);
    let volume_h24 = attrs.volume_usd.as_ref()
        .and_then(|v| v.get("h24"))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);

    let volume_liquidity_ratio = if reserve_usd > 0.0 {
        volume_h24 / reserve_usd
    } else {
        0.0
    };

    let volume_score = if volume_liquidity_ratio > 5.0 {
        35.0 // Very high ratio (>5)
    } else if volume_liquidity_ratio > 2.0 {
        20.0 // High ratio (>2)
    } else {
        volume_liquidity_ratio * 10.0 // Linear below 2
    };
    score += volume_score;
    components.push(("volume_liquidity_ratio", volume_score));

    // 4. Buy Pressure (25 pts max) - from transaction data
    let buy_pressure_score = if let Some(ref txns) = attrs.transactions {
        let h24_buys = txns.get("h24")
            .and_then(|v| v.get("buys"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let h24_sells = txns.get("h24")
            .and_then(|v| v.get("sells"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);

        let buy_ratio = if h24_buys + h24_sells > 0.0 {
            h24_buys / (h24_buys + h24_sells)
        } else {
            0.5
        };

        if buy_ratio > 2.0 {
            25.0 // Ratio > 2.0
        } else if buy_ratio > 1.3 {
            15.0 // Ratio > 1.3
        } else {
            buy_ratio * 11.5 // Linear for lower ratios
        }
    } else {
        0.0
    };
    score += buy_pressure_score;
    components.push(("buy_pressure", buy_pressure_score));

    // 5. Negative Penalties
    let mut penalty = 0.0;

    // Already pumped (5m >30%)
    if change_m5 > 30.0 {
        penalty += 25.0;
    }

    // Dumping (1h <-15%)
    if change_h1 < -15.0 {
        penalty += 20.0;
    }

    // Dead token (24h <-40%)
    let change_h24 = price_change.as_ref()
        .and_then(|p| p.get("h24"))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    if change_h24 < -40.0 {
        penalty += 20.0;
    }

    // Low liquidity (<$15k)
    if reserve_usd < 15_000.0 {
        penalty += 10.0;
    }

    // Sell pressure (buy/sell ratio <0.5)
    if let Some(ref txns) = attrs.transactions {
        let h24_buys = txns.get("h24")
            .and_then(|v| v.get("buys"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let h24_sells = txns.get("h24")
            .and_then(|v| v.get("sells"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if h24_buys + h24_sells > 0.0 && h24_buys / (h24_buys + h24_sells) < 0.5 {
            penalty += 15.0;
        }
    }

    score -= penalty;
    components.push(("penalties", -penalty));

    GeckoScore {
        total_score: score.max(0.0),
        components: components.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        fdv_usd: fdv,
        price_change_m5: change_m5,
        price_change_h1: change_h1,
        price_change_h24: change_h24,
        volume_liquidity_ratio,
        reserve_usd,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeckoScore {
    pub total_score: f64,
    pub components: Vec<(String, f64)>,
    pub fdv_usd: f64,
    pub price_change_m5: f64,
    pub price_change_h1: f64,
    pub price_change_h24: f64,
    pub volume_liquidity_ratio: f64,
    pub reserve_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoredPool {
    pub pool: Pool,
    pub score: GeckoScore,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_pool_with_attrs(attrs: PoolAttributes) -> Pool {
        Pool {
            id: "test-pool".to_string(),
            pool_type: "pool".to_string(),
            attributes: attrs,
            relationships: None,
            detailed_info: None,
        }
    }

    #[test]
    fn test_gecko_score_calculation() {
        let mut price_change = HashMap::new();
        price_change.insert("m5".to_string(), "5.0".to_string());
        price_change.insert("h1".to_string(), "10.0".to_string());
        price_change.insert("h24".to_string(), "15.0".to_string());

        let mut volume = HashMap::new();
        volume.insert("h24".to_string(), "500000".to_string());

        let pool = create_test_pool_with_attrs(PoolAttributes {
            name: "TEST/SOL".to_string(),
            address: "test123".to_string(),
            base_token_price_usd: "1.0".to_string(),
            quote_token_price_usd: "100.0".to_string(),
            base_token_price_native: "0.01".to_string(),
            quote_token_price_native: "1.0".to_string(),
            base_token_price_change: Some(price_change),
            quote_token_price_change: None,
            volume_usd: Some(volume),
            reserve_in_usd: "250000".to_string(), // $250k liquidity
            fdv_usd: Some("500000".to_string()), // $500k FDV (small cap)
            market_cap_usd: Some("500000".to_string()),
            transactions: None,
        });

        let score = calculate_gecko_score(&pool);

        assert!(score.total_score > 50.0, "Should have decent score with good metrics");
        assert_eq!(score.fdv_usd, 500000.0);
        assert_eq!(score.price_change_m5, 5.0);
        assert_eq!(score.price_change_h1, 10.0);
        assert_eq!(score.components.len(), 5); // early_stage, momentum, vol_liq_ratio, buy_pressure, penalties
    }

    #[test]
    fn test_early_stage_bonus_micro_cap() {
        let mut price_change = HashMap::new();
        price_change.insert("m5".to_string(), "2.0".to_string());
        price_change.insert("h1".to_string(), "5.0".to_string());
        price_change.insert("h24".to_string(), "8.0".to_string());

        let pool = create_test_pool_with_attrs(PoolAttributes {
            name: "TEST/SOL".to_string(),
            address: "test123".to_string(),
            base_token_price_usd: "1.0".to_string(),
            quote_token_price_usd: "100.0".to_string(),
            base_token_price_native: "0.01".to_string(),
            quote_token_price_native: "1.0".to_string(),
            base_token_price_change: Some(price_change),
            quote_token_price_change: None,
            volume_usd: None,
            reserve_in_usd: "50000".to_string(),
            fdv_usd: Some("400000".to_string()), // < $500k = micro cap
            market_cap_usd: Some("400000".to_string()),
            transactions: None,
        });

        let score = calculate_gecko_score(&pool);

        let early_stage = score.components.iter()
            .find(|(k, _)| k == "early_stage")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);

        assert_eq!(early_stage, 30.0, "Micro cap should get 30 points");
    }

    #[test]
    fn test_penalty_pumped_token() {
        let mut price_change = HashMap::new();
        price_change.insert("m5".to_string(), "35.0".to_string()); // > 30%
        price_change.insert("h1".to_string(), "50.0".to_string());
        price_change.insert("h24".to_string(), "100.0".to_string());

        let pool = create_test_pool_with_attrs(PoolAttributes {
            name: "TEST/SOL".to_string(),
            address: "test123".to_string(),
            base_token_price_usd: "1.0".to_string(),
            quote_token_price_usd: "100.0".to_string(),
            base_token_price_native: "0.01".to_string(),
            quote_token_price_native: "1.0".to_string(),
            base_token_price_change: Some(price_change),
            quote_token_price_change: None,
            volume_usd: None,
            reserve_in_usd: "100000".to_string(),
            fdv_usd: Some("1000000".to_string()),
            market_cap_usd: Some("1000000".to_string()),
            transactions: None,
        });

        let score = calculate_gecko_score(&pool);

        let penalties = score.components.iter()
            .find(|(k, _)| k == "penalties")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);

        assert!(penalties <= -25.0, "Should have significant penalty for pumped token");
    }
}
