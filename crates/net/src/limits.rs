// SPDX-License-Identifier: MIT OR Apache-2.0

//! What one client may take from a listener (docs/decisions.md, "Faz 15", "Bağlantı sınırları").
//!
//! Every connection costs a file descriptor and memory, and a request body is held in memory while it
//! arrives. Without a bound, a client that opens connections and then sends slowly, or never reads its answer,
//! holds them for ever. [`Limits`] bounds how many connections a listener serves at once and how long each step
//! of one may take, so every slot comes free again:
//!
//! | Step | Limit |
//! |---|---|
//! | TLS handshake, request header | [`crate::HANDSHAKE_TIMEOUT`], [`crate::HEADER_READ_TIMEOUT`] |
//! | request body | [`Limits::body_read`], from the end of the header |
//! | the whole connection | [`Limits::lifetime`], then [`Limits::last_request`] to finish what runs |
//!
//! The limit is per listener, not per client: one address that opens connections as fast as they end can still
//! keep others waiting. Limiting connections per address is the job of what stands in front of the services
//! (a firewall or a reverse proxy).

use core::future::Future as _;
use core::pin::Pin;
use core::task::{Context, Poll};
use core::time::Duration;

use axum::BoxError;
use axum::body::Bytes;
use hyper::body::{Body, Frame, Incoming, SizeHint};
use tokio::time::Sleep;

/// The limits of one listener. The services use the [`Default`]; tests take shorter times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Connections served at once. Further ones wait in the system's accept queue until one ends, so a voter
    /// in a rush waits instead of being refused.
    pub connections: usize,
    /// How long a client may take to send a request's body. The largest one, a padded OHTTP request of
    /// 1.25 MiB, needs about 175 kbit/s.
    pub body_read: Duration,
    /// How long a connection may stay open. At the end the request that runs is finished and no further one is
    /// read. Bounds a client that does not read its answer.
    pub lifetime: Duration,
    /// How long that last request may still take before the connection is cut.
    pub last_request: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: 1024,
            body_read: Duration::from_secs(60),
            lifetime: Duration::from_secs(5 * 60),
            last_request: Duration::from_secs(60),
        }
    }
}

/// A request body that fails once its time is over. The handler that reads it then answers with an error, and
/// hyper closes the connection, because the rest of the body was not read.
pub(crate) struct TimedBody {
    inner: Incoming,
    /// `None` for a request without a body (nothing to wait for).
    deadline: Option<Pin<Box<Sleep>>>,
}

impl TimedBody {
    /// `inner`, to be read completely within `time` from now.
    pub(crate) fn new(inner: Incoming, time: Duration) -> Self {
        let deadline = (!inner.is_end_stream()).then(|| Box::pin(tokio::time::sleep(time)));
        Self { inner, deadline }
    }
}

impl Body for TimedBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        // The deadline first: a client that always has one more byte ready must not outrun it.
        if let Some(deadline) = &mut self.deadline
            && deadline.as_mut().poll(cx).is_ready()
        {
            return Poll::Ready(Some(Err("the request body took too long".into())));
        }
        Pin::new(&mut self.inner)
            .poll_frame(cx)
            .map(|frame| frame.map(|f| f.map_err(Into::into)))
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}
