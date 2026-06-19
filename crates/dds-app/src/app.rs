//! The DDS application: map rendering, real-time simulation playback, and an
//! interactive map editor.

use dds_core::{Network, Scenario, SimClock, Simulation, StationId, TrackId, TrainState};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke};

use crate::camera::Camera;

/// The embedded default scenario shown on startup (the stochastic variant best
/// showcases distributions, the weather regime, percentiles and the delay
/// "steps" on the train graph).
const DEFAULT_SCENARIO: &str = include_str!("../../../examples/dolny-slask-stochastic.dds.toml");

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppMode {
    Simulate,
    EditMap,
    Graph,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorTool {
    Select,
    AddStation,
    AddTrack,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selected {
    Station(StationId),
    Track(TrackId),
}

pub struct DdsApp {
    /// Template the running simulation is (re)built from on reset, and the
    /// object the map editor mutates.
    scenario: Scenario,
    sim: Simulation,
    clock: SimClock,
    alpha: f64,
    camera: Camera,
    fitted: bool,
    seed_input: u64,

    mode: AppMode,
    tool: EditorTool,
    selected: Option<Selected>,
    track_start: Option<StationId>,
    drag_station: Option<StationId>,
    status: String,
    graph_corridor: usize,
    show_delay_editor: bool,
    delay_sel: usize,
    show_charts: bool,
}

impl Default for DdsApp {
    fn default() -> Self {
        let file = dds_scenario::parse(DEFAULT_SCENARIO, dds_scenario::Format::Toml)
            .expect("embedded example parses");
        let scenario = dds_scenario::build(&file).expect("embedded example builds");
        let seed_input = scenario.params.seed;
        let mut sim = Simulation::new(scenario.clone());
        sim.record_trajectories = true;
        let mut clock = SimClock::new(0.10);
        clock.speed = 4.0;
        DdsApp {
            scenario,
            sim,
            clock,
            alpha: 0.0,
            camera: Camera::default(),
            fitted: false,
            seed_input,
            mode: AppMode::Simulate,
            tool: EditorTool::Select,
            selected: None,
            track_start: None,
            drag_station: None,
            status: String::new(),
            graph_corridor: 0,
            show_delay_editor: false,
            delay_sel: 0,
            show_charts: false,
        }
    }
}

impl eframe::App for DdsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.mode != AppMode::EditMap {
            let dt = ctx.input(|i| i.stable_dt) as f64;
            self.alpha = self.clock.advance(&mut self.sim, dt);
        }

        self.top_bar(ctx);
        self.transport_bar(ctx);
        self.side_panel(ctx);
        self.map_panel(ctx);
        crate::delay_editor::window(
            ctx,
            &mut self.show_delay_editor,
            &mut self.scenario.delay_types,
            &mut self.delay_sel,
        );
        crate::charts::window(ctx, &mut self.show_charts, &self.sim);

        if self.mode != AppMode::EditMap && !self.clock.paused && !self.sim.all_done() {
            ctx.request_repaint();
        }
    }
}

impl DdsApp {
    fn reset(&mut self) {
        self.scenario.params.seed = self.seed_input;
        self.sim = Simulation::new(self.scenario.clone());
        self.sim.record_trajectories = true;
        self.alpha = 0.0;
    }

    /// Normalise the edited scenario (recompute Tc, validate) and enter Simulate.
    fn enter_simulate(&mut self) {
        match dds_scenario::build(&dds_scenario::to_file(&self.scenario)) {
            Ok(normalised) => {
                self.scenario = normalised;
                self.reset();
                self.mode = AppMode::Simulate;
                self.status.clear();
            }
            Err(e) => self.status = format!("Nie można uruchomić: {e}"),
        }
    }

    // -- top bar ------------------------------------------------------------

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("Plik", |ui| {
                    if ui.button("Otwórz…").clicked() {
                        self.open_file();
                        ui.close_menu();
                    }
                    if ui.button("Zapisz jako…").clicked() {
                        self.save_file();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Wyjdź").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.separator();

                // Simulate and Graph are two views of the same running sim; the
                // editor freezes it and re-normalises the map on the way out.
                let m = self.mode;
                if ui
                    .selectable_label(m == AppMode::Simulate, "▶ Symulacja")
                    .clicked()
                {
                    if m == AppMode::EditMap {
                        self.enter_simulate();
                    } else {
                        self.mode = AppMode::Simulate;
                    }
                }
                if ui
                    .selectable_label(m == AppMode::Graph, "📈 Wykres ruchu")
                    .clicked()
                {
                    if m == AppMode::EditMap {
                        self.enter_simulate();
                    }
                    if self.mode != AppMode::EditMap {
                        self.mode = AppMode::Graph;
                    }
                }
                if ui
                    .selectable_label(m == AppMode::EditMap, "✎ Edytor mapy")
                    .clicked()
                {
                    self.mode = AppMode::EditMap;
                    self.clock.paused = true;
                }

                ui.separator();
                if ui
                    .selectable_label(self.show_delay_editor, "⚙ Typy opóźnień")
                    .clicked()
                {
                    self.show_delay_editor = !self.show_delay_editor;
                }
                if ui
                    .selectable_label(self.show_charts, "📊 Rozkład")
                    .clicked()
                {
                    self.show_charts = !self.show_charts;
                }

                ui.separator();
                ui.label(format!("Scenariusz: {}", self.scenario.meta.name));
            });
        });
    }

    // -- bottom transport bar ----------------------------------------------

    fn transport_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("transport").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.mode != AppMode::EditMap {
                    let play_label = if self.clock.paused {
                        "▶ Graj"
                    } else {
                        "⏸ Pauza"
                    };
                    if ui.button(play_label).clicked() {
                        self.clock.paused = !self.clock.paused;
                    }
                    if ui.button("⏭ Krok").clicked() {
                        self.clock.step_once(&mut self.sim);
                    }
                    if ui.button("⟲ Reset").clicked() {
                        self.reset();
                    }
                    ui.separator();
                    ui.label("Tempo:");
                    ui.add(egui::Slider::new(&mut self.clock.speed, 0.1..=50.0).logarithmic(true));
                    ui.separator();
                    ui.label(format!("Klatka (min): {}", self.sim.frame));
                    if self.sim.all_done() {
                        ui.colored_label(Color32::LIGHT_GREEN, "✔ zakończono");
                    }
                } else {
                    ui.label("Tryb edycji mapy — przełącz na Symulację, aby uruchomić.");
                }
                if !self.status.is_empty() {
                    ui.separator();
                    ui.colored_label(Color32::from_rgb(240, 180, 80), &self.status);
                }
            });
        });
    }

    // -- right side panel ---------------------------------------------------

    fn side_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("side")
            .default_width(240.0)
            .show(ctx, |ui| match self.mode {
                AppMode::Simulate => self.stats_ui(ui),
                AppMode::EditMap => self.editor_ui(ui),
                AppMode::Graph => self.graph_ui(ui),
            });
    }

    fn graph_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Wykres ruchu");
        ui.add_space(4.0);
        let corridors = crate::graph::corridors(&self.sim);
        if corridors.is_empty() {
            ui.label("Brak tras do pokazania.");
            return;
        }
        if self.graph_corridor >= corridors.len() {
            self.graph_corridor = 0;
        }
        ui.label("Relacja (korytarz):");
        for (i, c) in corridors.iter().enumerate() {
            ui.selectable_value(&mut self.graph_corridor, i, &c.label);
        }
        ui.separator();
        ui.label("Pociągi:");
        for (i, tid) in corridors[self.graph_corridor].trains.iter().enumerate() {
            if let Some(t) = self.sim.trains.get(*tid) {
                ui.colored_label(crate::graph::train_color(i), format!("● {}", t.designation));
            }
        }
        ui.add_space(8.0);
        if ui.button("💾 Eksportuj SVG…").clicked() {
            let idx = self.graph_corridor.min(corridors.len() - 1);
            let svg = dds_core::train_graph::to_svg(&self.sim, &corridors[idx], 1100.0, 600.0);
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("SVG", &["svg"])
                .set_file_name("wykres-ruchu.svg")
                .save_file()
            {
                self.status = match std::fs::write(&path, svg) {
                    Ok(()) => format!("Zapisano {}", path.display()),
                    Err(e) => format!("Błąd zapisu: {e}"),
                };
            }
        }
        ui.add_space(4.0);
        ui.small("Oś X = czas (min), oś Y = dystans.\nUkos = jazda, poziomo = postój/opóźnienie.");
    }

    fn stats_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Statystyki");
        ui.add_space(4.0);
        ui.label(format!("Pociągi: {}", self.sim.trains.len()));
        ui.label(format!("Ukończone: {}", self.sim.stats.finished()));
        ui.label(format!("Odwołane: {}", self.sim.stats.cancelled()));
        ui.label(format!(
            "Śr. opóźnienie: {:.1} min",
            self.sim.stats.mean_significant_delay()
        ));
        let p = self.sim.stats.delay_percentiles(&[50.0, 90.0, 95.0, 99.0]);
        ui.label(format!(
            "P50/P90/P95/P99: {:.0}/{:.0}/{:.0}/{:.0} min",
            p[0], p[1], p[2], p[3]
        ));
        ui.separator();
        ui.label("Zdarzenia opóźnień wg typu:");
        for (code, n) in self.sim.stats.events_by_code() {
            ui.label(format!("   {code:<5} {n}"));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Seed:");
            ui.add(egui::DragValue::new(&mut self.seed_input));
        });
        if ui.button("Zastosuj seed i reset").clicked() {
            self.reset();
        }
        ui.add_space(8.0);
        ui.small("Przeciągnij = przesuń · kółko = zoom");
    }

    fn editor_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Edytor mapy");
        ui.add_space(4.0);
        ui.label("Narzędzie:");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.tool, EditorTool::Select, "Wybierz/przesuń");
            ui.selectable_value(&mut self.tool, EditorTool::AddStation, "+ Stacja");
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.tool, EditorTool::AddTrack, "+ Szlak");
            ui.selectable_value(&mut self.tool, EditorTool::Delete, "Usuń");
        });
        ui.separator();

        match self.selected {
            Some(Selected::Station(sid)) => self.station_props_ui(ui, sid),
            Some(Selected::Track(tid)) => self.track_props_ui(ui, tid),
            None => {
                ui.label("Nic nie zaznaczono.");
                ui.small("Wskazówki:\n• + Stacja: klik na pustym\n• + Szlak: klik dwie stacje\n• Wybierz: przeciągnij stację");
            }
        }

        ui.separator();
        let isolated = self.scenario.network.isolated_stations();
        if isolated.is_empty() {
            ui.colored_label(Color32::LIGHT_GREEN, "✔ graf spójny");
        } else {
            ui.colored_label(
                Color32::from_rgb(230, 120, 120),
                format!("⚠ izolowane stacje: {}", isolated.len()),
            );
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Otwórz…").clicked() {
                self.open_file();
            }
            if ui.button("Zapisz…").clicked() {
                self.save_file();
            }
        });
    }

    fn station_props_ui(&mut self, ui: &mut egui::Ui, sid: StationId) {
        let mut delete = false;
        {
            let Some(st) = self.scenario.network.stations.get_mut(sid) else {
                self.selected = None;
                return;
            };
            ui.label("Stacja:");
            ui.text_edit_singleline(&mut st.name);
            ui.horizontal(|ui| {
                ui.label("x");
                ui.add(egui::DragValue::new(&mut st.pos.x).speed(1.0));
                ui.label("y");
                ui.add(egui::DragValue::new(&mut st.pos.y).speed(1.0));
            });
            if ui.button("🗑 Usuń stację").clicked() {
                delete = true;
            }
        }
        if delete {
            self.try_delete_station(sid);
        }
    }

    fn track_props_ui(&mut self, ui: &mut egui::Ui, tid: TrackId) {
        let names = self.scenario.network.tracks.get(tid).map(|tr| {
            let a = self
                .scenario
                .network
                .stations
                .get(tr.a)
                .map(|s| s.name.clone())
                .unwrap_or_default();
            let b = self
                .scenario
                .network
                .stations
                .get(tr.b)
                .map(|s| s.name.clone())
                .unwrap_or_default();
            (a, b)
        });
        if let Some((a, b)) = names {
            ui.label(format!("Szlak: {a} — {b}"));
        }
        if let Some(tr) = self.scenario.network.tracks.get_mut(tid) {
            ui.horizontal(|ui| {
                ui.label("V_max");
                ui.add(
                    egui::DragValue::new(&mut tr.v_max)
                        .range(10..=400)
                        .suffix(" km/h"),
                );
            });
            ui.checkbox(&mut tr.double_track, "Dwutorowy");
        }
        if ui.button("🗑 Usuń szlak").clicked() {
            self.try_delete_track(tid);
        }
    }

    // -- map canvas ---------------------------------------------------------

    fn map_panel(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
            let rect = resp.rect;

            // Train graph is a self-contained view (its own paper background).
            if self.mode == AppMode::Graph {
                let corridors = crate::graph::corridors(&self.sim);
                if corridors.is_empty() {
                    painter.rect_filled(rect, 0.0, Color32::from_rgb(250, 249, 244));
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Brak tras do pokazania",
                        egui::FontId::proportional(14.0),
                        Color32::from_gray(120),
                    );
                } else {
                    let idx = self.graph_corridor.min(corridors.len() - 1);
                    crate::graph::draw(&painter, rect, &self.sim, &corridors[idx]);
                }
                return;
            }

            painter.rect_filled(rect, 0.0, Color32::from_rgb(24, 26, 30));

            if !self.fitted {
                self.camera.fit(rect, &self.scenario.network);
                self.fitted = true;
            }

            // Zoom works in both modes.
            if let Some(hover) = resp.hover_pos() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 0.0 {
                    self.camera.zoom_around(rect, hover, 1.0 + scroll * 0.001);
                }
            }

            match self.mode {
                AppMode::Simulate => {
                    if resp.dragged() {
                        self.camera.pan_screen(resp.drag_delta());
                    }
                    self.draw_tracks(&painter, rect, &self.sim.network);
                    self.draw_stations(&painter, rect, &self.sim.network, &[]);
                    self.draw_trains(&painter, rect, resp.hover_pos());
                }
                AppMode::EditMap => {
                    self.handle_editing(&resp, rect, &painter);
                    let isolated = self.scenario.network.isolated_stations();
                    let net = &self.scenario.network;
                    self.draw_tracks(&painter, rect, net);
                    self.draw_stations(&painter, rect, net, &isolated);
                    self.draw_editor_overlay(&painter, rect, resp.hover_pos());
                }
                AppMode::Graph => {} // handled by the early return above
            }
        });
    }

    fn handle_editing(&mut self, resp: &egui::Response, rect: Rect, _painter: &egui::Painter) {
        let pointer = resp.interact_pointer_pos();
        match self.tool {
            EditorTool::Select => {
                if resp.drag_started() {
                    self.drag_station = pointer.and_then(|p| self.hit_station(rect, p));
                }
                if resp.dragged() {
                    if let (Some(sid), Some(p)) = (self.drag_station, pointer) {
                        let w = self.camera.to_world(rect, p);
                        if let Some(st) = self.scenario.network.stations.get_mut(sid) {
                            st.pos = w;
                        }
                    } else {
                        self.camera.pan_screen(resp.drag_delta());
                    }
                }
                if resp.drag_stopped() {
                    self.drag_station = None;
                }
                if resp.clicked() {
                    self.selected = pointer.and_then(|p| self.hit_any(rect, p));
                }
            }
            EditorTool::AddStation => {
                if resp.clicked() {
                    if let Some(p) = pointer {
                        let w = self.camera.to_world(rect, p);
                        let n = self.scenario.network.stations.len() + 1;
                        let id = self.scenario.network.add_station(format!("Stacja {n}"), w);
                        self.selected = Some(Selected::Station(id));
                        self.status = format!("Dodano stację {n}");
                    }
                }
                if resp.dragged() {
                    self.camera.pan_screen(resp.drag_delta());
                }
            }
            EditorTool::AddTrack => {
                if resp.clicked() {
                    match pointer.and_then(|p| self.hit_station(rect, p)) {
                        Some(sid) => match self.track_start {
                            None => {
                                self.track_start = Some(sid);
                                self.status = "Wybierz drugą stację".into();
                            }
                            Some(start) => {
                                self.try_add_track(start, sid);
                                self.track_start = None;
                            }
                        },
                        None => self.track_start = None,
                    }
                }
                if resp.dragged() {
                    self.camera.pan_screen(resp.drag_delta());
                }
            }
            EditorTool::Delete => {
                if resp.clicked() {
                    if let Some(p) = pointer {
                        if let Some(sid) = self.hit_station(rect, p) {
                            self.try_delete_station(sid);
                        } else if let Some(tid) = self.hit_track(rect, p) {
                            self.try_delete_track(tid);
                        }
                    }
                }
                if resp.dragged() {
                    self.camera.pan_screen(resp.drag_delta());
                }
            }
        }
    }

    // -- editing operations -------------------------------------------------

    fn try_add_track(&mut self, a: StationId, b: StationId) {
        if a == b {
            self.status = "Szlak musi łączyć dwie różne stacje".into();
            return;
        }
        let exists = self
            .scenario
            .network
            .tracks
            .values()
            .any(|t| (t.a == a && t.b == b) || (t.a == b && t.b == a));
        if exists {
            self.status = "Taki szlak już istnieje".into();
            return;
        }
        let id = self.scenario.network.add_track(a, b, 100, false);
        self.selected = Some(Selected::Track(id));
        self.status = "Dodano szlak".into();
    }

    fn try_delete_station(&mut self, sid: StationId) {
        let referenced = self
            .scenario
            .network
            .tracks
            .values()
            .any(|t| t.has_endpoint(sid));
        if referenced {
            self.status = "Najpierw usuń szlaki tej stacji".into();
            return;
        }
        self.scenario.network.stations.remove(sid);
        if self.selected == Some(Selected::Station(sid)) {
            self.selected = None;
        }
        self.status = "Usunięto stację".into();
    }

    fn try_delete_track(&mut self, tid: TrackId) {
        let used = self
            .scenario
            .trains
            .values()
            .any(|t| t.route.contains(&tid));
        if used {
            self.status = "Szlak jest używany przez trasę pociągu".into();
            return;
        }
        self.scenario.network.tracks.remove(tid);
        if self.selected == Some(Selected::Track(tid)) {
            self.selected = None;
        }
        self.status = "Usunięto szlak".into();
    }

    // -- hit testing --------------------------------------------------------

    fn hit_station(&self, rect: Rect, p: Pos2) -> Option<StationId> {
        let mut best: Option<(StationId, f32)> = None;
        for (id, st) in &self.scenario.network.stations {
            let d = self.camera.to_screen(rect, st.pos).distance(p);
            if d <= 9.0 && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((id, d));
            }
        }
        best.map(|(id, _)| id)
    }

    fn hit_track(&self, rect: Rect, p: Pos2) -> Option<TrackId> {
        let mut best: Option<(TrackId, f32)> = None;
        for (id, tr) in &self.scenario.network.tracks {
            let (Some(a), Some(b)) = (
                self.scenario.network.station_pos(tr.a),
                self.scenario.network.station_pos(tr.b),
            ) else {
                continue;
            };
            let d = point_seg_dist(
                p,
                self.camera.to_screen(rect, a),
                self.camera.to_screen(rect, b),
            );
            if d <= 6.0 && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((id, d));
            }
        }
        best.map(|(id, _)| id)
    }

    fn hit_any(&self, rect: Rect, p: Pos2) -> Option<Selected> {
        if let Some(s) = self.hit_station(rect, p) {
            Some(Selected::Station(s))
        } else {
            self.hit_track(rect, p).map(Selected::Track)
        }
    }

    // -- drawing ------------------------------------------------------------

    fn draw_tracks(&self, painter: &egui::Painter, rect: Rect, network: &Network) {
        let single = Stroke::new(2.0, Color32::from_gray(120));
        let double = Stroke::new(2.0, Color32::from_gray(160));
        let sel = Stroke::new(3.0, Color32::from_rgb(120, 180, 255));
        for (id, track) in &network.tracks {
            let (Some(a), Some(b)) = (network.station_pos(track.a), network.station_pos(track.b))
            else {
                continue;
            };
            let pa = self.camera.to_screen(rect, a);
            let pb = self.camera.to_screen(rect, b);
            let stroke = if self.selected == Some(Selected::Track(id)) {
                sel
            } else if track.double_track {
                double
            } else {
                single
            };
            if track.double_track {
                let dir = (pb - pa).normalized();
                let perp = egui::vec2(-dir.y, dir.x) * 2.5;
                painter.line_segment([pa + perp, pb + perp], stroke);
                painter.line_segment([pa - perp, pb - perp], stroke);
            } else {
                painter.line_segment([pa, pb], stroke);
            }
        }
    }

    fn draw_stations(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        network: &Network,
        isolated: &[StationId],
    ) {
        for (id, st) in &network.stations {
            let p = self.camera.to_screen(rect, st.pos);
            let fill = if isolated.contains(&id) {
                Color32::from_rgb(220, 110, 110)
            } else {
                Color32::from_gray(210)
            };
            painter.circle_filled(p, 5.0, fill);
            let ring = if self.selected == Some(Selected::Station(id)) {
                Stroke::new(2.5, Color32::from_rgb(120, 180, 255))
            } else {
                Stroke::new(1.5, Color32::from_gray(90))
            };
            painter.circle_stroke(p, 5.0, ring);
            painter.text(
                p + egui::vec2(8.0, -8.0),
                Align2::LEFT_CENTER,
                &st.name,
                FontId::proportional(12.0),
                Color32::from_gray(180),
            );
        }
    }

    fn draw_trains(&self, painter: &egui::Painter, rect: Rect, hover: Option<Pos2>) {
        let mut hovered: Option<(Pos2, String)> = None;
        for t in self.sim.trains.values() {
            if t.state != TrainState::Running {
                continue;
            }
            let world = t.pos_prev.lerp(t.pos, self.alpha);
            let p = self.camera.to_screen(rect, world);
            painter.circle_filled(p, 4.5, delay_color(t.current_delay));
            painter.circle_stroke(p, 4.5, Stroke::new(1.0, Color32::BLACK));
            if let Some(h) = hover {
                if h.distance(p) <= 8.0 {
                    hovered = Some((
                        p,
                        format!(
                            "{}\nopóźnienie: {} min\nTc: {} min\nv: {} km/h",
                            t.designation, t.current_delay, t.anticipated_travel_time, t.v_max
                        ),
                    ));
                }
            }
        }
        if let Some((p, text)) = hovered {
            draw_tooltip(painter, p + egui::vec2(10.0, 10.0), &text);
        }
    }

    fn draw_editor_overlay(&self, painter: &egui::Painter, rect: Rect, hover: Option<Pos2>) {
        // Rubber-band line while placing a track.
        if let (Some(start), Some(h)) = (self.track_start, hover) {
            if let Some(sp) = self.scenario.network.station_pos(start) {
                let a = self.camera.to_screen(rect, sp);
                painter.line_segment([a, h], Stroke::new(1.5, Color32::from_rgb(120, 180, 255)));
            }
        }
    }

    // -- file IO ------------------------------------------------------------

    fn open_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("DDS scenario", &["toml", "json"])
            .pick_file()
        {
            match dds_scenario::load_and_build(&path) {
                Ok(scn) => {
                    self.scenario = scn;
                    self.seed_input = self.scenario.params.seed;
                    self.reset();
                    self.fitted = false;
                    self.selected = None;
                    self.status = format!("Wczytano {}", path.display());
                }
                Err(e) => self.status = format!("Błąd wczytywania: {e}"),
            }
        }
    }

    fn save_file(&mut self) {
        // Refuse to save a map that won't load back.
        if let Err(e) = dds_scenario::build(&dds_scenario::to_file(&self.scenario)) {
            self.status = format!("Mapa niepoprawna: {e}");
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("DDS scenario", &["toml", "json"])
            .set_file_name("scenariusz.dds.toml")
            .save_file()
        {
            let file = dds_scenario::to_file(&self.scenario);
            match dds_scenario::save(&path, &file) {
                Ok(()) => self.status = format!("Zapisano {}", path.display()),
                Err(e) => self.status = format!("Błąd zapisu: {e}"),
            }
        }
    }
}

/// Map a delay (minutes) to a green→red colour.
fn delay_color(delay: u32) -> Color32 {
    let t = (delay as f32 / 60.0).clamp(0.0, 1.0);
    let r = (60.0 + 195.0 * t) as u8;
    let g = (200.0 * (1.0 - t) + 50.0 * t) as u8;
    Color32::from_rgb(r, g, 70)
}

fn draw_tooltip(painter: &egui::Painter, at: Pos2, text: &str) {
    let font = FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(text.to_string(), font, Color32::WHITE);
    let pad = egui::vec2(6.0, 4.0);
    let bg = Rect::from_min_size(at, galley.size() + pad * 2.0);
    painter.rect_filled(bg, 4.0, Color32::from_rgba_unmultiplied(20, 20, 24, 230));
    painter.rect_stroke(bg, 4.0, Stroke::new(1.0, Color32::from_gray(90)));
    painter.galley(at + pad, galley, Color32::WHITE);
}

/// Distance from point `p` to segment `a`–`b` in screen space.
fn point_seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 <= f32::EPSILON {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    let proj = a + ab * t;
    p.distance(proj)
}
