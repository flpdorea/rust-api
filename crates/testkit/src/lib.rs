//! Tools to compare the Rust ledger with the Lean model. For tests only.

mod model;
mod requests;

pub use model::{Model, Outcome};
pub use requests::{config, requests};
