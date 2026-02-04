#!/bin/bash
# jup-cli Trading Monitor
# Autonomous trading bot using jup-cli
# 
# Usage: ./scripts/monitor.sh [config_file]
# Default config: ~/.config/jup-cli/trading.toml

set -e

# Configuration
CONFIG_FILE="${1:-$HOME/.config/jup-cli/trading.toml}"
JUP_CLI="${JUP_CLI:-./target/release/jup-cli}"
DATA_DIR="${DATA_DIR:-$HOME/.local/share/jup-cli}"
LOG_FILE="${LOG_FILE:-$DATA_DIR/monitor.log}"
POSITIONS_DB="${POSITIONS_DB:-$DATA_DIR/positions.sqlite}"

# Ensure directories exist
mkdir -p "$DATA_DIR"

# Logging function
log() {
    echo "[$(date '+%Y-%m-%d %H:%M:%S')] $1" | tee -a "$LOG_FILE"
}

# Load config or use defaults
load_config() {
    if [ -f "$CONFIG_FILE" ]; then
        log "Loading config from $CONFIG_FILE"
        # Source the TOML config (simplified - in production use proper TOML parser)
        # For now, we'll use environment variables with defaults
    fi
    
    # Default settings
    POSITION_SIZE_USD="${POSITION_SIZE_USD:-10}"
    MAX_POSITIONS="${MAX_POSITIONS:-4}"
    TAKE_PROFIT_PCT="${TAKE_PROFIT_PCT:-50}"
    STOP_LOSS_PCT="${STOP_LOSS_PCT:--25}"
    TRAILING_STOP_PCT="${TRAILING_STOP_PCT:-15}"
    SCAN_INTERVAL_MINUTES="${SCAN_INTERVAL_MINUTES:-5}"
    MIN_LIQUIDITY_USD="${MIN_LIQUIDITY_USD:-10000}"
    MAX_PRICE_IMPACT_PCT="${MAX_PRICE_IMPACT_PCT:-2.0}"
    KEYPAIR="${KEYPAIR:-$HOME/.config/solana/id.json}"
    
    log "Configuration:"
    log "  Position Size: $POSITION_SIZE_USD USD"
    log "  Max Positions: $MAX_POSITIONS"
    log "  Take Profit: $TAKE_PROFIT_PCT%"
    log "  Stop Loss: $STOP_LOSS_PCT%"
    log "  Trailing Stop: $TRAILING_STOP_PCT%"
}

# Get wallet balance
get_balance() {
    local mint="$1"
    local address
    address="$($JUP_CLI --json holdings-native --address "$($JUP_CLI --json price --input-mint So11111111111111111111111111111111111111112 --output-mint EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v --amount 1 | jq -r '.taker // empty' || echo "")" 2>/dev/null || echo ""
    
    if [ -z "$address" ]; then
        log "ERROR: Could not determine wallet address"
        return 1
    fi
    
    $JUP_CLI --json holdings --address "$address" 2>/dev/null | jq -r ".tokens[] | select(.mint == \"$mint\") | .amount" || echo "0"
}

# Calculate momentum score (simplified)
calculate_momentum() {
    local mint="$1"
    local symbol="$2"
    
    log "Analyzing $symbol ($mint)..."
    
    # Get current price vs USDC
    local price_data
    price_data="$($JUP_CLI --json price \
        --input-mint "$mint" \
        --output-mint EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v \
        --amount 1000000000 2>/dev/null || echo "")"
    
    if [ -z "$price_data" ]; then
        log "  ❌ No price data available"
        return 1
    fi
    
    # Check price impact (lower is better)
    local price_impact
    price_impact="$(echo "$price_data" | jq -r '.priceImpactPct // 999')"
    
    if (( $(echo "$price_impact > $MAX_PRICE_IMPACT_PCT" | bc -l) )); then
        log "  ⚠️ High price impact: $price_impact%"
        return 1
    fi
    
    # Simple scoring (in production, use DexScreener API, etc.)
    local score=50
    
    # Bonus for low price impact
    if (( $(echo "$price_impact < 1.0" | bc -l) )); then
        score=$((score + 20))
    fi
    
    # Bonus for low fees
    local fee_bps
    fee_bps="$(echo "$price_data" | jq -r '.feeBps // 100')"
    if [ "$fee_bps" = "69" ]; then
        score=$((score + 15))
    fi
    
    log "  ✅ Momentum score: $score/100 (Impact: ${price_impact}%)"
    echo "$score"
}

# Execute trade
execute_trade() {
    local input_mint="$1"
    local output_mint="$2"
    local amount="$3"
    local symbol="$4"
    
    log "🚀 Executing trade: $symbol"
    log "  From: $input_mint"
    log "  To: $output_mint"
    log "  Amount: $amount"
    
    # Dry run first
    log "  Testing with dry-run..."
    local dry_run_result
    dry_run_result="$($JUP_CLI --json swap \
        --input-mint "$input_mint" \
        --output-mint "$output_mint" \
        --amount "$amount" \
        --keypair "$KEYPAIR" \
        --dry-run 2>/dev/null || echo "")"
    
    if [ -z "$dry_run_result" ]; then
        log "  ❌ Dry-run failed"
        return 1
    fi
    
    local dry_ok
    dry_ok="$(echo "$dry_run_result" | jq -r '.ok // false')"
    if [ "$dry_ok" != "true" ]; then
        log "  ❌ Dry-run unsuccessful"
        return 1
    fi
    
    # Execute real trade
    log "  💰 Executing real trade..."
    local result
    result="$($JUP_CLI --json swap \
        --input-mint "$input_mint" \
        --output-mint "$output_mint" \
        --amount "$amount" \
        --keypair "$KEYPAIR" \
        --confirm 2>/dev/null || echo "")"
    
    if [ -z "$result" ]; then
        log "  ❌ Trade execution failed"
        return 1
    fi
    
    local ok
    ok="$(echo "$result" | jq -r '.ok // false')"
    
    if [ "$ok" = "true" ]; then
        local signature
        signature="$(echo "$result" | jq -r '.result.execute.signature')"
        log "  ✅ Trade successful! Signature: $signature"
        
        # Record position
        record_position "$output_mint" "$amount" "$symbol" "$signature"
        return 0
    else
        log "  ❌ Trade failed"
        return 1
    fi
}

# Record position in database
record_position() {
    local mint="$1"
    local amount="$2"
    local symbol="$3"
    local signature="$4"
    
    local timestamp
    timestamp="$(date +%s)"
    
    # Simple JSON-based storage (in production, use SQLite)
    local position
    position="$(cat <<EOF
{
  "mint": "$mint",
  "symbol": "$symbol",
  "amount": $amount,
  "entry_signature": "$signature",
  "entry_time": $timestamp,
  "take_profit_pct": $TAKE_PROFIT_PCT,
  "stop_loss_pct": $STOP_LOSS_PCT,
  "trailing_stop_pct": $TRAILING_STOP_PCT,
  "status": "open"
}
EOF
)"
    
    echo "$position" >> "$DATA_DIR/positions.jsonl"
    log "  📝 Position recorded"
}

# Check open positions for exit signals
check_positions() {
    log "📊 Checking open positions..."
    
    if [ ! -f "$DATA_DIR/positions.jsonl" ]; then
        log "  No positions to check"
        return
    fi
    
    local position_count
    position_count="$(wc -l < "$DATA_DIR/positions.jsonl" 2>/dev/null || echo "0")"
    log "  Found $position_count position(s)"
    
    # In production, iterate through positions and check exit conditions
    # This is simplified for the example
}

# Scan for opportunities
scan_opportunities() {
    log "🔍 Scanning for trading opportunities..."
    
    # Define watchlist (in production, load from config or scan DexScreener)
    local watchlist=(
        "So11111111111111111111111111111111111111112:SOL"
        "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v:USDC"
    )
    
    # Check each token
    for token in "${watchlist[@]}"; do
        local mint="${token%%:*}"
        local symbol="${token##*:}"
        
        # Skip if already have position
        if grep -q "\"mint\": \"$mint\"" "$DATA_DIR/positions.jsonl" 2>/dev/null; then
            log "  Already have position in $symbol, skipping"
            continue
        fi
        
        # Calculate momentum
        local score
        score="$(calculate_momentum "$mint" "$symbol")"
        
        if [ -n "$score" ] && [ "$score" -gt 60 ]; then
            log "  🎯 High momentum detected: $symbol (score: $score)"
            
            # Check position limit
            local current_positions
            current_positions="$(wc -l < "$DATA_DIR/positions.jsonl" 2>/dev/null || echo "0")"
            
            if [ "$current_positions" -ge "$MAX_POSITIONS" ]; then
                log "  ⚠️ Max positions reached ($MAX_POSITIONS), skipping"
                continue
            fi
            
            # Execute trade
            # For SOL->Token, use SOL as input
            if [ "$mint" != "So11111111111111111111111111111111111111112" ]; then
                # Convert position size USD to lamports (simplified)
                local sol_amount
                sol_amount="$((POSITION_SIZE_USD * 1000000000 / 150))"  # Assume ~$150/SOL
                execute_trade \
                    "So11111111111111111111111111111111111111112" \
                    "$mint" \
                    "$sol_amount" \
                    "$symbol"
            fi
        fi
    done
}

# Main monitoring loop
main() {
    log "=========================================="
    log "jup-cli Trading Monitor v0.1.0"
    log "=========================================="
    
    # Validate setup
    log "🔧 Validating setup..."
    if ! $JUP_CLI doctor > /dev/null 2>&1; then
        log "❌ Setup validation failed. Run 'jup-cli doctor' for details."
        exit 1
    fi
    log "✅ Setup validated"
    
    # Load configuration
    load_config
    
    # Check existing positions
    check_positions
    
    # Scan for new opportunities
    scan_opportunities
    
    log "=========================================="
    log "Monitor cycle complete"
    log "=========================================="
}

# Signal handlers
cleanup() {
    log "🛑 Monitor shutting down..."
    exit 0
}

trap cleanup SIGINT SIGTERM

# Run main function
main "$@"
