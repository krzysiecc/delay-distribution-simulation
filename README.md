# delay-distribution-simulation (DDS)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Rust](https://img.shields.io/badge/Rust-1.80%2B-orange.svg?logo=rust)](https://www.rust-lang.org)
[![Edition](https://img.shields.io/badge/edition-2021-blue.svg)](https://doc.rust-lang.org/edition-guide/)
[![GUI: egui](https://img.shields.io/badge/GUI-egui%2Feframe%200.29-purple.svg)](https://github.com/emilk/egui)
[![Version](https://img.shields.io/badge/version-0.1.0-brightgreen.svg)](Cargo.toml)

Symulator rozprzestrzeniania się opóźnień pociągów w sieci kolejowej — deterministyczne,
seedowalne narzędzie analityczne napisane w **Rust** z interaktywnym GUI w **egui/eframe**.

Projekt powstał z przepisania od zera wcześniejszego prototypu (Java/JavaFX). Model opóźnień
jest **data-driven** i **stochastyczny**: wielkości opóźnień próbkowane są z dopasowanych
rozkładów (ciężkie ogony), a ich częstość skaluje się z ekspozycją sieci.

## Architektura (workspace Cargo)

| Crate | Odpowiedzialność |
|-------|------------------|
| `dds-core` | model domenowy + silnik symulacji (headless, deterministyczny `StdRng`), rozkłady, statystyki, wykres ruchu/SVG |
| `dds-scenario` | format scenariusza `*.dds.toml` / JSON, walidacja, budowanie runtime |
| `dds-cli` | `validate` · `info` · `run` · `monte-carlo` (rayon) · `graph-svg`, eksport CSV |
| `dds-app` | aplikacja desktop (egui): symulacja, edytor map, wykres ruchu, edytor opóźnień, wykresy rozkładu |

Rdzeń jest wolny od zależności GUI i I/O — napędza zarówno pojedynczą symulację w GUI, jak i
masowe przebiegi Monte Carlo w CLI (równolegle).

## Model

- **Sieć**: stacje (wierzchołki) i szlaki jedno-/dwutorowe (krawędzie); pociągi jadą po
  predefiniowanych trasach. Graf musi być spójny (bez wierzchołków izolowanych).
- **Tick = 1 minuta**. Co tick: aktywacja pociągów, ruch, losowanie i kaskadowa propagacja opóźnień.
- **Typy opóźnień jako dane** — każdy ma:
  - **wyzwalanie**: globalne (Bernoulli/Poisson) albo **wg ekspozycji** (`per_train_minute`,
    `per_track_km_minute`) — zapadalność rośnie z siecią;
  - **wielkość**: stała formuła albo **próbka z rozkładu** (lognormal/gamma/Weibull/wykładniczy/…);
  - **propagację**: malejące udziały dla kolejnych pociągów na tym samym szlaku;
  - opcjonalny **reżim zakłóceń** (np. pogoda) — epizody korelujące opóźnienia w czasie.
- **Statystyki**: pełne rozkłady empiryczne, percentyle P50/P90/P95/P99, odwołania (>500 min),
  reguła UTK (opóźnienia <5 min poza agregatami). Wyniki są **bajt-w-bajt powtarzalne** dla
  ustalonego seeda.

## Budowanie i uruchamianie

Wymaga toolchainu Rust (stable). Build:

```bash
cargo build --workspace
cargo test --workspace
```

GUI:

```bash
cargo run -p dds-app
```

Tryby w górnym pasku: **▶ Symulacja**, **✎ Edytor mapy**, **📈 Wykres ruchu** (diagram czas–droga
w stylu PKP PLK), oraz okna **⚙ Typy opóźnień** i **📊 Rozkład**.

CLI:

```bash
cargo run -p dds-cli -- run          examples/dolny-slask-stochastic.dds.toml --seed 42
cargo run -p dds-cli -- monte-carlo  examples/dolny-slask-stochastic.dds.toml --runs 500 --csv wyniki.csv
cargo run -p dds-cli -- graph-svg    examples/dolny-slask-stochastic.dds.toml --out wykres.svg --corridor 0
```

## Scenariusze

Scenariusze to pliki `*.dds.toml` (przykłady w [`examples/`](examples/)): mapa (stacje, szlaki,
trasy), pociągi, parametry symulacji i definicje typów opóźnień. Można je tworzyć i edytować
interaktywnie w GUI (edytor map + edytor typów opóźnień) albo ręcznie.

## Licencja

MIT.
