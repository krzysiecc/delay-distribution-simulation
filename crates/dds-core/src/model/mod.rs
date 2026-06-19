//! Domain model: the rail network, trains, and data-driven delay types.

mod delay;
mod network;
mod train;

pub use delay::{
    DelayFormula, DelayType, ImpactSpec, PropagationSpec, RegimeSpec, Rounding, Stage,
    StageFormula, TriggerSpec,
};
pub use network::{Network, Station, Track};
pub use train::{Train, TrainState};
