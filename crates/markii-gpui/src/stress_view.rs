//! The "Teste de stress" tab of the Benchmark sheet: pick what to load, watch
//! the readings live, then the min / average / max of each phase and the CSV
//! with every reading.
use crate::theme::*;
use crate::view::{label, num, small, Dashboard};
use gpui::{div, prelude::*, px, Context, Div, FontWeight};
use markii_core::stress::{self, Target};

/// What the user picked (kept while Mark II is open).
pub struct StressUi {
    pub pick: [bool; 4],
    pub together: bool,
    pub minutes: u64,
}

impl Default for StressUi {
    fn default() -> Self {
        StressUi { pick: [true, false, false, false], together: false, minutes: 5 }
    }
}

/// The readings shown on screen (the CSV has all of them): (column, short name).
const KEY: [(&str, &str); 12] = [
    ("CPU temperatura pacote (°C)", "CPU °C"),
    ("CPU temperatura núcleo mais quente (°C)", "Núcleo mais quente °C"),
    ("CPU consumo pacote (W)", "CPU W"),
    ("CPU Vcore (V)", "Vcore V"),
    ("CPU VID (V)", "VID V"),
    ("CPU clock médio (MHz)", "CPU MHz"),
    ("GPU temperatura (°C)", "GPU °C"),
    ("GPU hotspot (°C)", "Hotspot °C"),
    ("GPU consumo (W)", "GPU W"),
    ("GPU tensão núcleo (V)", "GPU V"),
    ("GPU clock (MHz)", "GPU MHz"),
    ("RAM usada (GB)", "RAM GB"),
];

fn fmt(v: f64) -> String {
    if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Dashboard {
    pub(crate) fn stress_body(&self, cx: &mut Context<Self>) -> Div {
        let st = stress::global().state();
        let ui = &self.stress_ui;
        let bench_on = markii_core::bench::global().running();
        let chosen: Vec<Target> = Target::ALL.iter().zip(ui.pick).filter(|(_, on)| *on).map(|(t, _)| *t).collect();

        let chip = |id: String, txt: String, on: bool| {
            div()
                .id(gpui::SharedString::from(id))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(4.))
                .border_1()
                .text_size(px(12.5))
                .cursor_pointer()
                .when(on, |d| d.border_color(c(AMBER)).text_color(c(AMBER)).bg(ca(AMBER, 0.1)))
                .when(!on, |d| d.border_color(c(LINE2)).text_color(c(MUTED)).hover(|s| s.text_color(c(TEXT))))
                .child(txt)
        };
        let row = |name: &'static str| div().flex().items_center().gap(px(8.)).child(div().w(px(130.)).child(label(name)));

        let mut d = div().flex().flex_col().gap(px(10.)).child(
            div()
                .px(px(10.))
                .py(px(7.))
                .rounded(px(4.))
                .border_1()
                .border_color(c(ORANGE))
                .bg(ca(ORANGE, 0.1))
                .text_size(px(12.))
                .text_color(c(ORANGE))
                .child("⚠ Experimental por enquanto: os resultados e os limites de temperatura ainda estão sendo ajustados. Acompanhe o teste e pare se algo parecer errado."),
        )
        .child(small(
            "Deixa a peça escolhida a 100% para ver temperatura, consumo, tensões e estabilidade. Cada teste tem \
             20 s de repouso antes e depois, para comparar. Para sozinho se a CPU chegar a 98 °C ou a GPU a 92 °C \
             (hotspot 108 °C). Todas as leituras de todos os sensores ficam gravadas num arquivo CSV.",
            MUTED,
        ));

        if !st.running {
            d = d
                .child(row("O que estressar").children(Target::ALL.iter().enumerate().map(|(i, t)| {
                    chip(format!("pick-{i}"), t.label().into(), ui.pick[i]).on_click(cx.listener(move |this, _, _, cx| {
                        this.stress_ui.pick[i] = !this.stress_ui.pick[i];
                        cx.notify();
                    }))
                })))
                .child(
                    row("Como")
                        .child(chip("mode-seq".into(), "Um de cada vez".into(), !ui.together).on_click(cx.listener(|this, _, _, cx| {
                            this.stress_ui.together = false;
                            cx.notify();
                        })))
                        .child(chip("mode-all".into(), "Todos juntos".into(), ui.together).on_click(cx.listener(|this, _, _, cx| {
                            this.stress_ui.together = true;
                            cx.notify();
                        }))),
                )
                .child(row(if ui.together { "Duração" } else { "Duração de cada" }).children([1u64, 5, 10, 15, 30].into_iter().map(|m| {
                    chip(format!("min-{m}"), format!("{m} min"), ui.minutes == m).on_click(cx.listener(move |this, _, _, cx| {
                        this.stress_ui.minutes = m;
                        cx.notify();
                    }))
                })));
            let phases = stress::plan(&chosen, ui.together, ui.minutes * 60);
            let total: u64 = phases.iter().map(|p| p.secs).sum();
            let can = !chosen.is_empty() && !bench_on;
            d = d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("stress-start")
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(px(4.))
                            .font_family(NUM_FONT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(12.5))
                            .when(can, |d| d.bg(c(AMBER)).text_color(c(0x1a1205)).cursor_pointer())
                            .when(!can, |d| d.bg(c(PANEL2)).text_color(c(DIM)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let ui = &this.stress_ui;
                                let chosen: Vec<Target> = Target::ALL.iter().zip(ui.pick).filter(|(_, on)| *on).map(|(t, _)| *t).collect();
                                if chosen.is_empty() || markii_core::bench::global().running() {
                                    return;
                                }
                                stress::clean_leftovers();
                                stress::global().start(stress::plan(&chosen, ui.together, ui.minutes * 60));
                                cx.notify();
                            }))
                            .child("▶  Iniciar stress"),
                    )
                    .child(small(
                        if bench_on {
                            "espere o benchmark terminar".to_string()
                        } else if chosen.is_empty() {
                            "escolha pelo menos uma peça".to_string()
                        } else {
                            format!("{} no total", mmss(total as f64))
                        },
                        MUTED,
                    )),
            );
        } else {
            // running: the phases, the time left and the stop button
            let ph = st.phases.get(st.phase);
            let left: f64 = st.phases.iter().skip(st.phase).map(|p| p.secs as f64).sum::<f64>() - st.phase_secs;
            let frac = ph.map_or(0.0, |p| (st.phase_secs / p.secs.max(1) as f64) as f32);
            d = d
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .id("stress-stop")
                                .px(px(14.))
                                .py(px(7.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(c(RED))
                                .text_color(c(RED))
                                .font_family(NUM_FONT)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(12.5))
                                .cursor_pointer()
                                .on_click(cx.listener(|_, _, _, cx| {
                                    std::thread::spawn(|| stress::global().stop());
                                    cx.notify();
                                }))
                                .child("■  Parar"),
                        )
                        .child(num(ph.map_or(String::new(), |p| p.name.clone()), 14.).text_color(c(if ph.is_some_and(|p| p.targets.is_empty()) { CYAN } else { ORANGE })))
                        .child(div().ml_auto().child(small(format!("falta {}", mmss(left)), MUTED))),
                )
                .child(
                    div()
                        .h(px(8.))
                        .rounded(px(4.))
                        .bg(c(PANEL2))
                        .child(div().h_full().rounded(px(4.)).w(gpui::relative(frac.clamp(0.0, 1.0))).bg(c(ORANGE))),
                )
                .child(div().flex().flex_wrap().gap(px(6.)).children(st.phases.iter().enumerate().map(|(i, p)| {
                    let color = if i < st.phase { GREEN } else if i == st.phase { TEXT } else { DIM };
                    div().text_size(px(11.)).text_color(c(color)).child(format!("{}{}", if i > 0 { "→ " } else { "" }, p.name))
                })));
            // live readings
            let live: Vec<_> = KEY.iter().filter_map(|(k, n)| st.live.iter().find(|(c0, _)| c0 == k).map(|(_, v)| (*n, *v))).collect();
            d = d.child(div().flex().flex_wrap().gap(px(8.)).children(live.into_iter().map(|(n, v)| {
                div()
                    .w(px(146.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(4.))
                    .bg(c(PANEL2))
                    .child(num(fmt(v), 16.))
                    .child(small(n, MUTED))
            })));
            let fans: Vec<String> = st.live.iter().filter(|(k, _)| k.ends_with("(rpm)")).map(|(k, v)| format!("{} {v:.0}", k.trim_end_matches(" (rpm)"))).collect();
            if !fans.is_empty() {
                d = d.child(small(fans.join(" · "), MUTED));
            }
            d = d.child(small(format!("{} leituras gravadas por amostra", st.live.len()), DIM));
        }

        // what each load reports
        if st.mem_gb > 0.0 {
            d = d.child(small(
                format!("Memória: {:.1} GB testados · {}", st.mem_gb, if st.mem_errors == 0 { "nenhum erro".to_string() } else { format!("⚠ {} erros", st.mem_errors) }),
                if st.mem_errors == 0 { GREEN } else { RED },
            ));
        }
        if !st.gpu_name.is_empty() {
            d = d.child(small(format!("GPU: {}", st.gpu_name), MUTED));
        }
        if let Some(e) = &st.gpu_error {
            d = d.child(small(format!("⚠ GPU: {e}"), ORANGE));
        }
        if st.disk_mbs > 0.0 {
            d = d.child(small(format!("Disco: {:.0} MB/s (escrita + leitura)", st.disk_mbs), MUTED));
        }
        if let Some(e) = &st.disk_error {
            d = d.child(small(format!("⚠ {e}"), ORANGE));
        }
        if let Some(e) = st.ended.as_ref().filter(|_| !st.running) {
            d = d.child(small(format!("Terminou antes: {e}"), if e.contains("°C") { RED } else { MUTED }));
        }

        // after a run: min / avg / max of each phase
        if !st.running && st.stats.iter().any(|s| !s.is_empty()) {
            let cols: Vec<(&str, &str)> = KEY.iter().copied().filter(|(k, _)| st.stats.iter().flatten().any(|(c0, _)| c0 == k)).collect();
            let head = div()
                .flex()
                .gap(px(4.))
                .pb(px(4.))
                .border_b_1()
                .border_color(c(LINE))
                .child(div().w(px(150.)).child(label("Fase · mín / média / máx")))
                .children(cols.iter().map(|(_, n)| div().w(px(118.)).flex().justify_end().child(label(n))));
            let rows = st.phases.iter().enumerate().filter_map(|(i, p)| {
                let stats = st.stats.get(i).filter(|s| !s.is_empty())?;
                Some(
                    div()
                        .flex()
                        .gap(px(4.))
                        .py(px(4.))
                        .text_size(px(11.5))
                        .font_family(NUM_FONT)
                        .text_color(c(if p.targets.is_empty() { MUTED } else { TEXT }))
                        .child(div().w(px(150.)).child(p.name.clone()))
                        .children(cols.iter().map(|(k, _)| {
                            let txt = stats.iter().find(|(c0, _)| c0 == k).map_or("—".to_string(), |(_, s)| format!("{} / {} / {}", fmt(s.min), fmt(s.avg()), fmt(s.max)));
                            div().w(px(118.)).flex().justify_end().child(txt)
                        })),
                )
            });
            d = d.child(label("Resultado por fase")).child(
                div()
                    .id("stress-table")
                    .overflow_x_scroll()
                    .child(div().flex().flex_col().child(head).children(rows)),
            );
        }
        if let Some(f) = st.file.clone().filter(|_| !st.running) {
            d = d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(small(format!("Todas as leituras: {}", f.display()), MUTED))
                    .child(
                        div()
                            .id("stress-open")
                            .ml_auto()
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(c(LINE2))
                            .text_size(px(12.))
                            .cursor_pointer()
                            .hover(|s| s.border_color(c(MUTED)))
                            .on_click(move |_, _, _| markii_core::log::reveal(&f))
                            .child("Abrir pasta"),
                    ),
            );
        }
        d
    }
}
