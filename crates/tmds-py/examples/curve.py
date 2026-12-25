# Draws learning curves, one line for each run, from what ppo.py writes, and prints them as a table:
#
#   python examples/curve.py curve.svg "Made-up track=runs/Beginner-v1__ppo__*" "Stadium B1=runs/Beginner-v1-StadiumB1__ppo__*"
import csv
import glob
import math
import statistics
import sys

WIDTH, HEIGHT, LEFT, TOP, BETWEEN = 330, 170, 52, 46, 78
COLOURS = ["#0072B2", "#D55E00", "#009E73", "#CC79A7", "#56B4E9", "#E69F00"]


def read(pattern):
    runs = []
    for path in sorted(glob.glob(pattern + "/progress.csv")):
        with open(path, newline="") as f:
            runs.append([{k: float(v) for k, v in row.items()} for row in csv.DictReader(f)])
    if not runs:
        sys.exit(f"no runs in {pattern}")
    return runs


def report(name, runs):
    """The end of each run: the last tenth of its table."""
    print(f"{name}: {len(runs)} runs")
    for run in runs:
        last = run[-max(1, len(run) // 10) :]
        episodes = sum(r["episodes"] for r in last)
        finished = sum(r["finished"] * r["episodes"] for r in last) / episodes
        times = [r["finish_time_s"] for r in last if not math.isnan(r["finish_time_s"])]
        # Ten rounds together: in a single one, early on, only those may end that finish.
        most = math.nan
        for k in range(10, len(run) + 1):
            rounds = run[k - 10 : k]
            if sum(r["finished"] * r["episodes"] for r in rounds) >= 0.8 * sum(r["episodes"] for r in rounds):
                most = rounds[-1]["global_step"]
                break
        print(
            f"  80 % finish after {most / 1e6:.2f} million decisions; at the end {finished:.0%} of {episodes:.0f} episodes finish, "
            f"half of them within {statistics.median(times) if times else math.nan:.2f} s; {run[-1]['seconds']:.0f} s"
        )


def panel(x, y, title, runs, value, low, high, label, colour):
    end = max(run[-1]["global_step"] for run in runs)
    out = [f'<text x="{x}" y="{y - 10}" font-weight="bold">{title}</text>']
    for k in range(5):
        v = low + (high - low) * k / 4
        at = y + HEIGHT * (1 - k / 4)
        out.append(f'<path d="M{x} {at:.1f}h{WIDTH}" stroke="#ddd"/>')
        out.append(f'<text x="{x - 6}" y="{at + 4:.1f}" text-anchor="end">{label(v)}</text>')
        step = f"{end * k / 4 / 1e6:.1f}"
        out.append(f'<text x="{x + WIDTH * k / 4:.1f}" y="{y + HEIGHT + 16}" text-anchor="middle">{step}</text>')
    for run in runs:
        points = [(r["global_step"], r[value]) for r in run if not math.isnan(r[value])]
        line = " ".join(
            f"{x + WIDTH * s / end:.1f},{y + HEIGHT * (1 - (min(max(v, low), high) - low) / (high - low)):.1f}"
            for s, v in points
        )
        out.append(
            f'<polyline points="{line}" fill="none" stroke="{colour}" stroke-width="1.3" stroke-opacity="0.75"/>'
        )
    return out


def main():
    out = []
    kinds = [a.split("=", 1) for a in sys.argv[2:]]
    for row, (name, pattern) in enumerate(kinds):
        runs = read(pattern)
        report(name, runs)
        y = TOP + row * (HEIGHT + BETWEEN)
        colour = COLOURS[row % len(COLOURS)]
        out += panel(LEFT, y, f"{name}: episodes that finish", runs, "finished", 0, 1, lambda v: f"{v:.0%}", colour)
        times = [r["finish_time_s"] for run in runs for r in run if not math.isnan(r["finish_time_s"])]
        low, high = math.floor(min(times)), math.ceil(statistics.quantiles(times, n=20)[-1])
        title = f"{name}: finish time, the middle one"
        x = LEFT + WIDTH + 66
        out += panel(x, y, title, runs, "finish_time_s", low, max(high, low + 1), lambda v: f"{v:.1f} s", colour)
    wide, high = LEFT + 2 * WIDTH + 66 + 20, TOP + len(kinds) * (HEIGHT + BETWEEN) - 26
    foot = (
        f'<text x="{wide / 2}" y="{high - 8}" text-anchor="middle">millions of decisions, of all cars together</text>'
    )
    with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as f:
        f.write(
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {wide} {high}" font-family="sans-serif" font-size="11">\n'
            f'<rect width="100%" height="100%" fill="#fff"/>\n' + "\n".join([*out, foot]) + "\n</svg>\n"
        )


if __name__ == "__main__":
    main()
