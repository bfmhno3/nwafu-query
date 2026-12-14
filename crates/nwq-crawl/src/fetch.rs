//! Polite HTTP fetching: one request per host at a time, ≥500 ms apart, bounded retries.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::time::{Instant, sleep, sleep_until};
use url::Url;

use crate::CrawlError;

pub const USER_AGENT: &str = concat!(
    "nwq/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/bfmhno3/nwafu-query)"
);

const MIN_GAP: Duration = Duration::from_millis(500);
const MAX_RETRIES: u32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("HTTP {0}")]
    Status(u16),
    #[error("{0}")]
    Transport(#[from] reqwest::Error),
}

pub trait Fetch {
    fn get(&self, url: &Url) -> impl Future<Output = Result<String, FetchError>>;
}

type HostGate = Arc<tokio::sync::Mutex<Option<Instant>>>;

pub struct HttpFetcher {
    client: reqwest::Client,
    hosts: Mutex<HashMap<String, HostGate>>,
}

impl HttpFetcher {
    pub fn new() -> Result<Self, CrawlError> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(CrawlError::Client)?;
        Ok(Self {
            client,
            hosts: Mutex::new(HashMap::new()),
        })
    }

    fn gate(&self, url: &Url) -> HostGate {
        let key = url.host_str().unwrap_or_default().to_owned();
        let mut hosts = self.hosts.lock().unwrap_or_else(PoisonError::into_inner);
        hosts.entry(key).or_default().clone()
    }
}

impl Fetch for HttpFetcher {
    async fn get(&self, url: &Url) -> Result<String, FetchError> {
        let gate = self.gate(url);
        // Held for the whole call, retries included: one in-flight request per host.
        let mut last = gate.lock().await;
        let mut attempt = 0;
        loop {
            if let Some(t) = *last {
                sleep_until(t + MIN_GAP).await;
            }
            let result: Result<Result<String, u16>, reqwest::Error> = async {
                let resp = self.client.get(url.clone()).send().await?;
                let status = resp.status();
                if status.is_success() {
                    Ok(Ok(resp.text().await?))
                } else {
                    Ok(Err(status.as_u16()))
                }
            }
            .await;
            *last = Some(Instant::now());
            let retry = match &result {
                Ok(Err(code)) => *code >= 500,
                Err(e) => e.is_timeout(),
                Ok(Ok(_)) => false,
            };
            if retry && attempt < MAX_RETRIES {
                sleep(Duration::from_secs(1 << attempt)).await;
                attempt += 1;
                continue;
            }
            return match result {
                Ok(Ok(text)) => Ok(text),
                Ok(Err(code)) => Err(FetchError::Status(code)),
                Err(e) => Err(FetchError::Transport(e)),
            };
        }
    }
}
