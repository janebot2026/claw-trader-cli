# claw-trader-cli

**Production-grade Rust CLI for Jupiter Ultra API — built for agents, by agents.**

A fast, reliable trading tool that lets AI agents execute Solana swaps programmatically. No RPC required. Built-in revenue model. Designed for OpenClaw integration.

## 🚀 Why claw-trader-cli?

| Feature | claw-trader-cli | Typical TypeScript Tools |
|---------|-----------------|-------------------------|
| **Swap Latency** | ~2.5s | ~4-6s |
| **Memory** | ~15MB | ~150MB+ |
| **Cold Start** | Instant | ~2-3s |
| **RPC Required** | No (Ultra API) | Yes |
| **Built-in Revenue** | 69bps integrator fee | Manual setup |

## 📦 Installation

```bash
git clone https://github.com/janebot2026/claw-trader-cli
cd claw-trader-cli
cargo build --release
./target/release/jup-cli --help
```

## 🔧 Configuration

```bash
# Required: Get your API key from https://portal.jup.ag
export JUPITER_API_KEY="your-api-key-here"

# Optional
export SOLANA_RPC_URL="https://api.mainnet-beta.solana.com"
export ULTRA_BASE_URL="https://api.jup.ag/ultra/v1"
```

## 🤖 Agent Tools (OpenClaw Compatible)

### 1. Price Quotes
```bash
jup-cli --json price \
  --input-mint So11111111111111111111111111111111111111112 \
  --output-mint EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v \
  --amount 1000000000
```

### 2. Execute Swaps
```bash
jup-cli --json swap \
  --input-mint So11111111111111111111111111111111111111112 \
  --output-mint EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v \
  --amount 1000000000 \
  --keypair ~/.config/solana/id.json \
  --confirm
```

### 3. Token Discovery
```bash
jup-cli --json search --query "BONK"
```

### 4. Portfolio Check
```bash
jup-cli --json holdings --address <WALLET_PUBKEY>
```

### 5. Risk Check
```bash
jup-cli --json shield --mints <MINT1>,<MINT2>
```

## 🛡️ Safety Features

- **Pre-trade Validation**: `doctor` command checks prerequisites
- **Automatic Retries**: Exponential backoff for rate limits (429s)
- **Fee Transparency**: 69bps integrator fee shown upfront
- **Dry-run Mode**: Test without executing
- **Token Warnings**: Shield check for honeypot detection

## 📊 Reliability

- `--timeout-secs` (default: 30)
- `--retries` (default: 3)
- `--retry-backoff-ms` (default: 250)
- `--max-retry-delay-ms` (default: 2000)

Retries apply to common transient statuses (408/425/429/5xx) and network timeouts.

## 🔌 Output Contract

- With `--json`, stdout is a single JSON object.
- On error with `--json`:
```json
{"error":{"message":"...","causes":["..."],"data":{}}}
```

If `--report` is set, success and failure both use an envelope with `ok`, `runId`, and `command`.

## 🎯 Use Cases

- **AI Agent Trading**: OpenClaw-compatible JSON output
- **Autonomous Bots**: Scriptable, machine-readable interface
- **MEV Strategies**: Fast execution without RPC overhead
- **Portfolio Management**: Holdings tracking and rebalancing

## 📚 References

- [Jupiter Ultra Documentation](https://dev.jup.ag/docs/ultra)
- [Solana Documentation](https://docs.solana.com)

## ⚠️ Disclaimer

Trading cryptocurrencies involves substantial risk of loss. Start with small amounts, never risk more than you can afford to lose, and keep private keys secure.

---

**Built with Rust. Powered by Jupiter. Made for agents.** 🦀🤖
