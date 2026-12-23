// SPDX-License-Identifier: MIT OR Apache-2.0

//! The limits of a listener (docs/decisions.md, "Faz 15", "Bağlantı sınırları"): a client that sends slowly,
//! never reads its answer or only holds a connection open gives its slot back, and those who wait are served.
//! The tests speak HTTP by hand over TCP, because a proper client does none of this, and use short limits.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::routing::{get, post};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::time::timeout;
use zk_pqc_voting_net::limits::Limits;
use zk_pqc_voting_net::{ServeOptions, bind, serve_within};

/// Long enough for anything that should happen; reaching it fails the test.
const PATIENCE: Duration = Duration::from_secs(20);
/// A limit that no test waits for.
const LONG: Duration = Duration::from_secs(600);
/// Larger than what the sockets' buffers take, so sending it needs a client that reads.
const LARGE: usize = 64 * 1024 * 1024;

const NO_LIMIT: Limits = Limits {
    connections: 100,
    body_read: LONG,
    lifetime: LONG,
    last_request: LONG,
};

/// A plain listener on loopback: `/` answers "ok", `/size` the length of the body it was sent, `/slow` answers
/// after 400 ms, `/large` answers with [`LARGE`] bytes.
async fn start(limits: Limits) -> SocketAddr {
    let router = Router::new()
        .route("/", get(|| async { "ok" }))
        .route("/size", post(|b: Bytes| async move { b.len().to_string() }))
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(400)).await;
                "slow"
            }),
        )
        .route("/large", get(|| async { vec![0u8; LARGE] }));
    let options = ServeOptions {
        tls: None,
        keep_alive: true,
    };
    let listener = bind("127.0.0.1:0".parse().unwrap(), &options)
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve_within(
        limits,
        listener,
        router,
        options,
        std::future::pending(),
    ));
    addr
}

async fn open(addr: SocketAddr, text: &str) -> TcpStream {
    let mut tcp = TcpStream::connect(addr).await.unwrap();
    tcp.write_all(text.as_bytes()).await.unwrap();
    tcp
}

/// Everything the server sends until it closes the connection.
async fn until_closed(mut tcp: TcpStream) -> String {
    let mut all = Vec::new();
    timeout(PATIENCE, tcp.read_to_end(&mut all))
        .await
        .expect("the server closes the connection")
        .unwrap();
    String::from_utf8(all).unwrap()
}

/// One whole request on a connection of its own.
async fn ask(addr: SocketAddr) -> String {
    until_closed(
        open(
            addr,
            "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        )
        .await,
    )
    .await
}

#[tokio::test]
async fn a_body_that_arrives_too_slowly_is_given_up() {
    let addr = start(Limits {
        body_read: Duration::from_millis(300),
        ..NO_LIMIT
    })
    .await;
    // In time: read whole.
    let whole = open(
        addr,
        "POST /size HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 5\r\n\r\nhello",
    )
    .await;
    assert!(until_closed(whole).await.ends_with("\r\n\r\n5"));

    // A client that always sends one more byte, but would need 100 s for all of them.
    let started = Instant::now();
    let tcp = open(
        addr,
        "POST /size HTTP/1.1\r\nHost: x\r\nContent-Length: 1000\r\n\r\n",
    )
    .await;
    let (mut read, mut write) = tcp.into_split();
    let dripping = tokio::spawn(async move {
        while write.write_all(b"x").await.is_ok() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let mut first = [0u8; 12];
    timeout(PATIENCE, read.read_exact(&mut first))
        .await
        .expect("an answer although the body never ends")
        .unwrap();
    assert_eq!(&first, b"HTTP/1.1 400");
    assert!(started.elapsed() >= Duration::from_millis(300));
    dripping.abort();
}

#[tokio::test]
async fn connections_over_the_limit_wait_for_a_free_slot() {
    let addr = start(Limits {
        connections: 2,
        ..NO_LIMIT
    })
    .await;
    // Two clients hold the two slots (a request that has not ended yet).
    let held = [
        open(addr, "GET / HTTP/1.1\r\n").await,
        open(addr, "GET / HTTP/1.1\r\n").await,
    ];
    let mut third = tokio::spawn(ask(addr));
    assert!(
        timeout(Duration::from_millis(500), &mut third)
            .await
            .is_err(),
        "no slot is free"
    );
    // One of them leaves: the waiting client is served, not refused.
    drop(held);
    let answer = timeout(PATIENCE, third).await.unwrap().unwrap();
    assert!(answer.ends_with("ok"), "{answer}");
}

#[tokio::test]
async fn a_client_that_does_not_read_its_answer_loses_its_slot() {
    let addr = start(Limits {
        connections: 1,
        lifetime: Duration::from_millis(300),
        last_request: Duration::from_millis(300),
        ..NO_LIMIT
    })
    .await;
    // It asks for far more than the sockets' buffers hold and then reads nothing.
    let deaf = open(addr, "GET /large HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let answer = ask(addr).await;
    assert!(answer.ends_with("ok"), "{answer}");
    drop(deaf); // open until here: the server ended it, not the client
}

#[tokio::test]
async fn the_request_that_runs_at_the_end_of_a_connection_is_finished() {
    let addr = start(Limits {
        lifetime: Duration::from_millis(100),
        ..NO_LIMIT
    })
    .await;
    // Keep-alive, and the answer takes longer than the connection may live: it arrives whole, then the
    // server closes.
    let answer = until_closed(open(addr, "GET /slow HTTP/1.1\r\nHost: x\r\n\r\n").await).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.ends_with("slow"), "{answer}");
}
