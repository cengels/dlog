//! The logic of dlog, which the command line program is built on.
//!
//! Only the C functions in `ffi` are a stable interface. The other modules are public
//! for dlog's own program and can change at any time.

#[doc(hidden)]
pub mod entries;
#[doc(hidden)]
pub mod errors;
pub mod ffi;
#[doc(hidden)]
pub mod operations;
#[doc(hidden)]
pub mod store;

mod lock;

#[cfg(test)]
mod test;
