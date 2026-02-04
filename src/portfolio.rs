use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::position::PositionStatus;

/// Simplified position for portfolio tracking
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioPosition {
    pub mint: String,
    pub symbol: String,
    pub amount: f64,
    pub entry_price: f64,
    pub current_price: f64,
    pub total_cost_usd: f64,
    pub strategy: String,
    pub entry_time: String,
    pub high_pnl_pct: f64,
}

impl PortfolioPosition {
    pub fn current_value_usd(&self) -> f64 {
        self.amount * self.current_price
    }

    pub fn pnl_percentage(&self) -> f64 {
        if self.total_cost_usd > 0.0 {
            ((self.current_value_usd() - self.total_cost_usd) / self.total_cost_usd) * 100.0
        } else {
            0.0
        }
    }
}

/// Portfolio state for real-time valuation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioState {
    pub usdc_balance: f64,
    pub sol_balance: f64,
    pub sol_price_usd: f64,
    pub positions: HashMap<String, PortfolioPosition>,
    pub starting_value_usd: f64,
    pub strategy_stats: HashMap<String, StrategyStats>,
    pub last_run: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StrategyStats {
    pub wins: i64,
    pub losses: i64,
    pub total_pnl: f64,
}

impl PortfolioState {
    pub fn new(starting_usd: f64) -> Self {
        Self {
            usdc_balance: starting_usd * 0.85, // 85% USDC
            sol_balance: (starting_usd * 0.15) / 100.0, // 15% SOL at $100
            sol_price_usd: 100.0,
            positions: HashMap::new(),
            starting_value_usd: starting_usd,
            strategy_stats: HashMap::new(),
            last_run: None,
        }
    }

    /// Calculate current total portfolio value
    pub fn total_value_usd(&self) -> f64 {
        let sol_value = self.sol_balance * self.sol_price_usd;
        let positions_value: f64 = self.positions.values()
            .map(|p| p.current_value_usd())
            .sum();
        self.usdc_balance + sol_value + positions_value
    }

    /// Calculate total PnL
    pub fn total_pnl_usd(&self) -> f64 {
        self.total_value_usd() - self.starting_value_usd
    }

    /// Calculate PnL percentage
    pub fn pnl_percentage(&self) -> f64 {
        if self.starting_value_usd > 0.0 {
            (self.total_pnl_usd() / self.starting_value_usd) * 100.0
        } else {
            0.0
        }
    }

    /// Get number of open positions
    pub fn open_position_count(&self) -> usize {
        self.positions.len()
    }
}

/// Real-time portfolio valuation
pub struct PortfolioValuation;

impl PortfolioValuation {
    /// Fetch current SOL price
    pub async fn get_sol_price() -> Result<f64> {
        // Use CoinGecko API for SOL price
        let url = "https://api.coingecko.com/api/v3/simple/price?ids=solana&vs_currencies=usd";
        let response = reqwest::get(url).await
            .context("fetching SOL price from CoinGecko")?;
        
        if !response.status().is_success() {
            return Err(anyhow!("CoinGecko API error: {}", response.status()));
        }
        
        let data: serde_json::Value = response.json().await
            .context("parsing CoinGecko response")?;
        
        let price = data["solana"]["usd"]
            .as_f64()
            .ok_or_else(|| anyhow!("SOL price not found in response"))?;
        
        Ok(price)
    }

    /// Update portfolio with current prices
    pub async fn update_portfolio(state: &mut PortfolioState) -> Result<()> {
        // Update SOL price
        state.sol_price_usd = Self::get_sol_price().await?;
        
        // Update position values
        let client = crate::dexscreener::DexScreenerClient::new()?;
        for (mint, position) in state.positions.iter_mut() {
            // Fetch current token price from DexScreener
            if let Ok(response) = client.search_by_token(mint).await {
                if let Some(pair) = response.pairs.first() {
                    let current_price = pair.price_usd.parse::<f64>().unwrap_or(0.0);
                    position.current_price = current_price;
                    
                    // Update high PnL tracking
                    let pnl = position.pnl_percentage();
                    if pnl > position.high_pnl_pct {
                        position.high_pnl_pct = pnl;
                    }
                }
            }
        }
        
        state.last_run = Some(chrono::Utc::now().to_rfc3339());
        Ok(())
    }
}

/// Position exit automation with take-profit and stop-loss
pub struct PositionExitManager;

impl PositionExitManager {
    /// Check all positions for exit conditions
    pub fn check_exits(
        state: &PortfolioState,
        config: &ExitConfig,
    ) -> Vec<ExitSignal> {
        let mut exits = Vec::new();
        
        for (mint, pos) in &state.positions {
            let current_value = pos.current_value_usd();
            let pnl_pct = pos.pnl_percentage();
            let high_pnl_pct = pos.high_pnl_pct;
            
            // Take profit
            if pnl_pct >= config.take_profit_pct {
                exits.push(ExitSignal {
                    mint: mint.clone(),
                    reason: ExitReason::TakeProfit,
                    pnl_pct,
                    current_value,
                    symbol: pos.symbol.clone(),
                });
            }
            // Trailing stop (activated if ever up > 30%)
            else if high_pnl_pct > 30.0 && pnl_pct < high_pnl_pct - config.trailing_stop_pct {
                exits.push(ExitSignal {
                    mint: mint.clone(),
                    reason: ExitReason::TrailingStop,
                    pnl_pct,
                    current_value,
                    symbol: pos.symbol.clone(),
                });
            }
            // Stop loss
            else if pnl_pct <= config.stop_loss_pct {
                exits.push(ExitSignal {
                    mint: mint.clone(),
                    reason: ExitReason::StopLoss,
                    pnl_pct,
                    current_value,
                    symbol: pos.symbol.clone(),
                });
            }
        }
        
        exits
    }
}

/// Exit configuration
#[derive(Debug, Clone)]
pub struct ExitConfig {
    pub take_profit_pct: f64,
    pub stop_loss_pct: f64,
    pub trailing_stop_pct: f64,
}

impl Default for ExitConfig {
    fn default() -> Self {
        Self {
            take_profit_pct: 50.0,
            stop_loss_pct: -25.0,
            trailing_stop_pct: 15.0,
        }
    }
}

/// Exit signal for a position
#[derive(Debug, Clone, Serialize)]
pub struct ExitSignal {
    pub mint: String,
    pub reason: ExitReason,
    pub pnl_pct: f64,
    pub current_value: f64,
    pub symbol: String,
}

#[derive(Debug, Clone, Serialize)]
pub enum ExitReason {
    TakeProfit,
    TrailingStop,
    StopLoss,
    MomentumDeath,
}

impl std::fmt::Display for ExitReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExitReason::TakeProfit => write!(f, "take_profit"),
            ExitReason::TrailingStop => write!(f, "trailing_stop"),
            ExitReason::StopLoss => write!(f, "stop_loss"),
            ExitReason::MomentumDeath => write!(f, "momentum_death"),
        }
    }
}
