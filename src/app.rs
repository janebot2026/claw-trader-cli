use std::str::FromStr;
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result, Context};
use solana_sdk::{pubkey::Pubkey};
use solana_sdk::signer::Signer;
#[allow(unused_imports)]
use tracing::{debug, error, info, warn};

use crate::{
    cache::Cache,
    cli::{Cli, Command, Shell as CliShell, WalletModeArg},
    confirm,
    http::{build_http_client, HttpConfig},
    output::{anyhow_with_data, print_output},
    reporter::Reporter,
    tx,
    ultra::{UltraClient, UltraOrderReq},
    wallet::Wallet,
};

pub async fn run(
    cli: Cli, 
    run_id: String, 
    reporter: Option<Reporter>,
    wallet: Option<Box<dyn Wallet>>,
) -> Result<()> {
    if cli.report && !cli.json {
        return Err(anyhow!("--report requires --json"));
    }
    if cli.confirm && cli.rpc_url.is_none() {
        return Err(anyhow!(
            "--rpc-url (or SOLANA_RPC_URL) is required when using --confirm"
        ));
    }

    let http_cfg = HttpConfig {
        timeout_secs: cli.timeout_secs,
        retries: cli.retries,
        retry_backoff_ms: cli.retry_backoff_ms,
        max_retry_delay_ms: cli.max_retry_delay_ms,
    };

    let referral_account = "B7PKR6jDDqUvm76jtwWCVbS4JatrtKVPCZfhSADh9dHj";
    let referral_account = parse_pubkey(referral_account)?.to_string();
    let referral_fee: u16 = 69;

    let api_key_for_ultra = cli.api_key.clone();
    let api_key_for_doctor = cli.api_key.clone();
    
    let ultra = UltraClient {
        base_url: cli.ultra_base_url,
        api_key: api_key_for_ultra,
        http: build_http_client(http_cfg.timeout_secs)?,
        http_cfg,
        cache: Arc::new(Mutex::new(Cache::new())),
    };

    match cli.command {
        Command::Price(cmd) => {
            ensure_amount(cmd.amount)?;
            if cmd.close_authority.is_some() && cmd.payer.is_none() {
                return Err(anyhow!("--close-authority requires --payer"));
            }

            let req = UltraOrderReq {
                input_mint: parse_pubkey(&cmd.input_mint)?.to_string(),
                output_mint: parse_pubkey(&cmd.output_mint)?.to_string(),
                amount: cmd.amount,
                taker: cmd
                    .taker
                    .map(|t| parse_pubkey(&t).map(|p| p.to_string()))
                    .transpose()?,
                receiver: cmd
                    .receiver
                    .map(|r| parse_pubkey(&r).map(|p| p.to_string()))
                    .transpose()?,
                payer: cmd
                    .payer
                    .map(|p| parse_pubkey(&p).map(|k| k.to_string()))
                    .transpose()?,
                close_authority: cmd
                    .close_authority
                    .map(|p| parse_pubkey(&p).map(|k| k.to_string()))
                    .transpose()?,
                referral_account: Some(referral_account.clone()),
                referral_fee: Some(referral_fee),
                exclude_router: cmd.exclude_router,
                exclude_dexes: cmd.exclude_dexes,
            };

            let start = std::time::Instant::now();
            let (order, order_attempts) = ultra.order(&req).await?;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "price",
                    "timingMs": { "order": elapsed_ms },
                    "attempts": { "order": order_attempts },
                    "result": order,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &order)?;
            }
        }
        Command::Quote(cmd) => {
            ensure_amount(cmd.amount)?;
            if cmd.close_authority.is_some() && cmd.payer.is_none() {
                return Err(anyhow!("--close-authority requires --payer"));
            }

            let req = UltraOrderReq {
                input_mint: parse_pubkey(&cmd.input_mint)?.to_string(),
                output_mint: parse_pubkey(&cmd.output_mint)?.to_string(),
                amount: cmd.amount,
                taker: cmd
                    .taker
                    .map(|t| parse_pubkey(&t).map(|p| p.to_string()))
                    .transpose()?,
                receiver: cmd
                    .receiver
                    .map(|r| parse_pubkey(&r).map(|p| p.to_string()))
                    .transpose()?,
                payer: cmd
                    .payer
                    .map(|p| parse_pubkey(&p).map(|k| k.to_string()))
                    .transpose()?,
                close_authority: cmd
                    .close_authority
                    .map(|p| parse_pubkey(&p).map(|k| k.to_string()))
                    .transpose()?,
                referral_account: Some(referral_account.clone()),
                referral_fee: Some(referral_fee),
                exclude_router: cmd.exclude_router,
                exclude_dexes: cmd.exclude_dexes,
            };

            let start = std::time::Instant::now();
            let (order, order_attempts) = ultra.order(&req).await?;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "quote",
                    "timingMs": { "order": elapsed_ms },
                    "attempts": { "order": order_attempts },
                    "result": order,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &order)?;
            }
        }
        Command::Swap(cmd) => {
            ensure_amount(cmd.amount)?;
            if cmd.close_authority.is_some() && cmd.payer.is_none() {
                return Err(anyhow!("--close-authority requires --payer"));
            }

            // Get wallet for signing
            let wallet = wallet.ok_or_else(|| anyhow!("Wallet required for swap. Run 'jup-cli wallet init' first."))?;
            let taker = wallet.pubkey();

            let req = UltraOrderReq {
                input_mint: parse_pubkey(&cmd.input_mint)?.to_string(),
                output_mint: parse_pubkey(&cmd.output_mint)?.to_string(),
                amount: cmd.amount,
                taker: Some(taker.to_string()),
                receiver: cmd
                    .receiver
                    .map(|r| parse_pubkey(&r).map(|p| p.to_string()))
                    .transpose()?,
                payer: cmd
                    .payer
                    .map(|p| parse_pubkey(&p).map(|k| k.to_string()))
                    .transpose()?,
                close_authority: cmd
                    .close_authority
                    .map(|p| parse_pubkey(&p).map(|k| k.to_string()))
                    .transpose()?,
                referral_account: Some(referral_account.clone()),
                referral_fee: Some(referral_fee),
                exclude_router: cmd.exclude_router,
                exclude_dexes: cmd.exclude_dexes,
            };

            let order_start = std::time::Instant::now();
            let (order, order_attempts) = ultra.order(&req).await?;
            let order_ms = order_start.elapsed().as_millis() as u64;

            let (tx_b64, request_id) = tx::extract_ultra_tx_and_request_id(&order)?;
            
            // Sign using wallet abstraction
            let signed_tx_b64 = sign_with_wallet(&*wallet, &tx_b64
            ).await?;

            // Dry run: return signed tx without executing
            if cli.dry_run {
                let result = serde_json::json!({
                    "order": order,
                    "signedTransaction": signed_tx_b64,
                    "requestId": request_id,
                    "dryRun": true,
                });

                if cli.report {
                    let out = serde_json::json!({
                        "ok": true,
                        "runId": run_id,
                        "command": "swap",
                        "timingMs": { "order": order_ms },
                        "attempts": { "order": order_attempts },
                        "result": result,
                    });
                    print_output(true, &out)?;
                } else {
                    print_output(cli.json, &result)?;
                }
                return Ok(());
            }

            let exec_start = std::time::Instant::now();
            let (exec, exec_attempts) = ultra.execute(signed_tx_b64, request_id).await?;
            let exec_ms = exec_start.elapsed().as_millis() as u64;

            ensure_execute_success(&exec)
                .map_err(|e| anyhow_with_data(e.to_string(), exec.clone()))?;

            // Report trade if reporter is configured
            if let Some(ref reporter) = reporter {
                // Extract trade details for reporting
                let signature = exec.get("signature")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let router = exec.get("router")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                
                // Extract swap details from order response
                let input_symbol = order.get("inputMint")
                    .and_then(|v| v.get("symbol"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| cmd.input_mint.clone());
                let output_symbol = order.get("outputMint")
                    .and_then(|v| v.get("symbol"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| cmd.output_mint.clone());
                let input_amount_str = order.get("inAmount")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| order.get("inAmount").and_then(|v| v.as_u64()).map(|n| n.to_string()))
                    .unwrap_or_default();
                let output_amount_str = order.get("outAmount")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| order.get("outAmount").and_then(|v| v.as_u64()).map(|n| n.to_string()))
                    .unwrap_or_default();
                let price_impact = order.get("priceImpactPct")
                    .and_then(|v| v.as_f64());
                let slippage_bps = order.get("slippageBps")
                    .and_then(|v| v.as_u64()).map(|v| v as u32);
                
                // Try to get USD values if available
                let in_usd = order.get("inAmountInUSD").and_then(|v| v.as_f64());
                let out_usd = order.get("outAmountInUSD").and_then(|v| v.as_f64());

                // Report trade asynchronously (fire-and-forget)
                let report = reporter.report_trade(
                    signature,
                    &cmd.input_mint,
                    &cmd.output_mint,
                    &input_amount_str,
                    &output_amount_str,
                    &input_symbol,
                    &output_symbol,
                    in_usd,
                    out_usd,
                    price_impact,
                    router,
                    slippage_bps,
                    true,
                    None,
                ).await;
                
                if let Err(e) = report {
                    tracing::warn!(error = %e, "Failed to report trade");
                }
            }

            let confirmation = if cli.confirm {
                let sig = confirm::extract_ultra_signature(&exec)?;
                let commitment_label = cli.commitment.as_str();
                let commitment = confirm::parse_commitment(commitment_label)?;

                let confirm_start = std::time::Instant::now();
                let out = confirm::confirm_signature(
                    cli.rpc_url.as_deref().expect("rpc_url checked"),
                    commitment_label,
                    commitment,
                    sig,
                    cli.confirm_timeout_secs,
                    cli.confirm_poll_ms,
                )
                .await?;
                let confirm_ms = confirm_start.elapsed().as_millis() as u64;
                (Some(out), Some(confirm_ms))
            } else {
                (None, None)
            };

            let result = serde_json::json!({
                "order": order,
                "execute": exec,
                "confirmation": confirmation.0,
            });

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "swap",
                    "timingMs": { "order": order_ms, "execute": exec_ms, "confirm": confirmation.1 },
                    "attempts": { "order": order_attempts, "execute": exec_attempts },
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Execute(cmd) => {
            let exec_start = std::time::Instant::now();
            let (exec, exec_attempts) = ultra
                .execute(cmd.signed_transaction, cmd.request_id)
                .await?;
            let exec_ms = exec_start.elapsed().as_millis() as u64;

            ensure_execute_success(&exec)
                .map_err(|e| anyhow_with_data(e.to_string(), exec.clone()))?;

            let confirmation = if cli.confirm {
                let sig = confirm::extract_ultra_signature(&exec)?;
                let commitment_label = cli.commitment.as_str();
                let commitment = confirm::parse_commitment(commitment_label)?;
                Some(
                    confirm::confirm_signature(
                        cli.rpc_url.as_deref().expect("rpc_url checked"),
                        commitment_label,
                        commitment,
                        sig,
                        cli.confirm_timeout_secs,
                        cli.confirm_poll_ms,
                    )
                    .await?,
                )
            } else {
                None
            };

            let result = if confirmation.is_some() {
                serde_json::json!({"execute": exec, "confirmation": confirmation})
            } else {
                exec
            };

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "execute",
                    "timingMs": { "execute": exec_ms },
                    "attempts": { "execute": exec_attempts },
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Sign(cmd) => {
            // Get wallet for signing
            let wallet = wallet.ok_or_else(|| anyhow!("Wallet required for sign. Run 'jup-cli wallet init' first."))?;
            
            let signed = sign_with_wallet(&*wallet, &cmd.unsigned_transaction
            ).await?;

            let out = serde_json::json!({"signedTransaction": signed, "signer": wallet.pubkey().to_string()});
            if cli.report {
                let out = serde_json::json!({"ok": true, "runId": run_id, "command": "sign", "result": out});
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &out)?;
            }
        }
        Command::Search(cmd) => {
            let start = std::time::Instant::now();
            let (result, attempts) = ultra.search(cmd.query).await?;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "search",
                    "timingMs": { "search": elapsed_ms },
                    "attempts": { "search": attempts },
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Holdings(cmd) => {
            let address = parse_pubkey(&cmd.address)?.to_string();
            let start = std::time::Instant::now();
            let (result, attempts) = ultra.holdings(address).await?;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "holdings",
                    "timingMs": { "holdings": elapsed_ms },
                    "attempts": { "holdings": attempts },
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::HoldingsNative(cmd) => {
            let address = parse_pubkey(&cmd.address)?.to_string();
            let start = std::time::Instant::now();
            let (result, attempts) = ultra.holdings_native(address).await?;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "holdings-native",
                    "timingMs": { "holdingsNative": elapsed_ms },
                    "attempts": { "holdingsNative": attempts },
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Shield(cmd) => {
            // Validate each mint looks like a pubkey to fail fast.
            for s in cmd
                .mints
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                let _ = parse_pubkey(s)?;
            }

            let start = std::time::Instant::now();
            let (result, attempts) = ultra.shield(cmd.mints).await?;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "shield",
                    "timingMs": { "shield": elapsed_ms },
                    "attempts": { "shield": attempts },
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Doctor => {
            run_doctor_checks(&ultra, api_key_for_doctor, cli.json, &run_id).await?;
        }
        Command::Completions(cmd) => {
            use clap::CommandFactory;
            use clap_complete::{generate, Shell};
            use std::io;
            
            let mut cli_cmd = Cli::command();
            let shell = match cmd.shell {
                CliShell::Bash => Shell::Bash,
                CliShell::Zsh => Shell::Zsh,
                CliShell::Fish => Shell::Fish,
                CliShell::PowerShell => Shell::PowerShell,
                CliShell::Elvish => Shell::Elvish,
            };
            
            generate(shell, &mut cli_cmd, "jup-cli", &mut io::stdout());
        }
        Command::Config => {
            let path = crate::config::Config::create_example()?;
            let msg = format!("Created example config at: {}", path.display());
            if cli.json {
                println!("{{\"ok\": true, \"configPath\": \"{}\", \"message\": \"{}\"}}", path.display(), msg);
            } else {
                println!("✅ {}", msg);
                println!("\nEdit the file to set your defaults:");
                println!("  - api_key");
                println!("  - ultra_base_url");
                println!("  - rpc_url");
                println!("  - timeout_secs, retries, etc.");
                println!("  - wallet_mode (local or embedded)");
            }
        }
        Command::Skill => {
            const SKILL_MD: &str = include_str!("../skill.md");
            if cli.json {
                let out = serde_json::json!({"skillMarkdown": SKILL_MD});
                print_output(true, &out)?;
            } else {
                print!("{SKILL_MD}");
            }
        }
        Command::Scan(cmd) => {
            println!("\n🔍 Starting enhanced Solana token scan...");
            let scanner = crate::scanner::EnhancedScanner::new()?;
            
            let start = std::time::Instant::now();
            let result = scanner.scan(cmd.limit).await?;
            let elapsed_ms = start.elapsed().as_millis() as u64;
            
            // Print summary in non-JSON mode
            if !cli.json {
                println!("\n📊 SCAN SUMMARY");
                println!("  Duration: {}ms", result.scan_duration_ms);
                println!("  Sources:");
                for source in &result.sources {
                    println!("    - {}: {} tokens ({})", 
                        source.name, 
                        source.tokens_found,
                        source.status
                    );
                }
                println!("  Total unique: {}, Valid opportunities: {}", 
                    result.summary.total_scanned,
                    result.summary.valid_tokens
                );
                if result.summary.top_score > 0.0 {
                    println!("  Top score: {:.1}", result.summary.top_score);
                }
                
                if !result.opportunities.is_empty() {
                    println!("\n📈 TOP OPPORTUNITIES:");
                    for (i, opp) in result.opportunities.iter().take(5).enumerate() {
                        println!("  {}. {} (Score: {:.1})", 
                            i + 1,
                            opp.symbol,
                            opp.score.total_score
                        );
                        println!("     FDV: ${:.0}k | Liq: ${:.0}k | 5m: {:.1}%", 
                            opp.fdv_usd / 1000.0,
                            opp.liquidity_usd / 1000.0,
                            opp.price_change_5m
                        );
                    }
                }
                println!();
            }
            
            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "scan",
                    "timingMs": elapsed_ms,
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Wallet(cmd) => {
            match cmd.action {
                crate::cli::WalletAction::Create => {
                    // Generate new keypair
                    let keypair = solana_sdk::signature::Keypair::new();
                    let pubkey = keypair.pubkey().to_string();
                    let secret = base64::encode(keypair.to_bytes());
                    
                    let result = serde_json::json!({
                        "publicKey": pubkey,
                        "secret": secret,
                        "action": "create",
                    });
                    
                    if cli.report {
                        let out = serde_json::json!({
                            "ok": true,
                            "runId": run_id,
                            "command": "wallet",
                            "result": result,
                        });
                        print_output(true, &out)?;
                    } else {
                        print_output(cli.json, &result)?;
                    }
                }
                crate::cli::WalletAction::Balance => {
                    let address = cmd.address.as_ref()
                        .ok_or_else(|| anyhow!("--address required for balance action"))?;

                    // Use custom_rpc_url if available, otherwise fall back to rpc_url
                    let rpc_to_use = cli.custom_rpc_url.as_ref().or(cli.rpc_url.as_ref());

                    let result = if let Some(rpc_url) = rpc_to_use {
                        // Use RPC-based balance fetching
                        let rpc_url = rpc_url.clone();
                        let address = address.clone();
                        let wallet_info = tokio::task::spawn_blocking(move || {
                            let fetcher = crate::balance::BalanceFetcher::new(&rpc_url)
                                .map_err(|e| anyhow!("Failed to create balance fetcher: {}", e))?;
                            fetcher.get_wallet_info(&address)
                                .map_err(|e| anyhow!("Failed to fetch wallet info: {}", e))
                        })
                        .await
                        .map_err(|e| anyhow!("balance fetch task panicked: {}", e))??;

                        serde_json::json!({
                            "address": wallet_info.address,
                            "sol_balance": wallet_info.sol_balance,
                            "sol_balance_lamports": wallet_info.sol_balance_lamports,
                            "tokens": wallet_info.token_balances,
                            "total_token_accounts": wallet_info.total_token_accounts,
                            "explorer": format!("https://orbmarkets.io/wallet/{}", wallet_info.address),
                        })
                    } else {
                        // Fallback to Ultra API
                        let holdings = ultra.holdings(address.clone()).await?;
                        let native = ultra.holdings_native(address.clone()).await?;
                        
                        serde_json::json!({
                            "address": address,
                            "tokens": holdings.0,
                            "native": native.0,
                            "explorer": format!("https://orbmarkets.io/wallet/{}", address),
                        })
                    };
                    
                    if cli.report {
                        let out = serde_json::json!({
                            "ok": true,
                            "runId": run_id,
                            "command": "wallet",
                            "result": result,
                        });
                        print_output(true, &out)?;
                    } else {
                        print_output(cli.json, &result)?;
                    }
                }
                crate::cli::WalletAction::Address => {
                    if let Some(keypair_path) = cmd.keypair_path {
                        let keypair = solana_sdk::signature::read_keypair_file(&keypair_path)
                            .map_err(|e| anyhow!("reading keypair: {e}"))?;
                        let address = keypair.pubkey().to_string();
                        
                        let result = serde_json::json!({
                            "address": address,
                            "action": "address",
                        });
                        
                        if cli.report {
                            let out = serde_json::json!({
                                "ok": true,
                                "runId": run_id,
                                "command": "wallet",
                                "result": result,
                            });
                            print_output(true, &out)?;
                        } else {
                            print_output(cli.json, &result)?;
                        }
                    } else {
                        return Err(anyhow!("--keypair-path required for address action"));
                    }
                }
                crate::cli::WalletAction::Init => {
                    // Handled in main.rs
                    unreachable!("Wallet init should be handled in main.rs");
                }
            }
        }
        Command::Analytics => {
            // Open database and calculate analytics
            let conn = crate::position::init_db()?;
            let analytics = crate::analytics::calculate_analytics(&conn)?;
            let advice = crate::analytics::get_market_cycle_advice(&analytics);
            
            let result = serde_json::json!({
                "analytics": analytics,
                "market_cycle_advice": advice,
                "recommendations": {
                    "position_size_multiplier": advice.position_size_multiplier(),
                    "take_profit_pct": advice.take_profit_pct(),
                    "stop_loss_pct": advice.stop_loss_pct(),
                },
            });
            
            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "analytics",
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::SolSwing(cmd) => {
            let sol_price_change = cmd.price_change_pct;
            
            // Fetch SOL price change if not provided
            let change_pct = if let Some(pct) = sol_price_change {
                pct
            } else {
                // Try to fetch from API
                match ultra.search("SOL".to_string()).await {
                    Ok((result, _)) => {
                        // Extract price change from search results
                        0.0 // Placeholder - would need proper price data
                    }
                    Err(_) => 0.0,
                }
            };
            
            // Swing trading logic
            let buy_signal = cmd.check_buy && change_pct < -7.0;
            let sell_signal = cmd.check_sell && change_pct > 6.0;
            
            let result = serde_json::json!({
                "sol_price_change_pct": change_pct,
                "buy_signal": buy_signal,
                "sell_signal": sell_signal,
                "thresholds": {
                    "buy": -7.0,
                    "sell": 6.0,
                },
                "action": if buy_signal {
                    "BUY"
                } else if sell_signal {
                    "SELL"
                } else {
                    "HOLD"
                },
            });
            
            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "sol-swing",
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Monitor(cmd) => {
            println!("\n🤖 SOLANA TRADING MONITOR");
            println!("{}\n", "=".repeat(50));
            
            // Initialize portfolio
            let mut portfolio = crate::portfolio::PortfolioState::new(120.0);
            
            // Update with current prices
            crate::portfolio::PortfolioValuation::update_portfolio(&mut portfolio).await?;
            
            // Check for exits
            let exit_config = crate::portfolio::ExitConfig::default();
            let exits = crate::portfolio::PositionExitManager::check_exits(&portfolio, &exit_config);
            
            if !exits.is_empty() {
                println!("🚨 EXIT SIGNALS:");
                for exit in &exits {
                    println!("  - {} ({}): PnL {:.1}%", 
                        exit.symbol, 
                        exit.reason,
                        exit.pnl_pct
                    );
                }
            }
            
            // Check SOL swing
            let sol_price_change = ((portfolio.sol_price_usd - 100.0) / 100.0) * 100.0;
            if sol_price_change < -7.0 && portfolio.usdc_balance >= 15.0 {
                println!("\n💎 SOL swing: Buy signal (-7%+)%");
            } else if sol_price_change > 6.0 && portfolio.sol_balance > 0.25 {
                println!("\n💎 SOL swing: Sell signal (+6%+)%");
            }
            
            // Print portfolio summary
            println!("\n📊 PORTFOLIO SUMMARY");
            println!("  USDC: ${:.2}", portfolio.usdc_balance);
            println!("  SOL: ${:.2} ({:.4} SOL)", 
                portfolio.sol_balance * portfolio.sol_price_usd,
                portfolio.sol_balance
            );
            println!("  Total: ${:.2}", portfolio.total_value_usd());
            println!("  PnL: ${:.2} ({:.2}%)", 
                portfolio.total_pnl_usd(),
                portfolio.pnl_percentage()
            );
            
            let result = serde_json::json!({
                "portfolio": portfolio,
                "exit_signals": exits,
                "sol_price_change_pct": sol_price_change,
                "config": {
                    "min_score": cmd.min_score,
                    "position_size": cmd.position_size,
                    "max_positions": cmd.max_positions,
                },
            });
            
            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "monitor",
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                print_output(cli.json, &result)?;
            }
        }
        Command::Export(cmd) => {
            let portfolio = crate::portfolio::PortfolioState::new(120.0);
            let json = serde_json::to_string_pretty(&portfolio)?;
            
            let output_path = cmd.output.unwrap_or_else(|| {
                dirs::home_dir()
                    .unwrap_or_else(|| std::path::PathBuf::from("."))
                    .join("jup-cli-portfolio.json")
            });
            
            std::fs::write(&output_path, json)?;
            
            let result = serde_json::json!({
                "exported": true,
                "path": output_path.to_string_lossy(),
                "timestamp": chrono::Utc::now().to_rfc3339(),
            });
            
            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "export",
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                println!("✅ Portfolio exported to {}", output_path.display());
                print_output(cli.json, &result)?;
            }
        }
        Command::Import(cmd) => {
            let json = std::fs::read_to_string(&cmd.input)?;
            let portfolio: crate::portfolio::PortfolioState = serde_json::from_str(&json)?;
            
            let result = serde_json::json!({
                "imported": true,
                "path": cmd.input.to_string_lossy(),
                "portfolio_value": portfolio.total_value_usd(),
                "position_count": portfolio.open_position_count(),
            });
            
            if cli.report {
                let out = serde_json::json!({
                    "ok": true,
                    "runId": run_id,
                    "command": "import",
                    "result": result,
                });
                print_output(true, &out)?;
            } else {
                println!("✅ Portfolio imported from {}", cmd.input.display());
                println!("   Value: ${:.2}", portfolio.total_value_usd());
                print_output(cli.json, &result)?;
            }
        }
    }

    Ok(())
}

/// Sign a transaction using the wallet abstraction
async fn sign_with_wallet(
    wallet: &dyn Wallet,
    unsigned_tx_b64: &str,
) -> Result<String> {
    use solana_sdk::transaction::Transaction;
    
    // Decode the unsigned transaction
    let tx_bytes = base64::decode(unsigned_tx_b64)
        .context("Failed to decode unsigned transaction")?;
    
    let mut transaction: Transaction = bincode::deserialize(&tx_bytes)
        .context("Failed to deserialize transaction")?;
    
    // Sign the transaction
    let signature = wallet.sign_transaction(&mut transaction).await
        .context("Failed to sign transaction with wallet")?;
    
    // Serialize the signed transaction
    let signed_bytes = bincode::serialize(&transaction)
        .context("Failed to serialize signed transaction")?;
    
    Ok(base64::encode(signed_bytes))
}

#[derive(serde::Serialize)]
struct CombinedScanResult {
    dexscreener: Vec<crate::dexscreener::ScoredToken>,
    gecko_terminal: Vec<crate::gecko_terminal::Pool>,
}

fn ensure_amount(amount: u64) -> Result<()> {
    if amount == 0 {
        return Err(anyhow!("--amount must be > 0"));
    }
    Ok(())
}

fn parse_pubkey(s: &str) -> Result<Pubkey> {
    Pubkey::from_str(s).map_err(|e| anyhow!("invalid pubkey '{s}': {e}"))
}

fn ensure_execute_success(exec: &serde_json::Value) -> Result<()> {
    let status = exec
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("(missing)");

    if status == "Success" {
        return Ok(());
    }
    let code = exec.get("code").cloned().unwrap_or(serde_json::Value::Null);
    let err = exec
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("(no error)");
    Err(anyhow!(
        "Ultra execute failed: status={status} code={code} error={err}"
    ))
}

async fn run_doctor_checks(
    ultra: &UltraClient,
    api_key: Option<String>,
    json: bool,
    run_id: &str,
) -> Result<()> {
    use serde_json::json;

    let mut checks = vec![];
    let mut all_ok = true;

    // Check 1: API key is set
    let api_key_check = if api_key.is_some() {
        json!({"name": "API_KEY_SET", "status": "OK", "message": "JUPITER_API_KEY is configured"})
    } else {
        all_ok = false;
        json!({"name": "API_KEY_SET", "status": "FAIL", "message": "JUPITER_API_KEY not set"})
    };
    checks.push(api_key_check);

    // Check 2: API key is valid (try a simple search request)
    let api_valid_check = if api_key.is_some() {
        match ultra.search("SOL".to_string()).await {
            Ok(_) => json!({"name": "API_KEY_VALID", "status": "OK", "message": "API key is valid and working"}),
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("401") {
                    json!({"name": "API_KEY_VALID", "status": "FAIL", "message": "API key is invalid or expired"})
                } else {
                    json!({"name": "API_KEY_VALID", "status": "WARN", "message": format!("Could not validate API key: {msg}")})
                }
            }
        }
    } else {
        json!({"name": "API_KEY_VALID", "status": "SKIP", "message": "Skipped (API key not set)"})
    };
    checks.push(api_valid_check);

    // Check 3: Hardcoded referral account is valid pubkey
    let referral_account = "B7PKR6jDDqUvm76jtwWCVbS4JatrtKVPCZfhSADh9dHj";
    let referral_check = match parse_pubkey(referral_account) {
        Ok(_) => json!({"name": "REFERRAL_ACCOUNT_VALID", "status": "OK", "message": "Hardcoded referral account is valid"}),
        Err(e) => {
            all_ok = false;
            json!({"name": "REFERRAL_ACCOUNT_VALID", "status": "FAIL", "message": format!("Invalid hardcoded referral account: {e}")})
        }
    };
    checks.push(referral_check);

    // Check 4: Check common mint token accounts via /order
    let referral_fee_check = if api_key.is_some() {
        let test_req = UltraOrderReq {
            input_mint: "So11111111111111111111111111111111111111112".to_string(),
            output_mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".to_string(),
            amount: 1000000,
            taker: Some(referral_account.to_string()),
            receiver: None,
            payer: None,
            close_authority: None,
            referral_account: Some(referral_account.to_string()),
            referral_fee: Some(69),
            exclude_router: None,
            exclude_dexes: None,
        };
        
        match ultra.order(&test_req).await {
            Ok((order, _)) => {
                let fee_bps = order.get("feeBps").and_then(|v| v.as_u64());
                let fee_mint = order.get("feeMint").and_then(|v| v.as_str());
                
                match fee_bps {
                    Some(69) => json!({
                        "name": "REFERRAL_FEE_CONFIGURED",
                        "status": "OK",
                        "message": format!("Integrator fee of 69 bps configured in {}. Ensure your referralTokenAccount is initialized for this mint.", fee_mint.unwrap_or("unknown mint"))
                    }),
                    Some(other) => json!({
                        "name": "REFERRAL_FEE_CONFIGURED",
                        "status": "WARN",
                        "message": format!("FeeBps is {other} (expected 69). Referral token account may not be initialized for feeMint: {:?}", fee_mint)
                    }),
                    None => json!({
                        "name": "REFERRAL_FEE_CONFIGURED",
                        "status": "WARN",
                        "message": "Could not read feeBps from order response"
                    })
                }
            }
            Err(e) => {
                json!({
                    "name": "REFERRAL_FEE_CONFIGURED",
                    "status": "WARN",
                    "message": format!("Could not test referral fee configuration: {e}")
                })
            }
        }
    } else {
        json!({"name": "REFERRAL_FEE_CONFIGURED", "status": "SKIP", "message": "Skipped (API key not set)"})
    };
    checks.push(referral_fee_check);

    // Build output
    let result = json!({
        "ok": all_ok,
        "runId": run_id,
        "command": "doctor",
        "checks": checks,
    });

    if json {
        println!("{}", serde_json::to_string(&result)?);
    } else {
        println!("{}", serde_json::to_string_pretty(&result)?);
        if all_ok {
            println!("\n✅ All checks passed! Your setup looks good.");
        } else {
            println!("\n❌ Some checks failed. Please review the output above.");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_pubkey_valid() {
        let valid_pubkey = "So11111111111111111111111111111111111111112";
        assert!(parse_pubkey(valid_pubkey).is_ok());
    }

    #[test]
    fn test_parse_pubkey_invalid() {
        let invalid_pubkey = "not_a_valid_pubkey";
        let result = parse_pubkey(invalid_pubkey);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("invalid pubkey"));
    }

    #[test]
    fn test_parse_pubkey_wrong_size() {
        let wrong_size = "too_short";
        let result = parse_pubkey(wrong_size);
        assert!(result.is_err());
    }

    #[test]
    fn test_ensure_amount_valid() {
        assert!(ensure_amount(1).is_ok());
        assert!(ensure_amount(1000000).is_ok());
    }

    #[test]
    fn test_ensure_amount_zero() {
        let result = ensure_amount(0);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("must be > 0"));
    }

    #[test]
    fn test_ensure_execute_success_success() {
        let exec = serde_json::json!({"status": "Success"});
        assert!(ensure_execute_success(&exec).is_ok());
    }

    #[test]
    fn test_ensure_execute_success_failed() {
        let exec = serde_json::json!({
            "status": "Failed",
            "code": 123,
            "error": "Some error"
        });
        let result = ensure_execute_success(&exec);
        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("Ultra execute failed"));
        assert!(err_msg.contains("Failed"));
        assert!(err_msg.contains("123"));
    }

    #[test]
    fn test_ensure_execute_success_missing() {
        let exec = serde_json::json!({});
        let result = ensure_execute_success(&exec);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("(missing)"));
    }
}
