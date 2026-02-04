use anyhow::{anyhow, Context, Result};
use solana_client::rpc_client::RpcClient;
use solana_sdk::{commitment_config::CommitmentConfig, signature::Signature};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmationOut {
    pub signature: String,
    pub commitment: String,
    pub ok: bool,
    pub slot: Option<u64>,
    pub err: Option<String>,
    pub elapsed_ms: u64,
}

pub fn parse_commitment(label: &str) -> Result<CommitmentConfig> {
    match label {
        "processed" => Ok(CommitmentConfig::processed()),
        "confirmed" => Ok(CommitmentConfig::confirmed()),
        "finalized" => Ok(CommitmentConfig::finalized()),
        _ => Err(anyhow!(
            "invalid --commitment '{label}' (expected processed|confirmed|finalized)"
        )),
    }
}

pub fn extract_ultra_signature(exec: &serde_json::Value) -> Result<Signature> {
    let sig_str = exec
        .get("signature")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("/execute response missing signature"))?;
    sig_str
        .parse::<Signature>()
        .map_err(|e| anyhow!("invalid signature '{sig_str}': {e}"))
}

pub async fn confirm_signature(
    rpc_url: &str,
    commitment_label: &str,
    commitment: CommitmentConfig,
    signature: Signature,
    timeout_secs: u64,
    poll_ms: u64,
) -> Result<ConfirmationOut> {
    let rpc_url = rpc_url.to_string();
    let commitment_label = commitment_label.to_string();

    tokio::task::spawn_blocking(move || {
        confirm_signature_blocking(
            &rpc_url,
            &commitment_label,
            commitment,
            signature,
            timeout_secs,
            poll_ms,
        )
    })
    .await
    .context("join spawn_blocking")?
}

fn confirm_signature_blocking(
    rpc_url: &str,
    commitment_label: &str,
    commitment: CommitmentConfig,
    signature: Signature,
    timeout_secs: u64,
    poll_ms: u64,
) -> Result<ConfirmationOut> {
    let rpc = RpcClient::new_with_commitment(rpc_url.to_string(), commitment);
    let start = std::time::Instant::now();
    let timeout = std::time::Duration::from_secs(timeout_secs);

    loop {
        if start.elapsed() > timeout {
            return Ok(ConfirmationOut {
                signature: signature.to_string(),
                commitment: commitment_label.to_string(),
                ok: false,
                slot: None,
                err: Some("confirmation timeout".to_string()),
                elapsed_ms: start.elapsed().as_millis() as u64,
            });
        }

        let statuses = rpc
            .get_signature_statuses(&[signature])
            .context("rpc get_signature_statuses")?;
        let st = statuses.value.into_iter().next().flatten();

        if let Some(st) = st {
            let err = st.err.map(|e| e.to_string());
            let ok = err.is_none();
            return Ok(ConfirmationOut {
                signature: signature.to_string(),
                commitment: commitment_label.to_string(),
                ok,
                slot: Some(st.slot),
                err,
                elapsed_ms: start.elapsed().as_millis() as u64,
            });
        }

        std::thread::sleep(std::time::Duration::from_millis(poll_ms));
    }
}
