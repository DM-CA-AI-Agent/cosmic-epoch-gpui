// SPDX-License-Identifier: MPL-2.0

//! A preview of cosmic-monitor's dashboard built on cosmic-gpui.

use std::{collections::VecDeque, time::Duration};

use cosmic_gpui::*;
use gpui::{
    App, AsyncApp, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_platform::application;
use sysinfo::{MINIMUM_CPU_UPDATE_INTERVAL, System};

const HISTORY: usize = 60;
const PAGES: [&str; 2] = ["Dashboard", "CPU"];

struct Dashboard {
    system: System,
    cpu: VecDeque<f32>,
    memory: VecDeque<f32>,
    page: usize,
}

impl Dashboard {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async |this, cx: &mut AsyncApp| {
            loop {
                cx.background_executor()
                    .timer(MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(500)))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    this.sample();
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let mut this = Self {
            system: System::new(),
            cpu: VecDeque::new(),
            memory: VecDeque::new(),
            page: 0,
        };
        this.sample();
        this
    }

    fn sample(&mut self) {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        push(&mut self.cpu, self.system.global_cpu_usage());
        let total = self.system.total_memory().max(1);
        let used = total.saturating_sub(self.system.available_memory());
        push(&mut self.memory, 100.0 * used as f32 / total as f32);
    }

    fn stat(&self, name: &'static str, history: &VecDeque<f32>, cx: &App) -> gpui::Div {
        let now = history.back().copied().unwrap_or(0.0);
        card(cx)
            .flex_1()
            .child(title4(name))
            .child(caption(format!("{now:.0}%")))
            .child(progress_bar(now / 100.0, cx))
            .child(divider(cx))
            .child(line_graph(
                history.iter().copied().collect(),
                100.0,
                px(120.0),
                cx,
            ))
    }

    fn cores(&self, cx: &App) -> gpui::Div {
        card(cx)
            .child(heading("Utilization per core"))
            .children(self.system.cpus().iter().map(|cpu| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(body(cpu.name().to_string()).w(px(56.0)))
                    .child(progress_bar(cpu.cpu_usage() / 100.0, cx))
            }))
    }
}

fn push(history: &mut VecDeque<f32>, value: f32) {
    if history.len() == HISTORY {
        history.pop_front();
    }
    history.push_back(value);
}

impl Render for Dashboard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = PAGES
            .iter()
            .enumerate()
            .map(|(i, name)| {
                NavItem::new(("page", i), *name)
                    .active(self.page == i)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = i;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();

        let content = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(title3(PAGES[self.page]))
            .child(if self.page == 0 {
                div()
                    .flex()
                    .gap_4()
                    .child(self.stat("CPU", &self.cpu, cx))
                    .child(self.stat("Memory", &self.memory, cx))
            } else {
                self.cores(cx)
            });

        app_shell(sidebar, content, cx)
    }
}

fn main() {
    application().run(|cx: &mut App| {
        CosmicTheme::init(cx);
        let bounds = Bounds::centered(None, size(px(1000.0), px(600.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(Dashboard::new),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
