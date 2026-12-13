use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use bahaa_chain::{ChainError, Failure, Pool};
use bahaa_config::{Endpoint, Feature, Protocol};
use bahaa_types::{Address, ChainFamily, MAX_NFTS, Trust, hex, to_plain_text};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::StatusCode;
use reqwest::header::RETRY_AFTER;
use ruint::aliases::U256;
use serde_json::{Value, json};
use url::Url;

use crate::cells::{Account, Status};
use crate::fees::{Config, Param};
use crate::lite::{Lite, proven_library, proven_transactions, refused};
use crate::tl::BlockId;
use crate::transaction::{MAX_LISTED, Transaction};
use crate::vm::{self, Arg, Ran};

const MAX_REPLY: usize = 4 * 1024 * 1024;
const MAX_MESSAGE: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(20);
const CONFIG_FOR: Duration = Duration::from_secs(600);
const DNS_ROOT: i32 = 4;
const MASTERCHAIN: i8 = -1;
const MAX_NAMES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Num(U256),
    Negative,
    Cell(Vec<u8>),
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    pub address: Address,
    pub trust: Trust,
}

#[derive(Clone, Copy)]
enum Provider {
    Center,
    Api,
}

type Reply = (StatusCode, Option<Value>);

#[derive(Debug)]
pub(crate) struct Http {
    pool: Pool,
    client: reqwest::Client,
    zero_state: [u8; 32],
    verified: Mutex<BTreeSet<String>>,
    config: Mutex<Option<(Instant, Config)>>,
    libraries: Mutex<HashMap<[u8; 32], Vec<u8>>>,
    lite: Lite,
}

impl Http {
    pub(crate) fn new(
        endpoints: Vec<Endpoint>,
        zero_state: [u8; 32],
        checkpoint: BlockId,
    ) -> Result<Self, ChainError> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("bahaa-wallet/", env!("CARGO_PKG_VERSION")))
            .timeout(TIMEOUT)
            .redirect(bahaa_chain::http::https_only())
            .build()
            .map_err(|err| ChainError::Network(err.to_string()))?;
        Ok(Self {
            pool: Pool::new(endpoints),
            lite: Lite::new(client.clone(), zero_state, checkpoint),
            client,
            zero_state,
            verified: Mutex::new(BTreeSet::new()),
            config: Mutex::new(None),
            libraries: Mutex::new(HashMap::new()),
        })
    }

    pub(crate) fn trusted(&self) -> BlockId {
        self.lite.trusted()
    }

    pub(crate) fn trust(&self, key: BlockId) {
        self.lite.trust(key);
    }

    pub(crate) fn newest(&self) -> Option<u32> {
        self.lite.newest()
    }

    pub(crate) async fn run(
        &self,
        address: &Address,
        method: &str,
        args: &[Arg<'_>],
    ) -> Result<Option<Vec<Item>>, ChainError> {
        let account = self.account(address).await?;
        self.run_on(&account, method, args).await
    }

    pub(crate) async fn run_on(
        &self,
        account: &Account,
        method: &str,
        args: &[Arg<'_>],
    ) -> Result<Option<Vec<Item>>, ChainError> {
        if !matches!(account.status, Status::Active { .. }) {
            return Ok(None);
        }
        let params = self.config().await?.encoded().ok_or_else(|| {
            ChainError::Network("the network config cannot be encoded".to_owned())
        })?;
        let now = u32::try_from(bahaa_chain::now()).unwrap_or(u32::MAX);
        let mut libraries = Vec::new();
        for _ in 0..=vm::MAX_LIBRARIES {
            match vm::run(&account.boc, method, args, &params, &libraries, now)? {
                Ran::Done(items) => return Ok(Some(items)),
                Ran::Missing(hash) => libraries.push(self.library(&hash).await?),
            }
        }
        Err(ChainError::Network(
            "a contract needs too many libraries".to_owned(),
        ))
    }

    pub(crate) async fn account(&self, address: &Address) -> Result<Account, ChainError> {
        Ok(self
            .pool
            .call(None, |endpoint| async move {
                let base = &endpoint.url;
                match endpoint.protocol {
                    Protocol::TonLiteservers => self.lite.account(base, address).await,
                    _ => Err(unsupported()),
                }
            })
            .await?)
    }

    pub(crate) async fn dns_root(&self) -> Result<Address, ChainError> {
        let param = self
            .pool
            .call(None, |endpoint| async move {
                match endpoint.protocol {
                    Protocol::TonLiteservers => {
                        self.lite.config_param(&endpoint.url, DNS_ROOT).await
                    }
                    _ => Err(unsupported()),
                }
            })
            .await?;
        let Param::Present(cell) = param else {
            return Err(ChainError::Unsupported("names on this TON network"));
        };
        let hash: [u8; 32] = (cell.bit_len() == 256)
            .then(|| cell.data().try_into().ok())
            .flatten()
            .ok_or_else(ChainError::malformed)?;
        Ok(Address::Ton {
            workchain: MASTERCHAIN,
            hash,
        })
    }

    pub(crate) async fn config(&self) -> Result<Config, ChainError> {
        let cached = self
            .config
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|(at, _)| at.elapsed() < CONFIG_FOR);
        if let Some((_, config)) = cached {
            return Ok(config);
        }
        let config = self
            .pool
            .call(None, |endpoint| async move {
                let base = &endpoint.url;
                match endpoint.protocol {
                    Protocol::TonLiteservers => self.lite.config(base).await,
                    _ => Err(unsupported()),
                }
            })
            .await?;
        *self.config.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((Instant::now(), config.clone()));
        Ok(config)
    }

    pub(crate) async fn library(&self, hash: &[u8; 32]) -> Result<Vec<u8>, ChainError> {
        let known = self
            .libraries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(hash)
            .cloned();
        if let Some(library) = known {
            return Ok(library);
        }
        let library = self
            .pool
            .call(None, |endpoint| async move {
                let base = &endpoint.url;
                match endpoint.protocol {
                    Protocol::TonLiteservers => self.lite.library(base, hash).await,
                    Protocol::TonApi => {
                        self.ready(&endpoint).await?;
                        let path = format!("blockchain/libraries/{}", hex::encode(hash));
                        let reply =
                            api(self.fetch(base, &path, None).await?)?.ok_or_else(unsupported)?;
                        let data = reply["boc"]
                            .as_str()
                            .and_then(hex::decode)
                            .ok_or_else(malformed)?;
                        proven_library(data, hash)
                    }
                    _ => Err(unsupported()),
                }
            })
            .await?;
        self.libraries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(*hash, library.clone());
        Ok(library)
    }

    pub(crate) async fn send(&self, boc: &[u8]) -> Result<(), ChainError> {
        let encoded = STANDARD.encode(boc);
        let encoded = encoded.as_str();
        Ok(self
            .pool
            .call_all(None, |endpoint| async move {
                let base = &endpoint.url;
                if endpoint.protocol == Protocol::TonLiteservers {
                    return self.lite.send(base, boc).await;
                }
                let provider = self.ready(&endpoint).await?;
                let reply = match provider {
                    Provider::Api => {
                        let body = json!({ "body": encoded });
                        self.fetch(base, "liteserver/send_message", Some(&body))
                            .await?
                    }
                    Provider::Center => {
                        let body = json!({ "boc": encoded });
                        self.fetch(base, "v2/sendBoc", Some(&body)).await?
                    }
                };
                let error = reply.1.as_ref().and_then(|reply| reply["error"].as_str());
                if let Some(rejected) = error.and_then(refused) {
                    return Err(Failure::Fatal(rejected));
                }
                match provider {
                    Provider::Api => api(reply)?.ok_or_else(unsupported).map(drop),
                    Provider::Center => center(reply).map(drop),
                }
            })
            .await?)
    }

    pub(crate) async fn nfts(&self, owner: &Address) -> Result<(Vec<Listed>, bool), ChainError> {
        Ok(self
            .pool
            .call(Some(Feature::Nfts), |endpoint| async move {
                match endpoint.protocol {
                    Protocol::TonApi => {
                        self.ready(&endpoint).await?;
                        let path = format!(
                            "accounts/{owner}/nfts?limit={}&offset=0&indirect_ownership=false",
                            MAX_NFTS + 1
                        );
                        let reply = api(self.fetch(&endpoint.url, &path, None).await?)?
                            .ok_or_else(unsupported)?;
                        listed(&reply).ok_or_else(malformed)
                    }
                    _ => Err(unsupported()),
                }
            })
            .await?)
    }

    pub(crate) async fn names_of(&self, owner: &Address) -> Result<Vec<String>, ChainError> {
        Ok(self
            .pool
            .call(Some(Feature::Nfts), |endpoint| async move {
                match endpoint.protocol {
                    Protocol::TonApi => {
                        self.ready(&endpoint).await?;
                        let path = format!("accounts/{owner}/dns/backresolve");
                        match api(self.fetch(&endpoint.url, &path, None).await?)? {
                            Some(reply) => domains(&reply).ok_or_else(malformed),
                            None => Ok(Vec::new()),
                        }
                    }
                    _ => Err(unsupported()),
                }
            })
            .await?)
    }

    pub(crate) async fn transactions(
        &self,
        address: &Address,
        from: ([u8; 32], u64),
    ) -> Result<Vec<Transaction>, ChainError> {
        Ok(self
            .pool
            .call(None, |endpoint| async move {
                let base = &endpoint.url;
                match endpoint.protocol {
                    Protocol::TonLiteservers => self.lite.transactions(base, address, from).await,
                    Protocol::TonApi => {
                        self.ready(&endpoint).await?;
                        let path = format!(
                            "liteserver/get_transactions/{address}?count={MAX_LISTED}&lt={}&hash={}",
                            from.1,
                            hex::encode(&from.0)
                        );
                        let reply =
                            api(self.fetch(base, &path, None).await?)?.ok_or_else(unsupported)?;
                        let list = reply["transactions"]
                            .as_str()
                            .and_then(hex::decode)
                            .ok_or_else(malformed)?;
                        proven_transactions(&list, address, from)
                    }
                    _ => Err(unsupported()),
                }
            })
            .await?)
    }

    async fn ready(&self, endpoint: &Endpoint) -> Result<Provider, Failure<ChainError>> {
        let provider = match endpoint.protocol {
            Protocol::TonCenter => Provider::Center,
            Protocol::TonApi => Provider::Api,
            _ => {
                return Err(Failure::Unsupported(ChainError::Network(
                    "this endpoint kind is not used yet".to_owned(),
                )));
            }
        };
        let key = endpoint.url.to_string();
        if self.is_verified(&key) {
            return Ok(provider);
        }
        let base = &endpoint.url;
        let zero_state = match provider {
            Provider::Center => {
                let result = center(self.fetch(base, "v2/getMasterchainInfo", None).await?)?;
                result["init"]["root_hash"]
                    .as_str()
                    .and_then(|text| STANDARD.decode(text).ok())
            }
            Provider::Api => api(self
                .fetch(base, "liteserver/get_masterchain_info", None)
                .await?)?
            .and_then(|reply| reply["init"]["root_hash"].as_str().and_then(hex::decode)),
        };
        if zero_state.as_deref() != Some(self.zero_state.as_slice()) {
            return Err(Failure::Retry(ChainError::Network(
                "an endpoint serves another TON network".to_owned(),
            )));
        }
        self.verified
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key);
        tokio::time::sleep(Duration::from_millis(u64::from(endpoint.min_gap_ms))).await;
        Ok(provider)
    }

    fn is_verified(&self, key: &str) -> bool {
        self.verified
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key)
    }

    async fn fetch(
        &self,
        base: &Url,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Reply, Failure<ChainError>> {
        let network = |text: String| Failure::Retry(ChainError::Network(text));
        let url = join(base, path)
            .ok_or_else(|| network("an endpoint URL cannot take a path".to_owned()))?;
        let request = match body {
            Some(body) => self.client.post(url).json(body),
            None => self.client.get(url),
        };
        let mut response = request
            .send()
            .await
            .map_err(|err| network(err.without_url().to_string()))?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            let wait = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok())
                .map(Duration::from_secs);
            return Err(Failure::RateLimited(
                ChainError::Network("rate limited".to_owned()),
                wait,
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| network(err.without_url().to_string()))?
        {
            if bytes.len() + chunk.len() > MAX_REPLY {
                return Err(network("reply too large".to_owned()));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((status, serde_json::from_slice(&bytes).ok()))
    }
}

fn center((status, reply): Reply) -> Result<Value, Failure<ChainError>> {
    if matches!(
        status,
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
    ) {
        return Err(unsupported());
    }
    let reply = reply.ok_or_else(|| Failure::retry("reply is not JSON"))?;
    if status.is_success() && reply["ok"] == true {
        return Ok(reply["result"].clone());
    }
    Err(refusal(status, &reply["error"]))
}

fn api((status, reply): Reply) -> Result<Option<Value>, Failure<ChainError>> {
    let missing = reply
        .as_ref()
        .and_then(|reply| reply["error"].as_str())
        .is_some_and(|error| error.to_ascii_lowercase().contains("not found"));
    if status == StatusCode::NOT_FOUND && missing {
        return Ok(None);
    }
    if matches!(
        status,
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
    ) {
        return Err(unsupported());
    }
    let reply = reply.ok_or_else(|| Failure::retry("reply is not JSON"))?;
    if status.is_success() {
        return Ok(Some(reply));
    }
    Err(refusal(status, &reply["error"]))
}

fn refusal(status: StatusCode, error: &Value) -> Failure<ChainError> {
    let message = to_plain_text(error.as_str().unwrap_or("unknown error"), MAX_MESSAGE);
    let lower = message.to_ascii_lowercase();
    if lower.contains("rate limit") || lower.contains("ratelimit") {
        Failure::RateLimited(ChainError::Network(message), None)
    } else if status.is_server_error() || status.is_success() {
        Failure::Retry(ChainError::Network(message))
    } else {
        Failure::Fatal(ChainError::Rejected(message))
    }
}

fn join(base: &Url, path: &str) -> Option<Url> {
    let (path, query) = path
        .split_once('?')
        .map_or((path, None), |(path, query)| (path, Some(query)));
    let mut url = base.clone();
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(path.split('/'));
    if let Some(query) = query {
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=')?;
            url.query_pairs_mut().append_pair(key, value);
        }
    }
    Some(url)
}

fn listed(reply: &Value) -> Option<(Vec<Listed>, bool)> {
    let items = reply["nft_items"].as_array()?;
    let mut listed: Vec<Listed> = Vec::new();
    for item in items {
        let address = Address::parse(ChainFamily::Ton, item["address"].as_str()?).ok()?;
        let trust = match item["trust"].as_str() {
            Some("whitelist") => Trust::Trusted,
            Some("blacklist") => Trust::Flagged,
            _ => Trust::Unknown,
        };
        if !listed.iter().any(|known| known.address == address) {
            listed.push(Listed { address, trust });
        }
    }
    let capped = listed.len() > MAX_NFTS;
    listed.truncate(MAX_NFTS);
    Some((listed, capped))
}

#[cfg(fuzzing)]
pub(crate) fn fuzz_listed(reply: &Value) {
    let _ = listed(reply);
}

fn domains(reply: &Value) -> Option<Vec<String>> {
    reply["domains"]
        .as_array()?
        .iter()
        .take(MAX_NAMES)
        .map(|name| name.as_str().map(str::to_owned))
        .collect()
}

fn unsupported() -> Failure<ChainError> {
    Failure::Unsupported(ChainError::Network(
        "an endpoint does not serve this request".to_owned(),
    ))
}

fn malformed() -> Failure<ChainError> {
    Failure::retry("an endpoint sent a malformed reply")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_names_are_text_and_capped() {
        let many: Vec<String> = (0..12).map(|n| format!("name{n}.ton")).collect();
        assert_eq!(domains(&json!({"domains": many})).unwrap().len(), MAX_NAMES);
        assert_eq!(
            domains(&json!({"domains": []})).unwrap(),
            Vec::<String>::new()
        );
        assert!(domains(&json!({"domains": [1]})).is_none());
        assert!(domains(&json!({})).is_none());
    }

    #[test]
    fn nft_listings_keep_tonapi_trust_and_stop_at_the_limit() {
        let item = |index: usize, trust: &str| json!({"address": format!("0:{index:064x}"), "trust": trust});
        let reply = json!({"nft_items": [
            item(1, "whitelist"),
            item(2, "blacklist"),
            item(3, "graylist"),
            item(4, "none"),
            item(1, "whitelist"),
        ]});
        let (first, capped) = listed(&reply).unwrap();
        let trusts: Vec<Trust> = first.iter().map(|listed| listed.trust).collect();
        assert_eq!(
            trusts,
            [
                Trust::Trusted,
                Trust::Flagged,
                Trust::Unknown,
                Trust::Unknown
            ]
        );
        assert!(!capped);
        let many: Vec<Value> = (0..=MAX_NFTS).map(|index| item(index, "none")).collect();
        let (kept, capped) = listed(&json!({ "nft_items": many })).unwrap();
        assert_eq!((kept.len(), capped), (MAX_NFTS, true));
        assert_eq!(listed(&json!({"nft_items": [{"address": "nope"}]})), None);
        assert_eq!(listed(&json!({"items": []})), None);
    }

    #[test]
    fn requests_extend_the_endpoint_url() {
        let center = Url::parse("https://toncenter.com/api").unwrap();
        assert_eq!(
            join(&center, "v2/getAddressBalance?address=0:ab")
                .unwrap()
                .as_str(),
            "https://toncenter.com/api/v2/getAddressBalance?address=0%3Aab"
        );
        let tonapi = Url::parse("https://tonapi.io/v2").unwrap();
        assert_eq!(
            join(&tonapi, "blockchain/accounts/0:ab/methods/seqno")
                .unwrap()
                .as_str(),
            "https://tonapi.io/v2/blockchain/accounts/0:ab/methods/seqno"
        );
        assert_eq!(
            join(
                &tonapi,
                "liteserver/get_transactions/0:ab?count=16&lt=7&hash=cd"
            )
            .unwrap()
            .as_str(),
            "https://tonapi.io/v2/liteserver/get_transactions/0:ab?count=16&lt=7&hash=cd"
        );
        assert_eq!(join(&tonapi, "a?b"), None);
    }

    #[test]
    fn provider_errors_are_classified() {
        assert!(matches!(
            refusal(
                StatusCode::BAD_GATEWAY,
                &json!("LITE_SERVER_NETWORK timeout")
            ),
            Failure::Retry(_)
        ));
        assert!(matches!(
            refusal(StatusCode::BAD_REQUEST, &json!("Incorrect address")),
            Failure::Fatal(ChainError::Rejected(_))
        ));
        assert!(matches!(
            refusal(StatusCode::FORBIDDEN, &json!("Ratelimit exceeded")),
            Failure::RateLimited(..)
        ));
        assert_eq!(
            api((
                StatusCode::NOT_FOUND,
                Some(json!({"error": "entity not found"}))
            ))
            .ok(),
            Some(None)
        );
        assert!(matches!(
            api((StatusCode::NOT_FOUND, None)),
            Err(Failure::Unsupported(_))
        ));
    }

    #[tokio::test]
    #[ignore = "talks to the real TON network, run with --test-threads=1"]
    async fn live_contracts_run_here_match_the_network_vm() {
        let registry = bahaa_config::Registry::builtin().unwrap();
        let ton = registry.get(&"ton".parse().unwrap()).unwrap().clone();
        let bahaa_config::ChainKind::Ton {
            zero_state,
            checkpoint,
            ..
        } = ton.kind
        else {
            panic!("not TON");
        };
        let endpoints = ton
            .endpoints
            .iter()
            .filter(|endpoint| endpoint.protocol == Protocol::TonLiteservers)
            .cloned()
            .collect();
        let http = Http::new(endpoints, zero_state, crate::chain::block(&checkpoint)).unwrap();
        let client = reqwest::Client::new();
        let tonapi = |path: String| {
            let client = client.clone();
            async move {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                client
                    .get(format!("https://tonapi.io/v2/{path}"))
                    .send()
                    .await
                    .unwrap()
                    .json::<Value>()
                    .await
                    .unwrap()
            }
        };
        let raw = |text: &str| Address::parse(bahaa_types::ChainFamily::Ton, text).unwrap();
        for master in [
            "EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs",
            "EQAvlWFDxGF2lXm67y4yzC17wYKD9A0guwPkMs1gOsM__NOT",
            "EQCvxJy4eG8hyHBFsZ7eePxrRsUQSFE_jpptRAYBmcG_DOGS",
            "EQA2kCVNwVsil2EM2mB0SkXytxCqQjS4mttjDpnXmwG9T6bO",
            "EQC98_qAmNEptUtPc7W6xdHh_ZHrBUFpw5Ft_IzNU20QAJav",
        ] {
            let master = raw(master);
            let holders = tonapi(format!("jettons/{master}/holders?limit=1")).await;
            let top = &holders["addresses"][0];
            let owner = raw(top["owner"]["address"].as_str().unwrap());
            let wallet = raw(top["address"].as_str().unwrap());
            let found = http
                .run(&master, "get_wallet_address", &[Arg::Address(&owner)])
                .await
                .unwrap()
                .unwrap();
            let [Item::Cell(boc)] = found.as_slice() else {
                panic!("{master}: {found:?}");
            };
            assert_eq!(crate::wallet::read_address(boc), Some(wallet), "{master}");
            let data = http
                .run(&wallet, "get_wallet_data", &[])
                .await
                .unwrap()
                .unwrap();
            let [
                Item::Num(balance),
                Item::Cell(holder),
                Item::Cell(minter),
                _,
            ] = data.as_slice()
            else {
                panic!("{master}: {data:?}");
            };
            assert_eq!(crate::wallet::read_address(holder), Some(owner), "{master}");
            assert_eq!(
                crate::wallet::read_address(minter),
                Some(master),
                "{master}"
            );
            let remote = tonapi(format!(
                "blockchain/accounts/{wallet}/methods/get_wallet_data"
            ))
            .await;
            assert_eq!(
                balance.to_string(),
                remote["decoded"]["balance"].as_str().unwrap(),
                "{master}"
            );
        }
    }
}
