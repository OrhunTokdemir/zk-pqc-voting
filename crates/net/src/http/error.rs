// SPDX-License-Identifier: MIT OR Apache-2.0

//! The error answer of every endpoint: the shared [`ApiError`] body with its HTTP status. Messages are
//! fixed texts; they never repeat request data (identity, K, C_e, N_e) or internal error details.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use zkv_api::{ApiError, ErrorCode};

/// An error answer, optionally telling the client when to retry (`Retry-After`, seconds).
#[derive(Debug)]
pub struct AppError {
    pub body: ApiError,
    pub retry_after: Option<u64>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: &str) -> Self {
        Self {
            body: ApiError::new(code, message),
            retry_after: None,
        }
    }

    pub fn bad_request(message: &str) -> Self {
        Self::new(ErrorCode::BadRequest, message)
    }

    /// Any request whose body does not parse: one fixed message, whatever was wrong with it.
    pub fn malformed() -> Self {
        Self::bad_request("malformed request")
    }

    /// Wrong identity or password: the same answer for both, so identities cannot be probed.
    pub fn unauthorized() -> Self {
        Self::new(ErrorCode::Unauthorized, "identity or password is wrong")
    }

    pub fn rate_limited(retry_after_secs: u64) -> Self {
        Self {
            body: ApiError::new(ErrorCode::RateLimited, "too many attempts; try again later"),
            retry_after: Some(retry_after_secs.max(1)),
        }
    }

    pub fn wrong_phase(message: &str) -> Self {
        Self::new(ErrorCode::WrongPhase, message)
    }

    pub fn not_found() -> Self {
        Self::new(ErrorCode::NotFound, "not found")
    }

    pub fn unavailable() -> Self {
        Self::new(ErrorCode::Unavailable, "busy; try again later")
    }

    /// Unexpected failure (database, signing). The cause is not shown to the client.
    pub fn internal() -> Self {
        Self::new(ErrorCode::Internal, "internal error")
    }
}

impl From<ApiError> for AppError {
    fn from(body: ApiError) -> Self {
        Self {
            body,
            retry_after: None,
        }
    }
}

/// Database errors become a plain internal error; the details stay on the server side (and are not
/// logged either, since they could quote a value).
#[cfg(feature = "sqlx")]
impl From<sqlx::Error> for AppError {
    fn from(_: sqlx::Error) -> Self {
        Self::internal()
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.body.code.http_status())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = (status, axum::Json(self.body)).into_response();
        if let Some(secs) = self.retry_after
            && let Ok(value) = HeaderValue::from_str(&secs.to_string())
        {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        response
    }
}

pub type AppResult<T> = Result<T, AppError>;
