//! Statistics collected during a simulation run.
//!
//! The UTK rule from the README applies to aggregates: delays below
//! `min_stat_delay` minutes are still logged as events but excluded from the
//! summary figures (mean delay, histogram).

use std::collections::BTreeMap;

use crate::ids::TrainId;

/// A single delay applied to a train on a given frame.
#[derive(Clone, Debug)]
pub struct DelayEvent {
    pub frame: u32,
    pub code: String,
    pub train: TrainId,
    pub minutes: i64,
    /// 0 for the directly affected train, >0 for cascade followers.
    pub follower_index: usize,
}

/// The end state of a train.
#[derive(Clone, Debug)]
pub struct TrainOutcome {
    pub designation: String,
    pub total_delay: i32,
    pub cancelled: bool,
    pub finished_frame: Option<u32>,
}

/// Collected statistics. `outcomes` is keyed by [`TrainId`] in a [`BTreeMap`] so
/// iteration order is deterministic — two runs with the same seed produce
/// byte-identical output (CSV rows, raw samples).
#[derive(Clone, Debug, Default)]
pub struct StatsCollector {
    pub events: Vec<DelayEvent>,
    pub outcomes: BTreeMap<TrainId, TrainOutcome>,
    pub min_stat_delay: u32,
}

impl StatsCollector {
    pub fn new(min_stat_delay: u32) -> Self {
        StatsCollector {
            events: Vec::new(),
            outcomes: BTreeMap::new(),
            min_stat_delay,
        }
    }

    pub fn record_event(
        &mut self,
        frame: u32,
        code: &str,
        train: TrainId,
        minutes: i64,
        follower_index: usize,
    ) {
        self.events.push(DelayEvent {
            frame,
            code: code.to_string(),
            train,
            minutes,
            follower_index,
        });
    }

    pub fn record_finish(
        &mut self,
        train: TrainId,
        designation: &str,
        total_delay: i32,
        frame: u32,
    ) {
        self.outcomes.insert(
            train,
            TrainOutcome {
                designation: designation.to_string(),
                total_delay: total_delay.max(0),
                cancelled: false,
                finished_frame: Some(frame),
            },
        );
    }

    pub fn record_cancel(&mut self, train: TrainId, designation: &str, total_delay: i32) {
        self.outcomes.insert(
            train,
            TrainOutcome {
                designation: designation.to_string(),
                total_delay,
                cancelled: true,
                finished_frame: None,
            },
        );
    }

    pub fn finished(&self) -> usize {
        self.outcomes.values().filter(|o| !o.cancelled).count()
    }

    pub fn cancelled(&self) -> usize {
        self.outcomes.values().filter(|o| o.cancelled).count()
    }

    /// Mean delay over finished trains whose delay meets the UTK threshold.
    pub fn mean_significant_delay(&self) -> f64 {
        let vals: Vec<i32> = self
            .outcomes
            .values()
            .filter(|o| !o.cancelled && o.total_delay as u32 >= self.min_stat_delay)
            .map(|o| o.total_delay)
            .collect();
        if vals.is_empty() {
            0.0
        } else {
            vals.iter().sum::<i32>() as f64 / vals.len() as f64
        }
    }

    /// Histogram of significant finished-train delays, bucketed by `bucket` minutes.
    pub fn delay_histogram(&self, bucket: i32) -> Vec<(i32, usize)> {
        let bucket = bucket.max(1);
        let mut map: BTreeMap<i32, usize> = BTreeMap::new();
        for o in self.outcomes.values() {
            if o.cancelled || (o.total_delay as u32) < self.min_stat_delay {
                continue;
            }
            let b = (o.total_delay / bucket) * bucket;
            *map.entry(b).or_default() += 1;
        }
        map.into_iter().collect()
    }

    /// Count of delay events grouped by delay-type code.
    pub fn events_by_code(&self) -> BTreeMap<String, usize> {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for e in &self.events {
            *m.entry(e.code.clone()).or_default() += 1;
        }
        m
    }

    /// Delays (minutes) of finished trains meeting the UTK threshold — the raw
    /// sample for distributional analysis.
    pub fn significant_delays(&self) -> Vec<i32> {
        self.outcomes
            .values()
            .filter(|o| !o.cancelled && o.total_delay as u32 >= self.min_stat_delay)
            .map(|o| o.total_delay)
            .collect()
    }

    /// Percentiles (e.g. `[50.0, 90.0, 95.0, 99.0]`) of the significant-delay
    /// sample, via linear interpolation. Returns `0.0` for an empty sample.
    pub fn delay_percentiles(&self, qs: &[f64]) -> Vec<f64> {
        let mut xs = self.significant_delays();
        xs.sort_unstable();
        qs.iter().map(|&q| percentile_sorted(&xs, q)).collect()
    }
}

/// Linear-interpolated percentile `q` (in `0..=100`) of a sorted slice.
pub fn percentile_sorted(sorted: &[i32], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0] as f64;
    }
    let rank = (q / 100.0).clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    let frac = rank - lo as f64;
    sorted[lo] as f64 + (sorted[hi] as f64 - sorted[lo] as f64) * frac
}
