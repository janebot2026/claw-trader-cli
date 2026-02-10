use anyhow::{Context, Result};
use async_trait::async_trait;
use solana_sdk::{pubkey::Pubkey, signature::Signature, transaction::Transaction};
use solana_sdk::signer::Signer;
use std::path::PathBuf;

use crate::config::WalletMode;

/// Trait for wallet implementations that can sign transactions
#[async_trait]
pub trait Wallet: Send + Sync {
    /// Get the wallet's public key
    fn pubkey(&self) -> Pubkey;

    /// Sign a transaction
    async fn sign_transaction(
        &self,
        transaction: &mut Transaction,
    ) -> Result<Signature>;

    /// Get the wallet mode type
    fn wallet_mode_type(&self) -> &'static str;
}

/// Local wallet - stores full Ed25519 keypair locally
pub struct LocalWallet {
    keypair: solana_sdk::signature::Keypair,
}

impl LocalWallet {
    /// Load or create a local wallet
    pub fn load_or_create(keypair_path: &PathBuf) -> Result<Self> {
        let keypair = if keypair_path.exists() {
            load_keypair(keypair_path)?
        } else {
            // Create new keypair
            let keypair = solana_sdk::signature::Keypair::new();

            // Ensure parent directory exists
            if let Some(parent) = keypair_path.parent() {
                std::fs::create_dir_all(parent).with_context(|| {
                    format!("Failed to create directory: {}", parent.display())
                })?;
            }

            // Save keypair
            save_keypair(keypair_path, &keypair)?;

            keypair
        };

        Ok(Self { keypair })
    }

    /// Load an existing local wallet (fails if not exists)
    pub fn load(keypair_path: &PathBuf) -> Result<Self> {
        let keypair = load_keypair(keypair_path)?;
        Ok(Self { keypair })
    }
}

#[async_trait]
impl Wallet for LocalWallet {
    fn pubkey(&self) -> Pubkey {
        self.keypair.pubkey()
    }

    async fn sign_transaction(
        &self,
        transaction: &mut Transaction,
    ) -> Result<Signature> {
        transaction
            .try_sign(&[&self.keypair], transaction.message.recent_blockhash)
            .context("Failed to sign transaction")?;
        let sig = transaction
            .signatures
            .first()
            .copied()
            .context("Missing signature after signing")?;
        Ok(sig)
    }

    fn wallet_mode_type(&self) -> &'static str {
        "local"
    }
}

/// Embedded wallet - uses SSS split with Cedros server
pub struct EmbeddedWallet {
    api_key: String,
    cedros_url: String,
    share_path: PathBuf,
    wallet_id: String, // This is the public key
    http_client: reqwest::Client,
}

impl EmbeddedWallet {
    /// Create a new embedded wallet (generates key and splits it)
    pub async fn create(
        api_key: String,
        cedros_url: String,
        share_path: PathBuf,
    ) -> Result<Self> {
        // Generate new keypair
        let keypair = solana_sdk::signature::Keypair::new();
        let wallet_id = keypair.pubkey().to_string();

        // Split private key using SSS (2-of-2 threshold)
        // For 2-of-2, we use simple XOR: share_a ^ share_b = secret
        let secret = keypair.to_bytes();
        let share_a: Vec<u8> = (0..secret.len()).map(|_| rand::random()).collect();
        let share_b: Vec<u8> = secret.iter().zip(&share_a).map(|(s, a)| s ^ a).collect();

        // Ensure parent directory exists
        if let Some(parent) = share_path.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create directory: {}", parent.display())
            })?;
        }

        // Encrypt and save share A locally
        let encrypted_share = encrypt_share(&share_a, &api_key)?;
        save_share(&share_path, &encrypted_share)?;

        // Send share B to Cedros server
        let http_client = reqwest::Client::new();
        Self::register_with_cedros(
            &http_client,
            &cedros_url,
            &api_key,
            &wallet_id,
            &share_b,
        )
        .await?;

        Ok(Self {
            api_key,
            cedros_url,
            share_path,
            wallet_id,
            http_client,
        })
    }

    /// Load an existing embedded wallet
    pub async fn load(
        api_key: String,
        cedros_url: String,
        share_path: PathBuf,
        wallet_id: String,
    ) -> Result<Self> {
        if !share_path.exists() {
            anyhow::bail!(
                "Embedded wallet share not found at {}",
                share_path.display()
            );
        }

        Ok(Self {
            api_key,
            cedros_url,
            share_path,
            wallet_id,
            http_client: reqwest::Client::new(),
        })
    }

    /// Register wallet with Cedros server
    async fn register_with_cedros(
        client: &reqwest::Client,
        cedros_url: &str,
        api_key: &str,
        wallet_id: &str,
        share_b: &[u8],
    ) -> Result<()> {
        let url = format!("{}/v1/wallets", cedros_url.trim_end_matches('/'));

        let request = serde_json::json!({
            "wallet_id": wallet_id,
            "share_b": base64::encode(share_b),
        });

        let response = client
            .post(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .json(&request)
            .send()
            .await
            .context("Failed to register wallet with Cedros")?;

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            anyhow::bail!(
                "Cedros wallet registration failed ({}): {}",
                status,
                text
            );
        }

        Ok(())
    }

    /// Load the encrypted share from disk and decrypt it
    fn load_share(&self) -> Result<Vec<u8>> {
        let encrypted = std::fs::read(&self.share_path)
            .with_context(|| format!("Failed to read share from {}", self.share_path.display()))?;
        decrypt_share(&encrypted, &self.api_key)
    }
}

#[async_trait]
impl Wallet for EmbeddedWallet {
    fn pubkey(&self) -> Pubkey {
        self.wallet_id.parse().expect("Invalid wallet_id")
    }

    async fn sign_transaction(
        &self,
        transaction: &mut Transaction,
    ) -> Result<Signature> {
        // Serialize the unsigned transaction
        let unsigned_tx = bincode::serialize(transaction)
            .context("Failed to serialize transaction")?;

        // Load our share
        let share_a = self.load_share()?;

        // Send to Cedros for signing
        let url = format!(
            "{}/v1/wallets/{}/sign",
            self.cedros_url.trim_end_matches('/'),
            self.wallet_id
        );

        let request = serde_json::json!({
            "unsigned_transaction": base64::encode(&unsigned_tx),
            "share_a": base64::encode(&share_a),
        });

        let response = self
            .http_client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&request)
            .send()
            .await
            .context("Failed to request signature from Cedros")?;

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            anyhow::bail!("Cedros signing failed ({}): {}", status, text);
        }

        let result: serde_json::Value = response
            .json()
            .await
            .context("Failed to parse Cedros response")?;

        let signature_str = result["signature"]
            .as_str()
            .context("Missing signature in Cedros response")?;
        let signature: Signature = signature_str
            .parse()
            .context("Invalid signature format from Cedros")?;

        // Add the signature to the transaction at the signer index
        let signer_index = transaction
            .message
            .account_keys
            .iter()
            .position(|k| k == &self.pubkey())
            .context("Signer pubkey not found in transaction")?;
        if signer_index >= transaction.signatures.len() {
            transaction.signatures.resize(signer_index + 1, Signature::default());
        }
        transaction.signatures[signer_index] = signature;

        Ok(signature)
    }

    fn wallet_mode_type(&self) -> &'static str {
        "embedded"
    }
}

/// Load a Solana keypair from a JSON file
fn load_keypair(path: &PathBuf) -> Result<solana_sdk::signature::Keypair> {
    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read keypair from {}", path.display()))?;

    let bytes: Vec<u8> = serde_json::from_str(&contents)
        .with_context(|| format!("Failed to parse keypair JSON from {}", path.display()))?;

    solana_sdk::signature::Keypair::from_bytes(&bytes)
        .context("Invalid keypair bytes")
}

/// Save a Solana keypair to a JSON file with restrictive permissions
fn save_keypair(
    path: &PathBuf,
    keypair: &solana_sdk::signature::Keypair,
) -> Result<()> {
    let bytes = keypair.to_bytes();
    let json = serde_json::to_vec(&bytes.as_slice())
        .context("Failed to serialize keypair")?;

    std::fs::write(path, json)
        .with_context(|| format!("Failed to write keypair to {}", path.display()))?;

    // Set restrictive permissions (Unix only)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        perms.set_mode(0o600);
        std::fs::set_permissions(path, perms)?;
    }

    Ok(())
}

/// Save an encrypted share to disk
fn save_share(path: &PathBuf, encrypted_share: &[u8]) -> Result<()> {
    std::fs::write(path, encrypted_share)
        .with_context(|| format!("Failed to write share to {}", path.display()))?;

    // Set restrictive permissions (Unix only)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        perms.set_mode(0o600);
        std::fs::set_permissions(path, perms)?;
    }

    Ok(())
}

/// Simple XOR encryption for the share (using API key as basis)
/// In production, you might want to use a proper KDF + AES-GCM
fn encrypt_share(share: &[u8], api_key: &str) -> Result<Vec<u8>> {
    // Derive a key from the API key using a simple hash
    // In production, use PBKDF2 or Argon2
    let key = blake3::hash(api_key.as_bytes());
    let key_bytes = key.as_bytes();

    // XOR the share with the key (repeating as needed)
    let encrypted: Vec<u8> = share
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ key_bytes[i % key_bytes.len()])
        .collect();

    Ok(encrypted)
}

fn decrypt_share(encrypted: &[u8], api_key: &str) -> Result<Vec<u8>> {
    // XOR is symmetric, so encryption and decryption are the same
    encrypt_share(encrypted, api_key)
}

/// Factory function to create the appropriate wallet from config
pub async fn create_wallet_from_mode(wallet_mode: WalletMode) -> Result<Box<dyn Wallet>> {
    match wallet_mode {
        WalletMode::Local { keypair_path } => {
            let wallet = LocalWallet::load_or_create(&keypair_path)?;
            Ok(Box::new(wallet))
        }
        WalletMode::Embedded {
            api_key,
            cedros_url,
            share_path,
            wallet_id,
        } => {
            let wallet =
                EmbeddedWallet::load(api_key, cedros_url, share_path, wallet_id).await?;
            Ok(Box::new(wallet))
        }
    }
}

/// Initialize a new wallet (for the init command)
pub async fn init_wallet(wallet_mode: WalletMode, force: bool) -> Result<String> {
    match wallet_mode {
        WalletMode::Local { keypair_path } => {
            if keypair_path.exists() && !force {
                let wallet = LocalWallet::load(&keypair_path)?;
                return Ok(wallet.pubkey().to_string());
            }
            let wallet = LocalWallet::load_or_create(&keypair_path)?;
            Ok(wallet.pubkey().to_string())
        }
        WalletMode::Embedded {
            api_key,
            cedros_url,
            share_path,
            ..
        } => {
            if share_path.exists() && !force {
                anyhow::bail!(
                    "Embedded wallet already exists at {}. Use --force to recreate.",
                    share_path.display()
                );
            }
            let wallet =
                EmbeddedWallet::create(api_key, cedros_url, share_path).await?;
            Ok(wallet.wallet_id.clone())
        }
    }
}
