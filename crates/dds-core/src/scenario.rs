//! The built, validated runtime world handed to the simulation engine.
//!
//! This is distinct from the on-disk file format (`dds-scenario`): here ids are
//! resolved to `slotmap` keys and travel times are pre-computed.

use slotmap::SlotMap;

use crate::ids::TrainId;
use crate::model::{DelayType, Network, Train};

/// Which set of semantics the engine runs with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineMode {
    /// Bit-faithful reproduction of the original Java behaviour (RNG order,
    /// `min/rate` probability, integer division, strict stage bounds). Used for
    /// the parity test suite.
    ParityJava,
    /// Clean data-driven semantics with full probability distributions. Default
    /// for the GUI and new scenarios.
    #[default]
    DataDriven,
}

/// Tunable simulation parameters (the README's global constants, made explicit).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SimParams {
    /// Seed for the single `StdRng` driving the whole run.
    pub seed: u64,
    /// Minutes of simulated time per tick (canonical value: 1).
    pub tick_minutes: u32,
    /// Divisor applied to delay probabilities (`independentEventsRate`, 10).
    pub independent_events_rate: f64,
    /// A train is cancelled once total delay exceeds this many minutes (500).
    pub cancel_delay_threshold: i32,
    /// Delays below this many minutes are logged but excluded from aggregates
    /// (UTK 5-minute rule).
    pub min_stat_delay: u32,
    /// Hard stop for a run, in ticks (4000 in the original).
    pub max_frame: u32,
    pub mode: EngineMode,
}

impl Default for SimParams {
    fn default() -> Self {
        SimParams {
            seed: 42,
            tick_minutes: 1,
            independent_events_rate: 10.0,
            cancel_delay_threshold: 500,
            min_stat_delay: 5,
            max_frame: 4000,
            mode: EngineMode::DataDriven,
        }
    }
}

/// Descriptive metadata about a scenario.
#[derive(Clone, Debug)]
pub struct Meta {
    pub name: String,
    /// Editor canvas size `(width, height)` in world units.
    pub canvas: (f64, f64),
}

impl Default for Meta {
    fn default() -> Self {
        Meta {
            name: String::new(),
            canvas: (1000.0, 500.0),
        }
    }
}

/// A fully resolved scenario ready to be turned into a running simulation.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub meta: Meta,
    pub network: Network,
    pub trains: SlotMap<TrainId, Train>,
    pub delay_types: Vec<DelayType>,
    pub params: SimParams,
}
