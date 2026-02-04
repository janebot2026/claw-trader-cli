use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use tokio::time::sleep;

use crate::dexscreener::{DexScreenerClient, ScoredToken};
use crate::gecko_terminal::{GeckoTerminalClient, Pool, calculate_gecko_score};

const RATE_LIMIT_DEX: Duration = Duration::from_millis(200); // 5 calls/sec
const RATE_LIMIT_GECKO: Duration = Duration::from_millis(500); // 2 calls/sec
const MIN_LIQUIDITY_USD: f64 = 10_000.0;
const MIN_VOLUME_USD: f64 = 5_000.0;
const MIN_SCORE_THRESHOLD: f64 = 25.0;

/// Enhanced scanner combining multiple data sources with detailed output
pub struct EnhancedScanner {
    dex_client: DexScreenerClient,
    gecko_client: GeckoTerminalClient,
}

impl EnhancedScanner {
    pub fn new() -> Result<Self> {
        Ok(Self {
            dex_client: DexScreenerClient::new()?,
            gecko_client: GeckoTerminalClient::new()?,
        })
    }

    /// Comprehensive scan with detailed output
    pub async fn scan(&self, max_results: usize) -> Result<ScanResult> {
        let start_time = Instant::now();
        let mut result = ScanResult {
            timestamp: chrono::Utc::now().to_rfc3339(),
            scan_duration_ms: 0,
            sources: vec![],
            opportunities: vec![],
            summary: ScanSummary {
                total_scanned: 0,
                valid_tokens: 0,
                top_score: 0.0,
            },
        };

        let mut seen_tokens: HashSet<String> = HashSet::new();

        // 1. DexScreener Boosted Tokens
        println!("  🔍 Scanning DexScreener boosted tokens...");
        match self.scan_dexscreener_boosted(&mut seen_tokens).await {
            Ok(tokens) => {
                result.sources.push(ScanSource {
                    name: "dexscreener-boosted".to_string(),
                    tokens_found: tokens.len(),
                    status: "success".to_string(),
                    error: None,
                });
                for token in tokens {
                    if let Some(opp) = self.score_token(&token).await {
                        result.opportunities.push(opp);
                    }
                }
            }
            Err(e) => {
                result.sources.push(ScanSource {
                    name: "dexscreener-boosted".to_string(),
                    tokens_found: 0,
                    status: "error".to_string(),
                    error: Some(e.to_string()),
                });
            }
        }

        sleep(RATE_LIMIT_GECKO).await;

        // 2. GeckoTerminal Trending
        println!("  🔍 Scanning GeckoTerminal trending pools...");
        match self.scan_gecko_trending(&mut seen_tokens).await {
            Ok(pools) => {
                result.sources.push(ScanSource {
                    name: "geckoterminal-trending".to_string(),
                    tokens_found: pools.len(),
                    status: "success".to_string(),
                    error: None,
                });
                for pool in pools {
                    if let Some(opp) = self.score_gecko_pool(&pool) {
                        result.opportunities.push(opp);
                    }
                }
            }
            Err(e) => {
                result.sources.push(ScanSource {
                    name: "geckoterminal-trending".to_string(),
                    tokens_found: 0,
                    status: "error".to_string(),
                    error: Some(e.to_string()),
                });
            }
        }

        sleep(RATE_LIMIT_GECKO).await;

        // 3. GeckoTerminal New Pools
        println!("  🔍 Scanning GeckoTerminal new pools...");
        match self.scan_gecko_new_pools(&mut seen_tokens).await {
            Ok(pools) => {
                result.sources.push(ScanSource {
                    name: "geckoterminal-new".to_string(),
                    tokens_found: pools.len(),
                    status: "success".to_string(),
                    error: None,
                });
                for pool in pools {
                    if let Some(opp) = self.score_gecko_pool(&pool) {
                        result.opportunities.push(opp);
                    }
                }
            }
            Err(e) => {
                result.sources.push(ScanSource {
                    name: "geckoterminal-new".to_string(),
                    tokens_found: 0,
                    status: "error".to_string(),
                    error: Some(e.to_string()),
                });
            }
        }

        // Deduplicate and sort
        result.opportunities.sort_by(|a, b| b.score.total_score.partial_cmp(&a.score.total_score).unwrap());
        result.opportunities.truncate(max_results);

        // Update summary
        result.summary.total_scanned = seen_tokens.len();
        result.summary.valid_tokens = result.opportunities.len();
        result.summary.top_score = result.opportunities.first().map(|o| o.score.total_score).unwrap_or(0.0);
        result.scan_duration_ms = start_time.elapsed().as_millis() as u64;

        Ok(result)
    }

    async fn scan_dexscreener_boosted(&self, seen: &mut HashSet<String>) -> Result<Vec<String>> {
        let boosted = self.dex_client.get_boosted_tokens().await?;
        let sol_tokens: Vec<String> = boosted
            .into_iter()
            .filter(|t| t.chain_id == "solana")
            .map(|t| {
                seen.insert(t.token_address.clone());
                t.token_address
            })
            .collect();
        
        println!("    Found {} boosted tokens", sol_tokens.len());
        Ok(sol_tokens)
    }

    async fn scan_gecko_trending(&self, seen: &mut HashSet<String>) -> Result<Vec<Pool>> {
        let pools = self.gecko_client.get_trending_pools(15).await?;
        let unique: Vec<Pool> = pools
            .into_iter()
            .filter(|p| {
                let token_addr = extract_token_address(p);
                if token_addr.is_empty() || seen.contains(&token_addr) {
                    false
                } else {
                    seen.insert(token_addr);
                    true
                }
            })
            .collect();
        
        println!("    Found {} trending pools", unique.len());
        Ok(unique)
    }

    async fn scan_gecko_new_pools(&self, seen: &mut HashSet<String>) -> Result<Vec<Pool>> {
        let pools = self.gecko_client.get_new_pools(20).await?;
        let filtered: Vec<Pool> = pools
            .into_iter()
            .filter(|p| {
                let attrs = &p.attributes;
                let liq = attrs.reserve_in_usd.parse::<f64>().unwrap_or(0.0);

                // Filter: good liquidity only
                if liq < MIN_LIQUIDITY_USD {
                    return false;
                }

                let token_addr = extract_token_address(p);
                if token_addr.is_empty() || seen.contains(&token_addr) {
                    false
                } else {
                    seen.insert(token_addr);
                    true
                }
            })
            .collect();

        println!("    Found {} new pools (filtered)", filtered.len());
        Ok(filtered)
    }

    async fn score_token(&self, token_address: &str) -> Option<Opportunity> {
        // Fetch detailed info from DexScreener
        match self.dex_client.search_by_token(token_address).await {
            Ok(response) => {
                if let Some(pair) = response.pairs.first() {
                    let liq = pair.liquidity.usd.parse::<f64>().unwrap_or(0.0);
                    let vol = pair.volume.h24.parse::<f64>().unwrap_or(0.0);
                    
                    // Filter minimum requirements
                    if liq < MIN_LIQUIDITY_USD || (vol < MIN_VOLUME_USD && liq < 50_000.0) {
                        return None;
                    }
                    
                    let score = crate::dexscreener::calculate_enhanced_momentum_score(pair);

                    if score.total_score >= MIN_SCORE_THRESHOLD {
                        return Some(Opportunity {
                            mint: token_address.to_string(),
                            symbol: pair.base_token.symbol.clone(),
                            name: pair.base_token.name.clone(),
                            price_usd: pair.price_usd.parse::<f64>().unwrap_or(0.0),
                            score: score.clone(),
                            liquidity_usd: liq,
                            volume_24h: vol,
                            price_change_5m: score.price_change_m5,
                            price_change_1h: pair.price_change.h1.parse::<f64>().unwrap_or(0.0),
                            price_change_24h: score.price_change_h24,
                            fdv_usd: liq * 2.0, // Approximation
                            dexscreener_url: format!("https://dexscreener.com/solana/{}", pair.pair_id),
                            source: "dexscreener".to_string(),
                        });
                    }
                }
                None
            }
            Err(_) => None,
        }
    }

    fn score_gecko_pool(&self, pool: &Pool) -> Option<Opportunity> {
        let score = calculate_gecko_score(pool);
        
        if score.total_score >= MIN_SCORE_THRESHOLD {
            let attrs = &pool.attributes;
            let token_addr = extract_token_address(pool);
            
            return Some(Opportunity {
                mint: token_addr,
                symbol: attrs.name.split('/').next().unwrap_or("UNKNOWN").to_string(),
                name: attrs.name.clone(),
                price_usd: attrs.base_token_price_usd.parse::<f64>().unwrap_or(0.0),
                score: crate::dexscreener::MomentumScore {
                    total_score: score.total_score,
                    components: score.components.clone(),
                    price_change_m5: score.price_change_m5,
                    price_change_h24: score.price_change_h24,
                    volume_h24: score.reserve_usd * score.volume_liquidity_ratio,
                    liquidity_usd: score.reserve_usd,
                },
                liquidity_usd: score.reserve_usd,
                volume_24h: score.reserve_usd * score.volume_liquidity_ratio,
                price_change_5m: score.price_change_m5,
                price_change_1h: score.price_change_h1,
                price_change_24h: score.price_change_h24,
                fdv_usd: score.fdv_usd,
                dexscreener_url: format!("https://geckoterminal.com/solana/pools/{}", pool.id),
                source: "geckoterminal".to_string(),
            });
        }
        
        None
    }
}

/// Scan result with detailed information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub timestamp: String,
    pub scan_duration_ms: u64,
    pub sources: Vec<ScanSource>,
    pub opportunities: Vec<Opportunity>,
    pub summary: ScanSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSource {
    pub name: String,
    pub tokens_found: usize,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSummary {
    pub total_scanned: usize,
    pub valid_tokens: usize,
    pub top_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Opportunity {
    pub mint: String,
    pub symbol: String,
    pub name: String,
    pub price_usd: f64,
    pub score: crate::dexscreener::MomentumScore,
    pub liquidity_usd: f64,
    pub volume_24h: f64,
    pub price_change_5m: f64,
    pub price_change_1h: f64,
    pub price_change_24h: f64,
    pub fdv_usd: f64,
    pub dexscreener_url: String,
    pub source: String,
}

fn extract_token_address(pool: &Pool) -> String {
    pool.relationships
        .as_ref()
        .and_then(|r| r.base_token.data.id.split('_').last())
        .unwrap_or("")
        .to_string()
}
