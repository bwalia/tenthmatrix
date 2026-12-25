//! Overlay address allocation.
//!
//! Runs inside the caller's transaction, so an address is never held by a
//! session that failed to be created. The primary key on
//! `(network_id, address)` is what guarantees uniqueness; nothing here takes a
//! lock, because a lock around allocation is what would serialise ten thousand
//! people connecting at nine in the morning.

use crate::error::{AppError, AppResult};
use ipnetwork::IpNetwork;
use rand::Rng;
use sqlx::PgConnection;
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use uuid::Uuid;

/// Random draws before falling back to searching for a gap. At 90% full, 24
/// draws all miss about 8% of the time; below that, almost never.
const RANDOM_ATTEMPTS: usize = 24;

/// The fallback walks the range in the database, so it is bounded. A range
/// larger than this cannot be nearly full at any scale this serves.
const MAX_SCAN: u128 = 1 << 20;

/// How many addresses a range spans.
fn size(range: &IpNetwork) -> u128 {
    let bits = match range {
        IpNetwork::V4(n) => 32 - n.prefix(),
        IpNetwork::V6(n) => 128 - n.prefix(),
    };
    1u128.checked_shl(bits as u32).unwrap_or(u128::MAX)
}

fn nth(range: &IpNetwork, offset: u128) -> IpAddr {
    match range.network() {
        IpAddr::V4(base) => IpAddr::V4(Ipv4Addr::from(u32::from(base).wrapping_add(offset as u32))),
        IpAddr::V6(base) => IpAddr::V6(Ipv6Addr::from(u128::from(base).wrapping_add(offset))),
    }
}

/// Addresses never handed out: network, broadcast and gateway by convention —
/// in every /24, as this has always done — and the network's own resolvers.
fn reserved(addr: IpAddr, resolvers: &HashSet<IpAddr>) -> bool {
    let conventional = match addr {
        IpAddr::V4(v4) => matches!(v4.octets()[3], 0 | 1 | 255),
        IpAddr::V6(v6) => matches!(u128::from(v6) & 0xffff, 0 | 1),
    };
    conventional || resolvers.contains(&addr)
}

/// Take a free address for `session_id`.
///
/// `pool` narrows the choice to one gateway's slice of the network.
pub async fn allocate(
    tx: &mut PgConnection,
    network_id: Uuid,
    session_id: Uuid,
    pool: Option<IpNetwork>,
) -> AppResult<IpNetwork> {
    let (cidr, dns): (IpNetwork, Vec<String>) =
        sqlx::query_as("SELECT cidr, dns_servers FROM networks WHERE id = $1")
            .bind(network_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(AppError::NotFound)?;
    let range = pool.unwrap_or(cidr);
    let resolvers: HashSet<IpAddr> = dns.iter().filter_map(|d| d.parse().ok()).collect();
    let span = size(&range);

    for _ in 0..RANDOM_ATTEMPTS {
        let candidate = nth(&range, rand::thread_rng().gen_range(0..span));
        if reserved(candidate, &resolvers) {
            continue;
        }
        if claim(tx, network_id, session_id, candidate).await? {
            return Ok(IpNetwork::from(candidate));
        }
    }

    // Nearly full (or a small range): look for the gaps themselves. Another
    // request can take one between the search and the claim, so try several.
    let gaps: Vec<IpNetwork> = sqlx::query_scalar(
        r#"
        SELECT host(network($2::cidr) + n)::inet
        FROM generate_series(0::bigint, $3::bigint - 1) AS n
        WHERE NOT EXISTS (
            SELECT 1 FROM ipam_allocations a
            WHERE a.network_id = $1 AND a.address = host(network($2::cidr) + n)::inet)
          AND NOT (family($2::cidr) = 4
                   AND split_part(host(network($2::cidr) + n), '.', 4) IN ('0', '1', '255'))
          AND host(network($2::cidr) + n) <> ALL($4)
        LIMIT 256
        "#,
    )
    .bind(network_id)
    .bind(range)
    .bind(span.min(MAX_SCAN) as i64)
    .bind(resolvers.iter().map(|r| r.to_string()).collect::<Vec<_>>())
    .fetch_all(&mut *tx)
    .await?;
    let start = if gaps.is_empty() {
        0
    } else {
        rand::thread_rng().gen_range(0..gaps.len())
    };
    for gap in gaps.iter().cycle().skip(start).take(gaps.len()) {
        if !reserved(gap.ip(), &resolvers) && claim(tx, network_id, session_id, gap.ip()).await? {
            return Ok(IpNetwork::from(gap.ip()));
        }
    }
    tracing::error!(%network_id, %range, "address range exhausted");
    Err(AppError::Unavailable(
        "this network has no free addresses; an administrator needs to enlarge it".into(),
    ))
}

async fn claim(
    tx: &mut PgConnection,
    network_id: Uuid,
    session_id: Uuid,
    address: IpAddr,
) -> AppResult<bool> {
    let claimed = sqlx::query(
        "INSERT INTO ipam_allocations (network_id, address, session_id) VALUES ($1, $2, $3) \
         ON CONFLICT DO NOTHING",
    )
    .bind(network_id)
    .bind(IpNetwork::from(address))
    .bind(session_id)
    .execute(tx)
    .await?;
    Ok(claimed.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_stay_inside_the_range() {
        let range: IpNetwork = "10.88.0.0/18".parse().unwrap();
        assert_eq!(size(&range), 16384);
        assert_eq!(nth(&range, 0).to_string(), "10.88.0.0");
        assert_eq!(nth(&range, 16383).to_string(), "10.88.63.255");
        assert!(range.contains(nth(&range, 16383)));
    }

    #[test]
    fn infrastructure_addresses_are_never_handed_out() {
        let dns = HashSet::from(["10.88.0.53".parse().unwrap()]);
        for a in ["10.88.0.0", "10.88.0.1", "10.88.3.255", "10.88.0.53"] {
            assert!(reserved(a.parse().unwrap(), &dns), "{a}");
        }
        assert!(!reserved("10.88.0.2".parse().unwrap(), &dns));
    }
}
