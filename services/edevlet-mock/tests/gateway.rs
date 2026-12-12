// SPDX-License-Identifier: MIT OR Apache-2.0

//! e-Devlet's permit endpoint behind the OHTTP gateway (docs/decisions.md, "Faz 6"): outside
//! development permits are asked for only from the gateway's address; a device that connects directly
//! is refused (403); the eligibility tree stays readable by anyone; the gateway's shared ceiling and the
//! strict per-address limit apply. Before phase 6 the permit endpoint had no address limit at all.

mod common;

use axum::http::StatusCode;
use common::*;
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::{PeerAllowList, VoterAccess};

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn outside_development_permits_come_only_from_the_gateway() {
    let gateway = peer(1); // 127.0.0.1, on EDEVLET_GATEWAY_ADDRS
    let direct = peer(2);
    let h = Harness::with_access(VoterAccess::new(
        PeerAllowList::parse("127.0.0.1").unwrap(),
        false,
        RateLimit::new(3, 1).unwrap(),
        RateLimit::new(2, 1).unwrap(),
    ))
    .await;
    let permit = || post("/v1/permits", "{}");

    let a = send(&h.anonymous, permit(), direct).await;
    assert_eq!(
        (a.status, a.code().as_str()),
        (StatusCode::FORBIDDEN, "forbidden")
    );
    // From the gateway the request reaches the handler (which refuses the empty body).
    assert_eq!(
        send(&h.anonymous, permit(), gateway).await.status,
        StatusCode::BAD_REQUEST
    );
    // The eligibility tree is public and stays readable from anywhere.
    let tree = format!(
        "/v1/elections/{}/eligibility",
        zkv_core::election::ElectionId::from_bytes(&[5; 28])
            .unwrap()
            .to_hex()
    );
    for _ in 0..5 {
        assert_eq!(
            send(&h.anonymous, get(&tree), direct).await.status,
            StatusCode::NOT_FOUND
        );
    }
    // The gateway's shared ceiling: 3 at once (one used above).
    for _ in 0..2 {
        assert_eq!(
            send(&h.anonymous, permit(), gateway).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    let a = send(&h.anonymous, permit(), gateway).await;
    assert_eq!(a.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(a.headers.contains_key("retry-after"));

    // In development a direct device is accepted, under the strict per-address limit.
    let dev = Harness::with_access(VoterAccess::new(
        PeerAllowList::parse("127.0.0.1").unwrap(),
        true,
        RateLimit::new(3, 1).unwrap(),
        RateLimit::new(2, 1).unwrap(),
    ))
    .await;
    for _ in 0..2 {
        assert_eq!(
            send(&dev.anonymous, permit(), direct).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        send(&dev.anonymous, permit(), direct).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    dev.cleanup().await;
    h.cleanup().await;
}
