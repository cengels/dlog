//! The logic of dlog, which the command line program is built on.

pub mod entries;
pub mod errors;
pub mod operations;
pub mod store;

mod lock;

#[cfg(test)]
mod test;
