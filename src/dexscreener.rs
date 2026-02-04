use anyhow::{anyhow, Context, Result};
use reqwest;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::sleep;

const DEXSCREENER_BASE_URL: &str = "https://api.dexscreener.com/latest/dex";
const DEXSCREENER_TOKEN_BOOSTS_URL: &str = "https://api.dexscreener.com/token-boosts/latest/v1";

/// Minimum delay between requests in milliseconds (5 calls/second = 200ms)
const DEFAULT_MIN_DELAY_MS: u64 = 200;

/// DexScreener API client for token discovery and price data
#[derive(Clone)]
pub struct DexScreenerClient {
    http: reqwest::Client,
    /// Tracks the last request time for rate limiting
    last_request_time: Arc<Mutex<Option<Instant>>>,
}

impl DexScreenerClient {
    pub fn new() -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("jup-cli/0.1.0")
            .build()
            .context("building DexScreener HTTP client")?;

        Ok(Self {
            http,
            last_request_time: Arc::new(Mutex::new(None)),
        })
    }

    /// Wait for rate limit if needed before making a request.
    /// Ensures at least `min_delay_ms` milliseconds between consecutive requests.
    async fn rate_limited_request(&self, min_delay_ms: u64) {
        let mut last_request = self.last_request_time.lock().unwrap();

        if let Some(last_time) = *last_request {
            let elapsed = last_time.elapsed();
            let min_delay = Duration::from_millis(min_delay_ms);

            if elapsed < min_delay {
                let sleep_duration = min_delay - elapsed;
                // Release the lock before sleeping to avoid blocking other operations
                drop(last_request);
                sleep(sleep_duration).await;
                // Re-acquire lock to update the time
                last_request = self.last_request_time.lock().unwrap();
            }
        }

        // Update the last request time
        *last_request = Some(Instant::now());
    }

    /// Search for token pairs by token address
    pub async fn search_by_token(&self, token_address: &str) -> Result<TokenSearchResponse> {
        self.rate_limited_request(DEFAULT_MIN_DELAY_MS).await;

        let url = format!("{}/tokens/{}", DEXSCREENER_BASE_URL, token_address);

        let response = self.http.get(&url).send().await
            .context("DexScreener API request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("DexScreener API error {}: {}", status, body));
        }

        let data: TokenSearchResponse = response.json().await
            .context("parsing DexScreener response")?;

        Ok(data)
    }

    /// Get trending pairs on Solana
    pub async fn get_trending_solana(&self, limit: usize) -> Result<Vec<ScoredToken>> {
        // DexScreener doesn't have a direct "trending" endpoint, so we'll use
        // search with common token patterns and calculate momentum scores
        let popular_tokens = vec![
            "So11111111111111111111111111111111111111112", // SOL
            "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", // USDC
        ];

        let mut all_pairs = Vec::new();

        for token in popular_tokens {
            match self.search_by_token(token).await {
                Ok(response) => {
                    for pair in response.pairs {
                        all_pairs.push(pair);
                    }
                }
                Err(e) => {
                    eprintln!("Warning: Failed to fetch {}: {}", token, e);
                }
            }
        }

        // Calculate momentum scores and sort
        let mut scored: Vec<ScoredToken> = all_pairs
            .into_iter()
            .filter_map(|pair| {
                let score = calculate_enhanced_momentum_score(&pair);
                if score.total_score > 0.0 {
                    Some(ScoredToken { pair, score })
                } else {
                    None
                }
            })
            .collect();

        // Sort by total score descending
        scored.sort_by(|a, b| b.score.total_score.partial_cmp(&a.score.total_score).unwrap());

        // Limit results
        scored.truncate(limit);

        Ok(scored)
    }

    /// Get detailed pair information
    pub async fn get_pair(&self, chain_id: &str, pair_id: &str) -> Result<PairDetails> {
        self.rate_limited_request(DEFAULT_MIN_DELAY_MS).await;

        let url = format!("{}/pairs/{}/{}", DEXSCREENER_BASE_URL, chain_id, pair_id);

        let response = self.http.get(&url).send().await
            .context("DexScreener pair request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("DexScreener API error {}: {}", status, body));
        }

        let data: PairDetails = response.json().await
            .context("parsing pair details")?;

        Ok(data)
    }

    /// Fetch the latest boosted tokens from DexScreener API.
    /// Returns tokens filtered for the Solana chain only.
    pub async fn get_boosted_tokens(&self) -> Result<Vec<BoostedToken>> {
        self.rate_limited_request(DEFAULT_MIN_DELAY_MS).await;

        let response = self.http
            .get(DEXSCREENER_TOKEN_BOOSTS_URL)
            .send()
            .await
            .context("DexScreener token-boosts request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("DexScreener API error {}: {}", status, body));
        }

        let tokens: Vec<BoostedToken> = response
            .json()
            .await
            .context("parsing token-boosts response")?;

        // Filter for Solana chain only
        let solana_tokens: Vec<BoostedToken> = tokens
            .into_iter()
            .filter(|token| token.chain_id == "solana")
            .collect();

        Ok(solana_tokens)
    }
}

/// Represents a boosted token from the DexScreener token-boosts API.
/// Boosted tokens are tokens that have paid for promotion/visibility.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoostedToken {
    /// Token contract address
    #[serde(rename = "tokenAddress")]
    pub token_address: String,
    /// Token name
    #[serde(rename = "name")]
    pub name: String,
    /// Token symbol/ticker
    #[serde(rename = "symbol")]
    pub symbol: String,
    /// Chain identifier (e.g., "solana", "ethereum")
    #[serde(rename = "chainId")]
    pub chain_id: String,
    /// Amount paid for the boost (in USD or token units, depending on implementation)
    #[serde(rename = "amount")]
    pub amount: f64,
    /// Total amount paid for all boosts for this token
    #[serde(rename = "totalAmount")]
    pub total_amount: f64,
    /// Unix timestamp when the boost was created
    #[serde(rename = "date")]
    pub date: u64,
}

/// Calculate momentum score for a trading pair
fn calculate_momentum_score(pair: &Pair) -> MomentumScore {
    let mut score = 0.0;
    let mut components = Vec::new();

    // 1. Price change component (higher is better, up to 30 points)
    let price_change_m5 = pair.price_change.m5.parse::<f64>().unwrap_or(0.0);
    let price_change_h1 = pair.price_change.h1.parse::<f64>().unwrap_or(0.0);
    let price_change_h6 = pair.price_change.h6.parse::<f64>().unwrap_or(0.0);
    let price_change_h24 = pair.price_change.h24.parse::<f64>().unwrap_or(0.0);

    // Prefer positive but moderate momentum (avoid extreme pumps)
    let avg_change = (price_change_m5 + price_change_h1 + price_change_h6 + price_change_h24) / 4.0;
    let change_score = if avg_change > 5.0 && avg_change < 50.0 {
        (avg_change / 50.0) * 30.0 // Up to 30 points
    } else if avg_change >= 50.0 {
        30.0 - ((avg_change - 50.0) / 100.0) * 10.0 // Penalize extreme pumps slightly
    } else {
        avg_change.max(0.0) * 2.0
    };
    score += change_score;
    components.push(("price_momentum", change_score));

    // 2. Volume component (higher is better, up to 25 points)
    let volume_h24 = pair.volume.h24.parse::<f64>().unwrap_or(0.0);
    let volume_score = if volume_h24 > 100000.0 {
        // $100k+ volume
        25.0
    } else if volume_h24 > 50000.0 {
        20.0
    } else if volume_h24 > 10000.0 {
        15.0
    } else if volume_h24 > 1000.0 {
        10.0
    } else {
        (volume_h24 / 1000.0) * 10.0
    };
    score += volume_score;
    components.push(("volume", volume_score));

    // 3. Liquidity component (higher is better, up to 25 points)
    let liquidity_usd = pair.liquidity.usd.parse::<f64>().unwrap_or(0.0);
    let liquidity_score = if liquidity_usd > 500000.0 {
        // $500k+ liquidity
        25.0
    } else if liquidity_usd > 100000.0 {
        20.0
    } else if liquidity_usd > 50000.0 {
        15.0
    } else if liquidity_usd > 10000.0 {
        10.0
    } else {
        (liquidity_usd / 10000.0) * 10.0
    };
    score += liquidity_score;
    components.push(("liquidity", liquidity_score));

    // 4. Buy/sell ratio component (up to 20 points)
    let tx_m24_buys = pair.txns.h24.buys.parse::<f64>().unwrap_or(0.0);
    let tx_m24_sells = pair.txns.h24.sells.parse::<f64>().unwrap_or(0.0);
    let buy_ratio = if tx_m24_buys + tx_m24_sells > 0.0 {
        tx_m24_buys / (tx_m24_buys + tx_m24_sells)
    } else {
        0.5
    };
    let buy_pressure_score = buy_ratio * 20.0;
    score += buy_pressure_score;
    components.push(("buy_pressure", buy_pressure_score));

    MomentumScore {
        total_score: score,
        components: components
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        price_change_m5,
        price_change_h24,
        volume_h24,
        liquidity_usd,
    }
}

/// Enhanced momentum score calculation with OpenClaw-style scoring
///
/// Scoring breakdown:
/// - Early Stage Bonus: max 30 pts
/// - Enhanced Momentum: max 45 pts  
/// - Volume/Liquidity Ratio: max 35 pts
/// - Buy Pressure: max 25 pts
/// - Penalties: various negative points
/// Maximum theoretical score: 135 pts (before penalties)
pub fn calculate_enhanced_momentum_score(pair: &Pair) -> MomentumScore {
    let mut score = 0.0;
    let mut components = Vec::new();

    // Parse all required values
    let price_change_m5 = pair.price_change.m5.parse::<f64>().unwrap_or(0.0);
    let price_change_h1 = pair.price_change.h1.parse::<f64>().unwrap_or(0.0);
    let price_change_h6 = pair.price_change.h6.parse::<f64>().unwrap_or(0.0);
    let price_change_h24 = pair.price_change.h24.parse::<f64>().unwrap_or(0.0);

    let volume_h24 = pair.volume.h24.parse::<f64>().unwrap_or(0.0);
    let liquidity_usd = pair.liquidity.usd.parse::<f64>().unwrap_or(0.0);
    let fdv = liquidity_usd * 2.0; // FDV ≈ 2x liquidity for typical pairs

    let tx_m24_buys = pair.txns.h24.buys.parse::<f64>().unwrap_or(0.0);
    let tx_m24_sells = pair.txns.h24.sells.parse::<f64>().unwrap_or(0.0);
    let buy_sell_ratio = if tx_m24_sells > 0.0 {
        tx_m24_buys / tx_m24_sells
    } else if tx_m24_buys > 0.0 {
        2.0 // All buys, no sells
    } else {
        1.0 // No activity
    };

    // 1. Early Stage Bonus (max 30 pts)
    let early_stage_bonus = if fdv < 500_000.0 {
        30.0
    } else if fdv < 2_000_000.0 {
        20.0
    } else if fdv < 10_000_000.0 {
        10.0
    } else {
        0.0
    };
    score += early_stage_bonus;
    components.push(("early_stage_bonus", early_stage_bonus));

    // 2. Enhanced Momentum (max 45 pts)
    // 5m rise up to 15% = max 15 pts (1 pt per %)
    let momentum_5m = (price_change_m5.clamp(0.0, 15.0)) as f64;

    // Hourly momentum up to 30% = max 30 pts
    let hourly_momentum = ((price_change_h1 + price_change_h6) / 2.0).clamp(0.0, 30.0);

    // Acceleration bonus: if 5m > 1h average momentum
    let avg_hourly = (price_change_h1 / 12.0 + price_change_h6 / 72.0) / 2.0; // per 5min rate
    let acceleration_bonus = if price_change_m5 > avg_hourly && price_change_m5 > 0.0 {
        ((price_change_m5 - avg_hourly).min(5.0)) as f64 // Max 5 pts for acceleration
    } else {
        0.0
    };

    let momentum_score = (momentum_5m + hourly_momentum + acceleration_bonus).min(45.0);
    score += momentum_score;
    components.push(("enhanced_momentum", momentum_score));

    // 3. Volume/Liquidity Ratio (max 35 pts)
    let vol_liq_ratio = if liquidity_usd > 0.0 {
        volume_h24 / liquidity_usd
    } else {
        0.0
    };
    let vol_liq_score = if vol_liq_ratio > 5.0 {
        35.0
    } else if vol_liq_ratio > 2.0 {
        20.0
    } else if vol_liq_ratio > 1.0 {
        10.0
    } else {
        (vol_liq_ratio * 10.0).max(0.0)
    };
    score += vol_liq_score;
    components.push(("volume_liquidity_ratio", vol_liq_score));

    // 4. Buy Pressure (max 25 pts)
    let buy_pressure_score = if buy_sell_ratio > 2.0 {
        25.0
    } else if buy_sell_ratio > 1.3 {
        15.0
    } else if buy_sell_ratio > 1.0 {
        5.0 + (buy_sell_ratio - 1.0) * 33.3 // Linear from 5 to 15
    } else {
        0.0
    };
    score += buy_pressure_score;
    components.push(("buy_pressure", buy_pressure_score));

    // 5. Penalties (negative points)
    let mut penalties = 0.0;

    // 5m > 30% = -25 pts (suspicious pump)
    if price_change_m5 > 30.0 {
        penalties -= 25.0;
        components.push(("penalty_extreme_5m_pump", -25.0));
    }

    // 1h < -15% = -20 pts (strong downtrend)
    if price_change_h1 < -15.0 {
        penalties -= 20.0;
        components.push(("penalty_hourly_downtrend", -20.0));
    }

    // 24h < -40% = -20 pts (major selloff)
    if price_change_h24 < -40.0 {
        penalties -= 20.0;
        components.push(("penalty_daily_selloff", -20.0));
    }

    // Liquidity < $15k = -10 pts (low liquidity risk)
    if liquidity_usd < 15_000.0 {
        penalties -= 10.0;
        components.push(("penalty_low_liquidity", -10.0));
    }

    // Buy/sell ratio < 0.5 = -15 pts (strong selling pressure)
    if buy_sell_ratio < 0.5 {
        penalties -= 15.0;
        components.push(("penalty_selling_pressure", -15.0));
    }

    score += penalties;

    // Ensure score doesn't go below 0
    let final_score = score.max(0.0);

    MomentumScore {
        total_score: final_score,
        components: components
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        price_change_m5,
        price_change_h24,
        volume_h24,
        liquidity_usd,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MomentumScore {
    pub total_score: f64,
    pub components: Vec<(String, f64)>,
    pub price_change_m5: f64,
    pub price_change_h24: f64,
    pub volume_h24: f64,
    pub liquidity_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoredToken {
    pub pair: Pair,
    pub score: MomentumScore,
}

// API Response Types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSearchResponse {
    #[serde(rename = "schemaVersion")]
    pub schema_version: String,
    pub pairs: Vec<Pair>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pair {
    #[serde(rename = "schemaVersion")]
    pub schema_version: String,
    #[serde(rename = "pairId")]
    pub pair_id: String,
    #[serde(rename = "dexId")]
    pub dex_id: String,
    pub url: String,
    #[serde(rename = "chainId")]
    pub chain_id: String,
    #[serde(rename = "baseToken")]
    pub base_token: Token,
    #[serde(rename = "quoteToken")]
    pub quote_token: Token,
    pub price_native: String,
    pub price_usd: String,
    pub volume: Volume,
    #[serde(rename = "priceChange")]
    pub price_change: PriceChange,
    pub liquidity: Liquidity,
    pub txns: Transactions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub address: String,
    pub name: String,
    pub symbol: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Volume {
    pub h24: String,
    pub h6: String,
    pub h1: String,
    pub m5: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceChange {
    pub m5: String,
    pub h1: String,
    pub h6: String,
    pub h24: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Liquidity {
    pub usd: String,
    pub base: String,
    pub quote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transactions {
    pub m5: TxnStats,
    pub m15: TxnStats,
    pub h24: TxnStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxnStats {
    pub buys: String,
    pub sells: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairDetails {
    #[serde(rename = "schemaVersion")]
    pub schema_version: String,
    pub pairs: Vec<Pair>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_momentum_score_calculation() {
        let pair = Pair {
            schema_version: "1.0.0".to_string(),
            pair_id: "test".to_string(),
            dex_id: "raydium".to_string(),
            url: "".to_string(),
            chain_id: "solana".to_string(),
            base_token: Token {
                address: "test".to_string(),
                name: "Test".to_string(),
                symbol: "TEST".to_string(),
            },
            quote_token: Token {
                address: "usdc".to_string(),
                name: "USDC".to_string(),
                symbol: "USDC".to_string(),
            },
            price_native: "100".to_string(),
            price_usd: "100".to_string(),
            volume: Volume {
                h24: "150000".to_string(), // $150k volume - good
                h6: "50000".to_string(),
                h1: "10000".to_string(),
                m5: "1000".to_string(),
            },
            price_change: PriceChange {
                m5: "2.5".to_string(),
                h1: "10.0".to_string(), // 10% up - good
                h6: "15.0".to_string(),
                h24: "25.0".to_string(),
            },
            liquidity: Liquidity {
                usd: "200000".to_string(), // $200k liquidity
                base: "1000".to_string(),
                quote: "200000".to_string(),
            },
            txns: Transactions {
                m5: TxnStats {
                    buys: "10".to_string(),
                    sells: "5".to_string(),
                },
                m15: TxnStats {
                    buys: "30".to_string(),
                    sells: "15".to_string(),
                },
                h24: TxnStats {
                    buys: "150".to_string(),
                    sells: "100".to_string(),
                },
            },
        };

        let score = calculate_momentum_score(&pair);

        assert!(
            score.total_score > 50.0,
            "Should have decent score with good metrics"
        );
        assert!(score.volume_h24 == 150000.0);
        assert!(score.liquidity_usd == 200000.0);
        assert_eq!(score.components.len(), 4);
    }

    fn create_test_pair(
        fdv: f64,
        change_m5: f64,
        change_h1: f64,
        change_h6: f64,
        change_h24: f64,
        volume_h24: f64,
        liquidity_usd: f64,
        tx_buys: f64,
        tx_sells: f64,
    ) -> Pair {
        let reserve_multiplier = liquidity_usd / 200000.0;
        Pair {
            schema_version: "1.0.0".to_string(),
            pair_id: "test".to_string(),
            dex_id: "raydium".to_string(),
            url: "".to_string(),
            chain_id: "solana".to_string(),
            base_token: Token {
                address: "test".to_string(),
                name: "Test".to_string(),
                symbol: "TEST".to_string(),
            },
            quote_token: Token {
                address: "usdc".to_string(),
                name: "USDC".to_string(),
                symbol: "USDC".to_string(),
            },
            price_native: "100".to_string(),
            price_usd: "1.0".to_string(),
            volume: Volume {
                h24: volume_h24.to_string(),
                h6: (volume_h24 * 0.3).to_string(),
                h1: (volume_h24 * 0.1).to_string(),
                m5: (volume_h24 * 0.01).to_string(),
            },
            price_change: PriceChange {
                m5: change_m5.to_string(),
                h1: change_h1.to_string(),
                h6: change_h6.to_string(),
                h24: change_h24.to_string(),
            },
            liquidity: Liquidity {
                usd: liquidity_usd.to_string(),
                base: (1000.0 * reserve_multiplier).to_string(),
                quote: liquidity_usd.to_string(),
            },
            txns: Transactions {
                m5: TxnStats {
                    buys: (tx_buys * 0.1).to_string(),
                    sells: (tx_sells * 0.1).to_string(),
                },
                m15: TxnStats {
                    buys: (tx_buys * 0.3).to_string(),
                    sells: (tx_sells * 0.3).to_string(),
                },
                h24: TxnStats {
                    buys: tx_buys.to_string(),
                    sells: tx_sells.to_string(),
                },
            },
        }
    }

    #[test]
    fn test_enhanced_early_stage_bonus_tier1() {
        let pair = create_test_pair(
            400_000.0, // FDV < $500k = +30 pts
            5.0, 10.0, 15.0, 20.0, 500_000.0, 200_000.0, 100.0, 50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let early_stage = score
            .components
            .iter()
            .find(|(k, _)| k == "early_stage_bonus")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(early_stage, 30.0);
    }

    #[test]
    fn test_enhanced_early_stage_bonus_tier2() {
        let pair = create_test_pair(
            1_500_000.0, // FDV < $2M = +20 pts
            5.0,
            10.0,
            15.0,
            20.0,
            500_000.0,
            750_000.0,
            100.0,
            50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let early_stage = score
            .components
            .iter()
            .find(|(k, _)| k == "early_stage_bonus")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(early_stage, 20.0);
    }

    #[test]
    fn test_enhanced_early_stage_bonus_tier3() {
        let pair = create_test_pair(
            5_000_000.0, // FDV < $10M = +10 pts
            5.0,
            10.0,
            15.0,
            20.0,
            500_000.0,
            2_500_000.0,
            100.0,
            50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let early_stage = score
            .components
            .iter()
            .find(|(k, _)| k == "early_stage_bonus")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(early_stage, 10.0);
    }

    #[test]
    fn test_enhanced_volume_liquidity_ratio_high() {
        let pair = create_test_pair(
            400_000.0,
            5.0,
            10.0,
            15.0,
            20.0,
            3_000_000.0, // vol/liq = 15
            200_000.0,
            100.0,
            50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let vol_liq = score
            .components
            .iter()
            .find(|(k, _)| k == "volume_liquidity_ratio")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(vol_liq, 35.0);
    }

    #[test]
    fn test_enhanced_buy_pressure_max() {
        let pair = create_test_pair(
            400_000.0, 5.0, 10.0, 15.0, 20.0, 100_000.0, 200_000.0, 200.0,
            50.0, // buy/sell = 4.0
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let buy_pressure = score
            .components
            .iter()
            .find(|(k, _)| k == "buy_pressure")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(buy_pressure, 25.0);
    }

    #[test]
    fn test_enhanced_penalty_extreme_5m_pump() {
        let pair = create_test_pair(
            400_000.0, 35.0, // > 30% in 5m
            10.0, 15.0, 20.0, 100_000.0, 200_000.0, 100.0, 50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let penalty = score
            .components
            .iter()
            .find(|(k, _)| k == "penalty_extreme_5m_pump")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(penalty, -25.0);
    }

    #[test]
    fn test_enhanced_penalty_hourly_downtrend() {
        let pair = create_test_pair(
            400_000.0, 2.0, -20.0, // < -15% in 1h
            15.0, 20.0, 100_000.0, 200_000.0, 100.0, 50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let penalty = score
            .components
            .iter()
            .find(|(k, _)| k == "penalty_hourly_downtrend")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(penalty, -20.0);
    }

    #[test]
    fn test_enhanced_penalty_daily_selloff() {
        let pair = create_test_pair(
            400_000.0, 2.0, 10.0, 15.0, -50.0, // < -40% in 24h
            100_000.0, 200_000.0, 100.0, 50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let penalty = score
            .components
            .iter()
            .find(|(k, _)| k == "penalty_daily_selloff")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(penalty, -20.0);
    }

    #[test]
    fn test_enhanced_penalty_low_liquidity() {
        let pair = create_test_pair(
            20_000.0, // Low FDV
            5.0, 10.0, 15.0, 20.0, 10_000.0, 10_000.0, // < $15k
            100.0, 50.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let penalty = score
            .components
            .iter()
            .find(|(k, _)| k == "penalty_low_liquidity")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(penalty, -10.0);
    }

    #[test]
    fn test_enhanced_penalty_selling_pressure() {
        let pair = create_test_pair(
            400_000.0, 5.0, 10.0, 15.0, 20.0, 100_000.0, 200_000.0, 40.0,
            100.0, // buy/sell = 0.4 < 0.5
        );

        let score = calculate_enhanced_momentum_score(&pair);
        let penalty = score
            .components
            .iter()
            .find(|(k, _)| k == "penalty_selling_pressure")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert_eq!(penalty, -15.0);
    }

    #[test]
    fn test_enhanced_score_never_negative() {
        let pair = create_test_pair(
            400_000.0, 50.0, -50.0, -50.0, -60.0, 100_000.0, 10_000.0, 10.0, 100.0,
        );

        let score = calculate_enhanced_momentum_score(&pair);
        assert!(score.total_score >= 0.0, "Score should never go below 0");
    }

    #[test]
    fn test_enhanced_ideal_token_high_score() {
        let pair = create_test_pair(
            300_000.0, // FDV < $500k
            12.0,
            20.0,
            30.0,
            50.0,
            1_500_000.0,
            150_000.0,
            200.0,
            50.0, // buy/sell = 4.0
        );

        let score = calculate_enhanced_momentum_score(&pair);
        assert!(
            score.total_score > 100.0,
            "Ideal token should have high score: {}",
            score.total_score
        );
    }

    #[test]
    fn test_boosted_token_deserialization() {
        let json = r#"
        {
            "tokenAddress": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            "name": "USD Coin",
            "symbol": "USDC",
            "chainId": "solana",
            "amount": 1000.0,
            "totalAmount": 5000.0,
            "date": 1704067200
        }
        "#;

        let token: BoostedToken = serde_json::from_str(json).expect("should parse BoostedToken");
        assert_eq!(token.token_address, "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v");
        assert_eq!(token.name, "USD Coin");
        assert_eq!(token.symbol, "USDC");
        assert_eq!(token.chain_id, "solana");
        assert_eq!(token.amount, 1000.0);
        assert_eq!(token.total_amount, 5000.0);
        assert_eq!(token.date, 1704067200);
    }
}
