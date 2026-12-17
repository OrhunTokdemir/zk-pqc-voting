// SPDX-License-Identifier: MIT OR Apache-2.0

//! The verifier's HTTP: an Arweave gateway and an Ethereum node, both chosen by the person who verifies.
//!
//! - Plain `http` only to this machine; anything else needs `https`, checked against the system's trusted
//!   certificates. The transport is not what the result rests on (every record is signed or proven), but
//!   it keeps a bystander from seeing which election is read.
//! - A node's URL often contains an access key, so no message names a URL, and nothing is sent on to
//!   another address from the node. A gateway may redirect an item to its own subdomain (arweave.net does).
//! - Every answer is bounded in time and size. A request that fails for a passing reason is repeated twice:
//!   all requests only read.

use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, Method, StatusCode, Url};
use zkv_verify::Transport;

/// Time for one answer, with its body.
const TIMEOUT: Duration = Duration::from_secs(60);
/// Largest answer of a GraphQL search or an Ethereum node (a page of 100 entries is ~100 KB).
const MAX_ANSWER: usize = 16 << 20;
/// Largest data item (a chunk is at most 100,000 bytes, an index document 256 KiB).
const MAX_ITEM: usize = 1 << 20;
/// Waits before the second and the third attempt.
const RETRIES: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(3)];
/// Redirects followed for one item.
const MAX_REDIRECTS: usize = 5;

/// [`Transport`] over HTTP(S).
pub struct Http {
    /// For the gateway: follows a few redirects.
    gateway_client: Client,
    /// For the node: follows none.
    node_client: Client,
    gateway: Url,
    /// `None`: what is on Ethereum stays unchecked.
    node: Option<Url>,
}

impl Http {
    /// `gateway` and `node` are base URLs. An error says which of them is unusable, not what it is.
    pub fn new(gateway: &str, node: Option<&str>) -> Result<Self, String> {
        let client = |redirects: Policy| {
            Client::builder()
                .redirect(redirects)
                // Otherwise a followed redirect would carry the previous address.
                .referer(false)
                .timeout(TIMEOUT)
                .build()
                .map_err(|_| "the HTTP client could not be set up".to_owned())
        };
        // The rule for addresses holds for the ones a gateway sends us to as well.
        let same_rule = Policy::custom(|next| {
            if next.previous().len() > MAX_REDIRECTS || !allowed(next.url()) {
                next.stop()
            } else {
                next.follow()
            }
        });
        Ok(Self {
            gateway_client: client(same_rule)?,
            node_client: client(Policy::none())?,
            gateway: base("the Arweave gateway", gateway)?,
            node: node.map(|n| base("the Ethereum node", n)).transpose()?,
        })
    }

    /// The gateway's address with `segment` as its path.
    fn at(&self, segment: &str) -> Result<Url, String> {
        let mut url = self.gateway.clone();
        url.path_segments_mut()
            .map_err(|()| "unusable address".to_owned())?
            .pop_if_empty()
            .push(segment);
        Ok(url)
    }
}

/// `https` anywhere, `http` to this machine only.
fn allowed(url: &Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")),
        _ => false,
    }
}

fn base(what: &str, text: &str) -> Result<Url, String> {
    let url = Url::parse(text.trim()).map_err(|_| format!("{what}: not a URL"))?;
    if !allowed(&url) {
        return Err(format!(
            "{what}: needs https (plain http only to this machine)"
        ));
    }
    Ok(url)
}

/// What went wrong, and whether another attempt may help.
struct Failure {
    what: String,
    passing: bool,
}

/// One request; the body of a successful answer, at most `limit` bytes.
async fn once(
    client: &Client,
    url: &Url,
    json: Option<&str>,
    limit: usize,
) -> Result<Vec<u8>, Failure> {
    // Never the error's own text: it names the URL.
    let failed = |e: reqwest::Error| Failure {
        what: if e.is_timeout() {
            "no answer in time"
        } else if e.is_connect() {
            "could not connect"
        } else {
            "the connection failed"
        }
        .to_owned(),
        passing: true,
    };
    let request = match json {
        None => client.request(Method::GET, url.clone()),
        Some(body) => client
            .request(Method::POST, url.clone())
            .header("content-type", "application/json")
            .body(body.to_owned()),
    };
    let mut answer = request.send().await.map_err(failed)?;
    let status = answer.status();
    // Only 200 carries what was asked for: a gateway answers 202 for an item it does not have ready yet, and
    // its text must not be taken for the item.
    if status != StatusCode::OK {
        return Err(Failure {
            what: format!("HTTP {}", status.as_u16()),
            passing: status.is_server_error()
                || matches!(status, StatusCode::TOO_MANY_REQUESTS | StatusCode::ACCEPTED),
        });
    }
    let mut body = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(failed)? {
        if body.len() + part.len() > limit {
            return Err(Failure {
                what: "the answer is too large".into(),
                passing: false,
            });
        }
        body.extend_from_slice(&part);
    }
    Ok(body)
}

/// [`once`], repeated after a passing failure.
async fn read(
    client: &Client,
    url: &Url,
    json: Option<&str>,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let mut waits = RETRIES.iter();
    loop {
        match once(client, url, json, limit).await {
            Ok(body) => return Ok(body),
            Err(f) => match waits.next().filter(|_| f.passing) {
                Some(wait) => tokio::time::sleep(*wait).await,
                None => return Err(f.what),
            },
        }
    }
}

impl Transport for Http {
    async fn graphql(&self, body: &str) -> Result<Vec<u8>, String> {
        let url = self.at("graphql")?;
        read(&self.gateway_client, &url, Some(body), MAX_ANSWER).await
    }

    async fn item(&self, id: &str) -> Result<Vec<u8>, String> {
        read(&self.gateway_client, &self.at(id)?, None, MAX_ITEM).await
    }

    async fn rpc(&self, body: &str) -> Result<Vec<u8>, String> {
        let node = self.node.as_ref().ok_or("none given (set ETH_RPC_URL)")?;
        read(&self.node_client, node, Some(body), MAX_ANSWER).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;

    /// A server on this machine that answers the n-th connection with the n-th of `answers` (the last one
    /// for every later one); returns its address and how many connections it got.
    async fn server(answers: Vec<String>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                let n = seen.fetch_add(1, Ordering::SeqCst);
                let mut request = [0; 4096];
                let _ = s.read(&mut request).await;
                let answer = &answers[n.min(answers.len() - 1)];
                let _ = s.write_all(answer.as_bytes()).await;
            }
        });
        (address, count)
    }

    fn answer(status: &str, headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn plain_http_stays_on_this_machine() {
        for ok in [
            "http://127.0.0.1:1984",
            "http://localhost:1984/",
            "http://[::1]:1984",
            "https://arweave.net",
        ] {
            assert!(Http::new(ok, Some(ok)).is_ok(), "{ok}");
        }
        for bad in [
            "http://arweave.net",
            "http://127.0.0.1.example.invalid",
            "ftp://127.0.0.1",
            "arweave.net",
        ] {
            assert!(Http::new(bad, None).is_err(), "{bad}");
            let e = Http::new("https://arweave.net", Some(bad)).err().unwrap();
            assert!(e.contains("Ethereum node") && !e.contains(bad), "{e}");
        }
    }

    #[tokio::test]
    async fn no_message_shows_the_address_of_the_node() {
        let (address, count) = server(vec![answer("403 Forbidden", "", "no")]).await;
        let with_key = format!("{address}/v2/not-a-real-access-key");
        let http = Http::new(&address, Some(&with_key)).unwrap();
        assert_eq!(http.rpc("{}").await, Err("HTTP 403".into()));
        // A refusal is final: it was asked once.
        assert_eq!(count.load(Ordering::SeqCst), 1);
        // Nobody listens there.
        let nobody = "http://127.0.0.1:1/v2/not-a-real-access-key";
        let http = Http::new(&address, Some(nobody)).unwrap();
        assert_eq!(http.rpc("{}").await, Err("could not connect".into()));
        // Without a node the message says how to name one.
        let http = Http::new(&address, None).unwrap();
        assert!(http.rpc("{}").await.unwrap_err().contains("ETH_RPC_URL"));
    }

    #[tokio::test]
    async fn a_passing_failure_is_repeated_and_redirects_are_for_items_only() {
        let busy = answer("503 Service Unavailable", "", "");
        let (address, count) = server(vec![busy, answer("200 OK", "", "bytes")]).await;
        let http = Http::new(&address, Some(&address)).unwrap();
        assert_eq!(http.item("x").await, Ok(b"bytes".to_vec()));
        assert_eq!(count.load(Ordering::SeqCst), 2);

        // "Not ready yet" is not the item.
        let pending = answer("202 Accepted", "", "Pending");
        let (slow, _) = server(vec![pending, answer("200 OK", "", "bytes")]).await;
        let http = Http::new(&slow, None).unwrap();
        assert_eq!(http.item("x").await, Ok(b"bytes".to_vec()));

        // To the gateway's other address: followed for an item, never for the node.
        let moved = answer("302 Found", &format!("location: {address}/x\r\n"), "");
        let (redirecting, _) = server(vec![moved]).await;
        let http = Http::new(&redirecting, Some(&redirecting)).unwrap();
        assert_eq!(http.item("x").await, Ok(b"bytes".to_vec()));
        assert_eq!(http.rpc("{}").await, Err("HTTP 302".into()));
        // Away from https: not followed.
        let out = answer("302 Found", "location: http://example.invalid/x\r\n", "");
        let (leaving, _) = server(vec![out]).await;
        let http = Http::new(&leaving, None).unwrap();
        assert_eq!(http.item("x").await, Err("HTTP 302".into()));
    }

    #[tokio::test]
    async fn an_answer_that_is_too_large_is_cut() {
        let (address, _) = server(vec![answer("200 OK", "", &"x".repeat(MAX_ITEM + 1))]).await;
        let http = Http::new(&address, None).unwrap();
        assert_eq!(http.item("x").await, Err("the answer is too large".into()));
    }
}
