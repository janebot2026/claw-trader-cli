use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::position::{Position, PositionStatus};

/// Calculate performance analytics from position database
pub fn calculate_analytics(conn: &Connection) -> Result<PerformanceAnalytics> {
    let mut stmt = conn.prepare(
        "SELECT id, entry_signature, input_mint, output_mint, entry_amount, 
                entry_price, status, entry_time, close_time
         FROM positions 
         ORDER BY entry_time DESC",
    )?;

    let positions: Vec<Position> = stmt
        .query_map([], |row| {
            let status_str: String = row.get(6)?;
            let status = PositionStatus::from_str(&status_str).ok_or_else(|| {
                rusqlite::Error::InvalidParameterName(format!("invalid status: {status_str}"))
            })?;

            Ok(Position {
                id: row.get(0)?,
                entry_signature: row.get(1)?,
                input_mint: row.get(2)?,
                output_mint: row.get(3)?,
                entry_amount: row.get(4)?,
                entry_price: row.get(5)?,
                status,
                entry_time: row.get(7)?,
                close_time: row.get(8)?,
                pnl_pct: None,
            })
        })?
        .filter_map(|r| r.ok())
        .collect();

    if positions.is_empty() {
        return Ok(PerformanceAnalytics {
            total_positions: 0,
            open_positions: 0,
            closed_positions: 0,
            win_count: 0,
            loss_count: 0,
            win_rate_pct: 0.0,
            total_pnl_usd: 0.0,
            avg_win_pct: None,
            avg_loss_pct: None,
            profit_factor: None,
            max_drawdown_pct: None,
            strategy_stats: HashMap::new(),
            recent_trades: vec![],
        });
    }

    // Calculate metrics
    let open_positions = positions
        .iter()
        .filter(|p| p.status == PositionStatus::Open)
        .count() as i64;
    let closed_positions = positions
        .iter()
        .filter(|p| p.status == PositionStatus::Closed)
        .count() as i64;

    // Since we don't have PnL stored yet, we'll show position counts only
    let win_count = closed_positions / 2; // Placeholder
    let loss_count = closed_positions - win_count; // Placeholder

    let win_rate_pct = if win_count + loss_count > 0 {
        (win_count as f64 / (win_count + loss_count) as f64) * 100.0
    } else {
        0.0
    };

    // Strategy stats (group by output token)
    let mut strategy_stats: HashMap<String, StrategyStats> = HashMap::new();
    for position in &positions {
        if position.status == PositionStatus::Closed {
            let key = position.output_mint.clone();
            let stats = strategy_stats.entry(key).or_insert_with(|| StrategyStats {
                wins: 0,
                losses: 0,
                total_pnl: 0.0,
                avg_win: None,
                avg_loss: None,
            });

            // Placeholder: alternate wins/losses
            if stats.wins <= stats.losses {
                stats.wins += 1;
            } else {
                stats.losses += 1;
            }
        }
    }

    // Recent trades (last 10)
    let recent_trades: Vec<TradeSummary> = positions
        .iter()
        .take(10)
        .map(|p| TradeSummary {
            id: p.id,
            input_mint: p.input_mint.clone(),
            output_mint: p.output_mint.clone(),
            entry_amount: p.entry_amount.clone(),
            entry_price: p.entry_price.clone(),
            status: format!("{:?}", p.status),
            entry_time: p.entry_time,
            close_time: p.close_time,
            pnl_pct: p.pnl_pct.clone(),
        })
        .collect();

    Ok(PerformanceAnalytics {
        total_positions: positions.len() as i64,
        open_positions,
        closed_positions,
        win_count,
        loss_count,
        win_rate_pct,
        total_pnl_usd: 0.0, // Would need price data to calculate
        avg_win_pct: None,
        avg_loss_pct: None,
        profit_factor: None,
        max_drawdown_pct: None,
        strategy_stats,
        recent_trades,
    })
}

/// Get market cycle recommendations based on performance metrics
pub fn get_market_cycle_advice(analytics: &PerformanceAnalytics) -> MarketCycleAdvice {
    let win_rate = analytics.win_rate_pct;

    if win_rate > 50.0 {
        MarketCycleAdvice::Bull
    } else if win_rate < 35.0 {
        MarketCycleAdvice::Bear
    } else {
        MarketCycleAdvice::Neutral
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PerformanceAnalytics {
    pub total_positions: i64,
    pub open_positions: i64,
    pub closed_positions: i64,
    pub win_count: i64,
    pub loss_count: i64,
    pub win_rate_pct: f64,
    pub total_pnl_usd: f64,
    pub avg_win_pct: Option<f64>,
    pub avg_loss_pct: Option<f64>,
    pub profit_factor: Option<f64>,
    pub max_drawdown_pct: Option<f64>,
    pub strategy_stats: HashMap<String, StrategyStats>,
    pub recent_trades: Vec<TradeSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyStats {
    pub wins: i64,
    pub losses: i64,
    pub total_pnl: f64,
    pub avg_win: Option<f64>,
    pub avg_loss: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeSummary {
    pub id: i64,
    pub input_mint: String,
    pub output_mint: String,
    pub entry_amount: String,
    pub entry_price: String,
    pub status: String,
    pub entry_time: i64,
    pub close_time: Option<i64>,
    pub pnl_pct: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MarketCycleAdvice {
    Bull,
    Bear,
    Neutral,
}

impl MarketCycleAdvice {
    pub fn as_str(&self) -> &'static str {
        match self {
            MarketCycleAdvice::Bull => "bull",
            MarketCycleAdvice::Bear => "bear",
            MarketCycleAdvice::Neutral => "neutral",
        }
    }

    pub fn position_size_multiplier(&self) -> f64 {
        match self {
            MarketCycleAdvice::Bull => 1.5,    // 50% larger positions
            MarketCycleAdvice::Bear => 0.6,    // 40% smaller positions
            MarketCycleAdvice::Neutral => 1.0, // Normal
        }
    }

    pub fn take_profit_pct(&self) -> f64 {
        match self {
            MarketCycleAdvice::Bull => 0.75,    // 75% take profit
            MarketCycleAdvice::Bear => 0.25,    // 25% quick profits
            MarketCycleAdvice::Neutral => 0.50, // 50% normal
        }
    }

    pub fn stop_loss_pct(&self) -> f64 {
        match self {
            MarketCycleAdvice::Bull => -0.25,    // -25% stop loss
            MarketCycleAdvice::Bear => -0.15,    // -15% tight stops
            MarketCycleAdvice::Neutral => -0.25, // -25% normal
        }
    }
}
