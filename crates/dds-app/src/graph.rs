//! egui rendering of the time–distance train graph ("wykres ruchu pociągów").
//!
//! Corridor derivation and the SVG exporter live in `dds_core::train_graph`
//! (GUI-independent); this module only paints it with egui.

use dds_core::train_graph::Corridor;
use dds_core::Simulation;
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke};

pub use dds_core::train_graph::corridors;

/// Distinct colour per train index (stable, readable on light paper).
pub fn train_color(i: usize) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(200, 40, 40),
        Color32::from_rgb(40, 90, 200),
        Color32::from_rgb(30, 140, 60),
        Color32::from_rgb(190, 110, 20),
        Color32::from_rgb(140, 50, 180),
        Color32::from_rgb(20, 140, 150),
    ];
    PALETTE[i % PALETTE.len()]
}

fn nice_step(span: f32) -> f32 {
    let raw = span / 10.0;
    [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 240.0, 480.0]
        .into_iter()
        .find(|&c| c >= raw)
        .unwrap_or(480.0)
}

/// Render the train graph for `corridor` into `rect`.
pub fn draw(painter: &egui::Painter, rect: Rect, sim: &Simulation, corridor: &Corridor) {
    painter.rect_filled(rect, 0.0, Color32::from_rgb(250, 249, 244));

    let (left, bottom, top, right) = (98.0, 26.0, 12.0, 16.0);
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + left, rect.top() + top),
        Pos2::new(rect.right() - right, rect.bottom() - bottom),
    );
    if plot.width() < 10.0 || plot.height() < 10.0 {
        return;
    }

    let xmax = sim.frame.max(60) as f32;
    let ymax = corridor.total_len.max(1.0) as f32;
    let to_x = |t: f32| plot.left() + (t / xmax) * plot.width();
    let to_y = |d: f32| plot.top() + (d / ymax) * plot.height();

    let grid = Stroke::new(1.0, Color32::from_gray(210));
    let axis = Stroke::new(1.3, Color32::from_gray(110));
    let text_col = Color32::from_gray(70);

    // Station horizontal lines + labels.
    for (sid, dist) in &corridor.stations {
        let y = to_y(*dist as f32);
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            grid,
        );
        let name = sim
            .network
            .stations
            .get(*sid)
            .map(|s| s.name.as_str())
            .unwrap_or("");
        painter.text(
            Pos2::new(rect.left() + 4.0, y),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(11.0),
            text_col,
        );
    }

    // Time vertical gridlines + labels (minutes).
    let step = nice_step(xmax);
    let mut t = 0.0;
    while t <= xmax {
        let x = to_x(t);
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            grid,
        );
        painter.text(
            Pos2::new(x, plot.bottom() + 2.0),
            Align2::CENTER_TOP,
            format!("{t:.0}"),
            FontId::proportional(10.0),
            text_col,
        );
        t += step;
    }
    painter.line_segment([plot.left_bottom(), plot.right_bottom()], axis);
    painter.line_segment([plot.left_top(), plot.left_bottom()], axis);

    // Train trajectories (the sloped lines).
    for (i, tid) in corridor.trains.iter().enumerate() {
        let Some(traj) = sim.trajectories.get(tid) else {
            continue;
        };
        if traj.len() < 2 {
            continue;
        }
        let stroke = Stroke::new(1.7, train_color(i));
        let pts: Vec<Pos2> = traj
            .iter()
            .map(|(f, d)| Pos2::new(to_x(*f as f32), to_y(*d)))
            .collect();
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]], stroke);
        }
        if let (Some(last), Some(train)) = (pts.last(), sim.trains.get(*tid)) {
            painter.text(
                *last + egui::vec2(3.0, -2.0),
                Align2::LEFT_BOTTOM,
                &train.designation,
                FontId::proportional(9.0),
                train_color(i),
            );
        }
    }
}
