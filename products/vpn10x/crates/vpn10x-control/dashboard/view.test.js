// Run with `node --test crates/vpn10x-control/dashboard`.
import { test } from "node:test";
import assert from "node:assert/strict";
import * as v from "./view.js";

const now = Date.parse("2026-01-02T12:00:00Z");

test("people read as what they can do right now", () => {
  assert.equal(v.personStatus({ active: true, live_tunnels: 1 }).kind, "ok");
  assert.equal(v.personStatus({ active: true, live_tunnels: 0 }).text, "Not connected");
  // Removed wins over anything else that might still be true.
  assert.equal(v.personStatus({ active: false, live_tunnels: 1 }).kind, "off");
  assert.match(v.personStatus({ active: false, disabled_by: "directory" }).text, /left/);
});

test("a gateway that has gone quiet is never shown as fine", () => {
  const g = { online: true, draining: false, up_to_date: true, live_tunnels: 1, capacity: 2, last_heartbeat_at: "x" };
  assert.equal(v.gatewayStatus(g).kind, "ok");
  assert.equal(v.gatewayStatus({ ...g, online: false, draining: true }).kind, "bad");
  assert.equal(v.gatewayStatus({ ...g, up_to_date: false }).kind, "warn");
  assert.equal(v.gatewayStatus({ ...g, live_tunnels: 2 }).text, "Full");
});

test("sync speaks up only when someone should act", () => {
  assert.equal(v.syncNotice(null), null);
  assert.equal(v.syncNotice({ status: "ok" }), null);
  assert.equal(v.syncNotice({ status: "held", held_removals: 40 }).approve, 40);
  const failed = v.syncNotice({ status: "failed", message: "m", last_success_at: "2026-01-02T10:00:00Z" }, now);
  assert.match(failed.text, /2 hours ago\): m/);
});

test("addresses survive being pasted from anywhere", () => {
  assert.deepEqual(
    v.parseEmails('"Al B" <Al@Example.com>, bo@example.com;\n al@example.com cy'),
    ["al@example.com", "bo@example.com"],
  );
});

test("ages, ranges and address counts", () => {
  assert.equal(v.ago("2026-01-02T11:59:30Z", now), "just now");
  assert.equal(v.ago("2026-01-02T11:59:00Z", now), "1 minute ago");
  assert.equal(v.ago("2025-12-01T12:00:00Z", now), "32 days ago");
  assert.equal(v.ago(null), "never");
  assert.equal(v.range(50, 11, 10000), "51–61 of 10,000");
  assert.equal(v.range(0, 0, 0), "Nobody matches");
  assert.equal(v.usable("10.0.0.0/18"), 64 * 253);
  assert.equal(v.usable("fd00::/64"), null);
});

test("events say what happened, and unknown ones say their name", () => {
  const e = v.eventView({ action: "session.create", decision: "deny", resource: "dev", details: { reason: "no" } });
  assert.deepEqual(e, { what: "Connection refused", by: "system", about: "dev", detail: "no" });
  assert.equal(v.eventView({ action: "new.thing", details: null }).what, "new.thing");
  // `added` is a count on some events and a list on others.
  assert.equal(v.eventView({ action: "directory.sync", details: { added: 3 } }).detail, "");
});
