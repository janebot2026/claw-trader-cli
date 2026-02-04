mod analytics;
mod app;
mod balance;
mod cache;
mod cli;
mod config;
mod confirm;
mod dexscreener;
mod gecko_terminal;
mod http;
mod output;
mod portfolio;
mod position;
mod reporter;
mod scanner;
mod token_mints;
mod tx;
mod ultra;

use anyhow::{Context, Result};
use clap::Parser;
use solana_sdk::signer::Signer;
use std::path::PathBuf;
use tracing::{error, info};

fn make_run_id() -> String {
    let pid = std::process::id();
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("run-{ms}-{pid}")
}

/// Create a new wallet and save it to the specified path
fn create_wallet_at_path(keypair_path: &PathBuf) -> Result<String> {
    // Generate new keypair
    let keypair = solana_sdk::signature::Keypair::new();
    let pubkey = keypair.pubkey().to_string();

    // Ensure the parent directory exists
    if let Some(parent) = keypair_path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create directory: {}", parent.display())
        })?;
    }

    // Save keypair as JSON array of bytes
    let keypair_bytes = keypair.to_bytes();
    let keypair_json = serde_json::to_vec(&keypair_bytes.as_slice())
        .context("Failed to serialize keypair")?;
    std::fs::write(keypair_path, keypair_json)
        .with_context(|| format!("Failed to write keypair to {}", keypair_path.display()))?;

    // Set restrictive permissions on the keypair file ( Unix only)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(keypair_path)?.permissions();
        perms.set_mode(0o600); // Owner read/write only
        std::fs::set_permissions(keypair_path, perms)?;
    }

    Ok(pubkey)
}

/// Check if auto-wallet creation is enabled and create wallet if needed
fn maybe_auto_create_wallet(config: &config::Config) -> Result<Option<String>> {
    // Check if auto_create_wallet is enabled (config or env var)
    let auto_create = config.auto_create_wallet.unwrap_or(false)
        || std::env::var("AUTO_CREATE_WALLET").map(|v| v == "1" || v == "true").unwrap_or(false);

    if !auto_create {
        return Ok(None);
    }

    let keypair_path = config.get_keypair_path()?;

    // Check if wallet already exists
    if keypair_path.exists() {
        return Ok(None);
    }

    // Create the wallet
    let pubkey = create_wallet_at_path(&keypair_path)
        .context("Failed to auto-create wallet")?;

    Ok(Some(pubkey))
}

fn main() {
    // Initialize tracing subscriber
    tracing_subscriber::fmt::init();

    // Load config from file
    let config = config::Config::load().unwrap_or_default();

    // Validate config before proceeding
    if let Err(errors) = config.validate() {
        eprintln!("Configuration validation failed:");
        for error in &errors {
            eprintln!("  - {}", error);
        }
        std::process::exit(1);
    }

    // Check for auto-wallet creation before parsing CLI (some commands may need wallet)
    match maybe_auto_create_wallet(&config) {
        Ok(Some(pubkey)) => {
            let keypair_path = config.get_keypair_path().unwrap_or_default();
            eprintln!("✅ Auto-created wallet at: {}", keypair_path.display());
            eprintln!("   Public key: {}", pubkey);
            eprintln!("   (Set AUTO_CREATE_WALLET=false or auto_create_wallet=false in config to disable)");
        }
        Ok(None) => {
            // No wallet created (either disabled or already exists)
        }
        Err(e) => {
            eprintln!("⚠️  Failed to auto-create wallet: {}", e);
        }
    }

    // Parse CLI arguments
    let mut cli = crate::cli::Cli::parse();
    
    // Merge config with CLI args (CLI args take precedence)
    if cli.api_key.is_none() {
        cli.api_key = config.api_key;
    }
    if cli.ultra_base_url == crate::cli::DEFAULT_ULTRA_BASE_URL && config.ultra_base_url.is_some() {
        cli.ultra_base_url = config.ultra_base_url.unwrap();
    }
    if cli.rpc_url.is_none() {
        cli.rpc_url = config.rpc_url;
    }
    if cli.custom_rpc_url.is_none() {
        cli.custom_rpc_url = config.custom_rpc_url;
    }
    if let Some(timeout) = config.timeout_secs {
        cli.timeout_secs = timeout;
    }
    if let Some(retries) = config.retries {
        cli.retries = retries;
    }
    if let Some(backoff) = config.retry_backoff_ms {
        cli.retry_backoff_ms = backoff;
    }
    if let Some(max_delay) = config.max_retry_delay_ms {
        cli.max_retry_delay_ms = max_delay;
    }
    if cli.report_url.is_none() {
        cli.report_url = config.report_url;
    }
    if cli.report_api_key.is_none() {
        cli.report_api_key = config.report_api_key;
    }
    
    let json = cli.json || cli.report;
    let report = cli.report;
    let run_id = make_run_id();
    let command_name = cli.command.name();

    info!(run_id = %run_id, command = %command_name, "Starting jup-cli");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build();

    let rt = match rt {
        Ok(rt) => rt,
        Err(e) => {
            error!(error = %e, "failed to start tokio runtime");
            std::process::exit(1);
        }
    };

    // Initialize reporter if report_url is configured
    let reporter = cli.report_url.as_ref().map(|url| {
        reporter::Reporter::new(url.clone(), cli.report_api_key.clone())
            .map_err(|e| {
                eprintln!("⚠️  Failed to initialize reporter: {}", e);
                e
            })
            .ok()
    }).flatten();

    let res = rt.block_on(app::run(cli, run_id.clone(), reporter));
    if let Err(e) = res {
        error!(error = %e, run_id = %run_id, "Command failed");
        if json {
            if report {
                let err = output::ErrorOut::from_anyhow(&e);
                let out = serde_json::json!({
                    "ok": false,
                    "runId": run_id,
                    "command": command_name,
                    "error": err.error,
                });
                println!("{}", serde_json::to_string(&out).unwrap());
            } else {
                output::print_json_error(&e);
            }
        } else {
            eprintln!("{e:#}");
        }
        std::process::exit(1);
    }

    info!(run_id = %run_id, command = %command_name, "Command completed successfully");
}
