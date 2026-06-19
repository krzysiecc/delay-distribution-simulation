//! The train agent: a vehicle moving along a route of tracks, accumulating delay.

use crate::geom::Vec2;
use crate::ids::{StationId, TrackId};

/// Lifecycle of a train during a simulation run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainState {
    /// Not yet spawned (current frame < `start_frame`).
    NotStarted,
    /// Actively travelling.
    Running,
    /// Reached its final destination.
    Finished,
    /// Cancelled because accumulated delay exceeded the threshold.
    Cancelled,
}

/// A train and its runtime state.
///
/// Fields above the divider are immutable scenario inputs; fields below are
/// mutated by the simulation each tick. `pos_prev`/`pos` bracket one tick so the
/// renderer can interpolate smoothly between fixed simulation steps.
#[derive(Clone, Debug)]
pub struct Train {
    // --- scenario inputs ---
    pub designation: String,
    pub start: StationId,
    pub route: Vec<TrackId>,
    pub start_frame: u32,
    /// Number of return trips beyond the initial one (0 = one-way).
    pub back_and_forth: u32,

    // --- runtime state ---
    pub state: TrainState,
    pub pos: Vec2,
    pub pos_prev: Vec2,
    /// Max speed of the *current* track (km/h); 0 before the train starts.
    pub v_max: u32,
    /// Elapsed travel minutes (one increment per tick once running).
    pub frames_of_existence: i32,
    /// Planned total travel time `Tc` in minutes (computed from the route).
    pub anticipated_travel_time: u32,
    /// Remaining minutes the train must wait before it can move again.
    pub current_delay: u32,
    /// Index into `route` of the track currently being traversed.
    pub track_iteration: usize,
    pub current_track: Option<TrackId>,
    /// Direction of route iteration for back-and-forth trips.
    pub reversor: bool,
    /// Station the train entered the current track from (defines travel direction
    /// along the edge).
    pub entry_station: Option<StationId>,
    /// Distance covered along the current track, in kilometres.
    pub progress_km: f64,
    /// Remaining turnarounds (decrements once per route end reached).
    pub trips_remaining: u32,
}

impl Train {
    /// Build a train in its pre-spawn state, positioned at its start station.
    #[allow(clippy::too_many_arguments)]
    pub fn initial(
        designation: String,
        start: StationId,
        route: Vec<TrackId>,
        start_frame: u32,
        back_and_forth: u32,
        pos: Vec2,
        v_max: u32,
        tc: u32,
    ) -> Self {
        let current_track = route.first().copied();
        Train {
            designation,
            start,
            route,
            start_frame,
            back_and_forth,
            state: TrainState::NotStarted,
            pos,
            pos_prev: pos,
            v_max,
            frames_of_existence: 0,
            anticipated_travel_time: tc,
            current_delay: 0,
            track_iteration: 0,
            current_track,
            reversor: false,
            entry_station: None,
            progress_km: 0.0,
            trips_remaining: back_and_forth,
        }
    }

    /// Total realised delay so far (realised travel time minus planned `Tc`).
    pub fn total_delay(&self) -> i32 {
        self.frames_of_existence - self.anticipated_travel_time as i32
    }

    pub fn is_active(&self) -> bool {
        self.state == TrainState::Running
    }
}
