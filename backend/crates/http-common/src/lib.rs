//! Shared HTTP building blocks for Modern LMS services.

pub mod app;
pub mod error;
pub mod health;
pub mod rate_limit;
pub mod server;

pub use app::build_app;
pub use error::{ApiError, ProblemDetails};
pub use server::serve;
