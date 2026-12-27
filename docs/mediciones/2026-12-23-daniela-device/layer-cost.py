"""Compare each run of a model with the time that its device needed."""

import json
from pathlib import Path
import sys


# Print the time of the whole run, of its nodes and of the layer between them.
def report(path):
    events = json.loads(Path(path).read_text())
    runs = [event for event in events if event["name"] == "model_run"]
    nodes = [event for event in events if event["name"].endswith("_kernel_time")]
    costs = []
    for run in runs:
        end = run["ts"] + run["dur"]
        inside = sum(node["dur"] for node in nodes if run["ts"] <= node["ts"] < end)
        costs.append((run["dur"] - inside, run["dur"]))
    costs.sort()
    rank = lambda share: costs[max(0, -(-len(costs) * share // 100) - 1)]
    durations = sorted(run for _, run in costs)
    print(f"{Path(path).name}: {len(runs)} runs, {len(nodes) // max(1, len(runs))} nodes each, "
          f"run p50 {durations[len(durations) // 2]} us, "
          f"layer p50 {rank(50)[0]} us, p95 {rank(95)[0]} us, max {costs[-1][0]} us")


for name in sys.argv[1:]:
    report(name)
