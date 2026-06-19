//! `dds-core` — headless domain model and simulation engine for the
//! Delay Distribution Simulation (DDS).
//!
//! This crate is intentionally free of any GUI, file-IO or threading concerns.
//! It exposes pure, deterministic building blocks that are driven either by the
//! GUI (`dds-app`, one simulation) or the CLI (`dds-cli`, many simulations in
//! parallel). All randomness flows through a single seedable [`rand::rngs::StdRng`]
//! so that `(seed, scenario, mode)` reproduces a run bit-for-bit.

pub mod dist;
pub mod error;
pub mod geom;
pub mod ids;
pub mod model;
pub mod scenario;
pub mod sim;
pub mod stats;
pub mod train_graph;

pub use dist::Distribution;
pub use error::CoreError;
pub use geom::Vec2;
pub use ids::{StationId, TrackId, TrainId};
pub use model::{
    DelayFormula, DelayType, ImpactSpec, Network, PropagationSpec, RegimeSpec, Rounding, Stage,
    StageFormula, Station, Track, Train, TrainState, TriggerSpec,
};
pub use scenario::{EngineMode, Meta, Scenario, SimParams};
pub use sim::{SimClock, Simulation};
pub use stats::{percentile_sorted, DelayEvent, StatsCollector, TrainOutcome};
