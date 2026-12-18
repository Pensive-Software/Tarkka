"""Scores the runs in runs/ against the labels in evals.json. Run with python3 from anywhere."""
import json
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).parent
cases = {case["id"]: case for case in json.loads((HERE / "evals.json").read_text())["evals"]}
settled = [id for id, case in cases.items() if not case["arguable"]]
lives = lambda verdict: verdict != "drop"

runs = defaultdict(list)
for path in sorted((HERE / "runs").glob("*.json")):
    run = json.loads(path.read_text())
    runs[(run["model"], run["variant"])].append(run)

print("| Model | Variant | Runs | Exact | Keep or drop | Keeps kept | Drops dropped | Renames | All runs agree | Tokens per run | Per test | Tool calls |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|")
for (model, variant), group in sorted(runs.items(), key=lambda it: (it[0][0], ["skill", "trimmed", "none"].index(it[0][1]))):
    def mean(score):
        return sum(score(run) for run in group) / len(group)
    def share(ids, hit):
        return lambda run: sum(hit(run["verdicts"][id], cases[id]["expected_output"]) for id in ids) / len(ids)
    by = lambda label: [id for id in settled if cases[id]["expected_output"] == label]
    exact = mean(share(settled, lambda got, want: got == want))
    side = mean(share(settled, lambda got, want: lives(got) == lives(want)))
    kept = mean(share(by("keep"), lambda got, _: lives(got)))
    dropped = mean(share(by("drop"), lambda got, _: got == "drop"))
    renamed = mean(share(by("rename"), lambda got, _: got == "rename"))
    agree = sum(len({run["verdicts"][id] for run in group}) == 1 for id in cases) / len(cases)
    tokens = mean(lambda run: run["usage"]["total_tokens"])
    tools = mean(lambda run: run["usage"]["tool_uses"])
    pct = lambda x: f"{x:.0%}"
    print(f"| {model} | {variant} | {len(group)} | {pct(exact)} | {pct(side)} | {pct(kept)} | {pct(dropped)} | {pct(renamed)} | {pct(agree)} | {tokens/1000:.0f}k | {tokens/len(cases)/1000:.1f}k | {tools:.0f} |")

print("\n| Model | Variant | Prompt before any reading | Context at the end | Input summed over calls | Output | API calls |")
print("|---|---|---|---|---|---|---|")
for (model, variant), group in sorted(runs.items(), key=lambda it: (it[0][0], ["skill", "trimmed", "none"].index(it[0][1]))):
    usage = [run["usage"] for run in group if "api_calls" in run["usage"]]
    if not usage:
        continue
    mean = lambda key: sum(u[key] for u in usage) / len(usage)
    print(f"| {model} | {variant} | {mean('first_call_input')/1000:.1f}k | {mean('last_call_input')/1000:.0f}k | {mean('input_tokens')/1e6:.2f}M | {mean('output_tokens')/1000:.1f}k | {mean('api_calls'):.0f} |")

print("\nMisses on settled cases, as how many of each group's runs missed:")
for id in settled:
    misses = {f"{m}-{v}": sum(run["verdicts"][id] != cases[id]["expected_output"] for run in g) for (m, v), g in runs.items()}
    misses = {k: n for k, n in misses.items() if n}
    if misses:
        print(f"- {id} {cases[id]['test']} (want {cases[id]['expected_output']}): {misses}")

print("\nArguable cases, verdict counts across all runs of each variant:")
for id, case in cases.items():
    if case["arguable"]:
        counts = defaultdict(lambda: defaultdict(int))
        for (m, v), g in runs.items():
            for run in g:
                counts[v][run["verdicts"][id]] += 1
        print(f"- {id} {case['test']}: " + "; ".join(f"{v} {dict(c)}" for v, c in sorted(counts.items())))
