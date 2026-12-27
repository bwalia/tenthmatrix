//! VPN10x endpoint agent library (shared with CLI).

pub mod assistant;
pub mod client;
pub mod dns;
#[cfg(unix)]
pub mod health;
#[cfg(unix)]
pub mod helper;
#[cfg(unix)]
pub mod keeper;
pub mod oidc;
pub mod opsapi;
pub mod posture;
pub mod profile;
pub mod state;
pub mod tunnel;

pub use client::ControlClient;
pub use state::{AgentState, AgentStatus, Mode};
pub use tunnel::{Escalation, TunnelState};
pub use vpn10x_types::{PostureResult, PostureSignal};
