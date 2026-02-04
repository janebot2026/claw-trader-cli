use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use solana_sdk::{signer::Signer, transaction::VersionedTransaction};

pub fn sign_ultra_base64_transaction(signer: &dyn Signer, unsigned_tx_b64: &str) -> Result<String> {
    let unsigned_bytes = STANDARD
        .decode(unsigned_tx_b64)
        .context("base64 decode unsigned tx")?;
    let decoded: VersionedTransaction =
        bincode::deserialize(&unsigned_bytes).context("bincode tx decode")?;

    let signed = VersionedTransaction::try_new(decoded.message, &[signer])
        .map_err(|e| anyhow!("failed to sign transaction: {e}"))?;
    let signed_bytes = bincode::serialize(&signed).context("bincode tx encode")?;
    Ok(STANDARD.encode(signed_bytes))
}

pub fn extract_ultra_tx_and_request_id(order: &serde_json::Value) -> Result<(String, String)> {
    let request_id = order
        .get("requestId")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("/order response missing requestId"))?
        .to_string();

    let tx = order
        .get("transaction")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("/order response missing transaction"))?;

    if tx.is_empty() {
        let error_code = order
            .get("errorCode")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let error_message = order
            .get("errorMessage")
            .and_then(|v| v.as_str())
            .unwrap_or("(no errorMessage)");
        return Err(anyhow::anyhow!(
            "/order returned empty transaction: errorCode={error_code} errorMessage={error_message}"
        ));
    }

    Ok((tx.to_string(), request_id))
}
