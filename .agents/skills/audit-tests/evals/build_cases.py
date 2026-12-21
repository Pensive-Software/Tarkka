"""Builds cases.md, what the runners read, from the base commit's tests, the patches in evals.json and the planted fixtures."""
import re, subprocess, sys, json
from pathlib import Path

EVALS = Path(__file__).resolve().parent
REPO = EVALS.parents[3]
BASE = json.loads((EVALS / "evals.json").read_text())["base"]

def show(path):
    return subprocess.run(["git", "-C", str(REPO), "show", f"{BASE}:{path}"], capture_output=True, text=True, check=True).stdout

def extract(source, name):
    """The test fn named `name` with its attributes and doc comments."""
    lines = source.split("\n")
    for i, line in enumerate(lines):
        if re.search(rf"\bfn {name}\b", line):
            start = i
            while start > 0 and re.match(r"\s*(#\[|///)", lines[start - 1]):
                start -= 1
            depth, end, seen = 0, i, False
            for j in range(i, len(lines)):
                depth += lines[j].count("{") - lines[j].count("}")
                if "{" in lines[j]:
                    seen = True
                if seen and depth == 0:
                    end = j
                    break
            block = lines[start:end + 1]
            indent = min(len(l) - len(l.lstrip()) for l in block if l.strip())
            return "\n".join(l[indent:] for l in block)
    sys.exit(f"missing {name}")

cases = json.loads((EVALS / "evals.json").read_text())["evals"]
out = [
    "# Tests to audit",
    "",
    "These are the tests a branch adds or changes. Each one names the file it lives in.",
    "",
]
for case in cases:
    src = case["source"]
    if src["from"] == "master":
        body = extract(show(src["file"]), case["test"])
    elif src["from"] == "fixture":
        body = extract((EVALS / "fixtures" / src["fixture"]).read_text(), case["test"])
    else:
        body = src["code"]
    for old, new in src.get("patch", []):
        assert old in body, (case["test"], old)
        body = body.replace(old, new)
    out += [f"## {case['id']}: `{case['test']}`", "", f"In `{src['file']}`.", "", "```rust", body, "```", ""]
(EVALS / "cases.md").write_text("\n".join(out))
print(len(cases), "cases")
