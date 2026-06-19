//! Stable, generational identifiers for graph entities.
//!
//! Using `slotmap` keys (rather than plain indices) means an id stays valid and
//! unambiguous even as the user adds and removes stations/tracks/trains in the
//! map editor — a deleted slot's key will never silently alias a new entity.

use slotmap::new_key_type;

new_key_type! {
    /// Identifies a [`crate::model::Station`] within a [`crate::model::Network`].
    pub struct StationId;
    /// Identifies a [`crate::model::Track`] within a [`crate::model::Network`].
    pub struct TrackId;
    /// Identifies a [`crate::model::Train`] within a running simulation.
    pub struct TrainId;
}
