//! Time–distance train-graph data and SVG export (PKP PLK "wykres ruchu").
//!
//! GUI-independent: corridor derivation and an SVG renderer the CLI and the egui
//! app both build on. Time on X, distance along a corridor on Y, stations as
//! horizontal lines, each train a sloped polyline.

use std::fmt::Write;

use crate::ids::{StationId, TrackId, TrainId};
use crate::model::Network;
use crate::sim::Simulation;

/// A distinct route shared by a group of trains (one diagram per corridor).
pub struct Corridor {
    pub stations: Vec<(StationId, f64)>,
    pub total_len: f64,
    pub trains: Vec<TrainId>,
    pub label: String,
}

/// Group the simulation's trains into corridors by `(start station, route)`.
pub fn corridors(sim: &Simulation) -> Vec<Corridor> {
    let mut groups: Vec<(StationId, Vec<TrackId>, Vec<TrainId>)> = Vec::new();
    for (id, t) in &sim.trains {
        if t.route.is_empty() {
            continue;
        }
        match groups
            .iter_mut()
            .find(|(s, r, _)| *s == t.start && *r == t.route)
        {
            Some(g) => g.2.push(id),
            None => groups.push((t.start, t.route.clone(), vec![id])),
        }
    }
    groups
        .into_iter()
        .map(|(start, route, trains)| {
            let stations = station_chain(&sim.network, start, &route);
            let total_len = stations.last().map(|(_, d)| *d).unwrap_or(0.0);
            let label = corridor_label(&sim.network, &stations);
            Corridor {
                stations,
                total_len,
                trains,
                label,
            }
        })
        .collect()
}

fn station_chain(net: &Network, start: StationId, route: &[TrackId]) -> Vec<(StationId, f64)> {
    let mut out = vec![(start, 0.0)];
    let mut cur = start;
    let mut cum = 0.0;
    for &tid in route {
        let Some(tr) = net.tracks.get(tid) else { break };
        let Some(next) = tr.other(cur) else { break };
        cum += net.track_length(tid).unwrap_or(0.0);
        out.push((next, cum));
        cur = next;
    }
    out
}

fn corridor_label(net: &Network, stations: &[(StationId, f64)]) -> String {
    let name = |id: StationId| {
        net.stations
            .get(id)
            .map(|s| s.name.clone())
            .unwrap_or_default()
    };
    match (stations.first(), stations.last()) {
        (Some((a, _)), Some((b, _))) => format!("{} → {}", name(*a), name(*b)),
        _ => "—".to_string(),
    }
}

/// Stable per-train colour (hex), matching the GUI palette order.
pub const PALETTE: [&str; 6] = [
    "#c82828", "#285ac8", "#1e8c3c", "#be6e14", "#8c32b4", "#149696",
];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Render the train graph for `corridor` to a standalone SVG document.
pub fn to_svg(sim: &Simulation, corridor: &Corridor, width: f64, height: f64) -> String {
    let (left, bottom, top, right) = (110.0, 30.0, 18.0, 20.0);
    let (px0, py0) = (left, top);
    let pw = (width - left - right).max(1.0);
    let ph = (height - top - bottom).max(1.0);

    let xmax = corridor
        .trains
        .iter()
        .filter_map(|t| sim.trajectories.get(t))
        .filter_map(|v| v.last())
        .map(|(f, _)| *f)
        .max()
        .unwrap_or(sim.frame)
        .max(60) as f64;
    let ymax = corridor.total_len.max(1.0);
    let to_x = |t: f64| px0 + (t / xmax) * pw;
    let to_y = |d: f64| py0 + (d / ymax) * ph;

    // SVG attributes use single quotes so hex colours like '#faf9f4' don't clash
    // with Rust string delimiters.
    let mut s = String::from("<?xml version='1.0' encoding='UTF-8'?>\n");
    let _ = write!(
        s,
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}' viewBox='0 0 {width} {height}' font-family='sans-serif'>"
    );
    let _ = write!(
        s,
        "<rect width='{width}' height='{height}' fill='#faf9f4'/>"
    );
    let _ = write!(
        s,
        "<text x='{left}' y='14' font-size='13' fill='#333'>{}</text>",
        esc(&corridor.label)
    );

    // Station horizontal lines + labels.
    for (sid, dist) in &corridor.stations {
        let y = to_y(*dist);
        let _ = write!(
            s,
            "<line x1='{left}' y1='{y:.1}' x2='{:.1}' y2='{y:.1}' stroke='#d2d2d2'/>",
            px0 + pw
        );
        let name = sim
            .network
            .stations
            .get(*sid)
            .map(|st| st.name.as_str())
            .unwrap_or("");
        let _ = write!(
            s,
            "<text x='4' y='{:.1}' font-size='11' fill='#444'>{}</text>",
            y + 4.0,
            esc(name)
        );
    }

    // Time vertical gridlines + labels.
    let step = nice_step(xmax);
    let mut t = 0.0;
    while t <= xmax {
        let x = to_x(t);
        let _ = write!(
            s,
            "<line x1='{x:.1}' y1='{py0:.1}' x2='{x:.1}' y2='{:.1}' stroke='#e2e2e2'/>",
            py0 + ph
        );
        let _ = write!(
            s,
            "<text x='{x:.1}' y='{:.1}' font-size='10' fill='#555' text-anchor='middle'>{t:.0}</text>",
            py0 + ph + 14.0
        );
        t += step;
    }
    // Axes.
    let _ = write!(
        s,
        "<line x1='{left}' y1='{:.1}' x2='{:.1}' y2='{:.1}' stroke='#6e6e6e'/>",
        py0 + ph,
        px0 + pw,
        py0 + ph
    );
    let _ = write!(
        s,
        "<line x1='{left}' y1='{py0:.1}' x2='{left}' y2='{:.1}' stroke='#6e6e6e'/>",
        py0 + ph
    );

    // Train trajectories.
    for (i, tid) in corridor.trains.iter().enumerate() {
        let Some(traj) = sim.trajectories.get(tid) else {
            continue;
        };
        if traj.len() < 2 {
            continue;
        }
        let color = PALETTE[i % PALETTE.len()];
        let pts: String = traj
            .iter()
            .map(|(f, d)| format!("{:.1},{:.1}", to_x(*f as f64), to_y(*d as f64)))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            s,
            "<polyline points='{pts}' fill='none' stroke='{color}' stroke-width='1.6'/>"
        );
        if let (Some((f, d)), Some(train)) = (traj.last(), sim.trains.get(*tid)) {
            let _ = write!(
                s,
                "<text x='{:.1}' y='{:.1}' font-size='9' fill='{color}'>{}</text>",
                to_x(*f as f64) + 3.0,
                to_y(*d as f64) - 2.0,
                esc(&train.designation)
            );
        }
    }

    s.push_str("</svg>");
    s
}

fn nice_step(span: f64) -> f64 {
    let raw = span / 10.0;
    [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 240.0, 480.0]
        .into_iter()
        .find(|&c| c >= raw)
        .unwrap_or(480.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Vec2;
    use crate::ids::TrainId;
    use crate::model::Train;
    use crate::scenario::{Meta, Scenario, SimParams};
    use crate::Simulation;
    use slotmap::SlotMap;

    #[test]
    fn corridors_and_svg() {
        let mut network = Network::new();
        let a = network.add_station("A", Vec2::new(0.0, 0.0));
        let b = network.add_station("B", Vec2::new(60.0, 0.0));
        let tr = network.add_track(a, b, 60, true);
        let mut trains: SlotMap<TrainId, Train> = SlotMap::with_key();
        trains.insert(Train::initial(
            "T1".into(),
            a,
            vec![tr],
            0,
            0,
            Vec2::new(0.0, 0.0),
            60,
            60,
        ));
        let scn = Scenario {
            meta: Meta::default(),
            network,
            trains,
            delay_types: vec![],
            params: SimParams {
                max_frame: 200,
                ..Default::default()
            },
        };
        let mut sim = Simulation::new(scn);
        sim.record_trajectories = true;
        sim.run();

        let cs = corridors(&sim);
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].stations.len(), 2);

        let svg = to_svg(&sim, &cs[0], 800.0, 400.0);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("<polyline"));
        assert!(svg.trim_end().ends_with("</svg>"));
    }
}
