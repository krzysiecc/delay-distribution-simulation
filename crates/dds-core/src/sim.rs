//! The deterministic simulation engine.
//!
//! One [`Simulation`] owns the world plus a single seeded [`StdRng`]; every random
//! draw flows through it, so `(seed, scenario, mode)` reproduces a run exactly.
//! A tick is one simulated minute and runs in a fixed order: spawn due trains,
//! move running trains, then roll each delay type. The renderer never mutates the
//! simulation — it interpolates between `pos_prev` and `pos` using [`SimClock`].

use std::collections::BTreeMap;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use slotmap::SlotMap;

use crate::geom::Vec2;
use crate::ids::TrainId;
use crate::model::{DelayType, Network, Train, TrainState, TriggerSpec};
use crate::scenario::{Scenario, SimParams};
use crate::stats::StatsCollector;

/// A running simulation.
pub struct Simulation {
    pub network: Network,
    pub trains: SlotMap<TrainId, Train>,
    pub delay_types: Vec<DelayType>,
    pub params: SimParams,
    pub frame: u32,
    pub stats: StatsCollector,
    /// When enabled, each tick records every running train's distance travelled
    /// along its route — the data behind the time–distance train graph
    /// (PKP PLK "wykres ruchu pociągów"). Off by default (skipped in batch runs).
    pub record_trajectories: bool,
    /// `train -> [(frame, distance_km_along_route)]`.
    pub trajectories: BTreeMap<TrainId, Vec<(u32, f32)>>,
    rng: StdRng,
    /// Per-delay-type disruption-regime state: the frame an active episode ends.
    regime_active_until: Vec<Option<u32>>,
}

impl Simulation {
    pub fn new(scenario: Scenario) -> Self {
        let seed = scenario.params.seed;
        let stats = StatsCollector::new(scenario.params.min_stat_delay);
        let regime_active_until = vec![None; scenario.delay_types.len()];
        Simulation {
            network: scenario.network,
            trains: scenario.trains,
            delay_types: scenario.delay_types,
            params: scenario.params,
            frame: 0,
            stats,
            record_trajectories: false,
            trajectories: BTreeMap::new(),
            rng: StdRng::seed_from_u64(seed),
            regime_active_until,
        }
    }

    /// Every train has reached a terminal state.
    pub fn all_done(&self) -> bool {
        self.trains
            .values()
            .all(|t| matches!(t.state, TrainState::Finished | TrainState::Cancelled))
    }

    /// Advance the simulation by one minute.
    pub fn tick(&mut self) {
        let frame = self.frame;

        // 1. Spawn trains whose start frame has arrived.
        let to_spawn: Vec<TrainId> = self
            .trains
            .iter()
            .filter(|(_, t)| t.state == TrainState::NotStarted && t.start_frame == frame)
            .map(|(id, _)| id)
            .collect();
        for id in to_spawn {
            self.spawn(id);
        }

        // 2. Move every running train.
        let running: Vec<TrainId> = self
            .trains
            .iter()
            .filter(|(_, t)| t.state == TrainState::Running)
            .map(|(id, _)| id)
            .collect();
        for id in running {
            self.step_train(id);
        }

        // 3. Roll each delay type (fixed order → deterministic RNG consumption).
        for k in 0..self.delay_types.len() {
            let mult = self.update_regime(k);
            if mult <= 0.0 {
                continue;
            }
            match self.delay_types[k].trigger.clone() {
                TriggerSpec::Bernoulli { .. } | TriggerSpec::Poisson { .. } => {
                    let prob = self.delay_types[k].trigger.parity_probability() * mult;
                    if self.rng.gen::<f64>() < prob {
                        if let Some(hit) = self.pick_eligible_train() {
                            self.apply_delay(k, hit);
                        }
                    }
                }
                TriggerSpec::PerTrainMinute { rate } => {
                    let p = 1.0 - (-rate * mult).exp();
                    for id in self.eligible_trains() {
                        if self.rng.gen::<f64>() < p && self.is_eligible(id) {
                            self.apply_delay(k, id);
                        }
                    }
                }
                TriggerSpec::PerTrackKmMinute { rate } => {
                    for id in self.eligible_trains() {
                        let len = self.trains[id]
                            .current_track
                            .and_then(|t| self.network.track_length(t))
                            .unwrap_or(0.0);
                        let p = 1.0 - (-rate * mult * len).exp();
                        if self.rng.gen::<f64>() < p && self.is_eligible(id) {
                            self.apply_delay(k, id);
                        }
                    }
                }
            }
        }

        // 4. Record train-graph trajectories (distance along route vs time).
        if self.record_trajectories {
            let frame = self.frame;
            let running: Vec<TrainId> = self
                .trains
                .iter()
                .filter(|(_, t)| t.state == TrainState::Running)
                .map(|(id, _)| id)
                .collect();
            for id in running {
                let d = self.cumulative_dist_of(id) as f32;
                self.trajectories.entry(id).or_default().push((frame, d));
            }
        }

        self.frame += 1;
    }

    /// Distance travelled along a train's route from its start, in km.
    fn cumulative_dist_of(&self, id: TrainId) -> f64 {
        let Some(t) = self.trains.get(id) else {
            return 0.0;
        };
        let mut d = 0.0;
        for i in 0..t.track_iteration {
            if let Some(&tid) = t.route.get(i) {
                d += self.network.track_length(tid).unwrap_or(0.0);
            }
        }
        d + t.progress_km
    }

    /// Advance delay type `k`'s disruption regime and return the hazard
    /// multiplier for this tick. Types without a regime are always-on (`1.0`)
    /// and consume no RNG; gated types fire only during episodes.
    fn update_regime(&mut self, k: usize) -> f64 {
        let Some(regime) = self.delay_types[k].regime.clone() else {
            return 1.0;
        };
        let frame = self.frame;
        let active = self.regime_active_until[k].is_some_and(|until| frame < until);
        if active {
            return regime.hazard_multiplier;
        }
        if self.rng.gen::<f64>() < regime.start_prob_per_min {
            let dur = regime.duration.sample(&mut self.rng).max(1.0) as u32;
            self.regime_active_until[k] = Some(frame + dur);
            regime.hazard_multiplier
        } else {
            0.0
        }
    }

    /// Run until `max_frame` ticks elapse or every train is done.
    pub fn run_until(&mut self, max_frame: u32) {
        while self.frame < max_frame && !self.all_done() {
            self.tick();
        }
    }

    /// Run to the scenario's configured `max_frame`.
    pub fn run(&mut self) {
        self.run_until(self.params.max_frame);
    }

    // -- internals ----------------------------------------------------------

    fn spawn(&mut self, id: TrainId) {
        let (first, start) = {
            let t = &self.trains[id];
            (t.route[0], t.start)
        };
        let pos = self.network.station_pos(start).unwrap_or(Vec2::ZERO);
        let v_max = self.network.tracks.get(first).map(|t| t.v_max).unwrap_or(0);
        if let Some(tr) = self.network.tracks.get_mut(first) {
            tr.on_track.push(id);
        }
        let t = &mut self.trains[id];
        t.state = TrainState::Running;
        t.frames_of_existence = 0;
        t.current_track = Some(first);
        t.track_iteration = 0;
        t.reversor = false;
        t.progress_km = 0.0;
        t.entry_station = Some(start);
        t.v_max = v_max;
        t.pos = pos;
        t.pos_prev = pos;
    }

    fn step_train(&mut self, id: TrainId) {
        let (delay, foe, tc) = {
            let t = &mut self.trains[id];
            t.pos_prev = t.pos;
            t.frames_of_existence += 1;
            (
                t.current_delay,
                t.frames_of_existence,
                t.anticipated_travel_time,
            )
        };

        // Cancellation: accumulated delay beyond the threshold.
        if foe - tc as i32 > self.params.cancel_delay_threshold {
            self.cancel(id);
            return;
        }

        // Waiting out a delay: time passes but the train does not move.
        if delay > 0 {
            self.trains[id].current_delay -= 1;
            return;
        }

        self.move_train(id);
    }

    fn move_train(&mut self, id: TrainId) {
        let step = {
            let t = &self.trains[id];
            t.v_max as f64 / 60.0
        };
        self.trains[id].progress_km += step;

        loop {
            let (cur, entry, idx, reversor, last, trips) = {
                let t = &self.trains[id];
                (
                    t.current_track.expect("running train has a track"),
                    t.entry_station.expect("running train has an entry station"),
                    t.track_iteration,
                    t.reversor,
                    t.route.len() - 1,
                    t.trips_remaining,
                )
            };
            let len = self.network.track_length(cur).unwrap_or(f64::INFINITY);
            if self.trains[id].progress_km < len {
                break;
            }

            // Arrived at the far endpoint of the current track.
            let exit = self
                .network
                .tracks
                .get(cur)
                .and_then(|tr| tr.other(entry))
                .expect("entry is an endpoint");
            if let Some(tr) = self.network.tracks.get_mut(cur) {
                tr.on_track.retain(|&x| x != id);
            }
            let carry = self.trains[id].progress_km - len;

            match next_leg(idx, reversor, last, trips) {
                Some((nidx, nrev, turned)) => {
                    let ntrack = self.trains[id].route[nidx];
                    let nvmax = self
                        .network
                        .tracks
                        .get(ntrack)
                        .map(|t| t.v_max)
                        .unwrap_or(0);
                    if let Some(tr) = self.network.tracks.get_mut(ntrack) {
                        tr.on_track.push(id);
                    }
                    let t = &mut self.trains[id];
                    if turned {
                        t.trips_remaining = t.trips_remaining.saturating_sub(1);
                    }
                    t.track_iteration = nidx;
                    t.reversor = nrev;
                    t.current_track = Some(ntrack);
                    t.entry_station = Some(exit);
                    t.progress_km = carry;
                    t.v_max = nvmax;
                }
                None => {
                    let exit_pos = self.network.station_pos(exit).unwrap_or(Vec2::ZERO);
                    self.finish(id, exit_pos);
                    return;
                }
            }
        }

        self.update_pos(id);
    }

    fn update_pos(&mut self, id: TrainId) {
        let (cur, entry, progress) = {
            let t = &self.trains[id];
            (t.current_track, t.entry_station, t.progress_km)
        };
        let (Some(cur), Some(entry)) = (cur, entry) else {
            return;
        };
        let Some(exit) = self.network.tracks.get(cur).and_then(|tr| tr.other(entry)) else {
            return;
        };
        let ep = self.network.station_pos(entry).unwrap_or(Vec2::ZERO);
        let xp = self.network.station_pos(exit).unwrap_or(ep);
        let len = self.network.track_length(cur).unwrap_or(1.0).max(1e-9);
        let frac = (progress / len).clamp(0.0, 1.0);
        self.trains[id].pos = ep.lerp(xp, frac);
    }

    fn finish(&mut self, id: TrainId, pos: Vec2) {
        let (desig, total) = {
            let t = &mut self.trains[id];
            t.state = TrainState::Finished;
            t.pos = pos;
            t.current_track = None;
            (t.designation.clone(), t.total_delay())
        };
        let frame = self.frame;
        self.stats.record_finish(id, &desig, total, frame);

        // Close the train-graph line at the destination (full route length).
        if self.record_trajectories {
            let total_len: f64 = self
                .trains
                .get(id)
                .map(|t| {
                    t.route
                        .iter()
                        .map(|&tid| self.network.track_length(tid).unwrap_or(0.0))
                        .sum()
                })
                .unwrap_or(0.0);
            self.trajectories
                .entry(id)
                .or_default()
                .push((frame, total_len as f32));
        }
    }

    fn cancel(&mut self, id: TrainId) {
        let (cur, desig, total) = {
            let t = &self.trains[id];
            (t.current_track, t.designation.clone(), t.total_delay())
        };
        if let Some(c) = cur {
            if let Some(tr) = self.network.tracks.get_mut(c) {
                tr.on_track.retain(|&x| x != id);
            }
        }
        let t = &mut self.trains[id];
        t.state = TrainState::Cancelled;
        t.current_track = None;
        self.stats.record_cancel(id, &desig, total);
    }

    /// Running trains that currently carry no delay (delay agents target these).
    fn eligible_trains(&self) -> Vec<TrainId> {
        self.trains
            .iter()
            .filter(|(_, t)| t.state == TrainState::Running && t.current_delay == 0)
            .map(|(id, _)| id)
            .collect()
    }

    fn is_eligible(&self, id: TrainId) -> bool {
        self.trains
            .get(id)
            .is_some_and(|t| t.state == TrainState::Running && t.current_delay == 0)
    }

    /// Uniformly pick one eligible train (one RNG draw), or `None` if none.
    fn pick_eligible_train(&mut self) -> Option<TrainId> {
        let candidates = self.eligible_trains();
        if candidates.is_empty() {
            return None;
        }
        Some(candidates[self.rng.gen_range(0..candidates.len())])
    }

    /// Apply delay type `k` to `hit` and its followers on the same track. The
    /// primary magnitude is sampled once; the cascade propagates fractions of
    /// that single draw.
    fn apply_delay(&mut self, k: usize, hit: TrainId) {
        let Some(track) = self.trains[hit].current_track else {
            return;
        };
        let on: Vec<TrainId> = match self.network.tracks.get(track) {
            Some(tr) => tr.on_track.clone(),
            None => return,
        };
        let Some(idx) = on.iter().position(|&x| x == hit) else {
            return;
        };
        let double = self
            .network
            .tracks
            .get(track)
            .map(|t| t.double_track)
            .unwrap_or(true);

        let dt = self.delay_types[k].clone();
        let hit_tc = self.trains[hit].anticipated_travel_time as f64;
        let base_raw = dt.impact.base_raw_sampled(hit_tc, double, &mut self.rng);
        let last = dt.propagation.last_until() as usize;
        let frame = self.frame;

        for (i, &tid) in on[idx..].iter().take(last + 1).enumerate() {
            let minutes = if i == 0 {
                dt.impact.rounding.apply(base_raw)
            } else {
                match dt.propagation.stage_for(i as u32) {
                    Some(stage) => dt.impact.rounding.apply(stage.formula.eval(base_raw)),
                    None => continue,
                }
            };
            if minutes > 0 {
                if let Some(t) = self.trains.get_mut(tid) {
                    t.current_delay = t.current_delay.saturating_add(minutes as u32);
                }
                self.stats.record_event(frame, &dt.code, tid, minutes, i);
            }
        }
    }
}

/// Compute the next leg of a journey.
///
/// Returns `(new_track_index, new_reversor, turned_around)` or `None` when the
/// journey (including all back-and-forth trips) is complete. A turnaround keeps
/// the same track index but flips direction, re-entering the end track from the
/// far station.
fn next_leg(
    idx: usize,
    reversor: bool,
    last: usize,
    trips_remaining: u32,
) -> Option<(usize, bool, bool)> {
    if !reversor {
        if idx < last {
            Some((idx + 1, false, false))
        } else if trips_remaining > 0 {
            Some((idx, true, true))
        } else {
            None
        }
    } else if idx > 0 {
        Some((idx - 1, true, false))
    } else if trips_remaining > 0 {
        Some((idx, false, true))
    } else {
        None
    }
}

/// A wall-clock-driven clock that advances a [`Simulation`] in fixed steps and
/// reports the interpolation fraction so the GUI can render smoothly between
/// ticks. Lives here so the CLI and GUI share identical stepping semantics.
#[derive(Clone, Debug)]
pub struct SimClock {
    accumulator: f64,
    frame_dur_secs: f64,
    pub speed: f32,
    pub paused: bool,
}

impl SimClock {
    /// `frame_dur_secs` is the real-time duration of one tick at 1× speed.
    pub fn new(frame_dur_secs: f64) -> Self {
        SimClock {
            accumulator: 0.0,
            frame_dur_secs,
            speed: 1.0,
            paused: false,
        }
    }

    /// Advance by `real_dt` seconds, ticking the simulation as needed. Returns
    /// the interpolation fraction in `[0, 1)` for rendering between ticks.
    pub fn advance(&mut self, sim: &mut Simulation, real_dt: f64) -> f64 {
        if self.paused {
            return 0.0;
        }
        self.accumulator += real_dt * self.speed as f64;
        let dur = self.frame_dur_secs.max(1e-6);
        while self.accumulator >= dur && !sim.all_done() {
            sim.tick();
            self.accumulator -= dur;
        }
        (self.accumulator / dur).clamp(0.0, 1.0)
    }

    /// Advance exactly one tick (manual stepping).
    pub fn step_once(&mut self, sim: &mut Simulation) {
        self.accumulator = 0.0;
        sim.tick();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        DelayFormula, ImpactSpec, PropagationSpec, Rounding, Stage, StageFormula, TriggerSpec,
    };
    use crate::scenario::{EngineMode, Meta};

    fn tiny_scenario(seed: u64) -> Scenario {
        let mut network = Network::new();
        let a = network.add_station("A", Vec2::new(0.0, 0.0));
        let b = network.add_station("B", Vec2::new(60.0, 0.0)); // 60 km
        let track = network.add_track(a, b, 60, false); // v=60 → Tc = 60 min
        let mut trains: SlotMap<TrainId, Train> = SlotMap::with_key();
        for i in 0..4u32 {
            trains.insert(Train::initial(
                format!("T{i}"),
                a,
                vec![track],
                i, // staggered start frames
                0,
                Vec2::new(0.0, 0.0),
                60,
                60,
            ));
        }
        let al = DelayType {
            code: "AL".to_string(),
            name: "Awaria lokomotywy".to_string(),
            // min/rate = 1.0 → fires every tick, exercising propagation.
            trigger: TriggerSpec::Bernoulli {
                min_prob: 1.0,
                max_prob: 1.0,
                rate: 1.0,
            },
            impact: ImpactSpec {
                base: DelayFormula::FracOfTc { num: 0.5 },
                rounding: Rounding::Ceil,
            },
            propagation: PropagationSpec {
                stages: vec![Stage {
                    until: 3,
                    formula: StageFormula::FracOfImpact { value: 0.142857 },
                }],
            },
            regime: None,
        };
        Scenario {
            meta: Meta::default(),
            network,
            trains,
            delay_types: vec![al],
            params: SimParams {
                seed,
                max_frame: 1000,
                mode: EngineMode::DataDriven,
                ..Default::default()
            },
        }
    }

    #[test]
    fn run_is_deterministic_for_same_seed() {
        let mut a = Simulation::new(tiny_scenario(99));
        let mut b = Simulation::new(tiny_scenario(99));
        a.run();
        b.run();
        assert_eq!(a.frame, b.frame);
        assert_eq!(a.stats.events.len(), b.stats.events.len());
        assert_eq!(a.stats.finished(), b.stats.finished());
        assert_eq!(
            a.stats.mean_significant_delay(),
            b.stats.mean_significant_delay()
        );
    }

    #[test]
    fn different_seeds_can_diverge() {
        let mut a = Simulation::new(tiny_scenario(1));
        let mut b = Simulation::new(tiny_scenario(2));
        a.run();
        b.run();
        // Both runs must terminate; with a constant trigger they accumulate
        // delay events, and the seeds drive which train is hit.
        assert!(a.all_done() && b.all_done());
        assert!(!a.stats.events.is_empty());
    }

    fn stochastic_scenario(seed: u64) -> Scenario {
        use crate::dist::Distribution;
        use crate::model::RegimeSpec;

        let mut network = Network::new();
        let a = network.add_station("A", Vec2::new(0.0, 0.0));
        let b = network.add_station("B", Vec2::new(120.0, 0.0)); // 120 km
        let track = network.add_track(a, b, 60, false); // Tc = 120 min
        let mut trains: SlotMap<TrainId, Train> = SlotMap::with_key();
        for i in 0..5u32 {
            trains.insert(Train::initial(
                format!("T{i}"),
                a,
                vec![track],
                i * 2,
                0,
                Vec2::new(0.0, 0.0),
                60,
                120,
            ));
        }
        let weather = DelayType {
            code: "ZWA".to_string(),
            name: "Pogoda".to_string(),
            trigger: TriggerSpec::PerTrainMinute { rate: 0.05 },
            impact: ImpactSpec {
                base: DelayFormula::Sample {
                    distribution: Distribution::Lognormal {
                        mu: 2.5,
                        sigma: 0.7,
                    },
                },
                rounding: Rounding::Ceil,
            },
            propagation: PropagationSpec {
                stages: vec![Stage {
                    until: 2,
                    formula: StageFormula::Const { value: 1 },
                }],
            },
            regime: Some(RegimeSpec {
                start_prob_per_min: 0.02,
                duration: Distribution::Exponential { mean: 60.0 },
                hazard_multiplier: 1.0,
            }),
        };
        Scenario {
            meta: Meta::default(),
            network,
            trains,
            delay_types: vec![weather],
            params: SimParams {
                seed,
                max_frame: 2000,
                mode: EngineMode::DataDriven,
                ..Default::default()
            },
        }
    }

    #[test]
    fn stochastic_run_is_deterministic() {
        let mut a = Simulation::new(stochastic_scenario(2024));
        let mut b = Simulation::new(stochastic_scenario(2024));
        a.run();
        b.run();
        assert!(a.all_done() && b.all_done());
        assert_eq!(a.stats.events.len(), b.stats.events.len());
        assert_eq!(
            a.stats.significant_delays(),
            b.stats.significant_delays(),
            "same seed must reproduce the sampled delays exactly"
        );
    }

    #[test]
    fn trajectories_are_recorded_and_advance() {
        let mut scn = tiny_scenario(7);
        scn.delay_types.clear();
        let mut sim = Simulation::new(scn);
        sim.record_trajectories = true;
        sim.run();
        assert!(!sim.trajectories.is_empty());
        for points in sim.trajectories.values() {
            assert!(points.len() >= 2);
            // Distance is non-decreasing along a one-way route.
            for w in points.windows(2) {
                assert!(w[1].1 >= w[0].1 - 1e-3, "distance went backwards");
            }
            // The line ends at (or very near) the full 60 km route.
            assert!(points.last().unwrap().1 >= 59.0);
        }
    }

    #[test]
    fn trains_eventually_finish() {
        // Without any delay type, all trains reach their destination.
        let mut scn = tiny_scenario(7);
        scn.delay_types.clear();
        let mut sim = Simulation::new(scn);
        sim.run();
        assert!(sim.all_done());
        assert_eq!(sim.stats.finished(), 4);
        assert_eq!(sim.stats.cancelled(), 0);
        // 60 km at 60 km/h = 60 min travel, no delay.
        for o in sim.stats.outcomes.values() {
            assert_eq!(o.total_delay, 0);
        }
    }
}
