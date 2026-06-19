//! DDS command-line interface.
//!
//! Exposes scenario validation/inspection, a single-run simulation with optional
//! per-train CSV export, and a parallel Monte Carlo batch (rayon) over seeds.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use rayon::prelude::*;

use dds_core::{Scenario, Simulation};

#[derive(Parser)]
#[command(name = "dds", version, about = "Delay Distribution Simulation CLI")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Validate a scenario file and report any errors.
    Validate {
        /// Path to a `.dds.toml` or `.json` scenario file.
        scenario: PathBuf,
    },
    /// Print a summary of a scenario.
    Info { scenario: PathBuf },
    /// Run a single simulation and print summary statistics.
    Run {
        scenario: PathBuf,
        /// Override the scenario's RNG seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Override the maximum number of frames (minutes) to simulate.
        #[arg(long)]
        frames: Option<u32>,
        /// Write per-train outcomes to this CSV file.
        #[arg(long)]
        csv: Option<PathBuf>,
    },
    /// Run a simulation and export a corridor's train graph as SVG.
    GraphSvg {
        scenario: PathBuf,
        /// Output SVG path.
        #[arg(long)]
        out: PathBuf,
        /// Corridor index (see `info`; defaults to the first).
        #[arg(long, default_value_t = 0)]
        corridor: usize,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        frames: Option<u32>,
        #[arg(long, default_value_t = 1100.0)]
        width: f64,
        #[arg(long, default_value_t = 600.0)]
        height: f64,
    },
    /// Run many simulations over a seed range in parallel and aggregate.
    MonteCarlo {
        scenario: PathBuf,
        /// Number of runs.
        #[arg(long, default_value_t = 100)]
        runs: u64,
        /// First seed; runs use `base_seed .. base_seed + runs`.
        #[arg(long, default_value_t = 0)]
        base_seed: u64,
        /// Write one row per run to this CSV file.
        #[arg(long)]
        csv: Option<PathBuf>,
        /// Write every pooled significant delay (one per line) to this CSV file.
        #[arg(long)]
        delays_csv: Option<PathBuf>,
    },
}

/// Aggregate result of a single simulation run.
struct RunSummary {
    seed: u64,
    finished: usize,
    cancelled: usize,
    mean_delay: f64,
    events: usize,
    /// Significant per-train delays (minutes) — pooled for distribution analysis.
    delays: Vec<i32>,
}

/// Run one simulation from a (cloned) scenario at a given seed.
fn run_one(base: &Scenario, seed: u64) -> RunSummary {
    let mut scn = base.clone();
    scn.params.seed = seed;
    let max = scn.params.max_frame;
    let mut sim = Simulation::new(scn);
    sim.run_until(max);
    RunSummary {
        seed,
        finished: sim.stats.finished(),
        cancelled: sim.stats.cancelled(),
        mean_delay: sim.stats.mean_significant_delay(),
        events: sim.stats.events.len(),
        delays: sim.stats.significant_delays(),
    }
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}

fn std_dev(xs: &[f64], m: f64) -> f64 {
    if xs.len() < 2 {
        0.0
    } else {
        let var = xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (xs.len() - 1) as f64;
        var.sqrt()
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Validate { scenario } => {
            let scn = dds_scenario::load_and_build(&scenario)
                .with_context(|| format!("validating {}", scenario.display()))?;
            println!(
                "OK  {} stations, {} tracks, {} trains, {} delay types",
                scn.network.stations.len(),
                scn.network.tracks.len(),
                scn.trains.len(),
                scn.delay_types.len(),
            );
            Ok(())
        }
        Command::Info { scenario } => {
            let scn = dds_scenario::load_and_build(&scenario)
                .with_context(|| format!("loading {}", scenario.display()))?;
            println!("Scenario: {}", scn.meta.name);
            println!("  canvas: {} x {}", scn.meta.canvas.0, scn.meta.canvas.1);
            println!("  seed:   {} ({:?})", scn.params.seed, scn.params.mode);
            println!("  stations: {}", scn.network.stations.len());
            println!("  tracks:   {}", scn.network.tracks.len());
            println!("  trains:   {}", scn.trains.len());
            println!("  delay types:");
            for dt in &scn.delay_types {
                println!("    - {:<5} {}", dt.code, dt.name);
            }
            Ok(())
        }
        Command::Run {
            scenario,
            seed,
            frames,
            csv,
        } => {
            let mut scn = dds_scenario::load_and_build(&scenario)
                .with_context(|| format!("loading {}", scenario.display()))?;
            if let Some(s) = seed {
                scn.params.seed = s;
            }
            if let Some(f) = frames {
                scn.params.max_frame = f;
            }
            let seed = scn.params.seed;
            let max = scn.params.max_frame;
            let mut sim = Simulation::new(scn);
            sim.run_until(max);

            let total: usize = sim.trains.len();
            println!("Seed {seed}, stopped at frame {}", sim.frame);
            println!(
                "  finished: {} / {total}   cancelled: {}",
                sim.stats.finished(),
                sim.stats.cancelled(),
            );
            println!(
                "  mean significant delay: {:.1} min",
                sim.stats.mean_significant_delay()
            );
            let p = sim.stats.delay_percentiles(&[50.0, 90.0, 95.0, 99.0]);
            println!(
                "  delay percentiles: P50 {:.0}  P90 {:.0}  P95 {:.0}  P99 {:.0} min",
                p[0], p[1], p[2], p[3]
            );
            println!("  delay events: {}", sim.stats.events.len());
            for (code, n) in sim.stats.events_by_code() {
                println!("    {code:<5} {n}");
            }

            if let Some(path) = csv {
                let mut w = csv::Writer::from_path(&path)
                    .with_context(|| format!("writing {}", path.display()))?;
                w.write_record(["designation", "total_delay", "cancelled", "finished_frame"])?;
                for o in sim.stats.outcomes.values() {
                    w.write_record([
                        o.designation.as_str(),
                        &o.total_delay.to_string(),
                        &o.cancelled.to_string(),
                        &o.finished_frame.map(|f| f.to_string()).unwrap_or_default(),
                    ])?;
                }
                w.flush()?;
                println!("  wrote {}", path.display());
            }
            Ok(())
        }
        Command::GraphSvg {
            scenario,
            out,
            corridor,
            seed,
            frames,
            width,
            height,
        } => {
            let mut scn = dds_scenario::load_and_build(&scenario)
                .with_context(|| format!("loading {}", scenario.display()))?;
            if let Some(s) = seed {
                scn.params.seed = s;
            }
            if let Some(f) = frames {
                scn.params.max_frame = f;
            }
            let max = scn.params.max_frame;
            let mut sim = Simulation::new(scn);
            sim.record_trajectories = true;
            sim.run_until(max);

            let cs = dds_core::train_graph::corridors(&sim);
            let c = cs
                .get(corridor)
                .with_context(|| format!("corridor {corridor} out of range (have {})", cs.len()))?;
            let svg = dds_core::train_graph::to_svg(&sim, c, width, height);
            std::fs::write(&out, svg).with_context(|| format!("writing {}", out.display()))?;
            println!("Wrote {} ({})", out.display(), c.label);
            Ok(())
        }
        Command::MonteCarlo {
            scenario,
            runs,
            base_seed,
            csv,
            delays_csv,
        } => {
            let base = dds_scenario::load_and_build(&scenario)
                .with_context(|| format!("loading {}", scenario.display()))?;

            let mut results: Vec<RunSummary> = (0..runs)
                .into_par_iter()
                .map(|i| run_one(&base, base_seed + i))
                .collect();
            results.sort_by_key(|r| r.seed);

            let mean_delays: Vec<f64> = results.iter().map(|r| r.mean_delay).collect();
            let cancels: Vec<f64> = results.iter().map(|r| r.cancelled as f64).collect();
            let m = mean(&mean_delays);
            let sd = std_dev(&mean_delays, m);
            let lo = mean_delays.iter().cloned().fold(f64::INFINITY, f64::min);
            let hi = mean_delays
                .iter()
                .cloned()
                .fold(f64::NEG_INFINITY, f64::max);

            // Pool every significant per-train delay across all runs for the
            // empirical distribution — the headline analytical output.
            let mut pooled: Vec<i32> = results
                .iter()
                .flat_map(|r| r.delays.iter().copied())
                .collect();
            pooled.sort_unstable();
            let pct = |q: f64| dds_core::percentile_sorted(&pooled, q);

            println!(
                "Monte Carlo: {runs} runs (seeds {base_seed}..{})",
                base_seed + runs
            );
            println!(
                "  per-run mean delay : avg {m:.1}  sd {sd:.1}  min {lo:.1}  max {hi:.1} (min)"
            );
            println!("  cancelled          : avg {:.2} per run", mean(&cancels));
            println!(
                "  pooled delays      : n {}  P50 {:.0}  P90 {:.0}  P95 {:.0}  P99 {:.0}  max {} (min)",
                pooled.len(),
                pct(50.0),
                pct(90.0),
                pct(95.0),
                pct(99.0),
                pooled.last().copied().unwrap_or(0),
            );

            if let Some(path) = csv {
                let mut w = csv::Writer::from_path(&path)
                    .with_context(|| format!("writing {}", path.display()))?;
                w.write_record(["seed", "finished", "cancelled", "mean_delay", "events"])?;
                for r in &results {
                    w.write_record([
                        r.seed.to_string(),
                        r.finished.to_string(),
                        r.cancelled.to_string(),
                        format!("{:.3}", r.mean_delay),
                        r.events.to_string(),
                    ])?;
                }
                w.flush()?;
                println!("  wrote {}", path.display());
            }

            if let Some(path) = delays_csv {
                let mut w = csv::Writer::from_path(&path)
                    .with_context(|| format!("writing {}", path.display()))?;
                w.write_record(["delay_min"])?;
                for d in &pooled {
                    w.write_record([d.to_string()])?;
                }
                w.flush()?;
                println!("  wrote {} ({} delays)", path.display(), pooled.len());
            }
            Ok(())
        }
    }
}
