//! The runner: drives a coding agent's CLI on the machine it runs on, for
//! matos, over Iggy. See `matos-runner-protocol` for the contract.

pub mod bus;
pub mod claude;
pub mod cli;
pub mod codex;
pub mod harness;
pub mod process;
pub mod turn;
pub mod workspace;
