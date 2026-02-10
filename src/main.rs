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
mod wallet;

use anyhow::{Context, Result};
use clap::Parser;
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

/// Initialize wallet based on config
async fn init_wallet(config: &config::Config) -> Result<Box<dyn wallet::Wallet>> {
    let wallet_mode = config.get_wallet_mode();
    wallet::create_wallet_from_mode(wallet_mode).await
}

/// Auto-create wallet if enabled
async fn maybe_auto_create_wallet(config: &config::Config) -> Result<Option<String>> {
    let auto_create = config.auto_create_wallet.unwrap_or(false)
        || std::env::var("AUTO_CREATE_WALLET").map(|v| v == "1" || v == "true").unwrap_or(false);

    if !auto_create {
        return Ok(None);
    }

    let wallet_mode = config.get_wallet_mode();
    
    // Check if wallet already exists
    match &wallet_mode {
        config::WalletMode::Local { keypair_path } if keypair_path.exists() => {
            return Ok(None);
        }
        config::WalletMode::Embedded { share_path, .. } if share_path.exists() => {
            return Ok(None);
        }
        _ => {}
    }

    // Create the wallet
    let pubkey = wallet::init_wallet(wallet_mode, false).await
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

    // Create tokio runtime early for async wallet operations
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

    // Check for auto-wallet creation before parsing CLI
    let auto_wallet_result = rt.block_on(async {
        maybe_auto_create_wallet(&config).await
    });

    match auto_wallet_result {
        Ok(Some(pubkey)) => {
            let wallet_mode = config.get_wallet_mode();
            match wallet_mode {
                config::WalletMode::Local { ref keypair_path } => {
                    eprintln!("✅ Auto-created local wallet at: {}", keypair_path.display());
                }
                config::WalletMode::Embedded { ref wallet_id, .. } => {
                    eprintln!("✅ Auto-created embedded wallet: {}", wallet_id);
                }
            }
            eprintln!("   Public key: {}", pubkey);
            eprintln!("   (Set AUTO_CREATE_WALLET=false to disable)");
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
        cli.api_key = config.api_key.clone();
    }
    if cli.ultra_base_url == crate::cli::DEFAULT_ULTRA_BASE_URL && config.ultra_base_url.is_some() {
        cli.ultra_base_url = config.ultra_base_url.clone().unwrap();
    }
    if cli.rpc_url.is_none() {
        cli.rpc_url = config.rpc_url.clone();
    }
    if cli.custom_rpc_url.is_none() {
        cli.custom_rpc_url = config.custom_rpc_url.clone();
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
        cli.report_url = config.report_url.clone();
    }
    if cli.report_api_key.is_none() {
        cli.report_api_key = config.report_api_key.clone();
    }
    
    let json = cli.json || cli.report;
    let report = cli.report;
    let run_id = make_run_id();
    let command_name = cli.command.name();

    info!(run_id = %run_id, command = %command_name, "Starting jup-cli");

    // Initialize reporter if report_url is configured
    let reporter = cli.report_url.as_ref().map(|url| {
        reporter::Reporter::new(url.clone(), cli.report_api_key.clone())
            .map_err(|e| {
                eprintln!("⚠️  Failed to initialize reporter: {}", e);
                e
            })
            .ok()
    }).flatten();

    // Handle wallet init command specially
    if let cli::Command::Wallet(ref wallet_cmd) = cli.command {
        if wallet_cmd.action == cli::WalletAction::Init {
            let res = rt.block_on(handle_wallet_init(wallet_cmd, &config, json, &run_id));
            if let Err(e) = res {
                error!(error = %e, run_id = %run_id, "Wallet init failed");
                if json {
                    output::print_json_error(&e);
                } else {
                    eprintln!("{e:#}");
                }
                std::process::exit(1);
            }
            return;
        }
    }

    // For other commands, initialize wallet and run app
    let res = rt.block_on(async {
        // Initialize wallet for commands that need it
        let wallet = if needs_wallet(&cli.command) {
            Some(init_wallet(&config).await?)
        } else {
            None
        };

        app::run(cli, run_id.clone(), reporter, wallet).await
    });
    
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

/// Check if a command needs a wallet
fn needs_wallet(command: &cli::Command) -> bool {
    match command {
        cli::Command::Swap(_) |
        cli::Command::Sign(_) |
        cli::Command::Monitor(_) => true,
        _ => false,
    }
}

/// Handle wallet init command
async fn handle_wallet_init(
    cmd: &cli::WalletCmd,
    config: &config::Config,
    json: bool,
    run_id: &str,
) -> Result<()> {
    use cli::WalletModeArg;

    let mode = cmd.mode.or_else(|| {
        // Infer from CLI flags or config
        if cmd.cedros_api_key.is_some() || config.wallet_mode.as_ref().map(|m| matches!(m, config::WalletMode::Embedded { .. })).unwrap_or(false) {
            Some(WalletModeArg::Embedded)
        } else {
            Some(WalletModeArg::Local)
        }
    }).unwrap_or(WalletModeArg::Local);

    let wallet_mode = match mode {
        WalletModeArg::Local => {
            let keypair_path = cmd.keypair_path.clone()
                .or_else(|| config.get_keypair_path().ok())
                .unwrap_or_else(|| {
                    dirs::config_dir()
                        .map(|d| d.join("jup-cli").join("wallet.json"))
                        .unwrap_or_else(|| PathBuf::from("./wallet.json"))
                });
            config::WalletMode::Local { keypair_path }
        }
        WalletModeArg::Embedded => {
            let api_key = cmd.cedros_api_key.clone()
                .or_else(|| std::env::var("CEDROS_API_KEY").ok())
                .context("Cedros API key required for embedded wallet. Use --cedros-api-key or CEDROS_API_KEY env var.")?;
            
            let cedros_url = cmd.cedros_url.clone()
                .or_else(|| std::env::var("CEDROS_URL").ok())
                .or_else(|| config.wallet_mode.as_ref().and_then(|m| match m {
                    config::WalletMode::Embedded { cedros_url, .. } => Some(cedros_url.clone()),
                    _ => None,
                }))
                .unwrap_or_else(|| "https://api.cedros.io".to_string());

            let share_path = dirs::config_dir()
                .map(|d| d.join("jup-cli").join("wallet.share"))
                .unwrap_or_else(|| PathBuf::from("./wallet.share"));

            config::WalletMode::Embedded {
                api_key,
                cedros_url,
                share_path,
                wallet_id: String::new(), // Will be generated
            }
        }
    };

    let pubkey = wallet::init_wallet(wallet_mode, cmd.force).await?;

    let result = serde_json::json!({
        "ok": true,
        "runId": run_id,
        "command": "wallet",
        "action": "init",
        "publicKey": pubkey,
        "mode": match mode {
            WalletModeArg::Local => "local",
            WalletModeArg::Embedded => "embedded",
        },
    });

    if json {
        println!("{}", serde_json::to_string(&result)?);
    } else {
        println!("✅ Wallet initialized successfully!");
        println!("   Mode: {}", match mode {
            WalletModeArg::Local => "Local (full key stored locally)",
            WalletModeArg::Embedded => "Embedded (SSS split with Cedros)",
        });
        println!("   Public key: {}", pubkey);
        println!("\nTo use this wallet, ensure your config has:");
        match mode {
            WalletModeArg::Local => {
                println!("   [wallet_mode]");
                println!("   mode = \"local\"");
                println!("   keypair_path = \"~/.config/jup-cli/wallet.json\"");
            }
            WalletModeArg::Embedded => {
                println!("   [wallet_mode]");
                println!("   mode = \"embedded\"");
                println!("   api_key = \"your-cedros-api-key\"");
                println!("   cedros_url = \"https://api.cedros.io\"");
                println!("   share_path = \"~/.config/jup-cli/wallet.share\"");
                println!("   wallet_id = \"{}\"", pubkey);
            }
        }
    }

    Ok(())
}
