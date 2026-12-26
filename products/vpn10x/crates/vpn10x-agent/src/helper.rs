//! The part of a connection that needs root, kept as small as it can be.
//!
//! Connect asks for permission once and starts this helper as root. From then
//! on the agent, still an ordinary user, asks it over a local socket to change
//! or stop the tunnel, so a renewed session, a new gateway or Disconnect needs
//! no further prompt.
//!
//! It accepts three requests, only from the user who started it. A tunnel is
//! described by typed values that are checked here, never by a config file:
//! `wg-quick` runs commands it finds in a config as root, so a file that user
//! could edit would hand them root for as long as the helper lives.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::process::Command;
use vpn10x_types::ClientWireGuardConfig;

use crate::state::{render_wg_config, write_private_file};
use crate::tunnel::{self, Action, Escalation, Step, WgQuick, INTERFACE};

/// Where the socket goes. Overridable for tests.
const DIR_ENV: &str = "VPN10X_HELPER_DIR";
const REQUEST_LIMIT: u64 = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Up {
        wireguard: ClientWireGuardConfig,
        private_key: String,
        /// Unix seconds. If the agent has gone by then, the tunnel goes too.
        expires_at: i64,
    },
    /// When the gateway last answered, and how much has gone each way.
    Statistics,
    /// Take the tunnel down but stay, ready for the next `Up`.
    Pause,
    Down,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Reply {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    statistics: Statistics,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statistics {
    /// Seconds since 1970, 0 for never.
    pub handshake: i64,
    pub received: u64,
    pub sent: u64,
}

fn dir() -> PathBuf {
    std::env::var_os(DIR_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/var/run/vpn10x"))
}

fn socket(uid: u32) -> PathBuf {
    dir().join(format!("{uid}.sock"))
}

fn uid() -> u32 {
    // SAFETY: getuid is always safe to call and cannot fail.
    unsafe { libc::getuid() }
}

// ---- the agent's side ----

/// Ask the running helper. `Ok(None)` when there is none.
async fn ask(request: &Request) -> Result<Option<Reply>> {
    let Ok(stream) = UnixStream::connect(socket(uid())).await else {
        return Ok(None);
    };
    // Anyone could have put a socket there if the directory were theirs.
    if !matches!(stream.peer_cred()?.uid(), 0) && stream.peer_cred()?.uid() != uid() {
        bail!("the tunnel helper is not running as root");
    }
    let (read, mut write) = stream.into_split();
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    let answer = async {
        write.write_all(&line).await?;
        let mut reply = String::new();
        BufReader::new(read).read_line(&mut reply).await?;
        anyhow::Ok(serde_json::from_str::<Reply>(&reply)?)
    };
    let reply = tokio::time::timeout(Duration::from_secs(40), answer)
        .await
        .context("the tunnel helper did not answer")??;
    match reply.error {
        Some(error) => bail!("{error}"),
        None => Ok(Some(reply)),
    }
}

/// Bring the tunnel up, starting the helper if it isn't running.
pub async fn up(request: &Request, escalation: Escalation) -> Result<()> {
    if ask(request).await?.is_some() {
        return Ok(());
    }
    let wg = WgQuick::locate()?;
    let start = Step::new(
        std::env::current_exe()?,
        ["tunnel-helper".to_string(), uid().to_string()],
    );
    tunnel::run_privileged(
        &[start],
        &wg.path(),
        escalation,
        "Re-run as `sudo vpn10x connect`.",
    )
    .await?;
    ask(request)
        .await?
        .context("the tunnel helper started but cannot be reached")?;
    Ok(())
}

/// `None` without a helper.
pub async fn statistics() -> Result<Option<Statistics>> {
    Ok(ask(&Request::Statistics).await?.map(|r| r.statistics))
}

/// Take the tunnel down for now. A dead tunnel can be all that stands between
/// the agent and the control plane: the DNS server it uses is inside.
pub async fn pause() -> Result<()> {
    ask(&Request::Pause).await.map(drop)
}

/// Stop the tunnel. False when there was no helper to ask.
pub async fn down() -> Result<bool> {
    Ok(ask(&Request::Down).await?.is_some())
}

// ---- root's side ----

/// `vpn10x tunnel-helper UID`: leave the helper running and return once it is
/// listening, so that the permission prompt can finish.
pub async fn start(uid: u32) -> Result<()> {
    let _ = std::fs::remove_file(socket(uid));
    std::process::Command::new(std::env::current_exe()?)
        .args(["tunnel-helper", &uid.to_string(), "--serve"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // Its own process group: closing the terminal must not end the VPN.
        .process_group(0)
        .spawn()?;
    for _ in 0..50 {
        if socket(uid).exists() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    bail!("the tunnel helper did not start")
}

/// Serve one user until told to stop.
pub async fn serve(user: u32) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let wg = WgQuick::locate()?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(dir())?;
    let private = dir().join(user.to_string());
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&private)?;
    let conf = private.join(format!("{INTERFACE}.conf"));

    let path = socket(user);
    let _ = std::fs::remove_file(&path);
    // Bound under another name, so it never exists with looser permissions.
    let making = private.join("making.sock");
    let _ = std::fs::remove_file(&making);
    let listener = UnixListener::bind(&making)?;
    std::fs::set_permissions(&making, std::fs::Permissions::from_mode(0o600))?;
    std::os::unix::fs::chown(&making, Some(user), None)?;
    std::fs::rename(&making, &path)?;

    let mut current: Option<Request> = None;
    let mut expires_at = i64::MAX;
    loop {
        let accepted = tokio::time::timeout(Duration::from_secs(30), listener.accept()).await;
        let Ok(Ok((stream, _))) = accepted else {
            if chrono::Utc::now().timestamp() > expires_at {
                break;
            }
            continue;
        };
        match stream.peer_cred() {
            Ok(peer) if peer.uid() == user || peer.uid() == 0 => {}
            _ => continue,
        }
        let (read, mut write) = stream.into_split();
        let mut line = String::new();
        let mut reader = BufReader::new(read.take(REQUEST_LIMIT));
        let read = tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line)).await;
        if !matches!(read, Ok(Ok(_))) {
            continue;
        }
        let mut reply = Reply::default();
        let mut finished = false;
        match serde_json::from_str::<Request>(&line) {
            Err(e) => reply.error = Some(format!("not a request: {e}")),
            Ok(Request::Statistics) => reply.statistics = measure(&wg).await,
            Ok(Request::Pause) => {
                current = None;
                reply.error = stop(&wg, &conf).await.err().map(|e| e.to_string());
            }
            Ok(Request::Down) => {
                finished = true;
                let stopped = stop(&wg, &conf).await;
                reply.error = stopped.err().map(|e| e.to_string());
            }
            Ok(wanted) => match replace(&wg, &conf, &current, &wanted).await {
                Ok(()) => {
                    if let Request::Up { expires_at: at, .. } = &wanted {
                        expires_at = *at;
                    }
                    current = Some(wanted);
                }
                Err(e) => {
                    reply.error = Some(e.to_string());
                    current = None;
                }
            },
        }
        let mut answer = serde_json::to_vec(&reply)?;
        answer.push(b'\n');
        let _ = write.write_all(&answer).await;
        if finished {
            break;
        }
    }
    let _ = stop(&wg, &conf).await;
    let _ = std::fs::remove_file(&path);
    Ok(())
}

async fn replace(
    wg: &WgQuick,
    conf: &Path,
    current: &Option<Request>,
    wanted: &Request,
) -> Result<()> {
    let Request::Up {
        wireguard,
        private_key,
        ..
    } = wanted
    else {
        bail!("nothing to bring up");
    };
    check(wireguard, private_key)?;
    // A renewed session that changes nothing here must not interrupt anyone.
    if let Some(Request::Up {
        wireguard: w,
        private_key: k,
        ..
    }) = current
    {
        if w == wireguard && k == private_key && tunnel::state().is_up() {
            return Ok(());
        }
    }
    stop(wg, conf).await?;
    write_private_file(conf, &render_wg_config(wireguard, private_key))?;
    if let Err(e) = wg_quick(wg, Action::Up, conf).await {
        let _ = wg_quick(wg, Action::Down, conf).await;
        return Err(e);
    }
    Ok(())
}

async fn stop(wg: &WgQuick, conf: &Path) -> Result<()> {
    if conf.exists() {
        if tunnel::state().is_up() {
            wg_quick(wg, Action::Down, conf).await?;
        }
        std::fs::remove_file(conf)?;
    }
    Ok(())
}

async fn wg_quick(wg: &WgQuick, action: Action, conf: &Path) -> Result<()> {
    let step = wg.step(action, conf);
    let output = Command::new(&step.program)
        .args(&step.args)
        .env("PATH", wg.path())
        .stdin(std::process::Stdio::null())
        .output()
        .await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // wg-quick echoes each command it runs; the last line is the reason.
        let reason = stderr.lines().rfind(|l| !l.starts_with("[#]"));
        bail!(
            "the tunnel could not start: {}",
            reason.unwrap_or("wg-quick failed")
        );
    }
    Ok(())
}

async fn measure(wg: &WgQuick) -> Statistics {
    let tunnel::TunnelState::Up { interface } = tunnel::state() else {
        return Statistics::default();
    };
    let output = Command::new("wg")
        .args(["show", &interface, "dump"])
        .env("PATH", wg.path())
        .output()
        .await;
    output.map_or_else(
        |_| Statistics::default(),
        |o| parse_dump(&String::from_utf8_lossy(&o.stdout)),
    )
}

/// The first line of `wg show … dump` is the interface; the second is the
/// gateway: key, psk, endpoint, allowed IPs, handshake, received, sent, …
fn parse_dump(output: &str) -> Statistics {
    let gateway = output.lines().nth(1).unwrap_or("");
    let fields: Vec<&str> = gateway.split('\t').collect();
    let number = |i: usize| {
        fields
            .get(i)
            .and_then(|f| f.parse::<u64>().ok())
            .unwrap_or(0)
    };
    Statistics {
        handshake: number(4) as i64,
        received: number(5),
        sent: number(6),
    }
}

/// Everything that will be written into a file `wg-quick` obeys.
fn check(config: &ClientWireGuardConfig, private_key: &str) -> Result<()> {
    let network = |s: &str| {
        let (address, prefix) = s.split_once('/').unwrap_or((s, "0"));
        address.parse::<IpAddr>().is_ok() && prefix.parse::<u8>().is_ok_and(|p| p <= 128)
    };
    let endpoint = |s: &str| {
        let Some((host, port)) = s.rsplit_once(':') else {
            return false;
        };
        let host_ok = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
            Some(v6) => v6.parse::<std::net::Ipv6Addr>().is_ok(),
            None => {
                !host.is_empty()
                    && host
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            }
        };
        host_ok && port.parse::<u16>().is_ok()
    };
    // Any 32 bytes make a private key, so this checks the public one as well.
    let key = |s: &str| {
        !s.contains(char::is_whitespace) && vpn10x_crypto::public_key_from_private(s).is_some()
    };
    let valid = key(private_key)
        && key(&config.peer_public_key)
        && endpoint(&config.peer_endpoint)
        && network(&config.interface_address)
        && !config.allowed_ips.is_empty()
        && config.allowed_ips.iter().all(|a| network(a))
        && config.dns.iter().all(|d| d.parse::<IpAddr>().is_ok());
    if !valid {
        bail!("the control plane sent a tunnel configuration that is not valid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=";

    fn config() -> ClientWireGuardConfig {
        ClientWireGuardConfig {
            interface_address: "10.88.0.7/32".into(),
            dns: vec!["10.88.0.53".into()],
            peer_public_key: KEY.into(),
            peer_endpoint: "gw.example.com:51820".into(),
            allowed_ips: vec!["10.88.0.0/24".into(), "fd00::/8".into()],
            persistent_keepalive: 25,
        }
    }

    #[test]
    fn what_a_control_plane_sends_is_accepted() {
        check(&config(), KEY).unwrap();
        let v6 = ClientWireGuardConfig {
            peer_endpoint: "[2001:db8::1]:51820".into(),
            ..config()
        };
        check(&v6, KEY).unwrap();
    }

    /// `PostUp = …` in a config is a command wg-quick runs as root.
    #[test]
    fn no_field_can_carry_another_config_line() {
        let evil = "\nPostUp = touch /tmp/owned";
        let mut attempts = Vec::new();
        for i in 0..5 {
            let mut c = config();
            match i {
                0 => c.interface_address += evil,
                1 => c.dns[0] += evil,
                2 => c.peer_public_key += evil,
                3 => c.peer_endpoint = format!("a{evil}:1"),
                _ => c.allowed_ips[0] += evil,
            }
            attempts.push(check(&c, KEY));
        }
        attempts.push(check(&config(), &format!("{KEY}{evil}")));
        assert!(attempts.iter().all(Result::is_err), "{attempts:?}");
    }

    #[test]
    fn statistics_are_read_from_wg() {
        let dump = "priv\tpub\t51820\toff\nkey\t(none)\t10.0.0.1:51820\t10.88.0.0/24\t1800000000\t70\t80\t25\n";
        let expected = Statistics {
            handshake: 1_800_000_000,
            received: 70,
            sent: 80,
        };
        assert_eq!(parse_dump(dump), expected);
        assert_eq!(parse_dump(""), Statistics::default());
    }
}
