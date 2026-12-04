//! Pure planning logic. No I/O, no async, no LLM: everything here is
//! deterministic and unit tested, and it is what the service falls back to
//! when the agent is unavailable.

pub mod catalog;
pub mod gap;
pub mod graph;
pub mod level;
pub mod path;
pub mod profile;
pub mod progress;
pub mod schedule;
