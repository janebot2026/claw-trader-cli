use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use solana_account_decoder::UiAccountData;
use solana_client::rpc_client::RpcClient;
use solana_sdk::{commitment_config::CommitmentConfig, program_pack::Pack, pubkey::Pubkey};
use spl_token::state::Account as TokenAccount;
use std::str::FromStr;

/// Token balance information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenBalance {
    pub mint: String,
    pub balance: u64,
    pub decimals: u8,
    pub ui_amount: f64,
}

/// Complete wallet balance information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletBalanceInfo {
    pub address: String,
    pub sol_balance: f64,
    pub sol_balance_lamports: u64,
    pub token_balances: Vec<TokenBalance>,
    pub total_token_accounts: usize,
}

/// RPC-based balance fetcher
pub struct BalanceFetcher {
    client: RpcClient,
}

impl BalanceFetcher {
    pub fn new(rpc_url: &str) -> Result<Self> {
        let client =
            RpcClient::new_with_commitment(rpc_url.to_string(), CommitmentConfig::confirmed());
        Ok(Self { client })
    }

    /// Fetch native SOL balance
    pub fn get_sol_balance(&self, address: &str) -> Result<f64> {
        let pubkey = Pubkey::from_str(address).map_err(|e| anyhow!("Invalid address: {}", e))?;

        let lamports = self
            .client
            .get_balance(&pubkey)
            .context("Failed to fetch SOL balance")?;

        Ok(lamports as f64 / 1_000_000_000.0)
    }

    /// Fetch all token balances for an address
    pub fn get_token_balances(&self, address: &str) -> Result<Vec<TokenBalance>> {
        let pubkey = Pubkey::from_str(address).map_err(|e| anyhow!("Invalid address: {}", e))?;

        let token_accounts = self
            .client
            .get_token_accounts_by_owner(
                &pubkey,
                solana_client::rpc_request::TokenAccountsFilter::ProgramId(spl_token::ID),
            )
            .context("Failed to fetch token accounts")?;

        let mut balances = Vec::new();

        for account in token_accounts {
            // Get the account data bytes from UiAccountData
            let data: Vec<u8> = match account.account.data {
                UiAccountData::LegacyBinary(data) => data.into_bytes(),
                UiAccountData::Binary(data, _) => data.into_bytes(),
                _ => continue, // Skip other formats (Json, etc.)
            };

            if data.len() < TokenAccount::LEN {
                continue; // Invalid token account
            }

            // Parse token account using spl_token Pack trait
            if let Ok(token_account) = TokenAccount::unpack(&data) {
                // Skip zero balance accounts
                if token_account.amount > 0 {
                    // Fetch mint to get decimals
                    let decimals = self.get_mint_decimals(&token_account.mint).unwrap_or(0);

                    let ui_amount = token_account.amount as f64 / 10_f64.powi(decimals as i32);

                    balances.push(TokenBalance {
                        mint: token_account.mint.to_string(),
                        balance: token_account.amount,
                        decimals,
                        ui_amount,
                    });
                }
            }
        }

        Ok(balances)
    }

    /// Get complete wallet info (SOL + tokens)
    pub fn get_wallet_info(&self, address: &str) -> Result<WalletBalanceInfo> {
        let sol_balance = self.get_sol_balance(address)?;
        let sol_balance_lamports = (sol_balance * 1_000_000_000.0) as u64;
        let token_balances = self.get_token_balances(address)?;
        let total_token_accounts = token_balances.len();

        Ok(WalletBalanceInfo {
            address: address.to_string(),
            sol_balance,
            sol_balance_lamports,
            token_balances,
            total_token_accounts,
        })
    }

    /// Get mint decimals from the mint account
    fn get_mint_decimals(&self, mint: &Pubkey) -> Result<u8> {
        use spl_token::state::Mint;

        let account = self
            .client
            .get_account(mint)
            .context("Failed to fetch mint account")?;

        let mint_state = Mint::unpack(&account.data)
            .map_err(|e| anyhow!("Failed to parse mint account: {}", e))?;

        Ok(mint_state.decimals)
    }

    /// Get single token balance
    pub fn get_single_token_balance(&self, owner: &str, mint: &str) -> Result<TokenBalance> {
        let owner_pubkey =
            Pubkey::from_str(owner).map_err(|e| anyhow!("Invalid owner address: {}", e))?;
        let mint_pubkey =
            Pubkey::from_str(mint).map_err(|e| anyhow!("Invalid mint address: {}", e))?;

        let token_account =
            spl_associated_token_account::get_associated_token_address(&owner_pubkey, &mint_pubkey);

        let account = self
            .client
            .get_account(&token_account)
            .context("Token account not found")?;

        // Parse token account data using Pack trait
        let state = TokenAccount::unpack(&account.data)
            .map_err(|e| anyhow!("Failed to parse token account: {}", e))?;

        // Fetch mint to get decimals
        let decimals = self
            .get_mint_decimals(&Pubkey::from_str(mint).map_err(|e| anyhow!("Invalid mint: {}", e))?)
            .unwrap_or(0);

        let ui_amount = state.amount as f64 / 10_f64.powi(decimals as i32);

        Ok(TokenBalance {
            mint: mint.to_string(),
            balance: state.amount,
            decimals,
            ui_amount,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_balance_fetcher_creation() {
        let fetcher = BalanceFetcher::new("https://api.mainnet-beta.solana.com");
        assert!(fetcher.is_ok());
    }

    #[test]
    fn test_invalid_address() {
        let fetcher = BalanceFetcher::new("https://api.mainnet-beta.solana.com").unwrap();
        let result = fetcher.get_sol_balance("invalid");
        assert!(result.is_err());
    }
}
