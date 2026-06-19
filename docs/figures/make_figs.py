#!/usr/bin/env python3
"""Generuje rysunki rozkładów opóźnień (PDF wektorowy) z danych CSV symulacji DDS.

Wejście:  docs/data/pooled-delays.csv  (kolumna delay_min)
          docs/data/mc-runs.csv        (kolumny seed,finished,cancelled,mean_delay,events)
Wyjście:  docs/figures/*.pdf
"""
import csv
import os

import numpy as np
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(HERE, "..", "data")
OUT = HERE

plt.rcParams.update({
    "font.family": "DejaVu Sans",
    "font.size": 11,
    "axes.grid": True,
    "grid.alpha": 0.3,
    "figure.autolayout": True,
})

BLUE = "#285ac8"
ORANGE = "#e68c50"
RED = "#dc3c3c"
GREEN = "#1e8c3c"


def load_col(path, col):
    with open(path, newline="", encoding="utf-8") as f:
        r = csv.DictReader(f)
        return np.array([float(row[col]) for row in r])


def pct(a, q):
    return float(np.percentile(a, q))


def fig_distribution(delays):
    p50, p90, p95, p99 = (pct(delays, q) for q in (50, 90, 95, 99))
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(9.2, 3.6))

    # Histogram
    bins = np.arange(0, delays.max() + 10, 10)
    ax1.hist(delays, bins=bins, color=BLUE, alpha=0.85, edgecolor="white", linewidth=0.4)
    for x, c, lab in [(p95, ORANGE, "P95"), (p99, RED, "P99")]:
        ax1.axvline(x, color=c, linewidth=1.6, label=f"{lab}={x:.0f}")
    ax1.set_xlabel("Opóźnienie [min]")
    ax1.set_ylabel("Liczba pociągów")
    ax1.set_title("Histogram opóźnień")
    ax1.legend(frameon=False, fontsize=9)

    # CDF
    xs = np.sort(delays)
    ys = np.arange(1, len(xs) + 1) / len(xs)
    ax2.plot(xs, ys, color=GREEN, linewidth=1.8)
    for x, c, lab in [(p50, "#888888", "P50"), (p90, "#888888", "P90"),
                      (p95, ORANGE, "P95"), (p99, RED, "P99")]:
        ax2.axvline(x, color=c, linewidth=1.2, linestyle="--")
        ax2.text(x, 0.04, lab, rotation=90, fontsize=8, color=c, ha="right", va="bottom")
    ax2.set_xlabel("Opóźnienie [min]")
    ax2.set_ylabel("Dystrybuanta empiryczna")
    ax2.set_title("CDF opóźnień")
    ax2.set_ylim(0, 1.02)

    fig.savefig(os.path.join(OUT, "fig_distribution.pdf"))
    plt.close(fig)


def fig_tail(delays):
    """Funkcja przeżycia w skali log-y — dowód ciężkiego ogona."""
    xs = np.sort(delays)
    surv = 1.0 - np.arange(1, len(xs) + 1) / len(xs)
    fig, ax = plt.subplots(figsize=(5.2, 3.6))
    ax.semilogy(xs, np.clip(surv, 1e-4, 1.0), color=RED, linewidth=1.8)
    ax.set_xlabel("Opóźnienie t [min]")
    ax.set_ylabel(r"$P(\,\mathrm{op{\acute o}{\acute z}nienie} > t\,)$")
    ax.set_title("Funkcja przeżycia (skala logarytmiczna)")
    fig.savefig(os.path.join(OUT, "fig_tail.pdf"))
    plt.close(fig)


def fig_mc_mean(mean_delays):
    """Rozkład próbkowy średniego opóźnienia w przebiegu Monte Carlo."""
    fig, ax = plt.subplots(figsize=(5.2, 3.6))
    bins = np.arange(0, mean_delays.max() + 10, 10)
    ax.hist(mean_delays, bins=bins, color=BLUE, alpha=0.85, edgecolor="white", linewidth=0.4)
    mu = mean_delays.mean()
    ax.axvline(mu, color=RED, linewidth=1.6, label=f"średnia={mu:.1f}")
    ax.set_xlabel("Średnie opóźnienie w przebiegu [min]")
    ax.set_ylabel("Liczba przebiegów")
    ax.set_title("Rozkład próbkowy (2000 przebiegów MC)")
    ax.legend(frameon=False, fontsize=9)
    fig.savefig(os.path.join(OUT, "fig_mc_mean.pdf"))
    plt.close(fig)


def main():
    delays = load_col(os.path.join(DATA, "pooled-delays.csv"), "delay_min")
    means = load_col(os.path.join(DATA, "mc-runs.csv"), "mean_delay")
    means = means[means > 0]
    fig_distribution(delays)
    fig_tail(delays)
    fig_mc_mean(means)
    print(f"n_delays={len(delays)}  mean={delays.mean():.1f}  "
          f"P50={pct(delays,50):.0f} P90={pct(delays,90):.0f} "
          f"P95={pct(delays,95):.0f} P99={pct(delays,99):.0f} max={delays.max():.0f}")
    print("wrote fig_distribution.pdf, fig_tail.pdf, fig_mc_mean.pdf")


if __name__ == "__main__":
    main()
