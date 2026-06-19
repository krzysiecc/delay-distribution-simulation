//! Data-driven delay types.
//!
//! In the original Java each delay was a hand-written subclass. Here a delay type
//! is *data*: a trigger (how often it fires), an impact (how much it delays the
//! directly affected train), and a propagation spec (how the delay cascades to
//! following trains). This makes delay types serializable, validatable and
//! editable from a form in the GUI.
//!
//! The formula grammar is deliberately **closed** (a small enum, not an
//! expression interpreter) so it can be round-tripped, validated and rendered as
//! a form without `eval`-style risk. The four built-in Java delays map onto it:
//!
//! | code | impact base                                   | stage formula            |
//! |------|-----------------------------------------------|--------------------------|
//! | AL   | `frac_of_tc 0.5`                              | `frac_of_impact 0.14/0.07` |
//! | WCZ  | `scale 2 (double_if_single_track (frac_of_tc 1))` | `frac_of_impact 0.08/0.04` |
//! | ZWA  | `frac_of_tc 1/6` (int-div rounding)           | `const 1`                |
//! | ASRK | `const 2`                                     | `const 1 / 0`            |
//!
//! Note: this evaluator uses clean `ceil(base * frac)` semantics for the
//! `DataDriven` engine mode. Bit-exact reproduction of the Java rounding quirks
//! (e.g. WCZ's `ceil(workTc*frac)*2` double rounding) lives in the parity layer
//! used by `EngineMode::ParityJava`, not here.

use rand::rngs::StdRng;
use serde::{Deserialize, Serialize};

use crate::dist::Distribution;

/// How a delay type decides whether (and how often) to fire on a given tick.
///
/// `Bernoulli`/`Poisson` are *global* (one network-wide roll per tick — the
/// original behaviour, kept for parity). The `Per*` variants are
/// **exposure-based hazards**: incidence scales with the network (number of
/// running trains, or occupied track-km), which is how rail reliability is
/// actually expressed (events per train-hour / per 10⁶ km).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TriggerSpec {
    /// Per-tick Bernoulli trial. Parity mode uses `p = min_prob / rate`
    /// (matching `Math.random() < minProbability / independentEventsRate`);
    /// data-driven mode can use the full `[min_prob, max_prob]` range.
    Bernoulli {
        min_prob: f64,
        #[serde(default)]
        max_prob: f64,
        #[serde(default = "default_rate")]
        rate: f64,
    },
    /// Poisson arrivals with mean `lambda` events per tick (global).
    Poisson { lambda: f64 },
    /// Independent per-running-train hazard: each eligible train fires with
    /// probability `1 - exp(-rate)` per minute. `rate` is events per train-minute.
    PerTrainMinute { rate: f64 },
    /// Per-train hazard proportional to the length of its current track:
    /// probability `1 - exp(-rate · track_km)` per minute. `rate` is events per
    /// train-km-minute.
    PerTrackKmMinute { rate: f64 },
}

fn default_rate() -> f64 {
    10.0
}

impl TriggerSpec {
    /// Effective per-tick fire probability for the *global* (Bernoulli/Poisson)
    /// triggers; exposure-based triggers return 0 here and are handled per-train.
    pub fn parity_probability(&self) -> f64 {
        match self {
            TriggerSpec::Bernoulli { min_prob, rate, .. } => {
                if *rate == 0.0 {
                    *min_prob
                } else {
                    min_prob / rate
                }
            }
            TriggerSpec::Poisson { lambda } => *lambda,
            TriggerSpec::PerTrainMinute { .. } | TriggerSpec::PerTrackKmMinute { .. } => 0.0,
        }
    }

    /// `true` for global (one-roll-per-tick) triggers.
    pub fn is_global(&self) -> bool {
        matches!(
            self,
            TriggerSpec::Bernoulli { .. } | TriggerSpec::Poisson { .. }
        )
    }
}

/// Rounding mode applied when turning a real-valued delay into whole minutes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rounding {
    /// Round up (the README's "zaokrąglane w górę sufitowo").
    #[default]
    Ceil,
    /// Floor, matching Java integer division (`Tc / 6`).
    IntDiv,
    /// Truncate toward zero.
    Truncate,
}

impl Rounding {
    pub fn apply(self, v: f64) -> i64 {
        match self {
            Rounding::Ceil => v.ceil() as i64,
            Rounding::IntDiv => v.floor() as i64,
            Rounding::Truncate => v.trunc() as i64,
        }
    }
}

/// A closed grammar of delay-impact formulas.
///
/// The `Sample*` variants make the magnitude a *random variable* drawn from a
/// fitted [`Distribution`] — the basis for distributional analysis (tail risk,
/// P95/P99). Deterministic variants are kept for parity and simple cases.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DelayFormula {
    /// A constant number of minutes (e.g. ASRK's fixed 2 min).
    Const { value: i64 },
    /// A fraction of the planned travel time `Tc` (e.g. AL's `0.5 * Tc`).
    FracOfTc { num: f64 },
    /// Doubles the inner value on single-track lines (WCZ).
    DoubleIfSingleTrack { inner: Box<DelayFormula> },
    /// Scales the inner value by a constant factor.
    Scale { by: f64, inner: Box<DelayFormula> },
    /// Minutes sampled from a distribution (independent of `Tc`) — e.g. a fixed
    /// repair time is lognormal regardless of route length.
    Sample { distribution: Distribution },
    /// A sampled multiplier applied to `Tc` (e.g. a lognormal fraction of the
    /// planned travel time).
    SampleTimesTc { distribution: Distribution },
}

impl DelayFormula {
    /// Deterministic mean value (for previews/aggregate reasoning). `Sample`
    /// variants return the distribution mean.
    pub fn mean(&self, tc: f64, double_track: bool) -> f64 {
        match self {
            DelayFormula::Const { value } => *value as f64,
            DelayFormula::FracOfTc { num } => tc * num,
            DelayFormula::DoubleIfSingleTrack { inner } => {
                let v = inner.mean(tc, double_track);
                if double_track {
                    v
                } else {
                    v * 2.0
                }
            }
            DelayFormula::Scale { by, inner } => inner.mean(tc, double_track) * by,
            DelayFormula::Sample { distribution } => distribution.mean(),
            DelayFormula::SampleTimesTc { distribution } => distribution.mean() * tc,
        }
    }

    /// Draw a sample of the (unrounded) magnitude in minutes. Deterministic
    /// variants ignore `rng` and equal [`DelayFormula::mean`].
    pub fn sample(&self, tc: f64, double_track: bool, rng: &mut StdRng) -> f64 {
        match self {
            DelayFormula::Const { value } => *value as f64,
            DelayFormula::FracOfTc { num } => tc * num,
            DelayFormula::DoubleIfSingleTrack { inner } => {
                let v = inner.sample(tc, double_track, rng);
                if double_track {
                    v
                } else {
                    v * 2.0
                }
            }
            DelayFormula::Scale { by, inner } => inner.sample(tc, double_track, rng) * by,
            DelayFormula::Sample { distribution } => distribution.sample(rng),
            DelayFormula::SampleTimesTc { distribution } => distribution.sample(rng) * tc,
        }
    }
}

/// Impact on the directly affected train: a base formula plus a rounding mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactSpec {
    pub base: DelayFormula,
    #[serde(default)]
    pub rounding: Rounding,
}

impl ImpactSpec {
    /// Unrounded *mean* base impact — used for previews and as the reference for
    /// fractional propagation stages in the deterministic path.
    pub fn base_raw(&self, tc: f64, double_track: bool) -> f64 {
        self.base.mean(tc, double_track)
    }

    /// Unrounded *sampled* base impact (drives the engine). Propagation fractions
    /// are applied to this single draw so the cascade follows the primary delay.
    pub fn base_raw_sampled(&self, tc: f64, double_track: bool, rng: &mut StdRng) -> f64 {
        self.base.sample(tc, double_track, rng)
    }

    /// Mean whole-minute delay for the directly affected train (`i == 0`).
    pub fn affected_delay(&self, tc: f64, double_track: bool) -> i64 {
        self.rounding.apply(self.base_raw(tc, double_track))
    }
}

/// How a propagation stage computes the delay for a following train.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StageFormula {
    /// A fraction of the affected train's (unrounded) base impact.
    FracOfImpact { value: f64 },
    /// A fixed number of minutes.
    Const { value: i64 },
}

impl StageFormula {
    pub fn eval(&self, base_raw: f64) -> f64 {
        match self {
            StageFormula::FracOfImpact { value } => base_raw * value,
            StageFormula::Const { value } => *value as f64,
        }
    }
}

/// One propagation stage: applies to following trains with index `i <= until`.
///
/// Mirrors the Java `calcStageUntil[]` / `calcStageFormula[]` pairing — e.g.
/// AL's `[3, 6]` means trains k1-3 use stage 0 and k4-6 use stage 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub until: u32,
    pub formula: StageFormula,
}

/// The cascade: a sequence of stages applied to trains queued behind the
/// affected one on the same track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PropagationSpec {
    #[serde(default)]
    pub stages: Vec<Stage>,
}

impl PropagationSpec {
    /// The furthest following-train index this propagation can reach.
    pub fn last_until(&self) -> u32 {
        self.stages.last().map(|s| s.until).unwrap_or(0)
    }

    /// Index of the stage governing following-train index `i`, if any.
    pub fn stage_for(&self, i: u32) -> Option<&Stage> {
        self.stages.iter().find(|s| i <= s.until)
    }
}

/// A disruption regime: episodic, correlated elevation of a delay type's hazard.
///
/// Models phenomena like weather, where many delays cluster network-wide for an
/// extended period instead of arriving as independent per-minute coin flips.
/// While an episode is active the trigger hazard is multiplied by
/// `hazard_multiplier`; episodes begin with probability `start_prob_per_min` and
/// last for a duration drawn from `duration`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegimeSpec {
    pub start_prob_per_min: f64,
    pub duration: Distribution,
    pub hazard_multiplier: f64,
}

/// A complete, serializable delay type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DelayType {
    pub code: String,
    pub name: String,
    pub trigger: TriggerSpec,
    pub impact: ImpactSpec,
    #[serde(default)]
    pub propagation: PropagationSpec,
    /// Optional correlated-disruption regime (e.g. weather). `None` = always-on.
    #[serde(default)]
    pub regime: Option<RegimeSpec>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// README "Przykład nr 2": AL with Tc = 120 → affected 60 min,
    /// k1-3 → 9 min (≈ 1/7), k4-6 → 5 min (≈ 1/14).
    #[test]
    fn al_readme_example() {
        let impact = ImpactSpec {
            base: DelayFormula::FracOfTc { num: 0.5 },
            rounding: Rounding::Ceil,
        };
        let base_raw = impact.base_raw(120.0, true);
        assert_eq!(impact.affected_delay(120.0, true), 60);

        let s1 = StageFormula::FracOfImpact { value: 0.142857 };
        let s2 = StageFormula::FracOfImpact { value: 0.071428 };
        assert_eq!(Rounding::Ceil.apply(s1.eval(base_raw)), 9);
        assert_eq!(Rounding::Ceil.apply(s2.eval(base_raw)), 5);
    }

    /// WCZ doubles its impact on single-track lines.
    #[test]
    fn wcz_doubles_on_single_track() {
        let base = DelayFormula::Scale {
            by: 2.0,
            inner: Box::new(DelayFormula::DoubleIfSingleTrack {
                inner: Box::new(DelayFormula::FracOfTc { num: 1.0 }),
            }),
        };
        // double track: 2 * (1 * Tc) = 2 * Tc
        assert_eq!(base.mean(100.0, true), 200.0);
        // single track: 2 * (2 * Tc) = 4 * Tc
        assert_eq!(base.mean(100.0, false), 400.0);
    }

    /// ZWA uses integer-division (floor) rounding: floor(Tc/6).
    #[test]
    fn zwa_int_div_rounding() {
        let impact = ImpactSpec {
            base: DelayFormula::FracOfTc { num: 1.0 / 6.0 },
            rounding: Rounding::IntDiv,
        };
        assert_eq!(impact.affected_delay(100.0, true), 16); // floor(16.66)
    }

    #[test]
    fn stage_selection_matches_until_bounds() {
        let prop = PropagationSpec {
            stages: vec![
                Stage {
                    until: 3,
                    formula: StageFormula::FracOfImpact { value: 0.5 },
                },
                Stage {
                    until: 6,
                    formula: StageFormula::FracOfImpact { value: 0.25 },
                },
            ],
        };
        assert_eq!(prop.last_until(), 6);
        assert!(prop.stage_for(1).is_some());
        assert_eq!(prop.stage_for(4).unwrap().until, 6);
        assert!(prop.stage_for(7).is_none());
    }
}
