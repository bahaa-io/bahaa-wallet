use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bahaa_config::{Endpoint, Feature};
use serde_json::{Value, json};
use url::Url;

use crate::{ChainError, Failure, Pool, PoolError, http};

const REFUSAL_MEMORY: Duration = Duration::from_secs(3600);

pub trait Dialect: Send + Sync {
    const CHECK: &'static str;

    fn check(&self, reply: &Value) -> Result<(), ChainError>;

    fn classify(&self, error: &Value) -> Failure<ChainError>;
}

#[derive(Debug)]
pub struct JsonRpc<D> {
    dialect: D,
    pool: Pool,
    http: reqwest::Client,
    verified: Mutex<BTreeSet<String>>,
    verifying: Mutex<HashMap<String, Arc<futures_util::lock::Mutex<()>>>>,
    refused: Mutex<HashMap<(String, String), Instant>>,
}

impl<D: Dialect> JsonRpc<D> {
    pub fn new(endpoints: Vec<Endpoint>, dialect: D) -> Result<Self, ChainError> {
        let http = http::client()?;
        Ok(Self {
            dialect,
            pool: Pool::new(endpoints),
            http,
            verified: Mutex::new(BTreeSet::new()),
            verifying: Mutex::new(HashMap::new()),
            refused: Mutex::new(HashMap::new()),
        })
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, ChainError> {
        self.call_with(None, method, params).await
    }

    pub async fn call_with(
        &self,
        need: Option<Feature>,
        method: &str,
        params: Value,
    ) -> Result<Value, ChainError> {
        Ok(self
            .pool
            .call(need, |endpoint| {
                self.settled(endpoint, method, params.clone())
            })
            .await?)
    }

    pub async fn agreed<T: PartialEq>(
        &self,
        method: &str,
        params: Value,
        read: impl Fn(&Value) -> Result<T, ChainError>,
    ) -> Result<T, ChainError> {
        let answers = self.twice(method, params, read).await?;
        self.compared(answers, |one, other| one == other)
    }

    pub async fn twice<T>(
        &self,
        method: &str,
        params: Value,
        read: impl Fn(&Value) -> Result<T, ChainError>,
    ) -> Result<Vec<T>, ChainError> {
        let read = &read;
        Ok(self
            .pool
            .call_twice(None, |endpoint| {
                let attempt = self.settled(endpoint, method, params.clone());
                async move {
                    attempt
                        .await
                        .and_then(|reply| read(&reply).map_err(Failure::Retry))
                }
            })
            .await?)
    }

    pub async fn answer_agreed(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, Value>, ChainError> {
        let answers = self
            .pool
            .call_twice(None, |endpoint| {
                self.attempt(endpoint, method, params.clone())
            })
            .await?;
        self.compared(answers, |one, other| match (one, other) {
            (Ok(one), Ok(other)) => one == other,
            (Err(one), Err(other)) => {
                let data = |error: &Value| error["data"].as_str().map(str::to_ascii_lowercase);
                data(one) == data(other)
            }
            _ => false,
        })
    }

    fn compared<T>(&self, answers: Vec<T>, same: impl Fn(&T, &T) -> bool) -> Result<T, ChainError> {
        if answers.len() < 2.min(self.pool.offered(None)) {
            return Err(ChainError::Network(
                "only one server answered, so this can't be checked right now".to_owned(),
            ));
        }
        let mut answers = answers.into_iter();
        let first = answers.next().ok_or_else(ChainError::malformed)?;
        if answers.any(|other| !same(&first, &other)) {
            return Err(disagreed());
        }
        Ok(first)
    }

    pub async fn answer(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, Value>, ChainError> {
        Ok(self
            .pool
            .call(None, |endpoint| {
                self.attempt(endpoint, method, params.clone())
            })
            .await?)
    }

    pub async fn call_offered(
        &self,
        need: Feature,
        method: &str,
        params: Value,
    ) -> Result<Option<Value>, ChainError> {
        match self
            .pool
            .call(Some(need), |endpoint| {
                self.settled(endpoint, method, params.clone())
            })
            .await
        {
            Ok(value) => Ok(Some(value)),
            Err(PoolError::NoEndpoint) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    pub async fn call_all<T>(
        &self,
        need: Option<Feature>,
        method: &str,
        params: Value,
        judge: impl Fn(Result<Value, Failure<ChainError>>) -> Result<T, Failure<ChainError>>,
    ) -> Result<T, ChainError> {
        let judge = &judge;
        Ok(self
            .pool
            .call_all(need, |endpoint| {
                let attempt = self.settled(endpoint, method, params.clone());
                async move { judge(attempt.await) }
            })
            .await?)
    }

    async fn settled(
        &self,
        endpoint: Endpoint,
        method: &str,
        params: Value,
    ) -> Result<Value, Failure<ChainError>> {
        self.attempt(endpoint, method, params)
            .await?
            .map_err(|error| self.dialect.classify(&error))
    }

    async fn attempt(
        &self,
        endpoint: Endpoint,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, Value>, Failure<ChainError>> {
        let key = endpoint.url.to_string();
        let refusal = (key.clone(), method.to_owned());
        if self.refused_recently(&refusal) {
            return Err(Failure::Unsupported(ChainError::Network(format!(
                "an endpoint does not serve {method}"
            ))));
        }
        if !self.is_verified(&key) {
            let turn = Arc::clone(
                self.verifying
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .entry(key.clone())
                    .or_default(),
            );
            let _turn = turn.lock().await;
            if !self.is_verified(&key) {
                let reply = self
                    .send(&endpoint.url, D::CHECK, json!([]))
                    .await?
                    .map_err(|error| self.dialect.classify(&error))?;
                self.dialect.check(&reply).map_err(Failure::Retry)?;
                self.verified
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(key);
            }
        }
        let result = self.send(&endpoint.url, method, params).await;
        if let Err(Failure::Unsupported(err)) = &result
            && *err != ChainError::Pruned
        {
            self.refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(refusal, Instant::now() + REFUSAL_MEMORY);
        }
        result
    }

    fn refused_recently(&self, refusal: &(String, String)) -> bool {
        let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        match refused.get(refusal) {
            Some(until) if *until > Instant::now() => true,
            Some(_) => {
                refused.remove(refusal);
                false
            }
            None => false,
        }
    }

    fn is_verified(&self, key: &str) -> bool {
        self.verified
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key)
    }

    async fn send(
        &self,
        url: &Url,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, Value>, Failure<ChainError>> {
        let network = |text: String| Failure::Retry(ChainError::Network(text));
        let (status, body) = http::exchange(
            self.http
                .post(url.clone())
                .json(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})),
        )
        .await?;
        let reply: Option<Value> = serde_json::from_slice(&body).ok();
        let error = reply.as_ref().and_then(|reply| reply.get("error"));
        let failure = error.map(|error| self.dialect.classify(error));
        if !status.is_success() {
            return Err(match failure {
                Some(failure @ (Failure::Unsupported(_) | Failure::RateLimited(..))) => failure,
                _ => network(format!("HTTP {status}")),
            });
        }
        match (failure, error) {
            (Some(Failure::Fatal(_)), Some(error)) => return Ok(Err(error.clone())),
            (Some(failure), _) => return Err(failure),
            (None, _) => {}
        }
        let reply = reply.ok_or_else(|| network("reply is not JSON".to_owned()))?;
        reply
            .get("result")
            .cloned()
            .map(Ok)
            .ok_or_else(|| network("reply without a result".to_owned()))
    }
}

fn disagreed() -> ChainError {
    ChainError::Network(
        "two servers gave different answers, so this can't be trusted right now".to_owned(),
    )
}
