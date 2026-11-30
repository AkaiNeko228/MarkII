//! The Benchmark sheet: runs `markii_core::bench` and shows the scores, the
//! hottest the CPU got meanwhile and the past runs.
use crate::theme::*;
use crate::view::{label, num, small, Dashboard};
use gpui::{div, prelude::*, px, Context, Div, FontWeight, MouseButton, Stateful};
use markii_core::bench::{self, Step};

fn fmt(v: f64, unit: &str) -> String {
    if v <= 0.0 {
        "—".into()
    } else if v >= 100.0 {
        format!("{v:.0}{unit}")
    } else {
        format!("{v:.1}{unit}")
    }
}

fn step_value(r: &bench::Result, s: Step) -> f64 {
    match s {
        Step::CpuSingle => r.cpu_single,
        Step::CpuMulti => r.cpu_multi,
        Step::Memory => r.mem_gbs,
        Step::DiskWrite => r.disk_write,
        Step::DiskRead => r.disk_read,
    }
}

fn step_unit(s: Step) -> &'static str {
    match s {
        Step::CpuSingle | Step::CpuMulti => " pts",
        Step::Memory => " GB/s",
        Step::DiskWrite | Step::DiskRead => " MB/s",
    }
}

fn step_color(s: Step) -> u32 {
    match s {
        Step::CpuSingle | Step::CpuMulti => AMBER,
        Step::Memory => INDIGO,
        Step::DiskWrite | Step::DiskRead => CYAN,
    }
}

impl Dashboard {
    pub(crate) fn open_bench(&mut self) {
        bench::clean_leftovers();
        if !markii_core::stress::global().running() {
            markii_core::stress::clean_leftovers();
        }
        self.bench = Some(bench::history());
    }

    pub(crate) fn bench_sheet(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let st = bench::global().state();
        let history = self.bench.clone().unwrap_or_default();
        let best = |s: Step| history.iter().map(|r| step_value(r, s)).fold(0.0f64, f64::max);
        let cur = st.current.clone();
        let stress_on = markii_core::stress::global().running();

        let btn = |id: &'static str, txt: String, primary: bool| {
            div()
                .id(id)
                .px(px(14.))
                .py(px(7.))
                .rounded(px(4.))
                .font_family(NUM_FONT)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.5))
                .cursor_pointer()
                .when(primary, |d| d.bg(c(AMBER)).text_color(c(0x1a1205)))
                .when(!primary, |d| d.border_1().border_color(c(LINE2)).hover(|s| s.border_color(c(MUTED))))
                .child(txt)
        };

        let start = if st.running {
            btn("bench-stop", "■  Parar".into(), false).on_click(cx.listener(|_, _, _, cx| {
                std::thread::spawn(|| bench::global().stop());
                cx.notify();
            }))
        } else {
            btn("bench-start", if cur.is_some() { "▶  Rodar de novo".into() } else { "▶  Iniciar benchmark".into() }, true).on_click(cx.listener(
                |this, _, _, cx| {
                    if markii_core::stress::global().running() {
                        return;
                    }
                    let name = this.t.as_ref().map(|t| crate::view::clean_cpu(&t.cpu.name)).unwrap_or_default();
                    bench::global().start(name);
                    cx.notify();
                },
            ))
        };

        // one row per test: name, bar (progress while it runs, the score against
        // the best saved run after), value
        let rows = Step::ALL.iter().map(|&s| {
            let running_now = st.running && st.step == Some(s);
            let done = cur.as_ref().map_or(0.0, |r| step_value(r, s));
            let top = best(s).max(done);
            let frac = if running_now {
                st.frac
            } else if done > 0.0 && top > 0.0 {
                (done / top) as f32
            } else {
                0.0
            };
            let value = if running_now {
                format!("{:.0}%", st.frac * 100.0)
            } else {
                fmt(done, step_unit(s))
            };
            let color = step_color(s);
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(6.))
                .child(div().w(px(170.)).text_size(px(12.5)).text_color(c(if running_now { TEXT } else { MUTED })).child(s.label()))
                .child(
                    div()
                        .flex_1()
                        .h(px(8.))
                        .rounded(px(4.))
                        .bg(c(PANEL2))
                        .child(div().h_full().rounded(px(4.)).w(gpui::relative(frac.clamp(0.0, 1.0))).bg(c(color))),
                )
                .child(num(value, 13.).w(px(96.)).flex().justify_end().text_color(c(if done > 0.0 || running_now { TEXT } else { DIM })))
        });

        let summary = cur.as_ref().filter(|r| r.cpu_single > 0.0).map(|r| {
            let mut parts = vec![format!("{} · {} threads", if r.cpu.is_empty() { "CPU" } else { &r.cpu }, r.threads)];
            if let Some(t) = r.max_temp {
                parts.push(format!("máx. {t:.0} °C"));
            }
            if let Some(m) = r.max_mhz {
                parts.push(format!("até {m} MHz"));
            }
            small(parts.join(" · "), MUTED)
        });

        let hist_rows = history.iter().take(10).enumerate().map(|(i, r)| {
            let cell = |v: f64, unit: &str| div().w(px(86.)).flex().justify_end().child(fmt(v, unit));
            div()
                .flex()
                .gap(px(6.))
                .py(px(4.))
                .text_size(px(11.5))
                .text_color(c(if i == 0 { TEXT } else { MUTED }))
                .font_family(NUM_FONT)
                .child(div().w(px(118.)).child(r.date.clone()))
                .child(cell(r.cpu_single, ""))
                .child(cell(r.cpu_multi, ""))
                .child(cell(r.mem_gbs, ""))
                .child(cell(r.disk_write, ""))
                .child(cell(r.disk_read, ""))
                .child(div().flex_1().flex().justify_end().child(r.max_temp.map_or("—".into(), |t| format!("{t:.0} °C"))))
        });
        let hist_head = div()
            .flex()
            .gap(px(6.))
            .pb(px(4.))
            .border_b_1()
            .border_color(c(LINE))
            .child(div().w(px(118.)).child(label("Quando")))
            .child(div().w(px(86.)).flex().justify_end().child(label("1 núcleo")))
            .child(div().w(px(86.)).flex().justify_end().child(label("Todos")))
            .child(div().w(px(86.)).flex().justify_end().child(label("GB/s")))
            .child(div().w(px(86.)).flex().justify_end().child(label("Escrita")))
            .child(div().w(px(86.)).flex().justify_end().child(label("Leitura")))
            .child(div().flex_1().flex().justify_end().child(label("Temp.")));

        let bench_body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(small(
                "Mede a CPU (1 núcleo e todos), a velocidade da memória e a do disco. Leva cerca de 30 segundos. \
                 Feche jogos e programas pesados antes, para o resultado não variar. O teste de disco grava um \
                 arquivo de até 1 GB na pasta do Mark II e o apaga no fim.",
                MUTED,
            ))
            .child(div().flex().items_center().gap(px(10.)).child(start).when_some(summary, |d, s| d.child(s)))
            .when_some(st.error.clone().filter(|e| e != "parado"), |d, e| d.child(small(format!("⚠ {e}"), ORANGE)))
            .child(div().flex().flex_col().children(rows))
            .child(small("A barra compara com o melhor resultado salvo. Pontos de CPU são comparáveis com o app de Android.", DIM))
            .when(!history.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .pt(px(6.))
                        .child(label("Resultados anteriores"))
                        .child(
                            div()
                                .id("bench-clear")
                                .ml_auto()
                                .text_size(px(11.5))
                                .text_color(c(MUTED))
                                .cursor_pointer()
                                .hover(|s| s.text_color(c(RED)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    bench::clear_history();
                                    this.bench = Some(Vec::new());
                                    cx.notify();
                                }))
                                .child("Apagar histórico"),
                        ),
                )
                .child(div().flex().flex_col().child(hist_head).children(hist_rows))
            });

        let tab = |id: &'static str, txt: &'static str, n: u8, on: bool| {
            div()
                .id(id)
                .px(px(12.))
                .py(px(5.))
                .rounded(px(4.))
                .text_size(px(12.5))
                .cursor_pointer()
                .when(on, |d| d.bg(c(PANEL2)).text_color(c(TEXT)).border_1().border_color(c(LINE2)))
                .when(!on, |d| d.text_color(c(MUTED)).hover(|s| s.text_color(c(TEXT))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.bench_tab = n;
                    cx.notify();
                }))
                .child(txt)
        };
        let tabs = div()
            .flex()
            .gap(px(6.))
            .child(tab("tab-bench", "⏱  Benchmark", 0, self.bench_tab == 0))
            .child(tab("tab-stress", "🔥  Teste de stress · experimental", 1, self.bench_tab == 1));

        let k = crate::view::sheet_appear("bench");
        div()
            .id("bench-modal")
            .absolute()
            .inset_0()
            .bg(ca(0, 0.65 * k))
            .opacity(k)
            .pt(px((1.0 - k) * 24.))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("bench-sheet")
                    .w(px(680.))
                    .max_h(gpui::relative(0.92))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll[3].handle)
                    .bg(c(PANEL))
                    .relative()
                    .border_1()
                    .border_color(c(LINE2))
                    .rounded(px(6.))
                    .px(px(18.))
                    .pt(px(14.))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().absolute().top(px(-1.)).left(px(-1.)).right(px(-1.)).h(px(2.)).bg(c(GREEN)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(num(if self.bench_tab == 0 { "Benchmark" } else { "Teste de stress" }, 15.))
                            .child(small(
                                if st.running {
                                    format!("benchmark rodando · {}", st.step.map_or("", |s| s.label()))
                                } else if stress_on {
                                    "stress rodando".into()
                                } else {
                                    "parado".into()
                                },
                                if st.running || stress_on { GREEN } else { MUTED },
                            ))
                            .child(
                                div()
                                    .id("bench-close")
                                    .ml_auto()
                                    .px(px(8.))
                                    .cursor_pointer()
                                    .text_color(c(MUTED))
                                    .hover(|s| s.text_color(c(TEXT)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        // closing the sheet ends a run: nothing keeps going unseen
                                        std::thread::spawn(|| {
                                            bench::global().stop();
                                            markii_core::stress::global().stop();
                                        });
                                        this.bench = None;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    )
                    .child(tabs)
                    .when(self.bench_tab == 0, |d| d.child(bench_body))
                    .when(self.bench_tab == 1, |d| d.child(self.stress_body(cx)))
            )
    }

    /// A run that just finished goes to the top of the history shown.
    pub(crate) fn bench_tick(&mut self) {
        let Some(h) = self.bench.as_mut() else { return };
        let st = bench::global().state();
        if let Some(r) = st.current.filter(|_| !st.running) {
            if r.cpu_single > 0.0 && h.first() != Some(&r) && r.disk_read > 0.0 {
                h.insert(0, r);
            }
        }
    }
}
