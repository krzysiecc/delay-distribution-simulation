//! The rail network: a graph whose vertices are [`Station`]s and whose edges are
//! [`Track`]s. Trains travel along predefined routes (lists of tracks), so no
//! pathfinding is required — `slotmap` storage gives us stable ids for the editor
//! instead of `petgraph`'s algorithm machinery.

use slotmap::SlotMap;
use std::collections::HashSet;

use crate::geom::Vec2;
use crate::ids::{StationId, TrackId, TrainId};

/// A network vertex.
#[derive(Clone, Debug)]
pub struct Station {
    pub name: String,
    pub pos: Vec2,
}

/// A network edge between two stations.
///
/// `double_track` distinguishes single- vs double-track lines (rendered, and
/// used by delay types such as WCZ which double their impact on single track).
/// `on_track` lists the trains currently occupying the edge, in registration
/// order — this drives cascade propagation of delays to following trains.
#[derive(Clone, Debug)]
pub struct Track {
    pub a: StationId,
    pub b: StationId,
    pub v_max: u32,
    pub double_track: bool,
    pub on_track: Vec<TrainId>,
}

impl Track {
    /// The endpoint opposite `s`, or `None` if `s` is not an endpoint of this track.
    pub fn other(&self, s: StationId) -> Option<StationId> {
        if s == self.a {
            Some(self.b)
        } else if s == self.b {
            Some(self.a)
        } else {
            None
        }
    }

    pub fn has_endpoint(&self, s: StationId) -> bool {
        s == self.a || s == self.b
    }
}

/// The full graph: stations and tracks.
#[derive(Clone, Debug, Default)]
pub struct Network {
    pub stations: SlotMap<StationId, Station>,
    pub tracks: SlotMap<TrackId, Track>,
}

impl Network {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_station(&mut self, name: impl Into<String>, pos: Vec2) -> StationId {
        self.stations.insert(Station {
            name: name.into(),
            pos,
        })
    }

    pub fn add_track(
        &mut self,
        a: StationId,
        b: StationId,
        v_max: u32,
        double_track: bool,
    ) -> TrackId {
        self.tracks.insert(Track {
            a,
            b,
            v_max,
            double_track,
            on_track: Vec::new(),
        })
    }

    pub fn station_pos(&self, id: StationId) -> Option<Vec2> {
        self.stations.get(id).map(|s| s.pos)
    }

    /// Euclidean length of a track in canvas units (treated as kilometres).
    pub fn track_length(&self, id: TrackId) -> Option<f64> {
        let t = self.tracks.get(id)?;
        let pa = self.stations.get(t.a)?.pos;
        let pb = self.stations.get(t.b)?.pos;
        Some(pa.distance(pb))
    }

    /// `true` if every station is incident to at least one track (the README's
    /// "graf spójny" requirement forbids isolated vertices).
    pub fn has_no_isolated_stations(&self) -> bool {
        if self.stations.is_empty() {
            return true;
        }
        let mut incident: HashSet<StationId> = HashSet::new();
        for (_, t) in &self.tracks {
            incident.insert(t.a);
            incident.insert(t.b);
        }
        self.stations.keys().all(|k| incident.contains(&k))
    }

    /// Stations with no incident track, for editor validation feedback.
    pub fn isolated_stations(&self) -> Vec<StationId> {
        let mut incident: HashSet<StationId> = HashSet::new();
        for (_, t) in &self.tracks {
            incident.insert(t.a);
            incident.insert(t.b);
        }
        self.stations
            .keys()
            .filter(|k| !incident.contains(k))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_detection() {
        let mut net = Network::new();
        let a = net.add_station("A", Vec2::new(0.0, 0.0));
        let b = net.add_station("B", Vec2::new(10.0, 0.0));
        let _isolated = net.add_station("C", Vec2::new(5.0, 5.0));
        net.add_track(a, b, 100, false);
        assert!(!net.has_no_isolated_stations());
        assert_eq!(net.isolated_stations().len(), 1);
    }

    #[test]
    fn track_length_is_euclidean() {
        let mut net = Network::new();
        let a = net.add_station("A", Vec2::new(0.0, 0.0));
        let b = net.add_station("B", Vec2::new(3.0, 4.0));
        let t = net.add_track(a, b, 100, true);
        assert_eq!(net.track_length(t), Some(5.0));
    }
}
