// The dashboard. Everything on screen is set as text, never as markup: names,
// device names and the assistant's replies are all somebody else's words.

import * as v from "./view.js";

const $ = (id) => document.getElementById(id);
const TOKEN = "vpn10x-token";
const VERIFIER = "vpn10x-verifier";

let me;
let overview;
let people = { items: [], total: 0 };
let offset = 0;
const selected = new Set();

function h(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, value] of Object.entries(props)) {
    if (k.startsWith("on")) node.addEventListener(k.slice(2), value);
    else if (k in node && k !== "list") node[k] = value;
    else node.setAttribute(k, value);
  }
  node.append(...children.filter((c) => c !== null && c !== undefined));
  return node;
}

const badge = ({ kind, text }) => h("span", { className: `badge ${kind}` }, text);

// Requests ---------------------------------------------------------------------

async function api(path, body) {
  const response = await fetch(`/api/v1${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: {
      authorization: `Bearer ${sessionStorage.getItem(TOKEN)}`,
      ...(body === undefined ? {} : { "content-type": "application/json" }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = response.status === 204 ? null : await response.json().catch(() => null);
  if (response.status === 401) {
    sessionStorage.removeItem(TOKEN);
    gate("Your sign-in has ended.");
  }
  if (!response.ok) throw new Error(v.problem(response.status, data));
  return data;
}

function showError(error) {
  $("error").hidden = !error;
  $("error").textContent = error ? error.message : "";
}

// Run something for a button: no double clicks, and failures are shown.
async function busy(button, work) {
  button.disabled = true;
  try {
    showError(null);
    return await work();
  } catch (e) {
    showError(e);
  } finally {
    button.disabled = false;
  }
}

// Signing in -------------------------------------------------------------------

const base64url = (bytes) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes)))
    .replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");

async function signIn() {
  const verifier = base64url(crypto.getRandomValues(new Uint8Array(32)));
  sessionStorage.setItem(VERIFIER, verifier);
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  const query = new URLSearchParams({
    redirect_uri: `${location.origin}/admin`,
    client_challenge: base64url(digest),
  });
  location.assign(`/auth/oidc/authorize?${query}`);
}

function gate(text) {
  $("app").hidden = true;
  $("gate").hidden = false;
  $("gate-text").textContent = text;
  $("sign-in").hidden = false;
}

async function finishSignIn() {
  const code = new URLSearchParams(location.search).get("code");
  if (!code) return;
  // Out of the address bar and history before anything else happens.
  history.replaceState(null, "", "/admin");
  const verifier = sessionStorage.getItem(VERIFIER);
  sessionStorage.removeItem(VERIFIER);
  if (!verifier) return;
  const response = await fetch("/auth/oidc/exchange", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ code, verifier }),
  });
  if (!response.ok) throw new Error("Signing in did not complete. Try again.");
  sessionStorage.setItem(TOKEN, (await response.json()).access_token);
}

async function start() {
  try {
    await finishSignIn();
    if (!sessionStorage.getItem(TOKEN)) return gate("Sign in to manage who can connect.");
    me = await api("/admin/me");
  } catch (e) {
    return gate(e.message);
  }
  document.title = $("product").textContent = me.product;
  $("who").textContent = me.email;
  $("chat-toggle").hidden = !me.assistant;
  $("gate").hidden = true;
  $("app").hidden = false;
  await route();
  setInterval(() => {
    if (!document.hidden && !$("app").hidden && !$("dialog").open) refresh();
  }, 15000);
}

// Sections ---------------------------------------------------------------------

const section = () =>
  ["people", "gateways", "activity"].find((s) => `#${s}` === location.hash) ?? "people";

async function route() {
  for (const s of ["people", "gateways", "activity"]) $(s).hidden = s !== section();
  for (const a of document.querySelectorAll("nav a")) {
    if (a.hash === `#${section()}`) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
  await refresh();
}

async function refresh() {
  try {
    overview = await api("/admin/overview");
    drawNotice();
    if (section() === "people") await loadPeople();
    if (section() === "gateways") drawGateways();
    if (section() === "activity") await loadActivity();
    showError(null);
  } catch (e) {
    showError(e);
  }
}

function drawNotice() {
  const notice = v.syncNotice(overview.directory);
  const node = $("sync-notice");
  node.hidden = !notice;
  if (!notice) return;
  node.className = `notice ${notice.kind}`;
  node.replaceChildren(notice.text);
  if (notice.approve) {
    node.append(" ", h("button", {
      onclick: () => ask({
        title: `Remove access from ${notice.approve} people?`,
        body: [h("p", {}, "Their accounts are switched off and any tunnels end now.")],
        ok: "Remove access", danger: true,
        run: async () => {
          await api("/admin/directory/sync", { approve_removals: notice.approve });
          await refresh();
        },
      }),
    }, "Review"));
  }
}

// People -----------------------------------------------------------------------

function drawTotals() {
  const items = [
    ["Connected now", overview.live_tunnels],
    ["People with access", overview.people],
    ["Devices", overview.devices],
    ["Refused, last 24 hours", overview.refused_today],
  ];
  if (overview.pending.length) items.push(["Waiting to join", overview.pending.length]);
  $("totals").replaceChildren(...items.map(([k, n]) =>
    h("div", {}, h("dt", {}, k), h("dd", {}, n.toLocaleString("en")))));
}

function drawGroupFilter() {
  const current = $("group").value;
  $("group").replaceChildren(
    h("option", { value: "" }, "Any group"),
    ...overview.groups.map((g) => h("option", { value: g.name }, `${g.name} (${g.members})`)),
  );
  $("group").value = current;
}

let request = 0;
async function loadPeople() {
  drawTotals();
  drawGroupFilter();
  const query = new URLSearchParams({ limit: v.PAGE, offset });
  for (const id of ["search", "group", "status"]) if ($(id).value) query.set(id, $(id).value);
  // Typing sends several; only the last one's answer counts.
  const mine = ++request;
  const result = await api(`/admin/people?${query}`);
  if (mine !== request) return;
  people = result;
  drawPeople();
}

function drawPeople() {
  $("rows").replaceChildren(...people.items.map((p) => h("tr", {},
    h("td", { className: "check" }, h("input", {
      type: "checkbox", checked: selected.has(p.email), "aria-label": `Select ${p.email}`,
      onchange: (e) => { e.target.checked ? selected.add(p.email) : selected.delete(p.email); drawBulk(); },
    })),
    h("td", {},
      h("button", { className: "link", onclick: () => openPerson(p.email) }, p.display_name || p.email),
      p.role === "admin" ? h("span", { className: "tag" }, "admin") : null,
      p.display_name && p.display_name !== p.email ? h("div", { className: "muted" }, p.email) : null),
    h("td", {}, badge(v.personStatus(p))),
    h("td", {}, p.groups.join(", ") || h("span", { className: "muted" }, "None")),
    h("td", { className: "num" }, String(p.devices)),
    h("td", {}, v.ago(p.last_connected_at)),
  )));
  $("range").textContent = v.range(offset, people.items.length, people.total);
  $("prev").disabled = offset === 0;
  $("next").disabled = offset + people.items.length >= people.total;
  drawBulk();
}

function drawBulk() {
  $("bulk").hidden = selected.size === 0;
  $("bulk-count").textContent = `${selected.size} selected`;
  $("all").checked = people.items.length > 0 && people.items.every((p) => selected.has(p.email));
}

function restart() {
  offset = 0;
  loadPeople().catch(showError);
}

const listOf = (emails) => h("ul", { className: "names" }, ...emails.map((e) => h("li", {}, e)));

function groupChoices(name) {
  return h("fieldset", {}, h("legend", {}, name),
    ...overview.groups.map((g) => h("label", { className: "choice" },
      h("input", { type: "checkbox", value: g.name }), g.name)));
}
const chosen = (fieldset) => [...fieldset.querySelectorAll("input:checked")].map((i) => i.value);

// Make a change, then say how it went for each person if any of it failed or
// needs something further.
async function change(body) {
  const outcomes = await api("/admin/changes", body);
  selected.clear();
  await refresh();
  if (outcomes.length > 1 || outcomes.some((o) => !o.ok) || body.kind === "onboard") {
    showOutcomes(outcomes);
  }
}

function outcomeList(outcomes) {
  return h("ul", { className: "outcomes" }, ...outcomes.map((o) =>
    h("li", { className: o.ok ? "" : "bad-text" }, o.subject ? h("strong", {}, o.subject) : null,
      o.subject ? `: ${o.message}` : o.message)));
}

function showOutcomes(outcomes) {
  const failed = outcomes.filter((o) => !o.ok).length;
  ask({
    title: failed ? `${failed} of ${outcomes.length} not changed` : "Done",
    body: [outcomeList(outcomes)], ok: "Close", single: true,
  });
}

function addPeople() {
  const emails = h("textarea", { rows: 5, id: "new-emails", placeholder: "sam@example.com" });
  const groups = groupChoices("Groups");
  ask({
    title: "Add people",
    body: [
      h("label", { htmlFor: "new-emails" }, "Email addresses"), emails, groups,
      h("p", { className: "muted" }, me.opsapi
        ? `Anyone not yet in the ${me.opsapi} workspace in OpsAPI gets access when they join it.`
        : "They sign in with this address through your identity provider."),
    ],
    ok: "Give access",
    run: () => change({ kind: "onboard", emails: v.parseEmails(emails.value), groups: chosen(groups) }),
  });
}

const BULK = {
  offboard: (emails) => ({
    title: "Remove access?", danger: true, ok: "Remove access",
    body: [h("p", {}, "Tunnels end now, and these people can no longer sign in:"), listOf(emails)],
    run: () => change({ kind: "offboard", emails }),
  }),
  restore: (emails) => ({
    title: "Restore access?", ok: "Restore access",
    body: [h("p", {}, "These people can sign in again:"), listOf(emails)],
    run: () => change({ kind: "restore", emails }),
  }),
  disconnect: (emails) => ({
    title: "End tunnels?", ok: "End tunnels",
    body: [h("p", {}, "These people are disconnected now. They keep their access and can reconnect:"), listOf(emails)],
    run: () => change({ kind: "disconnect", emails }),
  }),
  groups: (emails) => {
    const add = groupChoices("Add to");
    const remove = groupChoices("Remove from");
    return {
      title: "Change groups", ok: "Change groups",
      body: [listOf(emails), add, remove],
      run: () => change({ kind: "change_groups", emails, add: chosen(add), remove: chosen(remove) }),
    };
  },
};

async function openPerson(email) {
  let p;
  try {
    p = await api(`/admin/people/${encodeURIComponent(email)}`);
  } catch (e) {
    return showError(e);
  }
  const act = (kind, label, props = {}) =>
    h("button", { ...props, onclick: () => { $("dialog").close(); ask(BULK[kind]([p.email])); } }, label);
  const deviceButton = (d) => {
    const kind = d.revoked ? "restore_device" : "revoke_device";
    return h("button", {
      onclick: () => {
        $("dialog").close();
        ask({
          title: d.revoked ? `Let “${d.name}” connect again?` : `Revoke “${d.name}”?`,
          body: [h("p", {}, d.revoked
            ? "Only do this if you know the device is in the right hands."
            : "Its tunnels end now and it cannot connect again until you restore it.")],
          ok: d.revoked ? "Restore device" : "Revoke device", danger: !d.revoked,
          run: () => change({ kind, device_id: d.id }),
        });
      },
    }, d.revoked ? "Restore" : "Revoke");
  };
  ask({
    title: p.display_name || p.email, ok: "Close", single: true, wide: true,
    body: [
      h("p", {}, p.email, h("br"), badge(v.personStatus(p))),
      h("p", {}, "Groups: ", p.groups.join(", ") || "none", h("br"),
        "Can reach: ", p.networks.join(", ") || "nothing"),
      h("div", { className: "bar" },
        act("groups", "Change groups"),
        p.live_tunnels ? act("disconnect", "End tunnels") : null,
        p.active ? act("offboard", "Remove access", { className: "danger" }) : act("restore", "Restore access")),
      h("h3", {}, "Devices"),
      p.device_list.length
        ? h("ul", { className: "lines" }, ...p.device_list.map((d) => h("li", {},
          h("span", {}, `${d.name} (${d.platform})${d.revoked ? ", revoked" : ""}`), deviceButton(d))))
        : h("p", { className: "muted" }, "None registered"),
      p.tunnels.length ? h("h3", {}, "Live tunnels") : null,
      p.tunnels.length ? h("ul", { className: "lines" }, ...p.tunnels.map((t) => h("li", {},
        h("span", {}, `${t.network} via ${t.gateway}, ${t.address}`),
        h("span", { className: "muted" }, `since ${v.ago(t.started_at)}`)))) : null,
      h("h3", {}, "Recent"),
      p.recent.length ? null : h("p", { className: "muted" }, "Nothing yet"),
      h("ul", { className: "lines" }, ...p.recent.map((e) => {
        const view = v.eventView(e);
        return h("li", {}, h("span", {}, [view.what, view.about !== p.email && view.about, view.detail]
          .filter(Boolean).join(", ")), h("span", { className: "muted" }, v.ago(e.at)));
      })),
    ],
  });
}

// Gateways ---------------------------------------------------------------------

function drawGateways() {
  $("gateway-rows").replaceChildren(...overview.gateways.map((g) => h("tr", {},
    h("td", {}, g.name, h("div", { className: "muted" }, g.endpoint)),
    h("td", {}, badge(v.gatewayStatus(g)), h("div", { className: "muted" }, `Seen ${v.ago(g.last_heartbeat_at)}`)),
    h("td", {}, g.network ?? "None"),
    h("td", {}, meter(g.live_tunnels, g.capacity)),
    h("td", {}, g.address_pool ?? h("span", { className: "muted" }, "Any")),
    h("td", {},
      h("button", {
        title: g.draining ? "Send new connections here again" : "Send no new connections here; existing ones stay",
        onclick: (e) => busy(e.target, async () => {
          await api(`/admin/gateways/${g.id}`, { draining: !g.draining });
          await refresh();
        }),
      }, g.draining ? "Resume" : "Drain"), " ",
      h("button", { onclick: () => editGateway(g) }, "Edit")),
  )));
  if (!overview.gateways.length) {
    $("gateway-rows").replaceChildren(h("tr", {}, h("td", { colSpan: 6, className: "muted" },
      "No gateway has registered yet, so nobody can connect.")));
  }
  $("network-rows").replaceChildren(...overview.networks.map((n) => {
    const total = v.usable(n.cidr);
    return h("tr", {}, h("td", {}, n.name), h("td", {}, n.cidr),
      h("td", {}, total === null ? String(n.addresses_used) : meter(n.addresses_used, total)));
  }));
}

function meter(n, of) {
  const bar = h("meter", { min: 0, max: of, high: of * 0.9, low: 0, value: n });
  return h("span", { className: "metered" }, `${n.toLocaleString("en")} of ${of.toLocaleString("en")}`, bar);
}

function editGateway(g) {
  const capacity = h("input", { type: "number", min: 1, id: "capacity", value: g.capacity });
  const pool = h("input", { id: "pool", value: g.address_pool ?? "", placeholder: "Any address in the network" });
  ask({
    title: `Edit ${g.name}`, ok: "Save",
    body: [
      h("label", { htmlFor: "capacity" }, "Most tunnels at once"), capacity,
      h("label", { htmlFor: "pool" }, "Address range (CIDR)"), pool,
      h("p", { className: "muted" }, "With several gateways on one network, give each its own range, so your "
        + "routers know which gateway to send replies to."),
    ],
    run: async () => {
      await api(`/admin/gateways/${g.id}`, { capacity: Number(capacity.value), address_pool: pool.value });
      await refresh();
    },
  });
}

// Activity ---------------------------------------------------------------------

async function loadActivity() {
  const events = await api(`/admin/events?limit=200&${$("event-filter").value}`);
  $("event-rows").replaceChildren(...events.map((e) => {
    const view = v.eventView(e);
    return h("tr", {},
      h("td", { title: e.at }, v.ago(e.at)),
      h("td", { className: e.decision === "deny" ? "bad-text" : "" }, view.what),
      h("td", {}, view.by), h("td", {}, view.about), h("td", {}, view.detail));
  }));
}

// Dialog -----------------------------------------------------------------------

let onOk = null;
function ask({ title, body, ok, run, danger, single, wide }) {
  $("dialog-title").textContent = title;
  $("dialog-body").replaceChildren(...body.filter(Boolean));
  $("dialog-error").hidden = true;
  $("dialog-ok").textContent = ok;
  $("dialog-ok").className = danger ? "danger" : single ? "" : "primary";
  $("dialog-cancel").hidden = Boolean(single);
  $("dialog").classList.toggle("wide", Boolean(wide));
  onOk = run;
  if ($("dialog").open) $("dialog").close();
  $("dialog").showModal();
}

$("dialog-ok").addEventListener("click", async () => {
  const run = onOk;
  if (!run) return $("dialog").close();
  $("dialog-ok").disabled = true;
  try {
    // `run` may open the next dialog; only close this one if it did not.
    await run();
    if (onOk === run) $("dialog").close();
  } catch (e) {
    $("dialog-error").hidden = false;
    $("dialog-error").textContent = e.message;
  } finally {
    $("dialog-ok").disabled = false;
  }
});
$("dialog-cancel").addEventListener("click", () => $("dialog").close());

// Assistant --------------------------------------------------------------------

let conversation = null;

function toggleChat(open) {
  $("chat").hidden = !open;
  $("chat-toggle").setAttribute("aria-expanded", String(open));
  if (open) $("chat-input").focus();
}

function log(node) {
  $("chat-log").append(node);
  node.scrollIntoView({ block: "end" });
  return node;
}

const bubble = (who, text) => log(h("p", { className: `bubble ${who}` }, text));

function proposalCard(p) {
  const card = h("div", { className: "proposal" }, h("p", {}, h("strong", {}, p.summary)));
  const names = v.proposalPeople(p.change);
  if (names.length > 1) card.append(listOf(names));
  const settle = (...nodes) => { buttons.remove(); card.append(...nodes); };
  const decide = (what) => async (e) => {
    for (const b of buttons.children) b.disabled = true;
    try {
      const done = await api(`/assistant/actions/${p.id}/${what}`, {});
      if (what === "reject") return settle(h("p", { className: "muted" }, "Rejected"));
      settle(outcomeList(done.result));
      refresh();
    } catch (error) {
      settle(h("p", { className: "bad-text" }, error.message));
    }
  };
  const danger = ["offboard", "revoke_device"].includes(p.change.kind);
  const buttons = h("div", { className: "bar" },
    h("button", { className: danger ? "danger" : "primary", onclick: decide("confirm") }, "Confirm"),
    h("button", { onclick: decide("reject") }, "Reject"));
  card.append(buttons);
  return card;
}

async function sendMessage(event) {
  event.preventDefault();
  const input = $("chat-input");
  const message = input.value.trim();
  const button = $("chat-form").querySelector("button");
  if (!message || button.disabled) return;
  button.disabled = true;
  bubble("me", message);
  input.value = "";
  const waiting = bubble("them waiting", "Working…");
  try {
    const reply = await api("/assistant/messages", { conversation_id: conversation, message });
    conversation = reply.conversation_id;
    waiting.remove();
    if (reply.text) bubble("them", reply.text);
    for (const p of reply.proposals) log(proposalCard(p));
  } catch (e) {
    waiting.remove();
    bubble("them bad-text", e.message);
    input.value = message;
  } finally {
    button.disabled = false;
    input.focus();
  }
}

// Wiring -----------------------------------------------------------------------

$("sign-in").addEventListener("click", signIn);
$("sign-out").addEventListener("click", async () => {
  await api("/sign-out", {}).catch(() => {});
  sessionStorage.clear();
  location.replace("/admin");
});
window.addEventListener("hashchange", route);
$("filters").addEventListener("submit", (e) => e.preventDefault());
let typing;
$("search").addEventListener("input", () => { clearTimeout(typing); typing = setTimeout(restart, 250); });
$("group").addEventListener("change", restart);
$("status").addEventListener("change", restart);
$("event-filter").addEventListener("change", () => loadActivity().catch(showError));
$("add").addEventListener("click", addPeople);
$("prev").addEventListener("click", () => { offset = Math.max(0, offset - v.PAGE); loadPeople().catch(showError); });
$("next").addEventListener("click", () => { offset += v.PAGE; loadPeople().catch(showError); });
$("all").addEventListener("change", (e) => {
  for (const p of people.items) e.target.checked ? selected.add(p.email) : selected.delete(p.email);
  drawPeople();
});
for (const b of document.querySelectorAll("[data-bulk]")) {
  b.addEventListener("click", () => ask(BULK[b.dataset.bulk]([...selected].sort())));
}
$("chat-toggle").addEventListener("click", () => toggleChat($("chat").hidden));
$("chat-close").addEventListener("click", () => toggleChat(false));
$("chat-new").addEventListener("click", () => { conversation = null; $("chat-log").replaceChildren(); $("chat-input").focus(); });
$("chat-form").addEventListener("submit", sendMessage);
$("chat-input").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) sendMessage(e);
});

start();
