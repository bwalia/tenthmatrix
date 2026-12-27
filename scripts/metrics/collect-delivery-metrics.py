#!/usr/bin/env python3
"""Measure TenthMatrix delivery metrics from GitHub and write aggregates only.

Reads every bwalia repository pushed to in the window (commits, merged pull
requests, GitHub Actions runs) through the `gh` CLI and writes
src/lib/delivery-metrics.json for the /ai-software-development page.
No repository names, messages or code leave this script: only counts.

  python3 scripts/metrics/collect-delivery-metrics.py [--days 90] [--end 2026-12-25]

API page caps (1,000 commits / 1,000 runs / 500 closed PRs per repository)
make the busiest repositories' counts lower bounds; `capped_repositories`
records how many hit a cap. A commit counts as AI co-authored when its message
carries a Claude Co-Authored-By trailer.
"""
import argparse, collections as co, concurrent.futures as cf, json, statistics as st, subprocess
from datetime import datetime, timedelta, timezone
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("--days", type=int, default=90)
ap.add_argument("--end", default=datetime.now(timezone.utc).strftime("%Y-%m-%d"))
ap.add_argument("--owner", default="bwalia")
args = ap.parse_args()
END = datetime.fromisoformat(args.end).replace(tzinfo=timezone.utc) + timedelta(days=1)
START = END - timedelta(days=args.days)
SINCE = START.strftime("%Y-%m-%dT%H:%M:%SZ")
P = lambda s: datetime.fromisoformat(s.replace("Z", "+00:00"))


def gh(path, pages):
    out = []
    for p in range(1, pages + 1):
        sep = "&" if "?" in path else "?"
        r = subprocess.run(["gh", "api", f"{path}{sep}per_page=100&page={p}"], capture_output=True, text=True, timeout=90)
        if r.returncode:
            break
        d = json.loads(r.stdout)
        d = d.get("workflow_runs", []) if isinstance(d, dict) else d
        out += d
        if len(d) < 100:
            break
    return out


def one(name):
    base = f"repos/{args.owner}/{name}"
    commits = [
        (c["commit"]["author"]["date"], "co-authored-by: claude" in c["commit"]["message"].lower())
        for c in gh(f"{base}/commits?since={SINCE}", 10)
    ]
    prs = [
        (p["created_at"], p["merged_at"])
        for p in gh(f"{base}/pulls?state=closed&sort=updated&direction=desc", 5)
        if p.get("merged_at") and SINCE <= p["merged_at"]
    ]
    runs = [
        (w["conclusion"], w.get("run_started_at"), w.get("updated_at"))
        for w in gh(f"{base}/actions/runs?created=>={SINCE[:10]}", 10)
    ]
    capped = len(commits) >= 1000 or len(runs) >= 1000 or len(prs) >= 500
    return commits, prs, runs, capped


listing = json.loads(
    subprocess.run(["gh", "repo", "list", args.owner, "--limit", "300", "--json", "name,pushedAt"], capture_output=True, text=True, check=True).stdout
)
repos = [r["name"] for r in listing if r["pushedAt"] >= SINCE]
with cf.ThreadPoolExecutor(8) as ex:
    results = list(ex.map(one, repos))

C = [c for r in results for c in r[0] if START <= P(c[0]) < END]
PR = [p for r in results for p in r[1] if P(p[1]) < END]
R = [x for r in results for x in r[2] if x[1] and START <= P(x[1]) < END]

hours = [[0, 0] for _ in range(24)]  # [ai, people]
for t, ai in C:
    hours[P(t).hour][0 if ai else 1] += 1

weeks = co.OrderedDict()
d0 = START - timedelta(days=START.weekday())
while d0 < END:
    weeks[d0.strftime("%Y-%m-%d")] = [0, 0]
    d0 += timedelta(days=7)
for t, ai in C:
    dt = P(t)
    wk = (dt - timedelta(days=dt.weekday())).strftime("%Y-%m-%d")
    weeks[wk][0 if ai else 1] += 1
first_full = (START + timedelta(days=(7 - START.weekday()) % 7)).strftime("%Y-%m-%d")
last_start = (END - timedelta(days=7)).strftime("%Y-%m-%d")
weekly = [{"week": k, "ai": v[0], "people": v[1]} for k, v in weeks.items() if first_full <= k <= last_start]

lt = sorted((P(m) - P(c)).total_seconds() / 60 for c, m in PR)
buckets = [("Under 10 min", 0, 10), ("10–60 min", 10, 60), ("1–8 hours", 60, 480), ("8–24 hours", 480, 1440), ("Over a day", 1440, 1e12)]
lead = [{"bucket": b, "prs": sum(lo <= x < hi for x in lt)} for b, lo, hi in buckets]
pct = lambda q: round(lt[min(len(lt) - 1, int(q * len(lt)))], 1)

concl = co.Counter(x[0] for x in R)
ok, bad = concl["success"], concl["failure"]
dur = sorted((P(x[2]) - P(x[1])).total_seconds() / 60 for x in R if x[0] == "success" and x[1] and x[2])
ai_n = sum(1 for _, a in C if a)
off = sum(sum(hours[h]) for h in list(range(0, 7)) + list(range(20, 24)))
weekend = sum(1 for t, _ in C if P(t).weekday() >= 5)
days = (END - START).days

out = {
    "window": {"start": START.strftime("%Y-%m-%d"), "end": (END - timedelta(days=1)).strftime("%Y-%m-%d"), "days": days},
    "source": "GitHub API: commits, merged pull requests and GitHub Actions runs",
    "repositories": len(repos),
    "capped_repositories": sum(1 for r in results if r[3]),
    "commits": {
        "total": len(C),
        "ai_coauthored": ai_n,
        "ai_share_pct": round(100 * ai_n / len(C), 1),
        "outside_office_hours_pct": round(100 * off / len(C), 1),
        "weekend_pct": round(100 * weekend / len(C), 1),
        "by_hour_utc": [{"hour": h, "ai": a, "people": p} for h, (a, p) in enumerate(hours)],
        "weekly": weekly,
    },
    "pull_requests": {
        "merged": len(PR),
        "merged_per_week": round(len(PR) / (days / 7)),
        "lead_time_minutes": {"median": round(st.median(lt), 1), "p75": pct(0.75), "p90": pct(0.9)},
        "merged_within_1h_pct": round(100 * sum(x < 60 for x in lt) / len(lt), 1),
        "merged_within_24h_pct": round(100 * sum(x < 1440 for x in lt) / len(lt), 1),
        "lead_time_buckets": lead,
    },
    "ci": {
        "runs": len(R),
        "passed": ok,
        "failed_and_stopped": bad,
        "cancelled": concl["cancelled"],
        "pass_rate_pct": round(100 * ok / (ok + bad), 1),
        "median_minutes": round(st.median(dur), 1),
        "p90_minutes": round(dur[int(0.9 * len(dur))], 1),
    },
}
dest = Path(__file__).resolve().parents[2] / "src/lib/delivery-metrics.json"
dest.write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
print(f"Wrote {dest.name}: {len(repos)} repos, {len(C)} commits, {len(PR)} PRs, {len(R)} runs")
