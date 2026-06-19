//! Error type for the core crate.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("station not found: {0}")]
    StationNotFound(String),
    #[error("track not found: {0}")]
    TrackNotFound(String),
    #[error("route is empty for train {0}")]
    EmptyRoute(String),
    #[error("invalid scenario: {0}")]
    Invalid(String),
}
