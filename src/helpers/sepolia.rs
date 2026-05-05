use num_bigint::BigUint;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{error::{AppError, AppResult}, state::AppState};

pub const USDC_SEPOLIA_CONTRACT: &str = "0x1c7d4b196cb0c7b01d743fbc6116a902379c7238";
const TRANSFER_TOPIC: &str =
    "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";

#[derive(Debug, Deserialize)]
struct RpcLog {
    address: String,
    topics: Vec<String>,
    data: String,
}

#[derive(Debug, Deserialize)]
struct RpcReceipt {
    status: String,
    #[serde(rename = "blockNumber")]
    block_number: String,
    logs: Vec<RpcLog>,
}

#[derive(Debug, Deserialize)]
struct RpcEnvelope<T> {
    result: Option<T>,
    error: Option<RpcErr>,
}

#[derive(Debug, Deserialize)]
struct RpcErr {
    message: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct VerifiedTransfer {
    #[serde(rename = "fromAddress")]
    pub from_address: String,
    #[serde(rename = "toAddress")]
    pub to_address: String,
    #[serde(rename = "amountUsdcCents")]
    pub amount_usdc_cents: i32,
    #[serde(rename = "blockNumber")]
    pub block_number: i32,
}

fn topic_to_address(topic: &str) -> String {
    format!("0x{}", topic[topic.len().saturating_sub(40)..].to_lowercase())
}

fn parse_hex_u128(s: &str) -> Option<BigUint> {
    let trimmed = s.trim_start_matches("0x");
    BigUint::parse_bytes(trimmed.as_bytes(), 16)
}

fn raw_to_cents(raw: &BigUint) -> i32 {
    // USDC has 6 decimals on-chain; cents has 2. cents = raw / 10_000.
    let divisor = BigUint::from(10_000u32);
    let cents = raw / divisor;
    cents.iter_u32_digits().next().unwrap_or(0) as i32
}

pub async fn verify_usdc_transfer(
    state: &AppState,
    tx_hash: &str,
    expected_to: &str,
) -> AppResult<VerifiedTransfer> {
    if !crate::helpers::validation::is_tx_hash(tx_hash) {
        return Err(AppError::Validation("Invalid transaction hash".into()));
    }

    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "eth_getTransactionReceipt",
        "params": [tx_hash],
    });
    let res = state
        .http
        .post(&state.config.sepolia_rpc_url)
        .json(&body)
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("Sepolia RPC failed: {e}")))?;
    if !res.status().is_success() {
        return Err(AppError::Upstream(format!("Sepolia RPC status {}", res.status())));
    }
    let env: RpcEnvelope<RpcReceipt> = res
        .json()
        .await
        .map_err(|e| AppError::Upstream(format!("Sepolia RPC parse: {e}")))?;
    if let Some(err) = env.error {
        return Err(AppError::Upstream(format!("Sepolia RPC error: {}", err.message)));
    }
    let receipt = env
        .result
        .ok_or_else(|| AppError::Validation("Transaction not found yet — wait for confirmation and retry".into()))?;
    if receipt.status != "0x1" {
        return Err(AppError::Validation("Transaction failed on-chain".into()));
    }

    let expected_to_lc = expected_to.to_lowercase();
    let usdc_log = receipt
        .logs
        .iter()
        .find(|log| {
            log.address.to_lowercase() == USDC_SEPOLIA_CONTRACT
                && log.topics.first().map(|t| t.as_str()) == Some(TRANSFER_TOPIC)
        })
        .ok_or_else(|| AppError::Validation("No USDC Transfer event in this transaction".into()))?;
    if usdc_log.topics.len() < 3 {
        return Err(AppError::Validation("Malformed USDC Transfer log".into()));
    }
    let from_address = topic_to_address(&usdc_log.topics[1]);
    let to_address = topic_to_address(&usdc_log.topics[2]);
    if to_address != expected_to_lc {
        return Err(AppError::Validation(format!(
            "USDC was sent to {to_address}, not the Vara deposit address"
        )));
    }

    let amount_raw = parse_hex_u128(&usdc_log.data)
        .ok_or_else(|| AppError::Validation("Invalid transfer amount".into()))?;
    if amount_raw == BigUint::from(0u32) {
        return Err(AppError::Validation("Transfer amount is zero".into()));
    }
    let cents = raw_to_cents(&amount_raw);

    let block_number = i32::from_str_radix(receipt.block_number.trim_start_matches("0x"), 16)
        .map_err(|_| AppError::Internal("Invalid block number from RPC".into()))?;

    Ok(VerifiedTransfer {
        from_address,
        to_address,
        amount_usdc_cents: cents,
        block_number,
    })
}
