//! Scenario file format and runtime builder.
//!
//! A scenario file (`*.dds.toml` by default, JSON also supported) is a stable,
//! human-editable contract describing a map, its trains, the delay types and the
//! simulation parameters. [`load`]/[`save`] handle IO; [`build`] resolves the
//! string-id DTOs into a [`dds_core::Scenario`] with `slotmap` keys, validating
//! references and graph connectivity along the way.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use slotmap::SlotMap;
use thiserror::Error;

use dds_core::ids::{StationId, TrackId, TrainId};
use dds_core::model::{DelayType, Network, Train};
use dds_core::{EngineMode, Meta, Scenario, SimParams, Vec2};

pub const CURRENT_SCHEMA_VERSION: &str = "1.0.0";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum ScenarioError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML parse error: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("unknown file format (expected .toml or .json): {0}")]
    UnknownFormat(String),
}

fn invalid(msg: impl Into<String>) -> ScenarioError {
    ScenarioError::Validation(msg.into())
}

// ---------------------------------------------------------------------------
// File DTOs (string ids, stable on-disk contract)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenarioFile {
    pub schema_version: String,
    #[serde(default)]
    pub meta: MetaDef,
    #[serde(default)]
    pub simulation: SimulationDef,
    #[serde(default, rename = "station")]
    pub stations: Vec<StationDef>,
    #[serde(default, rename = "track")]
    pub tracks: Vec<TrackDef>,
    #[serde(default, rename = "route")]
    pub routes: Vec<RouteDef>,
    #[serde(default, rename = "train")]
    pub trains: Vec<TrainDef>,
    #[serde(default, rename = "delay_type")]
    pub delay_types: Vec<DelayType>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetaDef {
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_canvas")]
    pub canvas: CanvasDef,
}

impl Default for MetaDef {
    fn default() -> Self {
        MetaDef {
            name: String::new(),
            canvas: default_canvas(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasDef {
    pub w: f64,
    pub h: f64,
}

fn default_canvas() -> CanvasDef {
    CanvasDef {
        w: 1000.0,
        h: 500.0,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimulationDef {
    pub seed: u64,
    pub tick_minutes: u32,
    pub independent_events_rate: f64,
    pub cancel_delay_threshold: i32,
    pub min_stat_delay: u32,
    pub max_frame: u32,
    pub mode: EngineMode,
}

impl Default for SimulationDef {
    fn default() -> Self {
        let p = SimParams::default();
        SimulationDef {
            seed: p.seed,
            tick_minutes: p.tick_minutes,
            independent_events_rate: p.independent_events_rate,
            cancel_delay_threshold: p.cancel_delay_threshold,
            min_stat_delay: p.min_stat_delay,
            max_frame: p.max_frame,
            mode: p.mode,
        }
    }
}

impl From<&SimulationDef> for SimParams {
    fn from(d: &SimulationDef) -> Self {
        SimParams {
            seed: d.seed,
            tick_minutes: d.tick_minutes,
            independent_events_rate: d.independent_events_rate,
            cancel_delay_threshold: d.cancel_delay_threshold,
            min_stat_delay: d.min_stat_delay,
            max_frame: d.max_frame,
            mode: d.mode,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StationDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackDef {
    pub id: String,
    pub a: String,
    pub b: String,
    pub v_max: u32,
    #[serde(default)]
    pub double_track: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteDef {
    pub id: String,
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainDef {
    #[serde(default)]
    pub designation: String,
    pub start: String,
    pub route: String,
    #[serde(default)]
    pub start_frame: u32,
    #[serde(default)]
    pub back_and_forth: u32,
}

// ---------------------------------------------------------------------------
// Format detection & IO
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Toml,
    Json,
}

fn format_for(path: &Path) -> Result<Format, ScenarioError> {
    match path.extension().and_then(|e| e.to_str()) {
        Some("toml") => Ok(Format::Toml),
        Some("json") => Ok(Format::Json),
        _ => Err(ScenarioError::UnknownFormat(path.display().to_string())),
    }
}

pub fn parse(text: &str, fmt: Format) -> Result<ScenarioFile, ScenarioError> {
    Ok(match fmt {
        Format::Toml => toml::from_str(text)?,
        Format::Json => serde_json::from_str(text)?,
    })
}

pub fn serialize(file: &ScenarioFile, fmt: Format) -> Result<String, ScenarioError> {
    Ok(match fmt {
        Format::Toml => toml::to_string_pretty(file)?,
        Format::Json => serde_json::to_string_pretty(file)?,
    })
}

pub fn load(path: &Path) -> Result<ScenarioFile, ScenarioError> {
    let text = std::fs::read_to_string(path)?;
    parse(&text, format_for(path)?)
}

pub fn save(path: &Path, file: &ScenarioFile) -> Result<(), ScenarioError> {
    std::fs::write(path, serialize(file, format_for(path)?)?)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Build: DTO -> runtime Scenario
// ---------------------------------------------------------------------------

/// Planned travel time `Tc` in minutes for a route, accounting for return trips.
fn compute_tc(network: &Network, route: &[TrackId], back_and_forth: u32) -> u32 {
    let mut minutes = 0.0_f64;
    for &tid in route {
        if let (Some(len), Some(track)) = (network.track_length(tid), network.tracks.get(tid)) {
            if track.v_max > 0 {
                minutes += len / track.v_max as f64 * 60.0;
            }
        }
    }
    (minutes * (back_and_forth as f64 + 1.0)).ceil() as u32
}

pub fn build(file: &ScenarioFile) -> Result<Scenario, ScenarioError> {
    let mut network = Network::new();

    // Stations
    let mut station_ids: HashMap<&str, StationId> = HashMap::new();
    for s in &file.stations {
        if station_ids.contains_key(s.id.as_str()) {
            return Err(invalid(format!("duplicate station id: {}", s.id)));
        }
        let name = if s.name.is_empty() {
            s.id.clone()
        } else {
            s.name.clone()
        };
        let id = network.add_station(name, Vec2::new(s.x, s.y));
        station_ids.insert(&s.id, id);
    }

    // Tracks
    let mut track_ids: HashMap<&str, TrackId> = HashMap::new();
    for t in &file.tracks {
        if track_ids.contains_key(t.id.as_str()) {
            return Err(invalid(format!("duplicate track id: {}", t.id)));
        }
        let a = *station_ids
            .get(t.a.as_str())
            .ok_or_else(|| invalid(format!("track {} references unknown station {}", t.id, t.a)))?;
        let b = *station_ids
            .get(t.b.as_str())
            .ok_or_else(|| invalid(format!("track {} references unknown station {}", t.id, t.b)))?;
        if a == b {
            return Err(invalid(format!(
                "track {} connects a station to itself",
                t.id
            )));
        }
        let id = network.add_track(a, b, t.v_max, t.double_track);
        track_ids.insert(&t.id, id);
    }

    // Routes
    let mut routes: HashMap<&str, Vec<TrackId>> = HashMap::new();
    for r in &file.routes {
        if routes.contains_key(r.id.as_str()) {
            return Err(invalid(format!("duplicate route id: {}", r.id)));
        }
        if r.tracks.is_empty() {
            return Err(invalid(format!("route {} is empty", r.id)));
        }
        let mut tracks = Vec::with_capacity(r.tracks.len());
        for tid in &r.tracks {
            let t = *track_ids.get(tid.as_str()).ok_or_else(|| {
                invalid(format!("route {} references unknown track {}", r.id, tid))
            })?;
            tracks.push(t);
        }
        routes.insert(&r.id, tracks);
    }

    // Trains
    let mut trains: SlotMap<TrainId, Train> = SlotMap::with_key();
    for (i, td) in file.trains.iter().enumerate() {
        let start = *station_ids.get(td.start.as_str()).ok_or_else(|| {
            invalid(format!(
                "train #{i} references unknown start station {}",
                td.start
            ))
        })?;
        let route = routes
            .get(td.route.as_str())
            .ok_or_else(|| invalid(format!("train #{i} references unknown route {}", td.route)))?
            .clone();

        // The start station must be an endpoint of the route's first track.
        let first = route[0];
        let first_track = network
            .tracks
            .get(first)
            .ok_or_else(|| invalid(format!("train #{i} first track missing")))?;
        if !first_track.has_endpoint(start) {
            return Err(invalid(format!(
                "train #{i} start station {} is not on the first track of route {}",
                td.start, td.route
            )));
        }

        let tc = compute_tc(&network, &route, td.back_and_forth);
        let pos = network.station_pos(start).unwrap_or(Vec2::ZERO);
        let v_max = first_track.v_max;
        let designation = if td.designation.is_empty() {
            format!("T{i:05}")
        } else {
            td.designation.clone()
        };
        trains.insert(Train::initial(
            designation,
            start,
            route,
            td.start_frame,
            td.back_and_forth,
            pos,
            v_max,
            tc,
        ));
    }

    // Delay types: unique codes.
    let mut seen_codes: HashMap<&str, ()> = HashMap::new();
    for dt in &file.delay_types {
        if seen_codes.insert(dt.code.as_str(), ()).is_some() {
            return Err(invalid(format!("duplicate delay type code: {}", dt.code)));
        }
    }

    // Graph connectivity: no isolated stations.
    let isolated = network.isolated_stations();
    if !isolated.is_empty() {
        let names: Vec<String> = isolated
            .iter()
            .filter_map(|&id| network.stations.get(id).map(|s| s.name.clone()))
            .collect();
        return Err(invalid(format!(
            "isolated station(s): {}",
            names.join(", ")
        )));
    }

    Ok(Scenario {
        meta: Meta {
            name: file.meta.name.clone(),
            canvas: (file.meta.canvas.w, file.meta.canvas.h),
        },
        network,
        trains,
        delay_types: file.delay_types.clone(),
        params: SimParams::from(&file.simulation),
    })
}

/// Convenience: load a file from disk and build it in one step.
pub fn load_and_build(path: &Path) -> Result<Scenario, ScenarioError> {
    build(&load(path)?)
}

/// Reverse of [`build`]: serialise a runtime [`Scenario`] back into a file DTO.
///
/// Station/track ids are synthesised (`S1`, `T1`, …) since the runtime model
/// drops the original string ids; routes are reconstructed by de-duplicating
/// trains' track sequences. Used by the GUI map editor to persist edits.
pub fn to_file(scn: &Scenario) -> ScenarioFile {
    let mut station_id: HashMap<StationId, String> = HashMap::new();
    let mut stations = Vec::new();
    for (i, (sid, st)) in scn.network.stations.iter().enumerate() {
        let id = format!("S{}", i + 1);
        station_id.insert(sid, id.clone());
        stations.push(StationDef {
            id,
            name: st.name.clone(),
            x: st.pos.x,
            y: st.pos.y,
        });
    }

    let mut track_id: HashMap<TrackId, String> = HashMap::new();
    let mut tracks = Vec::new();
    for (i, (tid, tr)) in scn.network.tracks.iter().enumerate() {
        let id = format!("T{}", i + 1);
        track_id.insert(tid, id.clone());
        tracks.push(TrackDef {
            id,
            a: station_id.get(&tr.a).cloned().unwrap_or_default(),
            b: station_id.get(&tr.b).cloned().unwrap_or_default(),
            v_max: tr.v_max,
            double_track: tr.double_track,
        });
    }

    let mut route_ids: HashMap<Vec<TrackId>, String> = HashMap::new();
    let mut routes = Vec::new();
    let mut trains = Vec::new();
    for t in scn.trains.values() {
        let key = t.route.clone();
        let rid = route_ids.get(&key).cloned().unwrap_or_else(|| {
            let rid = format!("R{}", route_ids.len() + 1);
            route_ids.insert(key.clone(), rid.clone());
            routes.push(RouteDef {
                id: rid.clone(),
                tracks: key
                    .iter()
                    .map(|tid| track_id.get(tid).cloned().unwrap_or_default())
                    .collect(),
            });
            rid
        });
        trains.push(TrainDef {
            designation: t.designation.clone(),
            start: station_id.get(&t.start).cloned().unwrap_or_default(),
            route: rid,
            start_frame: t.start_frame,
            back_and_forth: t.back_and_forth,
        });
    }

    ScenarioFile {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        meta: MetaDef {
            name: scn.meta.name.clone(),
            canvas: CanvasDef {
                w: scn.meta.canvas.0,
                h: scn.meta.canvas.1,
            },
        },
        simulation: SimulationDef {
            seed: scn.params.seed,
            tick_minutes: scn.params.tick_minutes,
            independent_events_rate: scn.params.independent_events_rate,
            cancel_delay_threshold: scn.params.cancel_delay_threshold,
            min_stat_delay: scn.params.min_stat_delay,
            max_frame: scn.params.max_frame,
            mode: scn.params.mode,
        },
        stations,
        tracks,
        routes,
        trains,
        delay_types: scn.delay_types.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_toml() -> &'static str {
        r#"
schema_version = "1.0.0"

[meta]
name = "Test"
canvas = { w = 1000.0, h = 500.0 }

[simulation]
seed = 7
mode = "data_driven"

[[station]]
id = "A"
name = "Alpha"
x = 100.0
y = 100.0

[[station]]
id = "B"
name = "Beta"
x = 400.0
y = 100.0

[[track]]
id = "AB"
a = "A"
b = "B"
v_max = 120
double_track = true

[[route]]
id = "R"
tracks = ["AB"]

[[train]]
designation = "KD1"
start = "A"
route = "R"
start_frame = 0

[[delay_type]]
code = "AL"
name = "Awaria lokomotywy"
trigger = { kind = "bernoulli", min_prob = 0.03, max_prob = 0.1, rate = 10.0 }
impact = { base = { kind = "frac_of_tc", num = 0.5 }, rounding = "ceil" }
propagation = { stages = [ { until = 3, formula = { kind = "frac_of_impact", value = 0.142857 } } ] }
"#
    }

    #[test]
    fn parse_and_build_toml() {
        let file = parse(sample_toml(), Format::Toml).expect("parse");
        let scn = build(&file).expect("build");
        assert_eq!(scn.network.stations.len(), 2);
        assert_eq!(scn.network.tracks.len(), 1);
        assert_eq!(scn.trains.len(), 1);
        assert_eq!(scn.delay_types.len(), 1);
        assert_eq!(scn.params.seed, 7);
        // Tc = ceil(300 / 120 * 60) = ceil(150) = 150
        let train = scn.trains.values().next().unwrap();
        assert_eq!(train.anticipated_travel_time, 150);
    }

    #[test]
    fn json_round_trip_is_identity() {
        let file = parse(sample_toml(), Format::Toml).expect("parse toml");
        let json = serialize(&file, Format::Json).expect("to json");
        let back = parse(&json, Format::Json).expect("from json");
        assert_eq!(file, back);
    }

    #[test]
    fn toml_round_trip_is_identity() {
        let file = parse(sample_toml(), Format::Toml).expect("parse toml");
        let text = serialize(&file, Format::Toml).expect("to toml");
        let back = parse(&text, Format::Toml).expect("reparse toml");
        assert_eq!(file, back);
    }

    #[test]
    fn isolated_station_is_rejected() {
        let mut file = parse(sample_toml(), Format::Toml).expect("parse");
        file.stations.push(StationDef {
            id: "C".into(),
            name: "Gamma".into(),
            x: 700.0,
            y: 100.0,
        });
        let err = build(&file).unwrap_err();
        assert!(matches!(err, ScenarioError::Validation(_)));
    }

    #[test]
    fn unknown_track_reference_is_rejected() {
        let mut file = parse(sample_toml(), Format::Toml).expect("parse");
        file.routes[0].tracks.push("NOPE".into());
        assert!(build(&file).is_err());
    }

    #[test]
    fn to_file_round_trips_through_build() {
        let file = parse(sample_toml(), Format::Toml).expect("parse");
        let scn = build(&file).expect("build");
        let regenerated = to_file(&scn);
        let scn2 = build(&regenerated).expect("rebuild from to_file");

        assert_eq!(scn.network.stations.len(), scn2.network.stations.len());
        assert_eq!(scn.network.tracks.len(), scn2.network.tracks.len());
        assert_eq!(scn.trains.len(), scn2.trains.len());
        assert_eq!(scn.delay_types, scn2.delay_types);
        // Tc is preserved because the map geometry is identical.
        let tc1: u32 = scn.trains.values().map(|t| t.anticipated_travel_time).sum();
        let tc2: u32 = scn2
            .trains
            .values()
            .map(|t| t.anticipated_travel_time)
            .sum();
        assert_eq!(tc1, tc2);
    }
}
