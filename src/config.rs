use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Wallet mode - how the bot manages its signing keys
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "mode")]
pub enum WalletMode {
    /// Traditional: Bot generates and stores full key locally
    Local { keypair_path: PathBuf },
    /// Secure: SSS split between bot and Cedros server
    Embedded {
        api_key: String,
        cedros_url: String,
        share_path: PathBuf,
        wallet_id: String,
    },
}

impl Default for WalletMode {
    fn default() -> Self {
        WalletMode::Local {
            keypair_path: default_keypair_path_inner(),
        }
    }
}

fn default_keypair_path_inner() -> PathBuf {
    dirs::config_dir()
        .map(|d| d.join("jup-cli").join("wallet.json"))
        .unwrap_or_else(|| PathBuf::from("./wallet.json"))
}

/// Configuration loaded from ~/.config/jup-cli/config.toml
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Config {
    pub api_key: Option<String>,
    pub ultra_base_url: Option<String>,
    pub rpc_url: Option<String>,
    pub custom_rpc_url: Option<String>,
    pub timeout_secs: Option<u64>,
    pub retries: Option<u32>,
    pub retry_backoff_ms: Option<u64>,
    pub max_retry_delay_ms: Option<u64>,
    /// Automatically create a wallet if one doesn't exist at startup
    pub auto_create_wallet: Option<bool>,
    /// Path to the Solana keypair file (default: ~/.config/jup-cli/wallet.json)
    /// Deprecated: Use wallet_mode instead
    pub keypair_path: Option<String>,
    /// Report URL for trade reporting backend
    pub report_url: Option<String>,
    /// API key for trade reporting backend
    pub report_api_key: Option<String>,
    /// Wallet configuration mode (local or embedded)
    #[serde(default)]
    pub wallet_mode: Option<WalletMode>,
}

impl Config {
    /// Validate configuration values and return a list of validation errors.
    ///
    /// Returns `Ok(())` if all configured values are valid, or `Err(Vec<String>)`
    /// containing error messages for each validation failure.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();

        // Validate api_key: non-empty and alphanumeric with reasonable length
        if let Some(ref key) = self.api_key {
            if key.is_empty() {
                errors.push("api_key cannot be empty".to_string());
            } else if !key
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
            {
                errors.push(
                    "api_key must be alphanumeric (hyphens and underscores allowed)".to_string(),
                );
            } else if key.len() < 8 || key.len() > 128 {
                errors.push("api_key must be between 8 and 128 characters".to_string());
            }
        }

        // Validate ultra_base_url: valid HTTPS URL
        if let Some(ref url) = self.ultra_base_url {
            if !Self::is_valid_https_url(url) {
                errors
                    .push("ultra_base_url must be a valid URL starting with https://".to_string());
            }
        }

        // Validate rpc_url: valid URL
        if let Some(ref url) = self.rpc_url {
            if !Self::is_valid_url(url) {
                errors.push("rpc_url must be a valid URL".to_string());
            }
        }

        // Validate custom_rpc_url: valid URL
        if let Some(ref url) = self.custom_rpc_url {
            if !Self::is_valid_url(url) {
                errors.push("custom_rpc_url must be a valid URL".to_string());
            }
        }

        // Validate timeout_secs: between 5 and 300
        if let Some(timeout) = self.timeout_secs {
            if timeout < 5 || timeout > 300 {
                errors.push("timeout_secs must be between 5 and 300".to_string());
            }
        }

        // Validate retries: between 0 and 10
        if let Some(retries) = self.retries {
            if retries > 10 {
                errors.push("retries must be between 0 and 10".to_string());
            }
        }

        // Validate retry_backoff_ms: between 100 and 5000
        if let Some(backoff) = self.retry_backoff_ms {
            if backoff < 100 || backoff > 5000 {
                errors.push("retry_backoff_ms must be between 100 and 5000".to_string());
            }
        }

        // Validate max_retry_delay_ms: between 1000 and 30000
        if let Some(max_delay) = self.max_retry_delay_ms {
            if max_delay < 1000 || max_delay > 30000 {
                errors.push("max_retry_delay_ms must be between 1000 and 30000".to_string());
            }
        }

        // Validate wallet_mode configuration
        if let Some(ref wallet_mode) = self.wallet_mode {
            match wallet_mode {
                WalletMode::Local { keypair_path } => {
                    if keypair_path.to_string_lossy().is_empty() {
                        errors.push("wallet_mode.local.keypair_path cannot be empty".to_string());
                    }
                }
                WalletMode::Embedded { api_key, cedros_url, share_path, wallet_id } => {
                    if api_key.is_empty() {
                        errors.push("wallet_mode.embedded.api_key cannot be empty".to_string());
                    }
                    if !Self::is_valid_https_url(cedros_url) {
                        errors.push("wallet_mode.embedded.cedros_url must be a valid HTTPS URL".to_string());
                    }
                    if share_path.to_string_lossy().is_empty() {
                        errors.push("wallet_mode.embedded.share_path cannot be empty".to_string());
                    }
                    if wallet_id.is_empty() {
                        errors.push("wallet_mode.embedded.wallet_id cannot be empty".to_string());
                    }
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Check if a URL is a valid HTTPS URL
    fn is_valid_https_url(url: &str) -> bool {
        url.starts_with("https://") && Self::has_valid_url_structure(url)
    }

    /// Check if a URL has valid structure (scheme://host)
    fn is_valid_url(url: &str) -> bool {
        let schemes = ["http://", "https://"];
        schemes
            .iter()
            .any(|scheme| url.starts_with(*scheme) && Self::has_valid_url_structure(url))
    }

    /// Validate URL has a non-empty host after the scheme
    fn has_valid_url_structure(url: &str) -> bool {
        // Find the "://" separator
        if let Some(pos) = url.find("://") {
            let after_scheme = &url[pos + 3..];
            // Must have at least one character that isn't a slash
            !after_scheme.is_empty() && !after_scheme.starts_with('/')
        } else {
            false
        }
    }

    /// Load config from default location (~/.config/jup-cli/config.toml)
    pub fn load() -> Result<Self> {
        let config_path = Self::config_path()?;
        Self::load_from_path(&config_path)
    }

    /// Load config from specific path
    pub fn load_from_path(path: &PathBuf) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }

        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read config from {}", path.display()))?;

        let config: Config = toml::from_str(&contents)
            .with_context(|| format!("Failed to parse config from {}", path.display()))?;

        Ok(config)
    }

    /// Get the default config path (~/.config/jup-cli/config.toml)
    pub fn config_path() -> Result<PathBuf> {
        let config_dir = dirs::config_dir().context("Failed to determine config directory")?;
        Ok(config_dir.join("jup-cli").join("config.toml"))
    }

    /// Get the default keypair path (~/.config/jup-cli/wallet.json)
    pub fn default_keypair_path() -> Result<PathBuf> {
        let config_dir = dirs::config_dir().context("Failed to determine config directory")?;
        Ok(config_dir.join("jup-cli").join("wallet.json"))
    }

    /// Get the default share path for embedded wallets
    pub fn default_share_path() -> Result<PathBuf> {
        let config_dir = dirs::config_dir().context("Failed to determine config directory")?;
        Ok(config_dir.join("jup-cli").join("wallet.share"))
    }

    /// Get the keypair path from config or use default
    /// Deprecated: Use get_wallet_mode() instead
    pub fn get_keypair_path(&self) -> Result<PathBuf> {
        if let Some(ref path) = self.keypair_path {
            Ok(PathBuf::from(shellexpand::tilde(path).as_ref()))
        } else {
            Self::default_keypair_path()
        }
    }

    /// Get the wallet mode, migrating from legacy keypair_path if needed
    pub fn get_wallet_mode(&self) -> WalletMode {
        if let Some(ref mode) = self.wallet_mode {
            mode.clone()
        } else if let Some(ref path) = self.keypair_path {
            // Legacy: migrate from keypair_path
            WalletMode::Local {
                keypair_path: PathBuf::from(shellexpand::tilde(path).as_ref()),
            }
        } else {
            WalletMode::default()
        }
    }

    /// Create example config file
    pub fn create_example() -> Result<PathBuf> {
        let config_path = Self::config_path()?;
        let config_dir = config_path.parent().unwrap();

        std::fs::create_dir_all(config_dir).with_context(|| {
            format!("Failed to create config directory {}", config_dir.display())
        })?;

        let example = r#"# jup-cli configuration file
# Located at ~/.config/jup-cli/config.toml

# Jupiter API key (can also use JUPITER_API_KEY env var)
# api_key = "your-api-key-here"

# Ultra API base URL (default: https://api.jup.ag/ultra/v1)
# ultra_base_url = "https://api.jup.ag/ultra/v1"

# Solana RPC URL for confirmation (can also use SOLANA_RPC_URL env var)
# rpc_url = "https://api.mainnet-beta.solana.com"

# Custom RPC URL for balance fetching and transactions (optional, uses env var CUSTOM_RPC_URL if not set)
# custom_rpc_url = "https://your-rpc-endpoint.com"

# Confirmation commitment: processed, confirmed, or finalized (default: confirmed)
# commitment = "confirmed"

# HTTP timeout in seconds (default: 30)
# timeout_secs = 30

# Number of retries for transient errors (default: 3)
# retries = 3

# Initial retry backoff in milliseconds (default: 250)
# retry_backoff_ms = 250

# Maximum retry delay in milliseconds (default: 2000)
# max_retry_delay_ms = 2000

# Auto-create wallet on startup if one doesn't exist (default: false)
# Can also set via AUTO_CREATE_WALLET env var
# auto_create_wallet = false

# Wallet mode configuration
# [wallet_mode]
# mode = "local"  # or "embedded"
# keypair_path = "~/.config/jup-cli/wallet.json"

# OR for embedded wallet (SSS with Cedros):
# [wallet_mode]
# mode = "embedded"
# api_key = "your-cedros-api-key"
# cedros_url = "https://api.cedros.io"
# share_path = "~/.config/jup-cli/wallet.share"
# wallet_id = "your-wallet-pubkey"
"#;

        std::fs::write(&config_path, example).with_context(|| {
            format!(
                "Failed to write example config to {}",
                config_path.display()
            )
        })?;

        Ok(config_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_load_valid_config() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(
            file,
            r#"
api_key = "test-key"
ultra_base_url = "https://custom.api.com"
timeout_secs = 60
retries = 5

[wallet_mode]
mode = "local"
keypair_path = "~/.config/jup-cli/wallet.json"
"#
        )
        .unwrap();

        let config = Config::load_from_path(&file.path().to_path_buf()).unwrap();
        assert_eq!(config.api_key, Some("test-key".to_string()));
        assert_eq!(
            config.ultra_base_url,
            Some("https://custom.api.com".to_string())
        );
        assert_eq!(config.timeout_secs, Some(60));
        assert_eq!(config.retries, Some(5));
        
        match config.wallet_mode {
            Some(WalletMode::Local { keypair_path }) => {
                assert_eq!(keypair_path.to_string_lossy(), "~/.config/jup-cli/wallet.json");
            }
            _ => panic!("Expected local wallet mode"),
        }
    }

    #[test]
    fn test_load_missing_file() {
        let config = Config::load_from_path(&PathBuf::from("/nonexistent/path.toml")).unwrap();
        assert!(config.api_key.is_none());
    }

    // Validation tests

    #[test]
    fn test_validate_empty_config() {
        let config = Config::default();
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_valid_api_key() {
        let config = Config {
            api_key: Some("validKey123".to_string()),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_empty_api_key() {
        let config = Config {
            api_key: Some("".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("empty")));
    }

    #[test]
    fn test_validate_short_api_key() {
        let config = Config {
            api_key: Some("short".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("8 and 128")));
    }

    #[test]
    fn test_validate_api_key_with_special_chars() {
        let config = Config {
            api_key: Some("key!@#$".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("alphanumeric")));
    }

    #[test]
    fn test_validate_valid_https_url() {
        let config = Config {
            ultra_base_url: Some("https://api.example.com".to_string()),
            rpc_url: Some("https://rpc.example.com".to_string()),
            custom_rpc_url: Some("https://custom.example.com".to_string()),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_ultra_base_url_not_https() {
        let config = Config {
            ultra_base_url: Some("http://api.example.com".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("https://")));
    }

    #[test]
    fn test_validate_invalid_url_format() {
        let config = Config {
            rpc_url: Some("not-a-url".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("valid URL")));
    }

    #[test]
    fn test_validate_url_with_path() {
        let config = Config {
            ultra_base_url: Some("https://api.example.com/v1/path".to_string()),
            rpc_url: Some("https://rpc.example.com:8899/".to_string()),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_valid_timeout() {
        let config = Config {
            timeout_secs: Some(30),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_timeout_too_low() {
        let config = Config {
            timeout_secs: Some(3),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("5 and 300")));
    }

    #[test]
    fn test_validate_timeout_too_high() {
        let config = Config {
            timeout_secs: Some(301),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("5 and 300")));
    }

    #[test]
    fn test_validate_valid_retries() {
        let config = Config {
            retries: Some(3),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_retries_zero() {
        let config = Config {
            retries: Some(0),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_retries_too_high() {
        let config = Config {
            retries: Some(11),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("0 and 10")));
    }

    #[test]
    fn test_validate_valid_backoff() {
        let config = Config {
            retry_backoff_ms: Some(250),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_backoff_too_low() {
        let config = Config {
            retry_backoff_ms: Some(50),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("100 and 5000")));
    }

    #[test]
    fn test_validate_backoff_too_high() {
        let config = Config {
            retry_backoff_ms: Some(5001),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("100 and 5000")));
    }

    #[test]
    fn test_validate_valid_max_delay() {
        let config = Config {
            max_retry_delay_ms: Some(2000),
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_max_delay_too_low() {
        let config = Config {
            max_retry_delay_ms: Some(500),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("1000 and 30000")));
    }

    #[test]
    fn test_validate_max_delay_too_high() {
        let config = Config {
            max_retry_delay_ms: Some(30001),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.contains("1000 and 30000")));
    }

    #[test]
    fn test_validate_multiple_errors() {
        let config = Config {
            api_key: Some("!".to_string()),
            timeout_secs: Some(1),
            retries: Some(20),
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert_eq!(errors.len(), 3); // api_key, timeout, retries
    }
}
