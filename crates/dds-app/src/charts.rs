//! Distribution charts for the current run: a histogram and empirical CDF of
//! significant delays, with percentile markers. This is the analytical payoff of
//! the stochastic model — the heavy tail is visible at a glance.

use dds_core::Simulation;
use egui::Color32;
use egui_plot::{Bar, BarChart, Line, Plot, PlotPoints, VLine};

pub fn window(ctx: &egui::Context, open: &mut bool, sim: &Simulation) {
    if !*open {
        return;
    }
    let mut is_open = true;
    egui::Window::new("Rozkład opóźnień")
        .open(&mut is_open)
        .default_size([560.0, 480.0])
        .vscroll(true)
        .show(ctx, |ui| {
            let mut data: Vec<f64> = sim
                .stats
                .significant_delays()
                .iter()
                .map(|&d| d as f64)
                .collect();
            if data.is_empty() {
                ui.label("Brak istotnych opóźnień (≥ próg). Uruchom symulację (tryb ▶).");
                return;
            }
            data.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let n = data.len();
            let pct = |q: f64| data[(((q / 100.0) * (n - 1) as f64).round() as usize).min(n - 1)];
            let mean = data.iter().sum::<f64>() / n as f64;
            let (p50, p90, p95, p99) = (pct(50.0), pct(90.0), pct(95.0), pct(99.0));

            ui.label(format!(
                "n = {n}  ·  śr {mean:.0}  ·  P50 {p50:.0}  ·  P90 {p90:.0}  ·  P95 {p95:.0}  ·  P99 {p99:.0} min"
            ));
            ui.separator();

            // Histogram.
            let maxv = *data.last().unwrap();
            let bin = nice_bin(maxv);
            let nbins = ((maxv / bin).floor() as usize + 1).max(1);
            let mut counts = vec![0u32; nbins];
            for &d in &data {
                let b = ((d / bin).floor() as usize).min(nbins - 1);
                counts[b] += 1;
            }
            let bars: Vec<Bar> = counts
                .iter()
                .enumerate()
                .map(|(i, &c)| Bar::new((i as f64 + 0.5) * bin, c as f64).width(bin * 0.9))
                .collect();

            ui.strong("Histogram (liczba pociągów wg opóźnienia)");
            Plot::new("hist")
                .height(170.0)
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .show(ui, |p| {
                    p.bar_chart(BarChart::new(bars).color(Color32::from_rgb(90, 150, 230)));
                    p.vline(VLine::new(p95).color(Color32::from_rgb(230, 140, 80)));
                    p.vline(VLine::new(p99).color(Color32::from_rgb(220, 60, 60)));
                });

            ui.add_space(6.0);

            // Empirical CDF.
            let cdf: Vec<[f64; 2]> = (0..n)
                .map(|i| [data[i], (i + 1) as f64 / n as f64])
                .collect();
            ui.strong("Dystrybuanta empiryczna (CDF)");
            Plot::new("cdf")
                .height(170.0)
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .include_y(0.0)
                .include_y(1.0)
                .show(ui, |p| {
                    p.line(Line::new(PlotPoints::from(cdf)).color(Color32::from_rgb(120, 200, 120)));
                    for (x, col) in [
                        (p90, Color32::from_gray(150)),
                        (p95, Color32::from_rgb(230, 140, 80)),
                        (p99, Color32::from_rgb(220, 60, 60)),
                    ] {
                        p.vline(VLine::new(x).color(col));
                    }
                });
            ui.small("Markery pionowe: P95 (pomarańcz) i P99 (czerwony).");
        });
    *open = is_open;
}

/// Choose a histogram bin width so the range spans ~10–30 bins.
fn nice_bin(maxv: f64) -> f64 {
    let target = (maxv / 20.0).max(1.0);
    [1.0, 2.0, 5.0, 10.0, 15.0, 20.0, 30.0, 60.0, 120.0]
        .into_iter()
        .find(|&c| c >= target)
        .unwrap_or(120.0)
}
