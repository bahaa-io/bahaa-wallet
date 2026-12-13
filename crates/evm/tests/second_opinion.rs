#![allow(clippy::unwrap_used)]

mod common;

use bahaa_chain::{Chain, ChainError, Transfer};
use bahaa_evm::EvmChain;
use bahaa_types::{Address, Amount};
use common::{Log, bsc_on, node, owner, result, word};
use ruint::aliases::U256;
use serde_json::{Value, json};

const GWEI: u128 = 1_000_000_000;

fn serves(tip: u128, owner: u128) -> impl Fn(&str, &Value) -> (u16, Value) + Send + Sync {
    move |method, _| match method {
        "eth_chainId" => result(&json!("0x38")),
        "eth_getBalance" => result(&json!(format!("{:#x}", 10 * GWEI * GWEI))),
        "eth_getTransactionCount" => result(&json!("0x0")),
        "eth_estimateGas" => result(&json!("0x5208")),
        "eth_getCode" => result(&json!("0x")),
        "eth_feeHistory" => result(&json!({"baseFeePerGas": ["0x0", "0x0"]})),
        "eth_maxPriorityFeePerGas" => result(&json!(format!("{tip:#x}"))),
        "eth_call" => result(&json!(word(owner))),
        _ => (502, json!("bad gateway")),
    }
}

fn transfer() -> Transfer {
    Transfer {
        account: 0,
        from: owner(),
        to: Address::Evm([9; 20]),
        asset: "bsc".parse().unwrap(),
        amount: Amount::new(U256::from(GWEI), 18).unwrap(),
        max: false,
        memo: None,
    }
}

#[tokio::test]
async fn a_server_that_asks_for_a_huge_tip_is_outvoted_by_the_second() {
    let greedy = node(Log::default(), serves(500 * GWEI, 1)).await;
    let fair = node(Log::default(), serves(GWEI, 1)).await;
    let chain = EvmChain::new(bsc_on(&[greedy, fair])).unwrap();
    let (_, quote) = chain.prepare(&transfer()).await.unwrap();
    assert_eq!(
        quote.max(),
        Amount::new(U256::from(21_000 * GWEI), 18).unwrap()
    );
}

#[tokio::test]
async fn a_name_two_servers_disagree_on_is_not_trusted() {
    let one = node(Log::default(), serves(GWEI, 1)).await;
    let other = node(Log::default(), serves(GWEI, 2)).await;
    let chain = EvmChain::new(bsc_on(&[one, other])).unwrap();
    let refused = chain.space_id_address("someone.bnb").await.unwrap_err();
    assert!(
        matches!(&refused, ChainError::Network(text) if text.contains("different answers")),
        "{refused}"
    );
}

#[tokio::test]
async fn with_one_server_down_fees_still_work_but_names_wait() {
    let up = node(Log::default(), serves(GWEI, 1)).await;
    let down = node(Log::default(), |method, _| match method {
        "eth_chainId" => result(&json!("0x38")),
        _ => (502, json!("bad gateway")),
    })
    .await;
    let chain = EvmChain::new(bsc_on(&[up, down])).unwrap();
    chain.prepare(&transfer()).await.unwrap();
    let waiting = chain.space_id_address("someone.bnb").await.unwrap_err();
    assert!(
        matches!(&waiting, ChainError::Network(text) if text.contains("only one server")),
        "{waiting}"
    );
}
