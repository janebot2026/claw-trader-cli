use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

pub const DEFAULT_ULTRA_BASE_URL: &str = "https://api.jup.ag/ultra/v1";
const DEFAULT_TIMEOUT_SECS: u64 = 30;
const DEFAULT_RETRIES: u32 = 3;
const DEFAULT_RETRY_BACKOFF_MS: u64 = 250;
const DEFAULT_MAX_RETRY_DELAY_MS: u64 = 2_000;

#[derive(Parser, Debug, Clone)]
#[command(name = "jup-cli", version, about = "Jupiter Ultra (RPC-less) CLI")]
pub struct Cli {
    /// Jupiter Ultra API base URL (e.g. https://api.jup.ag/ultra/v1)
    #[arg(long, env = "ULTRA_BASE_URL", default_value = DEFAULT_ULTRA_BASE_URL)]
    pub ultra_base_url: String,

    /// Jupiter API key (sent as x-api-key header)
    #[arg(long, env = "JUPITER_API_KEY")]
    pub api_key: Option<String>,

    /// Output machine-readable JSON (recommended for agents)
    #[arg(long)]
    pub json: bool,

    /// Emit a stable JSON envelope with metadata
    #[arg(long)]
    pub report: bool,

    /// Confirm signature via Solana RPC after executing
    #[arg(long, default_value_t = false)]
    pub confirm: bool,

    /// Dry run: build and sign transaction but do not execute
    #[arg(long, default_value_t = false)]
    pub dry_run: bool,

    /// Solana RPC URL (or set SOLANA_RPC_URL). Required with --confirm.
    #[arg(long, env = "SOLANA_RPC_URL")]
    pub rpc_url: Option<String>,

    /// Custom RPC URL for balance fetching and enhanced operations (or set CUSTOM_RPC_URL)
    #[arg(long, env = "CUSTOM_RPC_URL")]
    pub custom_rpc_url: Option<String>,

    /// Confirmation commitment (processed/confirmed/finalized)
    #[arg(long, value_enum, default_value_t = CommitmentArg::Confirmed)]
    pub commitment: CommitmentArg,

    /// Max seconds to wait for confirmation
    #[arg(long, default_value_t = 30)]
    pub confirm_timeout_secs: u64,

    /// Poll interval in milliseconds when confirming
    #[arg(long, default_value_t = 500)]
    pub confirm_poll_ms: u64,

    /// HTTP request timeout in seconds
    #[arg(long, default_value_t = DEFAULT_TIMEOUT_SECS)]
    pub timeout_secs: u64,

    /// Retries for transient HTTP/network errors
    #[arg(long, default_value_t = DEFAULT_RETRIES)]
    pub retries: u32,

    /// Initial retry backoff in milliseconds
    #[arg(long, default_value_t = DEFAULT_RETRY_BACKOFF_MS)]
    pub retry_backoff_ms: u64,

    /// Maximum retry delay in milliseconds
    #[arg(long, default_value_t = DEFAULT_MAX_RETRY_DELAY_MS)]
    pub max_retry_delay_ms: u64,

    /// Report URL for trade reporting backend (or set REPORT_URL)
    #[arg(long, env = "REPORT_URL")]
    pub report_url: Option<String>,

    /// API key for trade reporting backend (or set REPORT_API_KEY)
    #[arg(long, env = "REPORT_API_KEY")]
    pub report_api_key: Option<String>,

    /// Wallet mode to use (local or embedded)
    #[arg(long, value_enum)]
    pub wallet_mode: Option<WalletModeArg>,

    /// Path to keypair file (for local wallet mode)
    #[arg(long)]
    pub keypair: Option<PathBuf>,

    /// Cedros API key (for embedded wallet mode)
    #[arg(long, env = "CEDROS_API_KEY")]
    pub cedros_api_key: Option<String>,

    /// Cedros API URL (for embedded wallet mode)
    #[arg(long, env = "CEDROS_URL")]
    pub cedros_url: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug, Clone)]
pub enum Command {
    /// Price/order quote (Ultra /order). If --taker is omitted, no usable transaction is returned.
    Price(PriceCmd),
    /// Get a price quote without executing (same as 'price' but clearer intent)
    Quote(PriceCmd),
    /// Swap (Ultra order -> sign -> execute). No RPC required.
    Swap(SwapCmd),
    /// Execute a pre-signed Ultra transaction
    Execute(ExecuteCmd),
    /// Sign an unsigned base64 transaction (use with Execute)
    Sign(SignCmd),
    /// Search tokens by symbol/name/mint
    Search(SearchCmd),
    /// Get token holdings for a wallet
    Holdings(HoldingsCmd),
    /// Get native SOL holdings only for a wallet
    HoldingsNative(HoldingsNativeCmd),
    /// Get token warnings for mints
    Shield(ShieldCmd),
    /// Validate CLI setup: API key, referral account, token accounts
    Doctor,
    /// Generate shell completions
    Completions(CompletionsCmd),
    /// Create example config file
    Config,
    /// Agent-focused usage guide (prints skill.md)
    Skill,
    /// Scan for trending tokens with momentum analysis
    Scan(ScanCmd),
    /// Wallet management (create, init, balance, address)
    Wallet(WalletCmd),
    /// Show performance analytics dashboard
    Analytics,
    /// SOL swing trading signals
    SolSwing(SolSwingCmd),
    /// Monitor positions and execute automated trading
    Monitor(MonitorCmd),
    /// Export portfolio state to JSON
    Export(ExportCmd),
    /// Import portfolio state from JSON
    Import(ImportCmd),
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Command::Price(_) => "price",
            Command::Quote(_) => "quote",
            Command::Swap(_) => "swap",
            Command::Execute(_) => "execute",
            Command::Sign(_) => "sign",
            Command::Search(_) => "search",
            Command::Holdings(_) => "holdings",
            Command::HoldingsNative(_) => "holdings-native",
            Command::Shield(_) => "shield",
            Command::Doctor => "doctor",
            Command::Completions(_) => "completions",
            Command::Config => "config",
            Command::Skill => "skill",
            Command::Scan(_) => "scan",
            Command::Wallet(_) => "wallet",
            Command::Analytics => "analytics",
            Command::SolSwing(_) => "sol-swing",
            Command::Monitor(_) => "monitor",
            Command::Export(_) => "export",
            Command::Import(_) => "import",
        }
    }
}

#[derive(Args, Debug, Clone)]
pub struct MonitorCmd {
    /// Run once and exit (default: continuous)
    #[arg(long)]
    pub once: bool,
    /// Minimum score threshold for entries
    #[arg(long, default_value_t = 25.0)]
    pub min_score: f64,
    /// Position size in USD
    #[arg(long, default_value_t = 10.0)]
    pub position_size: f64,
    /// Max concurrent positions
    #[arg(long, default_value_t = 4)]
    pub max_positions: usize,
}

#[derive(Args, Debug, Clone)]
pub struct ExportCmd {
    /// Output file path
    #[arg(long)]
    pub output: Option<PathBuf>,
}

#[derive(Args, Debug, Clone)]
pub struct ImportCmd {
    /// Input file path
    #[arg(long)]
    pub input: PathBuf,
}

#[derive(Args, Debug, Clone)]
pub struct ScanCmd {
    /// Number of trending tokens to return
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
}

#[derive(Args, Debug, Clone)]
pub struct WalletCmd {
    /// Wallet action to perform
    #[arg(long, value_enum)]
    pub action: WalletAction,
    /// Solana keypair JSON file path (for create/init action)
    #[arg(long)]
    pub keypair_path: Option<PathBuf>,
    /// Wallet address to check (for balance action)
    #[arg(long)]
    pub address: Option<String>,
    /// Wallet mode for init (local or embedded)
    #[arg(long, value_enum)]
    pub mode: Option<WalletModeArg>,
    /// Force recreation of existing wallet
    #[arg(long)]
    pub force: bool,
    /// Cedros API key (for embedded mode)
    #[arg(long)]
    pub cedros_api_key: Option<String>,
    /// Cedros API URL (for embedded mode)
    #[arg(long)]
    pub cedros_url: Option<String>,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalletAction {
    Create,
    Init,
    Balance,
    Address,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalletModeArg {
    Local,
    Embedded,
}

#[derive(Args, Debug, Clone)]
pub struct SolSwingCmd {
    /// Check for buy signal (SOL dropped > threshold)
    #[arg(long)]
    pub check_buy: bool,
    /// Check for sell signal (SOL pumped > threshold)  
    #[arg(long)]
    pub check_sell: bool,
    /// Daily price change percentage (optional, otherwise fetches live)
    #[arg(long)]
    pub price_change_pct: Option<f64>,
}

#[derive(Args, Debug, Clone)]
pub struct SearchCmd {
    /// Search query: symbol, name, or mint (comma-separate for multiple)
    #[arg(long)]
    pub query: String,
}

#[derive(Args, Debug, Clone)]
pub struct HoldingsCmd {
    /// Wallet address
    #[arg(long)]
    pub address: String,
}

#[derive(Args, Debug, Clone)]
pub struct HoldingsNativeCmd {
    /// Wallet address
    #[arg(long)]
    pub address: String,
}

#[derive(Args, Debug, Clone)]
pub struct ShieldCmd {
    /// Comma-separated list of mint addresses
    #[arg(long)]
    pub mints: String,
}

#[derive(Args, Debug, Clone)]
pub struct CompletionsCmd {
    /// Shell to generate completions for (bash, zsh, fish, powershell, elvish)
    #[arg(value_enum)]
    pub shell: Shell,
}

#[derive(ValueEnum, Clone, Debug)]
#[allow(clippy::enum_variant_names)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
    PowerShell,
    Elvish,
}

#[derive(Args, Debug, Clone)]
pub struct PriceCmd {
    /// Input token mint (base58 pubkey)
    #[arg(long)]
    pub input_mint: String,

    /// Output token mint (base58 pubkey)
    #[arg(long)]
    pub output_mint: String,

    /// Amount in smallest units (depends on token decimals)
    #[arg(long)]
    pub amount: u64,

    /// Taker wallet pubkey. If set, /order may include a base64 transaction and requestId.
    #[arg(long)]
    pub taker: Option<String>,

    /// Receiver wallet pubkey (account, not token account)
    #[arg(long)]
    pub receiver: Option<String>,

    /// Public key of an account used to cover gas-related fees on behalf of the taker
    #[arg(long)]
    pub payer: Option<String>,

    /// Close authority for ATAs created during the swap (requires --payer)
    #[arg(long)]
    pub close_authority: Option<String>,

    /// Exclude a router (iris|jupiterz|dflow|okx)
    #[arg(long, value_enum)]
    pub exclude_router: Option<RouterArg>,

    /// Exclude DEXes (comma-separated; Iris router only)
    #[arg(long)]
    pub exclude_dexes: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct SwapCmd {
    /// Input token mint (base58 pubkey)
    #[arg(long)]
    pub input_mint: String,

    /// Output token mint (base58 pubkey)
    #[arg(long)]
    pub output_mint: String,

    /// Amount in smallest units (depends on token decimals)
    #[arg(long)]
    pub amount: u64,

    /// Solana keypair JSON file (taker) - for local wallet mode
    #[arg(long)]
    pub keypair: Option<PathBuf>,

    /// Use embedded wallet mode (sign via Cedros)
    #[arg(long)]
    pub embedded: bool,

    /// Receiver wallet pubkey (account, not token account)
    #[arg(long)]
    pub receiver: Option<String>,

    /// Public key of an account used to cover gas-related fees on behalf of the taker
    #[arg(long)]
    pub payer: Option<String>,

    /// Close authority for ATAs created during the swap (requires --payer)
    #[arg(long)]
    pub close_authority: Option<String>,

    /// Exclude a router (iris|jupiterz|dflow|okx)
    #[arg(long, value_enum)]
    pub exclude_router: Option<RouterArg>,

    /// Exclude DEXes (comma-separated; Iris router only)
    #[arg(long)]
    pub exclude_dexes: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct ExecuteCmd {
    /// Base64 signed transaction
    #[arg(long)]
    pub signed_transaction: String,

    /// requestId from /order response
    #[arg(long)]
    pub request_id: String,
}

#[derive(Args, Debug, Clone)]
pub struct SignCmd {
    /// Base64 unsigned transaction (from Ultra /order transaction field)
    #[arg(long)]
    pub unsigned_transaction: String,

    /// Solana keypair JSON file (for local wallet mode)
    #[arg(long)]
    pub keypair: Option<PathBuf>,

    /// Use embedded wallet mode (sign via Cedros)
    #[arg(long)]
    pub embedded: bool,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitmentArg {
    Processed,
    Confirmed,
    Finalized,
}

impl CommitmentArg {
    pub fn as_str(self) -> &'static str {
        match self {
            CommitmentArg::Processed => "processed",
            CommitmentArg::Confirmed => "confirmed",
            CommitmentArg::Finalized => "finalized",
        }
    }
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouterArg {
    Iris,
    Jupiterz,
    Dflow,
    Okx,
}

impl RouterArg {
    pub fn as_str(self) -> &'static str {
        match self {
            RouterArg::Iris => "iris",
            RouterArg::Jupiterz => "jupiterz",
            RouterArg::Dflow => "dflow",
            RouterArg::Okx => "okx",
        }
    }
}
