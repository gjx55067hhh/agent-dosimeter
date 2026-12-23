#!/usr/bin/env python3
"""Benchmark the injection guard: Python source vs Rust CLI, same fixtures.
Usage: python3 bench/bench.py /path/to/source/inject_guard.py
Writes evidence/benchmark.json. The Python source is not vendored."""
import json, os, shutil, statistics, subprocess, sys, tempfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target" / "release" / "agent-dosimeter"
RUNS = 9

def build(root: Path, n_lines: int, reps: int):
    (root / "dreams/alignment/derived").mkdir(parents=True, exist_ok=True)
    lines = ["# MEMORY.md"]
    for i in range(n_lines):
        lines.append(f"- **条目{i}**：当前状态句。" + "细节填充，" * reps + "尾。")
    (root / "MEMORY.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (root / "dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md").write_text("# A\nsmall\n", encoding="utf-8")

def timeit(cmd, cwd):
    ts = []
    for _ in range(RUNS):
        t = time.perf_counter()
        subprocess.run(cmd, cwd=cwd, capture_output=True)
        ts.append((time.perf_counter() - t) * 1000)
    return statistics.median(ts)

def main():
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else None
    if not src or not src.is_file():
        print("python source inject_guard.py not given; skipping")
        return 1
    rows = []
    for label, n, reps, mode in [
        ("check, ~45 KB memory", 2, 1500, "check"),
        ("fix, ~45 KB memory", 2, 1500, "fix"),
        ("fix, ~3.4 MB memory", 150, 1500, "fix"),
    ]:
        base = Path(tempfile.mkdtemp())
        template = base / "tpl"
        build(template, n, reps)
        size = (template / "MEMORY.md").stat().st_size
        def fresh():
            d = Path(tempfile.mkdtemp(dir=base))
            shutil.copytree(template, d, dirs_exist_ok=True)
            return d
        # fix mutates, so each run needs a fresh copy; measure individually
        def measure(make_cmd):
            ts = []
            for _ in range(RUNS):
                d = fresh()
                cmd = make_cmd(d)
                t = time.perf_counter()
                subprocess.run(cmd, capture_output=True)
                ts.append((time.perf_counter() - t) * 1000)
            return statistics.median(ts)
        py = measure(lambda d: ["python3", str(src), "--home", str(d), "--today", "2026-12-22", f"--{mode}"])
        rs = measure(lambda d: [str(BIN), "--root", str(d), "inject", f"--{mode}", "--today", "2026-12-22"])
        rows.append({"label": label, "bytes": size, "python_ms": round(py, 2), "rust_ms": round(rs, 2), "speedup": round(py / rs, 2)})
        shutil.rmtree(base)
    out = {"runs": RUNS, "note": "Synthetic fixtures; median wall-clock per invocation including process start-up.", "rows": rows,
           "python": subprocess.run(["python3", "--version"], capture_output=True, text=True).stdout.strip()}
    (ROOT / "evidence").mkdir(exist_ok=True)
    (ROOT / "evidence" / "benchmark.json").write_text(json.dumps(out, indent=1))
    print(json.dumps(out, indent=1))
    return 0

if __name__ == "__main__":
    sys.exit(main())
