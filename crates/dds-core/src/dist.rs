//! Probability distributions for sampling delay magnitudes and durations.
//!
//! Real railway delay durations are random variables with heavy right tails —
//! a few incidents cause most of the lost time. Characterising that tail
//! (P95/P99) is the whole point of an analytical tool, so magnitudes are sampled
//! from fitted distributions rather than computed from a fixed formula.
//!
//! Lognormal and Weibull/gamma are the families most cited in the rail
//! delay-modelling literature; exponential and uniform are included for
//! convenience and inter-arrival modelling.

use rand::rngs::StdRng;
use rand::Rng;
use rand_distr::{Exp, Gamma, LogNormal, Weibull};
use serde::{Deserialize, Serialize};

/// A non-negative probability distribution over minutes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Distribution {
    /// Degenerate: always `value`.
    Constant { value: f64 },
    /// Uniform on `[low, high]`.
    Uniform { low: f64, high: f64 },
    /// Exponential with the given mean (rate = 1/mean).
    Exponential { mean: f64 },
    /// Lognormal: `exp(N(mu, sigma))`. The canonical heavy-tailed delay model.
    Lognormal { mu: f64, sigma: f64 },
    /// Gamma with shape `k` and scale `theta` (mean = k·theta).
    Gamma { shape: f64, scale: f64 },
    /// Weibull with shape `k` and scale `lambda`.
    Weibull { shape: f64, scale: f64 },
}

impl Distribution {
    /// Draw a sample (clamped to be non-negative). Invalid parameters yield the
    /// distribution's mean (or zero) rather than panicking.
    pub fn sample(&self, rng: &mut StdRng) -> f64 {
        let v = match *self {
            Distribution::Constant { value } => value,
            Distribution::Uniform { low, high } => {
                let (lo, hi) = if low <= high {
                    (low, high)
                } else {
                    (high, low)
                };
                lo + rng.gen::<f64>() * (hi - lo)
            }
            Distribution::Exponential { mean } => match Exp::new(1.0 / mean.max(f64::MIN_POSITIVE))
            {
                Ok(d) if mean > 0.0 => rng.sample(d),
                _ => 0.0,
            },
            Distribution::Lognormal { mu, sigma } => {
                if sigma <= 0.0 {
                    mu.exp()
                } else {
                    LogNormal::new(mu, sigma)
                        .map(|d| rng.sample(d))
                        .unwrap_or(0.0)
                }
            }
            Distribution::Gamma { shape, scale } => {
                if shape > 0.0 && scale > 0.0 {
                    Gamma::new(shape, scale)
                        .map(|d| rng.sample(d))
                        .unwrap_or(0.0)
                } else {
                    0.0
                }
            }
            Distribution::Weibull { shape, scale } => {
                if shape > 0.0 && scale > 0.0 {
                    // rand_distr::Weibull::new(scale, shape)
                    Weibull::new(scale, shape)
                        .map(|d| rng.sample(d))
                        .unwrap_or(0.0)
                } else {
                    0.0
                }
            }
        };
        v.max(0.0)
    }

    /// Closed-form mean — used for deterministic previews (e.g. the editor curve).
    pub fn mean(&self) -> f64 {
        match *self {
            Distribution::Constant { value } => value.max(0.0),
            Distribution::Uniform { low, high } => ((low + high) / 2.0).max(0.0),
            Distribution::Exponential { mean } => mean.max(0.0),
            Distribution::Lognormal { mu, sigma } => (mu + sigma * sigma / 2.0).exp(),
            Distribution::Gamma { shape, scale } => (shape * scale).max(0.0),
            Distribution::Weibull { shape, scale } => {
                if shape > 0.0 {
                    scale * libm::tgamma(1.0 + 1.0 / shape)
                } else {
                    0.0
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn empirical_mean(d: &Distribution, n: usize, seed: u64) -> f64 {
        let mut rng = StdRng::seed_from_u64(seed);
        let sum: f64 = (0..n).map(|_| d.sample(&mut rng)).sum();
        sum / n as f64
    }

    #[test]
    fn means_match_closed_form() {
        let cases = [
            Distribution::Exponential { mean: 30.0 },
            Distribution::Lognormal {
                mu: 3.0,
                sigma: 0.5,
            },
            Distribution::Gamma {
                shape: 2.0,
                scale: 10.0,
            },
            Distribution::Weibull {
                shape: 1.5,
                scale: 20.0,
            },
            Distribution::Uniform {
                low: 5.0,
                high: 15.0,
            },
        ];
        for d in cases {
            let emp = empirical_mean(&d, 200_000, 42);
            let theo = d.mean();
            assert!(
                (emp - theo).abs() / theo < 0.05,
                "{d:?}: empirical {emp:.2} vs closed-form {theo:.2}"
            );
        }
    }

    #[test]
    fn samples_are_non_negative_and_deterministic() {
        let d = Distribution::Lognormal {
            mu: 2.0,
            sigma: 1.0,
        };
        let mut a = StdRng::seed_from_u64(1);
        let mut b = StdRng::seed_from_u64(1);
        for _ in 0..1000 {
            let x = d.sample(&mut a);
            assert!(x >= 0.0);
            assert_eq!(x, d.sample(&mut b));
        }
    }
}
