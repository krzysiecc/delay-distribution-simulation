//! Form editor for data-driven delay types: triggers (incl. exposure-based),
//! disruption regimes, the impact formula (including sampled distributions),
//! and the propagation cascade — with a live preview of the resulting delay
//! distribution.

use dds_core::{
    DelayFormula, DelayType, Distribution, ImpactSpec, PropagationSpec, RegimeSpec, Rounding,
    Stage, StageFormula, TriggerSpec,
};
use egui::{Color32, ComboBox, DragValue, Pos2, Rect, Sense, Stroke};
use rand::rngs::StdRng;
use rand::SeedableRng;

/// Show the delay-types editor window. `open` is toggled by the window's close
/// button; `sel` is the selected delay-type index.
pub fn window(
    ctx: &egui::Context,
    open: &mut bool,
    delay_types: &mut Vec<DelayType>,
    sel: &mut usize,
) {
    if !*open {
        return;
    }
    if *sel >= delay_types.len() {
        *sel = delay_types.len().saturating_sub(1);
    }
    let mut is_open = true;
    egui::Window::new("Typy opóźnień")
        .open(&mut is_open)
        .default_width(480.0)
        .default_height(560.0)
        .vscroll(true)
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(110.0);
                    for (i, dt) in delay_types.iter().enumerate() {
                        let label = if dt.code.is_empty() { "—" } else { &dt.code };
                        ui.selectable_value(sel, i, label);
                    }
                    ui.separator();
                    if ui.button("➕ Dodaj").clicked() {
                        delay_types.push(default_delay_type());
                        *sel = delay_types.len() - 1;
                    }
                    if ui.button("🗑 Usuń").clicked() && *sel < delay_types.len() {
                        delay_types.remove(*sel);
                        *sel = sel.saturating_sub(1);
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    if let Some(dt) = delay_types.get_mut(*sel) {
                        delay_form(ui, dt);
                    } else {
                        ui.label("Brak typów. Kliknij „Dodaj”.");
                    }
                });
            });
            ui.separator();
            ui.small("Zmiany w modelu działają po „Reset” symulacji.");
        });
    *open = is_open;
}

fn delay_form(ui: &mut egui::Ui, dt: &mut DelayType) {
    egui::Grid::new("dt-head").num_columns(2).show(ui, |ui| {
        ui.label("Kod");
        ui.text_edit_singleline(&mut dt.code);
        ui.end_row();
        ui.label("Nazwa");
        ui.text_edit_singleline(&mut dt.name);
        ui.end_row();
    });

    ui.separator();
    ui.strong("Wyzwalanie");
    ui.push_id("trigger", |ui| trigger_editor(ui, &mut dt.trigger));

    ui.separator();
    ui.strong("Reżim zakłóceń (np. pogoda)");
    ui.push_id("regime", |ui| regime_editor(ui, &mut dt.regime));

    ui.separator();
    ui.strong("Wielkość — pojazd dotknięty");
    ui.push_id("impact", |ui| impact_editor(ui, &mut dt.impact));

    ui.separator();
    ui.strong("Propagacja (kolejne pociągi)");
    ui.push_id("prop", |ui| propagation_editor(ui, &mut dt.propagation));

    ui.separator();
    preview(ui, dt);
}

// --- trigger ---------------------------------------------------------------

fn trigger_editor(ui: &mut egui::Ui, t: &mut TriggerSpec) {
    let mut kind = trigger_kind(t);
    ComboBox::from_id_salt("kind")
        .selected_text(TRIGGER_LABELS[kind])
        .show_ui(ui, |ui| {
            for (k, label) in TRIGGER_LABELS.iter().enumerate() {
                ui.selectable_value(&mut kind, k, *label);
            }
        });
    if kind != trigger_kind(t) {
        *t = default_trigger(kind);
    }
    match t {
        TriggerSpec::Bernoulli {
            min_prob,
            max_prob,
            rate,
        } => {
            num_row(ui, "min_prob", min_prob, 0.001);
            num_row(ui, "max_prob", max_prob, 0.001);
            num_row(ui, "rate", rate, 0.5);
        }
        TriggerSpec::Poisson { lambda } => num_row(ui, "lambda /tick", lambda, 0.001),
        TriggerSpec::PerTrainMinute { rate } => num_row(ui, "rate /pociąg-min", rate, 0.0002),
        TriggerSpec::PerTrackKmMinute { rate } => {
            num_row(ui, "rate /pociąg-km-min", rate, 0.000002)
        }
    }
}

const TRIGGER_LABELS: [&str; 4] = [
    "Bernoulli (globalne)",
    "Poisson (globalne)",
    "Na pociągo-minutę",
    "Na pociągo-km",
];

fn trigger_kind(t: &TriggerSpec) -> usize {
    match t {
        TriggerSpec::Bernoulli { .. } => 0,
        TriggerSpec::Poisson { .. } => 1,
        TriggerSpec::PerTrainMinute { .. } => 2,
        TriggerSpec::PerTrackKmMinute { .. } => 3,
    }
}

fn default_trigger(kind: usize) -> TriggerSpec {
    match kind {
        1 => TriggerSpec::Poisson { lambda: 0.01 },
        2 => TriggerSpec::PerTrainMinute { rate: 0.001 },
        3 => TriggerSpec::PerTrackKmMinute { rate: 0.000005 },
        _ => TriggerSpec::Bernoulli {
            min_prob: 0.05,
            max_prob: 0.1,
            rate: 10.0,
        },
    }
}

// --- regime ----------------------------------------------------------------

fn regime_editor(ui: &mut egui::Ui, r: &mut Option<RegimeSpec>) {
    let mut on = r.is_some();
    if ui.checkbox(&mut on, "włączony (epizody)").changed() {
        *r = on.then(default_regime);
    }
    if let Some(rg) = r {
        num_row(ui, "start /min", &mut rg.start_prob_per_min, 0.0005);
        num_row(ui, "mnożnik hazardu", &mut rg.hazard_multiplier, 0.1);
        ui.label("Czas trwania epizodu:");
        ui.push_id("regdur", |ui| distribution_editor(ui, &mut rg.duration));
    }
}

fn default_regime() -> RegimeSpec {
    RegimeSpec {
        start_prob_per_min: 0.0015,
        duration: Distribution::Exponential { mean: 180.0 },
        hazard_multiplier: 1.0,
    }
}

// --- impact ----------------------------------------------------------------

fn impact_editor(ui: &mut egui::Ui, im: &mut ImpactSpec) {
    ui.horizontal(|ui| {
        ui.label("Zaokrąglenie");
        let mut rk = rounding_idx(im.rounding);
        ComboBox::from_id_salt("round")
            .selected_text(ROUNDING_LABELS[rk])
            .show_ui(ui, |ui| {
                for (k, label) in ROUNDING_LABELS.iter().enumerate() {
                    ui.selectable_value(&mut rk, k, *label);
                }
            });
        im.rounding = rounding_from_idx(rk);
    });
    ui.label("Formuła bazowa:");
    formula_editor(ui, &mut im.base, 0);
}

const ROUNDING_LABELS: [&str; 3] = ["w górę (ceil)", "w dół (int-div)", "obcięcie"];

fn rounding_idx(r: Rounding) -> usize {
    match r {
        Rounding::Ceil => 0,
        Rounding::IntDiv => 1,
        Rounding::Truncate => 2,
    }
}

fn rounding_from_idx(k: usize) -> Rounding {
    match k {
        1 => Rounding::IntDiv,
        2 => Rounding::Truncate,
        _ => Rounding::Ceil,
    }
}

// --- formula (recursive) ---------------------------------------------------

const FORMULA_LABELS: [&str; 6] = [
    "stała (min)",
    "ułamek Tc",
    "×2 na jednotorówce",
    "skala × inner",
    "próbka z rozkładu",
    "próbka × Tc",
];

fn formula_kind(f: &DelayFormula) -> usize {
    match f {
        DelayFormula::Const { .. } => 0,
        DelayFormula::FracOfTc { .. } => 1,
        DelayFormula::DoubleIfSingleTrack { .. } => 2,
        DelayFormula::Scale { .. } => 3,
        DelayFormula::Sample { .. } => 4,
        DelayFormula::SampleTimesTc { .. } => 5,
    }
}

fn default_formula(kind: usize) -> DelayFormula {
    match kind {
        0 => DelayFormula::Const { value: 5 },
        2 => DelayFormula::DoubleIfSingleTrack {
            inner: Box::new(DelayFormula::FracOfTc { num: 1.0 }),
        },
        3 => DelayFormula::Scale {
            by: 2.0,
            inner: Box::new(DelayFormula::FracOfTc { num: 1.0 }),
        },
        4 => DelayFormula::Sample {
            distribution: default_distribution(3),
        },
        5 => DelayFormula::SampleTimesTc {
            distribution: default_distribution(3),
        },
        _ => DelayFormula::FracOfTc { num: 0.5 },
    }
}

fn formula_editor(ui: &mut egui::Ui, f: &mut DelayFormula, depth: usize) {
    ui.push_id(("formula", depth), |ui| {
        let mut kind = formula_kind(f);
        ComboBox::from_id_salt("k")
            .selected_text(FORMULA_LABELS[kind])
            .show_ui(ui, |ui| {
                for (k, label) in FORMULA_LABELS.iter().enumerate() {
                    ui.selectable_value(&mut kind, k, *label);
                }
            });
        if kind != formula_kind(f) {
            *f = default_formula(kind);
        }
        match f {
            DelayFormula::Const { value } => {
                ui.horizontal(|ui| {
                    ui.label("minuty");
                    ui.add(DragValue::new(value));
                });
            }
            DelayFormula::FracOfTc { num } => num_row(ui, "× Tc", num, 0.01),
            DelayFormula::DoubleIfSingleTrack { inner } => {
                ui.indent("inner", |ui| formula_editor(ui, inner, depth + 1));
            }
            DelayFormula::Scale { by, inner } => {
                num_row(ui, "współczynnik", by, 0.1);
                ui.indent("inner", |ui| formula_editor(ui, inner, depth + 1));
            }
            DelayFormula::Sample { distribution } => distribution_editor(ui, distribution),
            DelayFormula::SampleTimesTc { distribution } => distribution_editor(ui, distribution),
        }
    });
}

// --- distribution ----------------------------------------------------------

const DIST_LABELS: [&str; 6] = [
    "stała",
    "jednostajny",
    "wykładniczy",
    "log-normalny",
    "gamma",
    "Weibull",
];

fn dist_kind(d: &Distribution) -> usize {
    match d {
        Distribution::Constant { .. } => 0,
        Distribution::Uniform { .. } => 1,
        Distribution::Exponential { .. } => 2,
        Distribution::Lognormal { .. } => 3,
        Distribution::Gamma { .. } => 4,
        Distribution::Weibull { .. } => 5,
    }
}

fn default_distribution(kind: usize) -> Distribution {
    match kind {
        0 => Distribution::Constant { value: 10.0 },
        1 => Distribution::Uniform {
            low: 5.0,
            high: 20.0,
        },
        2 => Distribution::Exponential { mean: 15.0 },
        4 => Distribution::Gamma {
            shape: 2.0,
            scale: 8.0,
        },
        5 => Distribution::Weibull {
            shape: 1.5,
            scale: 20.0,
        },
        _ => Distribution::Lognormal {
            mu: 3.0,
            sigma: 0.6,
        },
    }
}

fn distribution_editor(ui: &mut egui::Ui, d: &mut Distribution) {
    ui.push_id("dist", |ui| {
        let mut kind = dist_kind(d);
        ComboBox::from_id_salt("k")
            .selected_text(DIST_LABELS[kind])
            .show_ui(ui, |ui| {
                for (k, label) in DIST_LABELS.iter().enumerate() {
                    ui.selectable_value(&mut kind, k, *label);
                }
            });
        if kind != dist_kind(d) {
            *d = default_distribution(kind);
        }
        match d {
            Distribution::Constant { value } => num_row(ui, "wartość", value, 0.5),
            Distribution::Uniform { low, high } => {
                num_row(ui, "min", low, 0.5);
                num_row(ui, "max", high, 0.5);
            }
            Distribution::Exponential { mean } => num_row(ui, "średnia", mean, 0.5),
            Distribution::Lognormal { mu, sigma } => {
                num_row(ui, "mu", mu, 0.05);
                num_row(ui, "sigma", sigma, 0.02);
            }
            Distribution::Gamma { shape, scale } => {
                num_row(ui, "kształt k", shape, 0.05);
                num_row(ui, "skala θ", scale, 0.2);
            }
            Distribution::Weibull { shape, scale } => {
                num_row(ui, "kształt k", shape, 0.05);
                num_row(ui, "skala λ", scale, 0.2);
            }
        }
        ui.small(format!("średnia ≈ {:.1} min", d.mean()));
    });
}

// --- propagation -----------------------------------------------------------

fn propagation_editor(ui: &mut egui::Ui, p: &mut PropagationSpec) {
    let mut remove: Option<usize> = None;
    for (i, stage) in p.stages.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.label("do k≤");
                ui.add(DragValue::new(&mut stage.until).range(0..=50));
                let mut frac = matches!(stage.formula, StageFormula::FracOfImpact { .. });
                ComboBox::from_id_salt("sf")
                    .selected_text(if frac { "ułamek wielkości" } else { "stała" })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut frac, true, "ułamek wielkości");
                        ui.selectable_value(&mut frac, false, "stała");
                    });
                match (&mut stage.formula, frac) {
                    (StageFormula::FracOfImpact { value }, true) => {
                        ui.add(DragValue::new(value).speed(0.01));
                    }
                    (StageFormula::Const { value }, false) => {
                        ui.add(DragValue::new(value));
                    }
                    (_, true) => stage.formula = StageFormula::FracOfImpact { value: 0.1 },
                    (_, false) => stage.formula = StageFormula::Const { value: 1 },
                }
                if ui.button("✕").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        p.stages.remove(i);
    }
    if ui.button("➕ etap").clicked() {
        let until = p.stages.last().map(|s| s.until + 3).unwrap_or(3);
        p.stages.push(Stage {
            until,
            formula: StageFormula::FracOfImpact { value: 0.1 },
        });
    }
}

// --- preview ---------------------------------------------------------------

/// Sample the primary impact at a reference Tc and draw a small histogram with
/// percentile read-out — the live "how heavy is the tail" view.
fn preview(ui: &mut egui::Ui, dt: &DelayType) {
    const TC: f64 = 120.0;
    const N: usize = 4000;
    let mut rng = StdRng::seed_from_u64(0xDD5);
    let mut samples: Vec<f64> = (0..N)
        .map(|_| dt.impact.base_raw_sampled(TC, true, &mut rng).max(0.0))
        .collect();
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |q: f64| -> f64 {
        let idx = ((q / 100.0) * (samples.len() - 1) as f64).round() as usize;
        samples[idx.min(samples.len() - 1)]
    };
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;

    ui.strong("Podgląd (Tc = 120 min, tor podwójny)");
    ui.label(format!(
        "śr {:.0} · P50 {:.0} · P90 {:.0} · P95 {:.0} · P99 {:.0} min",
        mean,
        pct(50.0),
        pct(90.0),
        pct(95.0),
        pct(99.0),
    ));

    let (resp, painter) =
        ui.allocate_painter(egui::vec2(ui.available_width(), 80.0), Sense::hover());
    let rect = resp.rect;
    painter.rect_filled(rect, 2.0, Color32::from_gray(28));
    let hi = pct(99.0).max(1.0);
    const BINS: usize = 40;
    let mut counts = [0u32; BINS];
    for &s in &samples {
        let b = ((s / hi) * BINS as f64).floor() as usize;
        counts[b.min(BINS - 1)] += 1;
    }
    let maxc = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
    let bw = rect.width() / BINS as f32;
    for (i, &c) in counts.iter().enumerate() {
        let h = (c as f32 / maxc) * (rect.height() - 4.0);
        let x = rect.left() + i as f32 * bw;
        let bar = Rect::from_min_max(
            Pos2::new(x, rect.bottom() - h),
            Pos2::new(x + bw - 1.0, rect.bottom()),
        );
        painter.rect_filled(bar, 0.0, Color32::from_rgb(90, 150, 230));
    }
    // P95 marker
    let x95 = rect.left() + (pct(95.0) / hi) as f32 * rect.width();
    painter.line_segment(
        [Pos2::new(x95, rect.top()), Pos2::new(x95, rect.bottom())],
        Stroke::new(1.5, Color32::from_rgb(230, 120, 80)),
    );
}

fn default_delay_type() -> DelayType {
    DelayType {
        code: "NOWY".to_string(),
        name: "Nowy typ".to_string(),
        trigger: TriggerSpec::PerTrainMinute { rate: 0.001 },
        impact: ImpactSpec {
            base: DelayFormula::Sample {
                distribution: Distribution::Lognormal {
                    mu: 3.0,
                    sigma: 0.6,
                },
            },
            rounding: Rounding::Ceil,
        },
        propagation: PropagationSpec {
            stages: vec![Stage {
                until: 3,
                formula: StageFormula::FracOfImpact { value: 0.1 },
            }],
        },
        regime: None,
    }
}

fn num_row(ui: &mut egui::Ui, label: &str, v: &mut f64, speed: f64) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(DragValue::new(v).speed(speed).range(0.0..=f64::MAX));
    });
}
