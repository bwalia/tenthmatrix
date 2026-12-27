use crate::config::GatewayConfigFile;
use crate::firewall;
use crate::wg::{self, ReconcilePlan};
use anyhow::{Context, Result};
use ipnetwork::IpNetwork;
use std::process::Stdio;
use tokio::process::Command;
use vpn10x_types::GatewayConfig;

/// Apply WireGuard peer configuration using `wg` (native WireGuard tools).
/// Does not implement cryptography. Fail closed on validation errors.
///
/// Returns the number of peers the control plane expects on the wire.
pub async fn apply_config(
    cfg: &GatewayConfigFile,
    config: &GatewayConfig,
    private_key_b64: Option<&str>,
) -> Result<usize> {
    if config.listen_port == 0 {
        anyhow::bail!("invalid listen_port");
    }
    for peer in &config.peers {
        if peer.public_key.is_empty() {
            anyhow::bail!("peer missing public key");
        }
        if peer.allowed_ips.is_empty() {
            anyhow::bail!("peer missing allowed_ips");
        }
        if chrono::Utc::now() > peer.expires_at {
            anyhow::bail!("refusing expired peer {}", peer.peer_id);
        }
    }

    let managed = cfg.managed_range(&config.private_network_cidr);
    if managed.is_none() {
        tracing::warn!(
            control_cidr = %config.private_network_cidr,
            "no managed range resolved; peer removal is disabled this cycle"
        );
    }

    // Read live state so the plan is a real diff. If `wg` is unavailable we
    // degrade to an empty view rather than failing: in dry-run that is merely a
    // less useful log, and under management the adds below are still correct.
    let live = match wg::live_peers(&cfg.wireguard.interface).await {
        Ok(peers) => peers,
        Err(e) => {
            tracing::warn!(
                interface = %cfg.wireguard.interface,
                error = %e,
                "could not read live peers; treating interface as empty"
            );
            Vec::new()
        }
    };

    let plan = wg::plan(&config.peers, &live, managed.as_ref());
    log_plan(cfg, &plan, config);

    if !cfg.wireguard.manage_interface {
        tracing::info!(
            interface = %cfg.wireguard.interface,
            "manage_interface=false; no changes applied"
        );
        return Ok(plan.desired_count());
    }

    if cfg.wireguard.adopt_existing {
        // Never create the interface, set its listen port, or write its private
        // key: the hub already owns all three, and rewriting the key would
        // invalidate every peer on it.
        if private_key_b64.is_some() {
            anyhow::bail!(
                "refusing to write a private key to adopted interface {}",
                cfg.wireguard.interface
            );
        }
        tracing::info!(
            interface = %cfg.wireguard.interface,
            "adopt_existing=true; managing peers only"
        );
    } else {
        ensure_interface(cfg, config, private_key_b64).await?;
    }

    if plan.is_noop() {
        tracing::debug!(
            interface = %cfg.wireguard.interface,
            "peer state already converged"
        );
    } else {
        // Removals first: they are what makes a revocation real, and an address
        // that has moved to another peer must be free before it is assigned.
        // `plan` has already excluded every peer outside the managed range, so
        // foreign hub peers cannot land here.
        let removals: Vec<Vec<&str>> = plan
            .remove
            .iter()
            .map(|key| vec!["peer", key.as_str(), "remove"])
            .collect();
        wg_set(&cfg.wireguard.interface, &removals).await?;
        for public_key in &plan.remove {
            tracing::info!(public_key = %public_key, "removed revoked peer");
        }

        let allowed: Vec<(&str, String)> = plan
            .add
            .iter()
            .chain(plan.update.iter())
            .map(|p| (p.public_key.as_str(), p.allowed_ips.join(",")))
            .collect();
        let sets: Vec<Vec<&str>> = allowed
            .iter()
            .map(|(key, ips)| vec!["peer", *key, "allowed-ips", ips.as_str()])
            .collect();
        wg_set(&cfg.wireguard.interface, &sets).await?;
    }

    apply_firewall(config, managed.as_ref()).await;

    Ok(plan.desired_count())
}

/// Peers per `wg set`. One process per peer makes a cold start with thousands
/// of them take minutes; this many stays far below the argument-length limit.
const PEERS_PER_COMMAND: usize = 200;

async fn wg_set(interface: &str, peers: &[Vec<&str>]) -> Result<()> {
    for chunk in peers.chunks(PEERS_PER_COMMAND) {
        let output = Command::new("wg")
            .args(["set", interface])
            .args(chunk.iter().flatten())
            .output()
            .await
            .context("wg set")?;
        if !output.status.success() {
            anyhow::bail!(
                "wg set failed for {} peer(s): {}",
                chunk.len(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
    }
    Ok(())
}

/// Create the interface if need be, and leave it able to carry traffic: keyed,
/// listening, addressed and up. Peers on an interface that is down, or that
/// the kernel has no route to, look connected here and reach nothing.
async fn ensure_interface(
    cfg: &GatewayConfigFile,
    config: &GatewayConfig,
    private_key_b64: Option<&str>,
) -> Result<()> {
    let interface = cfg.wireguard.interface.as_str();
    if ip(&["link", "show", "dev", interface]).await.is_err() {
        ip(&["link", "add", "dev", interface, "type", "wireguard"]).await?;
    }

    if let Some(key) = private_key_b64 {
        use tokio::io::AsyncWriteExt;
        let port = config.listen_port.to_string();
        let mut child = Command::new("wg")
            .args(["set", interface, "listen-port", &port])
            .args(["private-key", "/dev/stdin"])
            .stdin(Stdio::piped())
            .spawn()
            .context("wg set private-key")?;
        let mut stdin = child.stdin.take().context("wg stdin")?;
        stdin.write_all(format!("{key}\n").as_bytes()).await?;
        drop(stdin);
        if !child.wait().await?.success() {
            anyhow::bail!("wg refused the key or port for {interface}");
        }
    }

    // The address brings the route to every device with it.
    let address = gateway_address(&config.private_network_cidr)?;
    ip(&["address", "replace", &address, "dev", interface]).await?;
    ip(&["link", "set", "up", "dev", interface]).await?;

    const FORWARDING: &str = "/proc/sys/net/ipv4/ip_forward";
    let forwards = || std::fs::read_to_string(FORWARDING).is_ok_and(|v| v.trim() == "1");
    if !forwards() && std::fs::write(FORWARDING, "1").is_err() {
        tracing::warn!(
            "IPv4 forwarding is off and could not be turned on: set net.ipv4.ip_forward=1, \
             or devices will reach this gateway and nothing behind it"
        );
    }
    Ok(())
}

/// The first address of the network, which is never given to a device.
fn gateway_address(cidr: &str) -> Result<String> {
    let network: ipnetwork::IpNetwork = cidr
        .parse()
        .with_context(|| format!("network range {cidr}"))?;
    let first = match network.network() {
        std::net::IpAddr::V4(a) => std::net::IpAddr::from((u32::from(a) + 1).to_be_bytes()),
        std::net::IpAddr::V6(a) => std::net::IpAddr::from((u128::from(a) + 1).to_be_bytes()),
    };
    Ok(format!("{first}/{}", network.prefix()))
}

async fn ip(args: &[&str]) -> Result<()> {
    let output = Command::new("ip")
        .args(args)
        .output()
        .await
        .context("ip (iproute2)")?;
    if !output.status.success() {
        anyhow::bail!(
            "ip {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// Apply the gateway's nftables policy: which services overlay clients may
/// reach, with everything else from the overlay denied.
///
/// The whole ruleset is replaced atomically in a table the gateway owns, so
/// rules cannot accumulate and the host's own firewall is never touched.
async fn apply_firewall(config: &GatewayConfig, managed: Option<&IpNetwork>) {
    let range = managed.map(|m| m.to_string());
    let Some(script) = firewall::render(&config.services, &config.routes, range.as_deref()) else {
        tracing::warn!("no managed range; skipping firewall policy");
        return;
    };

    let child = Command::new("nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();

    let Ok(mut child) = child else {
        tracing::warn!("nft unavailable; service restrictions not applied");
        return;
    };

    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        if let Err(e) = stdin.write_all(script.as_bytes()).await {
            tracing::warn!(error = %e, "failed writing nft ruleset");
            return;
        }
        drop(stdin);
    }

    match child.wait_with_output().await {
        Ok(out) if out.status.success() => {
            tracing::info!(services = config.services.len(), "applied firewall policy");
        }
        Ok(out) => {
            // Loud rather than silent: an unapplied ruleset means services the
            // operator believes are restricted are not.
            tracing::error!(
                stderr = %String::from_utf8_lossy(&out.stderr).trim(),
                "nft rejected the ruleset; service restrictions NOT applied"
            );
        }
        Err(e) => tracing::error!(error = %e, "nft failed; service restrictions NOT applied"),
    }
}

fn log_plan(cfg: &GatewayConfigFile, plan: &ReconcilePlan, config: &GatewayConfig) {
    let dry_run = !cfg.wireguard.manage_interface;
    tracing::info!(
        interface = %cfg.wireguard.interface,
        version = config.version,
        dry_run,
        add = plan.add.len(),
        update = plan.update.len(),
        unchanged = plan.unchanged.len(),
        remove = plan.remove.len(),
        foreign = plan.foreign.len(),
        "reconcile plan"
    );
    for peer in &plan.add {
        tracing::info!(
            public_key = %peer.public_key,
            allowed_ips = ?peer.allowed_ips,
            expires_at = %peer.expires_at,
            dry_run,
            "peer add"
        );
    }
    for peer in &plan.update {
        tracing::info!(
            public_key = %peer.public_key,
            allowed_ips = ?peer.allowed_ips,
            dry_run,
            "peer update"
        );
    }
    for public_key in &plan.remove {
        tracing::info!(public_key = %public_key, dry_run, "peer remove");
    }
    for public_key in &plan.foreign {
        tracing::debug!(
            public_key = %public_key,
            "peer outside managed range; left untouched"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gateway_takes_the_networks_first_address() {
        assert_eq!(gateway_address("10.88.0.0/18").unwrap(), "10.88.0.1/18");
        assert_eq!(gateway_address("10.88.5.7/24").unwrap(), "10.88.5.1/24");
        assert_eq!(gateway_address("fd00:88::/64").unwrap(), "fd00:88::1/64");
        assert!(gateway_address("nonsense").is_err());
    }
}
