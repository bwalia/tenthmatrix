// What the dashboard says, separate from how it is drawn. No DOM in here, so
// `node --test` can check it.

export const PAGE = 50;

export function personStatus(p) {
  if (!p.active) {
    const by = p.disabled_by === "directory" ? "left the workspace" : "by an administrator";
    return { kind: "off", text: `Access removed ${by}` };
  }
  if (p.live_tunnels > 0) return { kind: "ok", text: "Connected" };
  return { kind: "idle", text: "Not connected" };
}

export function gatewayStatus(g) {
  if (!g.online) return { kind: "bad", text: g.last_heartbeat_at ? "Not responding" : "Never seen" };
  if (g.draining) return { kind: "warn", text: "Draining" };
  if (!g.up_to_date) return { kind: "warn", text: "Applying changes" };
  if (g.live_tunnels >= g.capacity) return { kind: "warn", text: "Full" };
  return { kind: "ok", text: "Online" };
}

// What, if anything, an administrator should know about directory sync.
export function syncNotice(d, now = Date.now()) {
  if (!d) return null;
  if (d.held_removals) {
    return {
      kind: "warn",
      approve: d.held_removals,
      text: `${d.held_removals} people are no longer in the OpsAPI workspace. That is more than is `
        + "removed automatically, so they still have access until you approve it.",
    };
  }
  if (d.status === "failed") {
    const last = d.last_success_at ? `last succeeded ${ago(d.last_success_at, now)}` : "never succeeded";
    return { kind: "bad", text: `OpsAPI sync is failing (${last}): ${d.message}` };
  }
  return null;
}

export function ago(iso, now = Date.now()) {
  if (!iso) return "never";
  const s = Math.max(0, Math.round((now - Date.parse(iso)) / 1000));
  if (s < 60) return "just now";
  for (const [unit, size, top] of [["minute", 60, 60], ["hour", 3600, 24], ["day", 86400, Infinity]]) {
    const n = Math.floor(s / size);
    if (n < top) return `${n} ${unit}${n === 1 ? "" : "s"} ago`;
  }
}

// Addresses pasted from anywhere: lines, commas, or `Name <address>`.
export function parseEmails(text) {
  const found = text.toLowerCase().split(/[\s,;<>"]+/).filter((w) => w.includes("@"));
  return [...new Set(found)];
}

export function range(offset, shown, total) {
  return total === 0 ? "Nobody matches" : `${offset + 1}–${offset + shown} of ${total.toLocaleString("en")}`;
}

// Addresses an IPv4 range can hand out: .0, .1 and .255 of every /24 are not.
export function usable(cidr) {
  const bits = Number(cidr.split("/")[1]);
  if (cidr.includes(":") || Number.isNaN(bits)) return null;
  return bits <= 24 ? 253 * 2 ** (24 - bits) : Math.max(0, 2 ** (32 - bits) - 3);
}

const ACTIONS = {
  "session.create": (e) => (e.decision === "deny" ? "Connection refused" : "Connected"),
  "session.revoke": () => "Tunnels ended",
  "user.disable": () => "Access removed",
  "user.enable": () => "Access restored",
  "access.granted": () => "Access granted",
  "access.pending": () => "Access promised",
  "access.pending_cancelled": () => "Promised access cancelled",
  "access.groups_changed": () => "Groups changed",
  "device.revoke": () => "Device revoked",
  "device.restore": () => "Device restored",
  "directory.sync": () => "Workspace synced",
  "directory.removals_approved": () => "Removals approved",
  "gateway.update": () => "Gateway changed",
  "user.sign_in": () => "Signed in",
  "control.bootstrap": () => "Control plane started",
  "assistant.message": () => "Asked the assistant",
};

export function eventView(e) {
  const d = e.details ?? {};
  const detail = [];
  if (d.reason) detail.push(d.reason);
  if (d.groups) detail.push(d.groups.join(", "));
  if (d.added?.length) detail.push(`added to ${[].concat(d.added).join(", ")}`);
  if (d.removed?.length) detail.push(`removed from ${d.removed.join(", ")}`);
  if (d.sessions_ended) detail.push(`${d.sessions_ended} tunnel${d.sessions_ended === 1 ? "" : "s"} ended`);
  if (d.gateway) detail.push(`via ${d.gateway}`);
  if (d.via === "assistant") detail.push("through the assistant");
  return {
    what: ACTIONS[e.action]?.(e) ?? e.action,
    by: e.actor ?? "system",
    // A conversation's id means nothing to a reader.
    about: e.action === "assistant.message" ? "" : e.resource ?? "",
    detail: detail.join("; "),
  };
}

export function proposalPeople(change) {
  return change.emails ?? [];
}

export function problem(status, body) {
  if (status === 403) return "This page is for administrators. Your account is not one.";
  if (status === 429) return "Too many requests. Wait a moment and try again.";
  if (body?.message) return body.message[0].toUpperCase() + body.message.slice(1);
  return `The server answered ${status}.`;
}
