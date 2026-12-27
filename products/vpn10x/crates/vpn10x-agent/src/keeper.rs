//! Keeping a connection up after Connect has returned.
//!
//! `vpn10x keep` runs in the background as the ordinary user for as long as
//! there is a session: it renews the session before it expires, moves to
//! another gateway when this one stops answering, and stops the tunnel when
//! access is taken away.

use anyhow::Result;
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::time::Duration;

use crate::client::{ControlClient, Refused};
use crate::health::{backoff, next, Next, Stall};
use crate::helper::{self, Request};
use crate::state::AgentState;
use crate::tunnel::Escalation;

/// How long to wait for a new session before trying another way.
const ATTEMPT: Duration = Duration::from_secs(8);

/// Held while changing the session, so that Disconnect and a renewal cannot
/// overtake each other. Released when dropped.
pub fn lock() -> Result<File> {
    let file = File::create(AgentState::data_dir()?.join("session.lock"))?;
    file.lock()?;
    Ok(file)
}

/// Open a session, bring the tunnel up and leave something looking after it.
pub async fn connect(
    client: &ControlClient,
    state: &mut AgentState,
    network: Option<&str>,
    escalation: Escalation,
) -> Result<vpn10x_types::CreateSessionResponse> {
    let _lock = lock()?;
    *state = AgentState::load()?;
    let created = client.connect(state, network).await?;
    helper::up(&request(state)?, escalation).await?;
    state.notice = None;
    state.save()?;
    std::process::Command::new(std::env::current_exe()?)
        .arg("keep")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()?;
    Ok(created)
}

fn request(state: &AgentState) -> Result<Request> {
    let (wireguard, session) = state
        .wireguard
        .clone()
        .zip(state.session.as_ref())
        .ok_or_else(|| anyhow::anyhow!("no session"))?;
    Ok(Request::Up {
        wireguard,
        private_key: state.private_key()?,
        expires_at: session.expires_at.timestamp(),
    })
}

/// Runs until there is no session, or no tunnel, left to look after.
pub async fn keep(client: &ControlClient) -> Result<()> {
    // One is enough: Connect starts another each time.
    let only = File::create(AgentState::data_dir()?.join("keeper.lock"))?;
    if only.try_lock().is_err() {
        return Ok(());
    }
    let mut attempt = 0;
    let mut watching = None;
    let mut connected_at = 0;
    let mut stall = Stall::default();
    loop {
        let state = AgentState::load()?;
        let Some(session) = state.session.clone().filter(|_| state.profile.is_none()) else {
            return Ok(());
        };
        let now = chrono::Utc::now().timestamp();
        if watching != Some(session.id) {
            watching = Some(session.id);
            connected_at = now;
            stall = Stall::default();
        }
        let Some(seen) = helper::statistics().await? else {
            return Ok(());
        };
        let handshake = seen.handshake;
        if handshake > 0 {
            attempt = 0;
            set_notice(session.id, None)?;
        }
        let mut action = next(now, connected_at, handshake, session.expires_at.timestamp());
        if action == Next::Keep && handshake > 0 && stall.check(now, seen.received, seen.sent) {
            action = Next::Reconnect;
        }
        if action == Next::Keep {
            let wait = if handshake == 0 { 1 } else { 5 };
            tokio::time::sleep(Duration::from_secs(wait)).await;
            continue;
        }
        if action == Next::Reconnect {
            set_notice(
                session.id,
                Some("Reconnecting: the gateway stopped answering."),
            )?;
        }
        let dead = state
            .wireguard
            .as_ref()
            .filter(|_| action == Next::Reconnect)
            .map(|wg| wg.peer_public_key.as_str());
        let replaced = match replace(client, session.id, dead).await {
            Err(e) if e.downcast_ref::<Refused>().is_none() && dead.is_some() => {
                helper::pause().await?;
                replace(client, session.id, dead).await
            }
            other => other,
        };
        match replaced {
            Ok(false) => return Ok(()),
            Ok(true) if action == Next::Renew => continue,
            Ok(true) => {}
            Err(e) => {
                if let Some(refused) = e.downcast_ref::<Refused>() {
                    return give_up(session.id, refused).await;
                }
                tracing::warn!(error = %e, "could not replace the session; trying again");
            }
        }
        let spread = f64::from(uuid::Uuid::new_v4().as_bytes()[0]) / 255.0;
        tokio::time::sleep(backoff(attempt, spread)).await;
        attempt += 1;
    }
}

/// False when the person disconnected in the meantime.
async fn replace(client: &ControlClient, old: uuid::Uuid, avoid: Option<&str>) -> Result<bool> {
    let _lock = lock()?;
    let mut state = AgentState::load()?;
    if state.session.as_ref().map(|s| s.id) != Some(old) {
        return Ok(state.session.is_some());
    }
    let network = state.network_name.clone();
    let opening = client.connect_avoiding(&mut state, network.as_deref(), avoid);
    tokio::time::timeout(ATTEMPT, opening).await??;
    helper::up(&request(&state)?, Escalation::None).await?;
    Ok(true)
}

async fn give_up(session: uuid::Uuid, refused: &Refused) -> Result<()> {
    let _lock = lock()?;
    let mut state = AgentState::load()?;
    if state.session.as_ref().map(|s| s.id) != Some(session) {
        return Ok(());
    }
    helper::down().await?;
    state.end_session();
    if *refused == Refused::SignedOut {
        state.forget_sign_in();
    }
    state.notice = Some(refused.to_string());
    state.save()
}

fn set_notice(session: uuid::Uuid, notice: Option<&str>) -> Result<()> {
    if AgentState::load()?.notice.as_deref() == notice {
        return Ok(());
    }
    let _lock = lock()?;
    let mut state = AgentState::load()?;
    if state.session.as_ref().map(|s| s.id) == Some(session) {
        state.notice = notice.map(str::to_owned);
        state.save()?;
    }
    Ok(())
}
