use alloy_consensus::TxEip1559;
use alloy_primitives::TxKind;
use bahaa_chain::{
    Balance, Chain, ChainError, Decimals, Decoded, Failure, FeeItem, FeeLine, FeeOption, FeeQuote,
    FeeRate, MAX_MEMO, Pace, RateUnit, Replace, Signed, Speed, Transfer, TxId, TxStatus, Wait,
    abi_text, amount, enough, on_network, parse_nft_transfer, parse_transfer, transfer_data,
};
use bahaa_config::{ChainKind, Coin, Feature, Network, Protocol};
use bahaa_crypto::{DerivationPath, Seed, secp256k1_address};
use bahaa_types::{Address, Amount, AssetId, MAX_DECIMALS, NftId, is_plain_text};
use futures_util::future::{try_join, try_join_all, try_join3};
use ruint::aliases::U256;
use serde_json::{Value, json};

mod calls;
mod ens;
mod linking;
mod logs;
mod names;
mod nfts;
mod replace;
mod rollup;
mod watch;

pub use calls::EvmCall;
pub use ens::normalize as ens_normalize;
pub use linking::EvmLinking;
pub use names::{
    ens_coins, name_homes, space_id_home, unstoppable_chains, unstoppable_codes,
    unstoppable_normalize, unstoppable_readers,
};

use crate::rpc::{Evm, Rpc, quantity};
use crate::tx;

const BALANCE_OF: &str = "70a08231";
const DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];
const SYMBOL: &str = "95d89b41";
const NAME: &str = "06fdde03";
const PLAIN_GAS: u64 = 21_000;
const GWEI_DECIMALS: u8 = 9;
const HISTORY_BLOCKS: u64 = 20;
const PERCENTILES: [u8; 3] = [10, 50, 90];

#[derive(Debug)]
pub struct EvmChain {
    network: Network,
    chain_id: u64,
    rpc: Rpc,
    decimals: Decimals,
    listings: nfts::Listings,
}

struct Held {
    native: U256,
    token: U256,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvmPlan {
    transfer: Transfer,
    tx: TxEip1559,
}

impl EvmChain {
    pub fn new(network: Network) -> Result<Self, ChainError> {
        let ChainKind::Evm { chain_id, .. } = network.kind else {
            return Err(ChainError::Invalid("not an EVM network"));
        };
        let (calls, listings) = network
            .endpoints
            .iter()
            .cloned()
            .partition(|endpoint| endpoint.protocol == Protocol::JsonRpc);
        Ok(Self {
            rpc: Rpc::new(calls, Evm { chain_id })?,
            listings: nfts::Listings::new(listings)?,
            network,
            chain_id,
            decimals: Decimals::default(),
        })
    }

    fn native(&self, units: U256) -> Result<Amount, ChainError> {
        amount(units, self.network.native.decimals)
    }

    fn known_decimals(&self, contract: &[u8; 20]) -> Option<u8> {
        self.decimals.get(&self.network, &Address::Evm(*contract))
    }

    fn symbol(&self, contract: &[u8; 20]) -> String {
        bahaa_chain::symbol(&self.network, &Address::Evm(*contract))
    }

    async fn token_decimals(&self, contract: &[u8; 20]) -> Result<u8, ChainError> {
        if let Some(decimals) = self.known_decimals(contract) {
            return Ok(decimals);
        }
        let reply = self.read_agreed(contract, &DECIMALS).await?;
        if reply.is_empty() {
            return Err(ChainError::Invalid("this address is not a token contract"));
        }
        let reported = bahaa_chain::abi::uint(&reply, 0).ok_or_else(ChainError::malformed)?;
        let decimals = u8::try_from(reported)
            .ok()
            .filter(|decimals| *decimals <= MAX_DECIMALS)
            .ok_or(ChainError::Invalid(
                "this token reports impossible decimals",
            ))?;
        self.decimals.learn(Address::Evm(*contract), decimals);
        Ok(decimals)
    }

    async fn call_text(&self, contract: &[u8; 20], selector: &str) -> Result<String, ChainError> {
        let reply = self
            .rpc
            .call(
                "eth_call",
                json!([{"to": hex(contract), "data": format!("0x{selector}")}, "latest"]),
            )
            .await?;
        let data = reply
            .as_str()
            .and_then(|text| text.strip_prefix("0x"))
            .and_then(|digits| alloy_primitives::hex::decode(digits).ok())
            .ok_or_else(ChainError::malformed)?;
        if data.is_empty() {
            return Err(ChainError::Invalid("this address is not a token contract"));
        }
        abi_text(&data).ok_or(ChainError::Invalid("this token reports unreadable details"))
    }

    async fn call_uint(&self, contract: &[u8; 20], data: &str) -> Result<U256, ChainError> {
        let reply = self
            .rpc
            .call(
                "eth_call",
                json!([{"to": hex(contract), "data": data}, "latest"]),
            )
            .await?;
        if reply.as_str() == Some("0x") {
            return Err(ChainError::Invalid("this address is not a token contract"));
        }
        quantity(&reply)
    }

    async fn native_balance(&self, owner: &[u8; 20]) -> Result<U256, ChainError> {
        quantity(
            &self
                .rpc
                .call("eth_getBalance", json!([hex(owner), "latest"]))
                .await?,
        )
    }

    async fn token_balance(
        &self,
        owner: &[u8; 20],
        contract: &[u8; 20],
    ) -> Result<U256, ChainError> {
        self.call_uint(contract, &format!("0x{BALANCE_OF}{}", word(owner)))
            .await
    }

    async fn fees(&self) -> Result<Market, ChainError> {
        let (histories, suggested) = Box::pin(try_join(
            self.rpc.twice(
                "eth_feeHistory",
                json!([format!("{HISTORY_BLOCKS:#x}"), "latest", PERCENTILES]),
                |history| {
                    let next = history["baseFeePerGas"]
                        .as_array()
                        .and_then(|fees| fees.last())
                        .ok_or(ChainError::Unsupported("networks without EIP-1559 fees"))?;
                    Ok((quantity(next)?, history["reward"].clone()))
                },
            ),
            self.rpc
                .twice("eth_maxPriorityFeePerGas", json!([]), quantity),
        ))
        .await?;
        let lowest = suggested
            .into_iter()
            .min()
            .ok_or_else(ChainError::malformed)?;
        histories
            .iter()
            .map(|(base, reward)| Market::read(*base, lowest, reward))
            .reduce(|one, other| Ok(one?.lower(&other?)))
            .ok_or_else(ChainError::malformed)?
    }
}

impl EvmChain {
    async fn nonce(&self, from: &[u8; 20]) -> Result<u64, ChainError> {
        let nonce = self
            .rpc
            .call("eth_getTransactionCount", json!([hex(from), "pending"]))
            .await?;
        u64::try_from(quantity(&nonce)?).map_err(|_| ChainError::Invalid("impossible nonce"))
    }

    async fn send_raw(&self, signed: &Signed, need: Option<Feature>) -> Result<TxId, ChainError> {
        let ours = |reply: &Value| {
            reply.as_str().map(str::to_ascii_lowercase).as_deref() == Some(signed.id.as_str())
        };
        self.rpc
            .call_all(
                need,
                "eth_sendRawTransaction",
                json!([hex(&signed.bytes)]),
                |reply| match reply {
                    Ok(reply) if ours(&reply) => Ok(()),
                    Ok(_) => Err(Failure::Retry(ChainError::Network(
                        "the node answered with another transaction id".to_owned(),
                    ))),
                    Err(Failure::Fatal(ChainError::Rejected(message)))
                        if already_known(&message) =>
                    {
                        Ok(())
                    }
                    Err(other) => Err(other),
                },
            )
            .await?;
        Ok(signed.id.clone())
    }
}

impl EvmChain {
    async fn held(&self, from: &[u8; 20], token: Option<&[u8; 20]>) -> Result<Held, ChainError> {
        let native = self.native_balance(from);
        match token {
            None => Ok(Held {
                native: native.await?,
                token: U256::ZERO,
            }),
            Some(contract) => {
                let (native, token) = try_join(native, self.token_balance(from, contract)).await?;
                Ok(Held { native, token })
            }
        }
    }

    async fn resolve(&self, held: &Held, transfer: &Transfer) -> Result<Transfer, ChainError> {
        let mut transfer = transfer.clone();
        if !transfer.max {
            return Ok(transfer);
        }
        let all = match transfer.asset.contract().map(bytes).transpose()? {
            None => self.native(held.native)?,
            Some(contract) => amount(held.token, self.token_decimals(&contract).await?)?,
        };
        transfer.take_all(all)?;
        Ok(transfer)
    }

    fn leave_fees(
        &self,
        transfer: &mut Transfer,
        tx: &mut TxEip1559,
        max: U256,
    ) -> Result<(), ChainError> {
        let balance = tx.value;
        let Some(left) = balance.checked_sub(max).filter(|left| !left.is_zero()) else {
            return Err(ChainError::insufficient(
                self.network.native.symbol.clone(),
                max.checked_add(U256::from(1u8))
                    .ok_or_else(ChainError::overflow)?,
                balance,
                self.network.native.decimals,
            ));
        };
        tx.value = left;
        transfer.amount = self.native(left)?;
        Ok(())
    }

    fn memo_allowed(transfer: &Transfer) -> Result<(), ChainError> {
        if transfer.memo.is_some() && transfer.asset.contract().is_some() {
            return Err(ChainError::Unsupported("memos on token transfers"));
        }
        Ok(())
    }

    async fn route(&self, transfer: &Transfer) -> Result<Route, ChainError> {
        Self::memo_allowed(transfer)?;
        let to = bytes(&transfer.to)?;
        let units = transfer.amount.units();
        let route = match transfer.asset.contract().map(bytes).transpose()? {
            None => Route {
                call_to: to,
                value: units,
                data: match &transfer.memo {
                    Some(memo) => self.memo_to(&to, memo).await?,
                    None => Vec::new(),
                },
                token: None,
                decimals: self.network.native.decimals,
            },
            Some(contract) => Route {
                call_to: contract,
                value: U256::ZERO,
                data: transfer_data(&to, units),
                token: Some(contract),
                decimals: self.token_decimals(&contract).await?,
            },
        };
        if transfer.amount.decimals() != route.decimals {
            return Err(ChainError::Invalid(
                "the amount uses the wrong number of decimals",
            ));
        }
        Ok(route)
    }

    async fn memo_to(&self, to: &[u8; 20], memo: &str) -> Result<Vec<u8>, ChainError> {
        let code = self
            .rpc
            .call("eth_getCode", json!([hex(to), "latest"]))
            .await?;
        if code.as_str() != Some("0x") {
            return Err(ChainError::Invalid(
                "this address has contract code, a memo would run as a call",
            ));
        }
        Ok(memo.as_bytes().to_vec())
    }

    async fn estimate(&self, from: &[u8; 20], route: &Route) -> Result<u64, ChainError> {
        let call = json!([{
            "from": hex(from),
            "to": hex(&route.call_to),
            "value": format!("{:#x}", route.value),
            "data": hex(&route.data),
        }]);
        u64::try_from(quantity(&self.rpc.call("eth_estimateGas", call).await?)?)
            .map_err(|_| ChainError::Invalid("impossible gas estimate"))
    }

    async fn priced_tx(
        &self,
        from: &[u8; 20],
        nonce: u64,
        route: &Route,
        speed: Speed,
    ) -> Result<(TxEip1559, Fees), ChainError> {
        let estimate = self.estimate(from, route).await?;
        let gas_limit = if route.data.is_empty() && estimate == PLAIN_GAS {
            estimate
        } else {
            estimate.saturating_add(estimate / 5)
        };
        let market = self.fees().await?;
        let mut fees = self.priced_at(&market, speed, (estimate, gas_limit))?;
        let tx = TxEip1559 {
            chain_id: self.chain_id,
            nonce,
            gas_limit,
            max_fee_per_gas: u128::try_from(fees.max_fee).map_err(|_| ChainError::overflow())?,
            max_priority_fee_per_gas: u128::try_from(fees.tip)
                .map_err(|_| ChainError::overflow())?,
            to: TxKind::Call(route.call_to.into()),
            value: route.value,
            input: route.data.clone().into(),
            ..TxEip1559::default()
        };
        let gas = fees.expected;
        if self.is_rollup() {
            self.add_rollup_fees(&tx, estimate, &mut fees).await?;
        }
        let extra = fees.expected.saturating_sub(gas);
        fees.options = Speed::CHOICES
            .into_iter()
            .filter_map(|choice| {
                let option = self
                    .priced_at(&market, choice, (estimate, gas_limit))
                    .ok()?;
                Some((
                    choice,
                    option.expected.checked_add(extra)?,
                    option.wait,
                    option.tip,
                ))
            })
            .collect();
        Ok((tx, fees))
    }

    fn priced_at(
        &self,
        market: &Market,
        speed: Speed,
        gas: (u64, u64),
    ) -> Result<Fees, ChainError> {
        let tip = market.tip(speed)?;
        let max_fee = market
            .base
            .checked_mul(U256::from(2u8))
            .and_then(|fee| fee.checked_add(tip))
            .ok_or_else(ChainError::overflow)?;
        let mut fees = self.priced(gas, market.base, tip, max_fee)?;
        fees.wait = Some(market.wait(tip, self.network.block_ms));
        Ok(fees)
    }

    fn priced(
        &self,
        (estimate, gas_limit): (u64, u64),
        base: U256,
        tip: U256,
        max_fee: U256,
    ) -> Result<Fees, ChainError> {
        let price = base
            .checked_add(tip)
            .ok_or_else(ChainError::overflow)?
            .min(max_fee);
        let max = U256::from(gas_limit)
            .checked_mul(max_fee)
            .ok_or_else(ChainError::overflow)?;
        let expected = U256::from(estimate)
            .checked_mul(price)
            .ok_or_else(ChainError::overflow)?;
        Ok(Fees {
            max_fee,
            tip,
            max,
            expected,
            wait: None,
            options: Vec::new(),
            lines: vec![(
                FeeItem::Gas {
                    units: estimate,
                    price: self.native(price)?,
                },
                expected,
            )],
        })
    }

    fn fee_quote(&self, fees: Fees) -> Result<FeeQuote, ChainError> {
        let lines = fees
            .lines
            .into_iter()
            .map(|(item, units)| {
                Ok(FeeLine {
                    item,
                    amount: self.native(units)?,
                })
            })
            .collect::<Result<Vec<_>, ChainError>>()?;
        let block = Wait::blocks(1, self.network.block_ms);
        let options = fees
            .options
            .into_iter()
            .map(|(speed, expected, wait, tip)| {
                Ok(FeeOption {
                    speed,
                    fee: self.native(expected)?,
                    pace: Pace {
                        rate: gwei(tip),
                        wait: wait.or(Some(block)),
                    },
                })
            })
            .collect::<Result<Vec<_>, ChainError>>()?;
        Ok(
            FeeQuote::new(self.native(fees.max)?, self.native(fees.expected)?, lines)?
                .paced(Pace {
                    rate: gwei(fees.max_fee),
                    wait: fees.wait.or(Some(block)),
                })
                .offering(options),
        )
    }

    fn funds(
        &self,
        held: &Held,
        transfer: &Transfer,
        route: &Route,
        max: U256,
    ) -> Result<(), ChainError> {
        let (symbol, decimals) = (&self.network.native.symbol, self.network.native.decimals);
        let units = transfer.amount.units();
        match route.token {
            None if transfer.asset.is_nft() => enough(symbol, max, held.native, decimals)?,
            None => {
                let needed = units.checked_add(max).ok_or_else(ChainError::overflow)?;
                enough(symbol, needed, held.native, decimals)?;
            }
            Some(contract) => {
                enough(&self.symbol(&contract), units, held.token, route.decimals)?;
                enough(symbol, max, held.native, decimals)?;
            }
        }
        Ok(())
    }
}

struct Route {
    call_to: [u8; 20],
    value: U256,
    data: Vec<u8>,
    token: Option<[u8; 20]>,
    decimals: u8,
}

pub(crate) fn gwei(wei: U256) -> Option<FeeRate> {
    Some(FeeRate {
        amount: Amount::new(wei, GWEI_DECIMALS).ok()?,
        unit: RateUnit::Gwei,
    })
}

struct Fees {
    max_fee: U256,
    tip: U256,
    max: U256,
    expected: U256,
    wait: Option<Wait>,
    options: Vec<(Speed, U256, Option<Wait>, U256)>,
    lines: Vec<(FeeItem, U256)>,
}

pub(crate) struct Market {
    pub base: U256,
    tips: [U256; 3],
    levels: Vec<u64>,
}

impl Market {
    fn read(base: U256, suggested: U256, reward: &Value) -> Result<Self, ChainError> {
        let rows: Vec<Vec<U256>> = match reward {
            Value::Null => Vec::new(),
            Value::Array(rows) => rows
                .iter()
                .map(|row| {
                    row.as_array()
                        .filter(|row| row.len() == PERCENTILES.len())
                        .ok_or_else(ChainError::malformed)?
                        .iter()
                        .map(quantity)
                        .collect()
                })
                .collect::<Result<_, ChainError>>()?,
            _ => return Err(ChainError::malformed()),
        };
        let median = |column: usize| {
            let mut values: Vec<U256> = rows.iter().map(|row| row[column]).collect();
            values.sort_unstable();
            values.get(values.len() / 2).copied().unwrap_or(suggested)
        };
        let normal = median(1).max(suggested);
        Ok(Self {
            base,
            tips: [median(0).min(normal), normal, median(2).max(normal)],
            levels: rows
                .iter()
                .map(|row| u64::try_from(row[0]).unwrap_or(u64::MAX))
                .collect(),
        })
    }

    fn lower(self, other: &Self) -> Self {
        Self {
            base: self.base.min(other.base),
            tips: [0, 1, 2].map(|speed| self.tips[speed].min(other.tips[speed])),
            levels: self.levels,
        }
    }

    pub(crate) fn normal(&self) -> (U256, U256) {
        (self.base, self.tips[1])
    }

    fn tip(&self, speed: Speed) -> Result<U256, ChainError> {
        Ok(match speed {
            Speed::Slow => self.tips[0],
            Speed::Normal => self.tips[1],
            Speed::Fast => self.tips[2],
            Speed::Custom(rate) => {
                let places = rate.amount.decimals();
                if rate.unit != RateUnit::Gwei || places > GWEI_DECIMALS {
                    return Err(ChainError::Invalid(
                        "an EVM priority fee is in gwei with at most 9 decimals",
                    ));
                }
                rate.amount
                    .units()
                    .checked_mul(U256::from(10u8).pow(U256::from(GWEI_DECIMALS - places)))
                    .ok_or_else(ChainError::overflow)?
            }
        })
    }

    fn wait(&self, tip: U256, block_ms: u32) -> Wait {
        let tip = u64::try_from(tip).unwrap_or(u64::MAX);
        Wait::fitting(&self.levels, tip, 0, block_ms).unwrap_or_else(|| Wait::blocks(1, block_ms))
    }
}

impl Fees {
    fn add(&mut self, item: FeeItem, expected: U256, max: U256) -> Result<(), ChainError> {
        self.expected = self
            .expected
            .checked_add(expected)
            .ok_or_else(ChainError::overflow)?;
        self.max = self.max.checked_add(max).ok_or_else(ChainError::overflow)?;
        self.lines.push((item, expected));
        Ok(())
    }
}

impl Chain for EvmChain {
    type Plan = EvmPlan;

    fn network(&self) -> &Network {
        &self.network
    }

    fn derive(&self, seed: &Seed, account: u32) -> Result<Address, ChainError> {
        derive(seed, account)
    }

    async fn balances(
        &self,
        address: &Address,
        assets: &[AssetId],
    ) -> Result<Vec<Balance>, ChainError> {
        let owner = bytes(address)?;
        on_network(&self.network.id, assets)?;
        try_join_all(assets.iter().map(|asset| async {
            let amount = match asset.contract() {
                None => self.native(self.native_balance(&owner).await?)?,
                Some(contract) => {
                    let contract = bytes(contract)?;
                    let (decimals, units) = try_join(
                        self.token_decimals(&contract),
                        self.token_balance(&owner, &contract),
                    )
                    .await?;
                    amount(units, decimals)?
                }
            };
            Ok(Balance {
                asset: asset.clone(),
                amount,
                staked: None,
            })
        }))
        .await
    }

    async fn prepare_with(
        &self,
        transfer: &Transfer,
        speed: Speed,
    ) -> Result<(EvmPlan, FeeQuote), ChainError> {
        if transfer.asset.is_nft() {
            return self.prepare_nft(transfer, speed).await;
        }
        let from = bytes(&transfer.from)?;
        transfer.check(&self.network.id)?;
        Self::memo_allowed(transfer)?;
        let token = transfer.asset.contract().map(bytes).transpose()?;
        let (held, nonce) = try_join(self.held(&from, token.as_ref()), self.nonce(&from)).await?;
        let mut transfer = self.resolve(&held, transfer).await?;
        let route = self.route(&transfer).await?;
        self.funds(&held, &transfer, &route, U256::ZERO)?;
        let (mut tx, fees) = self.priced_tx(&from, nonce, &route, speed).await?;
        if transfer.max && route.token.is_none() {
            self.leave_fees(&mut transfer, &mut tx, fees.max)?;
        }
        self.funds(&held, &transfer, &route, fees.max)?;
        Ok((EvmPlan { transfer, tx }, self.fee_quote(fees)?))
    }

    fn planned<'a>(&self, plan: &'a EvmPlan) -> &'a Transfer {
        &plan.transfer
    }

    async fn replace(
        &self,
        original: &Signed,
        account: u32,
        how: Replace,
    ) -> Result<(EvmPlan, FeeQuote), ChainError> {
        self.replacement(original, account, how).await
    }

    fn sign(&self, plan: &EvmPlan, seed: &Seed) -> Result<Signed, ChainError> {
        signed(&plan.tx, seed, plan.transfer.account, &plan.transfer.from)
    }

    fn decode(&self, signed: &Signed) -> Result<Decoded, ChainError> {
        let parsed = tx::parse(&signed.bytes)?;
        if parsed.tx.chain_id != self.chain_id {
            return Err(ChainError::Mismatch("the network"));
        }
        let TxKind::Call(target) = parsed.tx.to else {
            return Err(ChainError::Invalid("contract creation is not a transfer"));
        };
        let target = target.into_array();
        let memo = memo(&parsed.tx.input);
        let (to, asset, amount) = if parsed.tx.input.is_empty() || memo.is_some() {
            (
                target,
                AssetId::Native(self.network.id.clone()),
                self.native(parsed.tx.value)?,
            )
        } else if let Some(moved) = parse_nft_transfer(&parsed.tx.input) {
            if moved.from != parsed.from || !parsed.tx.value.is_zero() {
                return Err(ChainError::Invalid("not a plain NFT transfer"));
            }
            let nft = NftId::new(Address::Evm(target), Some(moved.id))
                .map_err(|_| ChainError::Invalid("not a plain NFT transfer"))?;
            (
                moved.to,
                AssetId::Nft(self.network.id.clone(), Box::new(nft)),
                amount(moved.units, 0)?,
            )
        } else {
            let (to, units) = parse_transfer(&parsed.tx.input)
                .ok_or(ChainError::Invalid("not a plain token transfer"))?;
            if !parsed.tx.value.is_zero() {
                return Err(ChainError::Invalid(
                    "a token transfer must not also send coins",
                ));
            }
            let decimals = self.known_decimals(&target).ok_or(ChainError::Invalid(
                "unknown token, prepare the transfer first",
            ))?;
            (
                to,
                AssetId::Token(self.network.id.clone(), Address::Evm(target)),
                amount(units, decimals)?,
            )
        };
        Ok(Decoded {
            from: Address::Evm(parsed.from),
            to: Address::Evm(to),
            asset,
            amount,
            everything: false,
            sequence: Some(parsed.tx.nonce),
            expires_at: None,
            memo,
        })
    }

    async fn broadcast(&self, signed: &Signed) -> Result<TxId, ChainError> {
        self.send_raw(signed, None).await
    }

    async fn status(
        &self,
        id: &TxId,
        _from: &Address,
        _expires_at: Option<u64>,
    ) -> Result<TxStatus, ChainError> {
        let receipt = self
            .rpc
            .call("eth_getTransactionReceipt", json!([id.as_str()]))
            .await?;
        if receipt.is_null() {
            let known = self
                .rpc
                .twice("eth_getTransactionByHash", json!([id.as_str()]), |reply| {
                    Ok(!reply.is_null())
                })
                .await?;
            return Ok(if known.contains(&true) {
                TxStatus::Pending
            } else {
                TxStatus::NotFound
            });
        }
        let field = |name: &str| quantity(&receipt[name]);
        let block = u64::try_from(field("blockNumber")?).ok();
        let gas_used = field("gasUsed")?;
        let gas_fee = gas_used
            .checked_mul(field("effectiveGasPrice")?)
            .ok_or_else(ChainError::overflow)?;
        if receipt["status"] != "0x1" {
            return Ok(TxStatus::Failed("the transaction reverted".to_owned()));
        }
        let fee = if self.is_rollup() {
            self.rollup_paid(&receipt, gas_used)
                .await
                .and_then(|extra| gas_fee.checked_add(extra))
        } else {
            Some(gas_fee)
        };
        Ok(TxStatus::Confirmed {
            block,
            fee: fee.map(|fee| self.native(fee)).transpose()?,
            transaction: Some(id.clone()),
        })
    }

    async fn token(&self, contract: &Address) -> Result<Coin, ChainError> {
        let contract = bytes(contract)?;
        let (decimals, symbol, name) = try_join3(
            self.token_decimals(&contract),
            self.call_text(&contract, SYMBOL),
            self.call_text(&contract, NAME),
        )
        .await?;
        Ok(Coin {
            symbol,
            name,
            decimals,
            price: None,
            color: None,
        })
    }

    fn know(&self, contract: &Address, decimals: u8) {
        self.decimals.learn(*contract, decimals);
    }
}

pub fn derive(seed: &Seed, account: u32) -> Result<Address, ChainError> {
    Ok(Address::Evm(secp256k1_address(
        &key(seed, account)?.public_key(),
    )))
}

fn signed(tx: &TxEip1559, seed: &Seed, account: u32, from: &Address) -> Result<Signed, ChainError> {
    let key = key(seed, account)?;
    if Address::Evm(secp256k1_address(&key.public_key())) != *from {
        return Err(ChainError::Invalid(
            "this seed does not own the sending account",
        ));
    }
    let (bytes, hash) = tx::sign(tx.clone(), &key)?;
    Ok(Signed {
        id: TxId::new(hex(&hash))?,
        bytes,
    })
}

fn key(seed: &Seed, account: u32) -> Result<bahaa_crypto::SecretKey, ChainError> {
    let path: DerivationPath = format!("m/44'/60'/0'/0/{account}")
        .parse()
        .map_err(|_| ChainError::Invalid("account index out of range"))?;
    Ok(bahaa_crypto::secp256k1(seed, &path)?)
}

fn already_known(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    ["already known", "already imported", "known transaction"]
        .iter()
        .any(|phrase| lower.contains(phrase))
}

fn memo(input: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(input).ok()?;
    (!text.is_empty() && is_plain_text(text, MAX_MEMO)).then(|| text.to_owned())
}

pub(crate) fn bytes(address: &Address) -> Result<[u8; 20], ChainError> {
    match address {
        Address::Evm(bytes) => Ok(*bytes),
        _ => Err(ChainError::Invalid("not an EVM address")),
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    format!("0x{}", bahaa_types::hex::encode(bytes))
}

fn word(address: &[u8; 20]) -> String {
    format!("{:0>64}", &hex(address)[2..])
}

#[cfg(fuzzing)]
pub(crate) fn fuzz(value: &Value) {
    nfts::fuzz(value);
    calls::fuzz(value);
    logs::fuzz(value);
    rollup::fuzz(value);
    watch::fuzz(value);
    let _ = already_known(value["message"].as_str().unwrap_or_default());
    if let Ok(market) = Market::read(U256::from(7u8), U256::from(3u8), &value["reward"]) {
        for speed in Speed::CHOICES {
            if let Ok(tip) = market.tip(speed) {
                let _ = market.wait(tip, 12_000);
            }
        }
    }
}

#[cfg(fuzzing)]
pub(crate) fn fuzz_input(input: &[u8]) {
    ens::fuzz(input);
    names::fuzz(input);
    linking::fuzz(input);
    let _ = memo(input);
}

#[cfg(test)]
mod tests {
    use bahaa_config::Registry;
    use bahaa_crypto::Mnemonic;

    use super::*;

    fn chain(id: &str) -> EvmChain {
        let registry = Registry::builtin().unwrap();
        EvmChain::new(registry.get(&id.parse().unwrap()).unwrap().clone()).unwrap()
    }

    fn seed() -> Seed {
        Mnemonic::parse("test test test test test test test test test test test junk")
            .unwrap()
            .to_seed("")
    }

    #[test]
    fn derives_the_standard_accounts_on_every_evm_network() {
        for id in [
            "bsc",
            "ethereum",
            "polygon",
            "arbitrum",
            "avalanche",
            "base",
            "optimism",
        ] {
            let chain = chain(id);
            assert_eq!(
                chain.derive(&seed(), 0).unwrap().to_string(),
                "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
            );
            assert_eq!(
                chain.derive(&seed(), 1).unwrap().to_string(),
                "0x70997970C51812dc3A010C7d01b50e0d17dc79C8"
            );
        }
    }

    #[test]
    fn refuses_networks_of_other_families() {
        let registry = Registry::builtin().unwrap();
        let tron = registry.get(&"tron".parse().unwrap()).unwrap().clone();
        assert!(matches!(EvmChain::new(tron), Err(ChainError::Invalid(_))));
    }

    #[test]
    fn pads_addresses_into_abi_words() {
        assert_eq!(
            word(&[0xab; 20]),
            format!("{}{}", "0".repeat(24), "ab".repeat(20))
        );
    }

    fn plan(chain: &EvmChain, to: [u8; 20], value: U256, input: Vec<u8>) -> EvmPlan {
        let from = chain.derive(&seed(), 0).unwrap();
        EvmPlan {
            transfer: Transfer {
                account: 0,
                from,
                to: Address::Evm(to),
                asset: AssetId::Native(chain.network.id.clone()),
                amount: chain.native(value).unwrap(),
                max: false,
                memo: None,
            },
            tx: TxEip1559 {
                chain_id: chain.chain_id,
                nonce: 4,
                gas_limit: 60_000,
                max_fee_per_gas: 3,
                max_priority_fee_per_gas: 1,
                to: TxKind::Call(to.into()),
                value,
                input: input.into(),
                ..TxEip1559::default()
            },
        }
    }

    #[test]
    fn decodes_native_and_token_transfers_from_the_signed_bytes() {
        let bsc = chain("bsc");
        let signed = bsc
            .sign(
                &plan(&bsc, [9; 20], U256::from(10u64.pow(17)), Vec::new()),
                &seed(),
            )
            .unwrap();
        let native = bsc.decode(&signed).unwrap();
        assert_eq!(
            (native.to, native.amount.to_string(), native.sequence),
            (Address::Evm([9; 20]), "0.1".to_owned(), Some(4))
        );
        assert_eq!(native.asset.to_string(), "bsc");
        let usdt = bytes(&bsc.network.tokens[0].contract).unwrap();
        let data = transfer_data(&[9; 20], U256::from(25u64) * U256::from(10u64.pow(17)));
        let token = bsc
            .decode(
                &bsc.sign(&plan(&bsc, usdt, U256::ZERO, data), &seed())
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(
            (token.to, token.amount.to_string()),
            (Address::Evm([9; 20]), "2.5".to_owned())
        );
        assert_eq!(token.asset.contract(), Some(&Address::Evm(usdt)));
    }

    #[test]
    fn refuses_to_decode_what_is_not_a_plain_transfer() {
        let bsc = chain("bsc");
        let usdt = bytes(&bsc.network.tokens[0].contract).unwrap();
        let mut approve = transfer_data(&[9; 20], U256::from(1u8));
        approve[..4].copy_from_slice(&[0x09, 0x5e, 0xa7, 0xb3]);
        let signed = bsc
            .sign(&plan(&bsc, usdt, U256::ZERO, approve), &seed())
            .unwrap();
        assert!(matches!(bsc.decode(&signed), Err(ChainError::Invalid(_))));
        let both = transfer_data(&[9; 20], U256::from(1u8));
        let signed = bsc
            .sign(&plan(&bsc, usdt, U256::from(1u8), both), &seed())
            .unwrap();
        assert!(matches!(bsc.decode(&signed), Err(ChainError::Invalid(_))));
        let ethereum = chain("ethereum");
        let foreign = bsc
            .sign(&plan(&bsc, [9; 20], U256::from(1u8), Vec::new()), &seed())
            .unwrap();
        assert_eq!(
            ethereum.decode(&foreign).unwrap_err(),
            ChainError::Mismatch("the network")
        );
    }

    #[test]
    fn a_memo_rides_on_a_plain_coin_transfer_only() {
        let bsc = chain("bsc");
        let noted = bsc
            .sign(
                &plan(&bsc, [9; 20], U256::from(5u8), b"deposit 4417".to_vec()),
                &seed(),
            )
            .unwrap();
        let decoded = bsc.decode(&noted).unwrap();
        assert_eq!(decoded.asset, AssetId::Native(bsc.network.id.clone()));
        assert_eq!(decoded.memo.as_deref(), Some("deposit 4417"));
        for data in [vec![0xff, 0xfe], "pay\u{202e}lla".as_bytes().to_vec()] {
            let signed = bsc
                .sign(&plan(&bsc, [9; 20], U256::from(5u8), data), &seed())
                .unwrap();
            assert!(matches!(bsc.decode(&signed), Err(ChainError::Invalid(_))));
        }
        let plain = bsc
            .sign(&plan(&bsc, [9; 20], U256::from(5u8), Vec::new()), &seed())
            .unwrap();
        assert_eq!(bsc.decode(&plain).unwrap().memo, None);
    }

    #[test]
    fn only_the_owning_seed_signs() {
        let bsc = chain("bsc");
        let stranger = Mnemonic::from_entropy(&[1; 16]).unwrap().to_seed("");
        assert!(matches!(
            bsc.sign(&plan(&bsc, [9; 20], U256::from(1u8), Vec::new()), &stranger),
            Err(ChainError::Invalid(_))
        ));
    }

    #[test]
    fn three_tips_come_from_what_recent_blocks_paid() {
        let gwei = |value: u64| U256::from(value) * U256::from(1_000_000_000u64);
        let rows: Vec<Value> = [(64, 121, 161), (60, 118, 170), (70, 125, 150), (0, 0, 0)]
            .iter()
            .map(|(low, middle, high)| {
                json!([
                    format!("{:#x}", gwei(*low)),
                    format!("{:#x}", gwei(*middle)),
                    format!("{:#x}", gwei(*high))
                ])
            })
            .collect();
        let market = Market::read(gwei(245), gwei(27), &Value::Array(rows)).unwrap();
        assert_eq!(market.normal(), (gwei(245), gwei(121)));
        assert_eq!(
            Speed::CHOICES.map(|speed| market.tip(speed).unwrap()),
            [gwei(64), gwei(121), gwei(161)]
        );
        let block_ms = 2_000;
        assert_eq!(market.wait(gwei(161), block_ms), Wait::blocks(1, block_ms));
        assert_eq!(market.wait(gwei(64), block_ms), Wait::blocks(2, block_ms));
        assert_eq!(market.wait(U256::ZERO, block_ms), Wait::blocks(4, block_ms));
        let quiet = Market::read(gwei(1), gwei(2), &Value::Null).unwrap();
        assert_eq!(
            Speed::CHOICES.map(|speed| quiet.tip(speed).unwrap()),
            [gwei(2); 3]
        );
        assert_eq!(quiet.wait(gwei(2), block_ms), Wait::blocks(1, block_ms));
        let custom = |text: &str, unit| {
            Speed::Custom(FeeRate {
                amount: Amount::parse(text, 1).unwrap(),
                unit,
            })
        };
        assert_eq!(
            market.tip(custom("0.5", RateUnit::Gwei)).unwrap(),
            U256::from(500_000_000u64)
        );
        assert!(market.tip(custom("0.5", RateUnit::SatPerVbyte)).is_err());
        for bad in [
            json!([["0x1", "0x2"]]),
            json!({"0": 1}),
            json!([["0x1", "0x2", "x"]]),
        ] {
            assert!(Market::read(gwei(1), gwei(1), &bad).is_err(), "{bad}");
        }
    }
}
