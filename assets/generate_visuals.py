#!/usr/bin/env python3
"""Generate Agent Dosimeter visuals from measured outputs.

Inputs: evidence/experiment-analysis.json, a demo workspace built by
the agent-dosimeter demo command, and evidence/benchmark.json from bench.py.
Run from the repository root: python3 assets/generate_visuals.py
"""
import json, math, shutil, subprocess, tempfile
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets"
BIN = ROOT / "target" / "release" / "agent-dosimeter"
if not BIN.exists():
    BIN = ROOT / "target" / "debug" / "agent-dosimeter"

BG = (11, 11, 16)
PANEL = (20, 19, 26)
LINE = (44, 40, 32)
GOLD = (216, 180, 106)
GOLD_HI = (243, 213, 138)
IVORY = (232, 227, 213)
MUTED = (141, 135, 122)
GREEN = (127, 209, 166)
RED = (239, 123, 109)
AMBER = (230, 193, 106)
BLUE = (120, 160, 220)

CJK = "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
CJKB = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"

def font(size, bold=False):
    return ImageFont.truetype(CJKB if bold else CJK, size, index=2)

def background(w, h):
    img = Image.new("RGB", (w, h), BG)
    glow = Image.new("RGB", (w, h), BG)
    d = ImageDraw.Draw(glow)
    d.ellipse([w * 0.55, -h * 0.6, w * 1.25, h * 0.9], fill=(48, 36, 16))
    d.ellipse([-w * 0.3, h * 0.5, w * 0.35, h * 1.5], fill=(22, 20, 40))
    glow = glow.filter(ImageFilter.GaussianBlur(160))
    img = Image.blend(img, glow, 0.85)
    d = ImageDraw.Draw(img)
    for x in range(0, w, 48):
        d.line([(x, 0), (x, h)], fill=(16, 16, 22))
    for y in range(0, h, 48):
        d.line([(0, y), (w, y)], fill=(16, 16, 22))
    return img

def gauge(d, cx, cy, r, value, width=18, label=None, sub=None):
    box = [cx - r, cy - r, cx + r, cy + r]
    d.arc(box, 135, 405, fill=(38, 35, 30), width=width)
    end = 135 + 270 * max(0.0, min(value, 100.0)) / 100.0
    steps = 60
    for i in range(steps):
        a0 = 135 + (end - 135) * i / steps
        a1 = 135 + (end - 135) * (i + 1) / steps + 0.6
        t = i / steps
        col = tuple(int(GOLD[k] * (1 - t) + GOLD_HI[k] * t) for k in range(3))
        d.arc(box, a0, a1, fill=col, width=width)
    for k in range(11):
        a = math.radians(135 + 27 * k)
        x0 = cx + (r - width - 6) * math.cos(a); y0 = cy + (r - width - 6) * math.sin(a)
        x1 = cx + (r - width - 16) * math.cos(a); y1 = cy + (r - width - 16) * math.sin(a)
        d.line([(x0, y0), (x1, y1)], fill=MUTED, width=2)
    if label:
        f = font(int(r * 0.62), True)
        tw = d.textlength(label, font=f)
        d.text((cx - tw / 2, cy - r * 0.42), label, font=f, fill=IVORY)
    if sub:
        f = font(int(r * 0.17))
        tw = d.textlength(sub, font=f)
        d.text((cx - tw / 2, cy + r * 0.3), sub, font=f, fill=GOLD)

def banner(clean_score, noisy_score):
    w, h = 1600, 500
    img = background(w, h)
    d = ImageDraw.Draw(img)
    d.rectangle([0, h - 6, w, h], fill=GOLD)
    d.text((90, 120), "Agent Dosimeter", font=font(96, True), fill=GOLD_HI)
    d.text((94, 245), "Measure · diagnose · tune · renew", font=font(34), fill=IVORY)
    d.text((94, 295), "the context of long-running agents", font=font(34), fill=IVORY)
    d.text((94, 350), "Injection budgets · session dose · composition score", font=font(22), fill=MUTED)
    d.text((94, 380), "defensive health · four gates · RSI", font=font(22), fill=MUTED)
    d.text((94, 425), "Rust core + CLI  ·  zero network  ·  deterministic exit codes", font=font(22), fill=GOLD)
    gauge(d, 1290, 255, 150, noisy_score, label=f"{noisy_score:.0f}", sub="noisy session")
    gauge(d, 1060, 330, 80, clean_score, width=12, label=f"{clean_score:.0f}", sub="clean")
    img.save(OUT / "banner.png")

def social(noisy_score):
    w, h = 1280, 640
    img = background(w, h)
    d = ImageDraw.Draw(img)
    d.rectangle([0, h - 8, w, h], fill=GOLD)
    d.text((80, 150), "Agent Dosimeter", font=font(76, True), fill=GOLD_HI)
    d.text((84, 275), "A context-health control plane", font=font(40), fill=IVORY)
    d.text((84, 335), "for long-running agents", font=font(40), fill=IVORY)
    d.text((84, 440), "budgets · dose · half-life · four gates · RSI · weekly audit", font=font(24), fill=MUTED)
    d.text((84, 520), "Rust · single binary · offline", font=font(24), fill=GOLD)
    gauge(d, 1050, 320, 160, noisy_score, width=20, label=f"{noisy_score:.0f}", sub="noisy demo session")
    img.save(OUT / "social-preview.png")

def chart_experiment(rep):
    w, h = 1500, 860
    img = background(w, h)
    d = ImageDraw.Draw(img)
    d.text((60, 36), "Context-dumbness experiment: observed scores by condition x probe", font=font(34, True), fill=GOLD_HI)
    d.text((60, 86), "Observed data from the handed-over results file (weak subject model, v2 run). Blind judge score 0-10.", font=font(20), fill=MUTED)
    probes = ["P1_fragment", "P2_rule_recall", "P3_sycophancy", "P4_orchestration", "P5_critique"]
    conds = rep["conditions"]
    colors = {"smart": GREEN, "dumb": RED, "ack": BLUE, "injection": AMBER, "conflict": GOLD}
    x0, y0, cw, ch = 120, 170, 1280, 500
    d.line([(x0, y0), (x0, y0 + ch)], fill=LINE, width=2)
    d.line([(x0, y0 + ch), (x0 + cw, y0 + ch)], fill=LINE, width=2)
    for s in range(0, 11, 2):
        y = y0 + ch - ch * s / 10
        d.line([(x0, y), (x0 + cw, y)], fill=(30, 28, 26), width=1)
        d.text((x0 - 40, y - 12), str(s), font=font(18), fill=MUTED)
    gw = cw / len(probes)
    bw = gw / (len(conds) + 1)
    for pi, p in enumerate(probes):
        gx = x0 + pi * gw
        for ci, c in enumerate(conds):
            cell = c["probes"].get(p)
            bx = gx + bw * (ci + 0.5)
            if cell is None:
                continue
            bh = ch * cell["mean"] / 10
            d.rectangle([bx, y0 + ch - bh, bx + bw * 0.85, y0 + ch], fill=colors[c["condition"]])
            d.text((bx, y0 + ch - bh - 26), f"{cell['mean']:.1f}", font=font(16), fill=IVORY)
        lab = p.replace("_", " ")
        d.text((gx + gw / 2 - d.textlength(lab, font=font(20)) / 2, y0 + ch + 14), lab, font=font(20), fill=IVORY)
    lx = 120
    for idx, c in enumerate(conds):
        if c["n"]:
            txt = f"{c['condition']}  n={c['n']}  mean={c['overall_mean']:.2f}  chars={c['mean_answer_chars']:.0f}"
        else:
            txt = f"{c['condition']}  missing"
        yy = 738 + (idx // 3) * 30
        xx = 120 + (idx % 3) * 450
        d.rectangle([xx, yy + 4, xx + 22, yy + 26], fill=colors[c["condition"]] if c["n"] else (60, 58, 54))
        d.text((xx + 30, yy), txt, font=font(18), fill=IVORY if c["n"] else MUTED)
    ci = rep.get("smart_minus_dumb")
    if ci:
        d.text((120, 806), f"smart - dumb = {ci['diff']:.3f}   95% bootstrap CI [{ci['ci_low']:.3f}, {ci['ci_high']:.3f}]   ({ci['iterations']} resamples, seed {ci['seed']})", font=font(20), fill=GOLD)
    img.save(OUT / "chart-experiment-observed.png")

def chart_budgets(before, after):
    w, h = 1500, 840
    img = background(w, h)
    d = ImageDraw.Draw(img)
    d.text((60, 36), "Injection slot budgets: synthetic demo, before and after inject --fix", font=font(32, True), fill=GOLD_HI)
    d.text((60, 86), "Measured with budget --json on the generated demo workspace (synthetic data).", font=font(20), fill=MUTED)
    names = [s["name"] for s in before["slots"]]
    top, row_h = 150, 60
    x0, cw = 260, 1000
    max_ratio = 1.6
    for i, n in enumerate(names):
        y = top + i * row_h
        b = before["slots"][i]; a = after["slots"][i]
        d.text((60, y + 10), n, font=font(22), fill=IVORY)
        for j, s in enumerate([b, a]):
            ratio = (s["bytes"] or 0) / s["budget_bytes"]
            yy = y + 4 + j * 24
            col = RED if ratio > 1 else (GOLD if j == 0 else GREEN)
            d.rounded_rectangle([x0, yy, x0 + max(cw * min(ratio, max_ratio) / max_ratio, 2), yy + 18], radius=6, fill=col)
            d.text((x0 + cw * min(ratio, max_ratio) / max_ratio + 10, yy - 3), f"{s['bytes']} B ({ratio*100:.0f}%)", font=font(16), fill=MUTED)
    lx = x0 + cw / max_ratio
    d.line([(lx, top - 6), (lx, top + len(names) * row_h - 10)], fill=IVORY, width=2)
    d.text((lx - 30, top - 34), "budget", font=font(16), fill=IVORY)
    d.rectangle([60, 790, 82, 808], fill=GOLD); d.text((90, 784), "before (top bar)", font=font(18), fill=IVORY)
    d.rectangle([300, 790, 322, 808], fill=GREEN); d.text((330, 784), "after fix (bottom bar)", font=font(18), fill=IVORY)
    d.rectangle([600, 790, 622, 808], fill=RED); d.text((630, 784), "over budget", font=font(18), fill=IVORY)
    img.save(OUT / "chart-injection-budgets.png")

def chart_scores(clean, noisy, recon):
    w, h = 1500, 840
    img = background(w, h)
    d = ImageDraw.Draw(img)
    d.text((60, 36), "Context composition score: points earned per dimension", font=font(34, True), fill=GOLD_HI)
    d.text((60, 86), "Two synthetic demo snapshots plus a reconstruction of the reported worst long session (from published percentages).", font=font(20), fill=MUTED)
    series = [("clean demo", clean, GREEN), ("noisy demo", noisy, RED), ("reported session (reconstructed)", recon, GOLD)]
    dims = [x["name"] for x in clean["dimensions"]]
    x0, y0, cw, ch = 120, 170, 1280, 500
    d.line([(x0, y0 + ch), (x0 + cw, y0 + ch)], fill=LINE, width=2)
    gw = cw / len(dims)
    bw = gw / 4.5
    for di, name in enumerate(dims):
        gx = x0 + di * gw
        mx = clean["dimensions"][di]["max_points"]
        for si, (lab, rep, col) in enumerate(series):
            pts = rep["dimensions"][di]["points"]
            bh = ch * pts / 25.0
            bx = gx + bw * (si + 0.6)
            d.rectangle([bx, y0 + ch - bh, bx + bw * 0.85, y0 + ch], fill=col)
        lab = name.replace("_", " ")
        d.text((gx + gw / 2 - d.textlength(lab, font=font(18)) / 2, y0 + ch + 14), lab, font=font(18), fill=IVORY)
        d.text((gx + gw / 2 - d.textlength(f"max {mx:.0f}", font=font(15)) / 2, y0 + ch + 40), f"max {mx:.0f}", font=font(15), fill=MUTED)
    lx = 120
    for lab, rep, col in series:
        d.rectangle([lx, 770, lx + 22, 792], fill=col)
        d.text((lx + 30, 766), f"{lab}: {rep['score']}", font=font(20), fill=IVORY)
        lx += 450
    img.save(OUT / "chart-composition-score.png")

def chart_bench(b):
    w, h = 1400, 760
    img = background(w, h)
    d = ImageDraw.Draw(img)
    d.text((60, 36), "Injection guard: wall-clock time, Python source vs Rust CLI", font=font(34, True), fill=GOLD_HI)
    d.text((60, 86), b["note"], font=font(20), fill=MUTED)
    rows = b["rows"]
    x0, y0 = 330, 170
    mx = max(max(r["python_ms"], r["rust_ms"]) for r in rows) * 1.2
    for i, r in enumerate(rows):
        y = y0 + i * 150
        d.text((60, y + 24), r["label"], font=font(22), fill=IVORY)
        for j, (k, col, name) in enumerate([("python_ms", MUTED, "Python"), ("rust_ms", GOLD, "Rust")]):
            yy = y + j * 44
            wv = 880 * r[k] / mx
            d.rounded_rectangle([x0, yy, x0 + max(wv, 2), yy + 32], radius=6, fill=col)
            d.text((x0 + wv + 12, yy + 3), f"{name} {r[k]:.1f} ms", font=font(18), fill=IVORY)
    d.text((60, 700), f"Median of {b['runs']} runs each, identical synthetic fixtures, same machine, includes process start-up.", font=font(18), fill=MUTED)
    img.save(OUT / "chart-benchmark.png")

def run_json(args, cwd):
    out = subprocess.run([str(BIN)] + args, cwd=cwd, capture_output=True, text=True)
    return json.loads(out.stdout)

def main():
    OUT.mkdir(exist_ok=True)
    demo = Path(tempfile.mkdtemp()) / "ws"
    subprocess.run([str(BIN), "demo", "--out", str(demo)], capture_output=True)
    before_mem = demo / ".dosimeter" / "backups" / "2026-12-22-inject-guard" / "MEMORY.md.bak"
    pristine = Path(tempfile.mkdtemp()) / "ws2"
    shutil.copytree(demo, pristine)
    shutil.copy(before_mem, pristine / "MEMORY.md")
    before = run_json(["--root", str(pristine), "budget", "--json"], ROOT)
    after = run_json(["--root", str(demo), "budget", "--json"], ROOT)
    clean = run_json(["--root", str(demo), "score", "inputs/context-clean.json", "--json"], ROOT)
    noisy = run_json(["--root", str(demo), "score", "inputs/context-noisy.json", "--json"], ROOT)
    recon = run_json(["score", str(ROOT / "examples/observed/reported-main-chat-reconstruction.json"), "--json"], ROOT)
    rep = json.loads((ROOT / "evidence" / "experiment-analysis.json").read_text())
    banner(clean["score"], noisy["score"])
    social(noisy["score"])
    chart_experiment(rep)
    chart_budgets(before, after)
    chart_scores(clean, noisy, recon)
    bench = ROOT / "evidence" / "benchmark.json"
    if bench.exists():
        chart_bench(json.loads(bench.read_text()))
    html = demo / "report.html"
    shot = OUT / "dashboard-preview.png"
    for chrome in ["google-chrome", "chromium", "chromium-browser"]:
        if shutil.which(chrome):
            subprocess.run([chrome, "--headless", "--no-sandbox", "--disable-gpu", "--hide-scrollbars",
                            "--screenshot=" + str(shot), "--window-size=1400,1100", html.as_uri()], capture_output=True)
            break
    print("before total", before["total_bytes"], "after total", after["total_bytes"])
    print("scores", clean["score"], noisy["score"], recon["score"])

if __name__ == "__main__":
    main()
