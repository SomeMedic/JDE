//! JDE Service 01. The charts sample the same process tree as the table;
//! collapsing a row never subtracts its children from the totals.
use gpui::{Div, PathBuilder, Rgba, canvas};
use std::collections::VecDeque;

use super::*;

const CAPACITY: usize = 60;

#[derive(Default)]
pub(super) struct History {
    samples: VecDeque<[f64; 2]>,
    failed: bool,
}

fn local(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

fn cpu(value: f64) -> String {
    let value = format!("{value:.1}");
    if crate::nls::is_russian() { value.replace('.', ",") } else { value }
}

fn usage(item: &ProcessItem) -> [f64; 2] {
    item.children.iter().fold([item.load, item.mem / BYTES_PER_MB], |[load, memory], child| {
        let [child_load, child_memory] = usage(child);
        [load + child_load, memory + child_memory]
    })
}

impl History {
    pub(super) fn record(&mut self, root: Option<&ProcessItem>) {
        self.failed = root.is_none();
        let Some(root) = root else {
            // A gap must not connect points across two unrelated intervals.
            self.samples.clear();
            return;
        };
        if self.samples.len() == CAPACITY {
            self.samples.pop_front();
        }
        self.samples.push_back(usage(root));
    }

    pub(super) fn summary(&self, workbench: &Workbench, viewport: Size<Pixels>) -> Div {
        let muted = workbench.foreground_or("descriptionForeground");
        let status = if self.failed {
            local("Data unavailable", "Данные недоступны")
        } else if self.samples.is_empty() {
            local("Updating…", "Обновление…")
        } else {
            local("Live", "В реальном времени")
        };
        let compact = viewport.height < px(405.);
        let header = div()
            .flex()
            .justify_between()
            .items_center()
            .child(
                div()
                    .font_family("JDE Halo Display")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(23.))
                    .child(local("JDE Processes", "Процессы JDE")),
            )
            .child(div().text_size(px(13.)).text_color(muted).child(status));
        let card = |index: usize, title: &'static str, color: Rgba| {
            let value = self
                .samples
                .back()
                .map(|sample| {
                    if index == 0 {
                        format!("{} %", cpu(sample[0]))
                    } else {
                        format!("{} {}", to_fixed_0(sample[1]), local("MB", "МБ"))
                    }
                })
                .unwrap_or_else(|| "—".to_string());
            let samples: Vec<_> = self.samples.iter().map(|s| s[index] as f32).collect();
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .rounded(px(14.))
                .bg(workbench.color("sideBar.background"))
                .px(px(18.))
                .py(px(if compact { 9. } else { 15. }))
                .child(div().text_size(px(13.)).line_height(px(18.)).text_color(muted).child(title))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(22.)).line_height(px(28.)).child(value))
                .when(!compact, |card| card.child(sparkline(samples, color)))
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(if compact { 8. } else { 18. }))
            .px(px(4.))
            .pb(px(10.))
            .child(header)
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(card(0, local("CPU", "Процессор"), workbench.foreground_or("textLink.foreground")))
                    .child(card(1, local("Memory", "Память"), workbench.foreground_or("charts.purple"))),
            )
    }
}

/// Fit measured values to the plot, centering a flat series. A single
/// measurement is a point, never a made-up stretch of historical samples.
fn sparkline(samples: Vec<f32>, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if samples.is_empty() {
                return;
            }
            let low = samples.iter().copied().fold(f32::INFINITY, f32::min);
            let high = samples.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let x = bounds.origin.x + px(2.);
            let y = bounds.origin.y + px(4.);
            let width = bounds.size.width - px(4.);
            let height = bounds.size.height - px(8.);
            let mut line = PathBuilder::stroke(px(1.7));
            if samples.len() == 1 {
                let centre = point(x + width, y + height * 0.5);
                window.paint_quad(
                    gpui::fill(
                        Bounds {
                            origin: centre - point(px(2.), px(2.)),
                            size: size(px(4.), px(4.)),
                        },
                        color,
                    )
                    .corner_radii(px(2.)),
                );
                return;
            }
            for (index, sample) in samples.iter().enumerate() {
                let offset = if high == low { 0.5 } else { (high - *sample) / (high - low) };
                let position = point(x + width * (index as f32 / (samples.len() - 1) as f32), y + height * offset);
                if index == 0 {
                    line.move_to(position);
                } else {
                    line.line_to(position);
                }
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w_full()
    .h(px(42.))
}

/// Keep the original command for hover, copy and debugging. Only identify
/// tools by the executable, never by an arbitrary argument containing its name.
fn presentation(row: &Row) -> (&'static str, String) {
    if row.id == RowId::Header {
        return ("", local("Process", "Процесс").to_owned());
    }
    if row.depth == 2 {
        return ("pulse", "JDE".to_owned());
    }
    if row.cells[0] == EXTENSION_HOST_NAME {
        return ("extensions", local("Extension Host", "Узел расширений").to_owned());
    }
    let exe = row
        .cmd
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches('"')
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .trim_start_matches('-');
    match exe.trim_end_matches(".exe") {
        "zsh" | "bash" | "pwsh" | "powershell" | "cmd" | "fish" | "sh" => ("terminal", format!("{} · {exe}", local("Terminal", "Терминал"))),
        "rust-analyzer" => ("settings-gear", exe.to_owned()),
        _ => ("symbol-event", row.cells[0].clone()),
    }
}

pub(super) fn cells(index: usize, row: &Row, workbench: &Workbench, selected: bool, width: Pixels) -> Div {
    let header = row.id == RowId::Header;
    let muted = workbench.foreground_or("descriptionForeground");
    let (icon, title) = presentation(row);
    let name = div()
        .id(("process-name", index))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(11.))
        .pr(px(6.))
        .when(!header, |name| {
            name.tooltip(workbench.title_tooltip(row.cmd.clone())).child(workbench.icon(
                icon,
                17.,
                15.,
                if selected { workbench.foreground_or("textLink.foreground") } else { muted },
            ))
        })
        .child(div().flex_1().min_w_0().truncate().child(title));
    // Anchor numeric columns to the panel, independently of nesting and twistie indentation.
    let scale = (f32::from(width) / 820.).clamp(0.65, 1.);
    let value = |text: String| div().flex_none().truncate().text_right().when(!header, |d| d.font_family("JDE Halo Mono")).child(text);
    div()
        .h_full()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .pr(px(14.))
        .text_size(px(14.))
        .when(header, |cells| cells.text_size(px(13.)).text_color(muted).pl(px(6.)))
        .when(selected, |cells| cells.text_color(workbench.foreground_or("textLink.foreground")))
        .child(name)
        .child(
            value(if header { local("CPU, %", "ЦП, %").to_owned() } else { cpu(row.load) })
                .w(px(100. * scale))
                .min_w(px(61.)),
        )
        .child(
            value(if header {
                local("Memory, MB", "Память, МБ").to_owned()
            } else {
                row.cells[2].clone()
            })
            .w(px(136. * scale))
            .min_w(px(98.)),
        )
        .child(value(row.cells[3].clone()).w(px(105. * scale)).min_w(px(67.)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ps::ProcessItem;

    #[test]
    fn sampled_totals_include_descendants_reset_on_error_and_keep_only_the_last_minute() {
        let item = |load, mem| ProcessItem {
            pid: 0,
            ppid: 0,
            cmd: String::new(),
            name: String::new(),
            children: vec![],
            mem,
            load,
        };
        let mut root = item(100.1, 23. * BYTES_PER_MB);
        let mut child = item(8.5, 6. * BYTES_PER_MB);
        child.children.push(item(0.4, BYTES_PER_MB));
        root.children.push(child);
        let mut history = History::default();
        history.record(Some(&root));
        assert_eq!(history.samples.back(), Some(&[109., 30.]));
        root.children.clear();
        for index in 0..CAPACITY {
            root.load = index as f64;
            history.record(Some(&root));
        }
        assert_eq!(history.samples.len(), CAPACITY);
        assert_eq!(history.samples.front(), Some(&[0., 23.]));
        history.record(None);
        assert!(history.failed && history.samples.is_empty());
        history.record(Some(&root));
        assert!(!history.failed && history.samples.len() == 1);
    }

    #[test]
    fn process_labels_preserve_command_for_actions_and_only_classify_the_executable() {
        let _ru = crate::nls::test_pack::russian();
        let process = |pid, cmd: &str| ProcessItem {
            pid,
            ppid: 0,
            name: cmd.into(),
            cmd: cmd.into(),
            children: vec![],
            mem: 0.,
            load: 0.,
        };
        let mut root = process(2, "jde");
        root.children.push(process(3, "/bin/zsh -l"));
        root.children.push(process(4, "tool --search rust-analyzer"));
        let rows = visible_rows(Some(&root), "jde", &HashSet::new());
        assert_eq!(presentation(&rows[2]).1, "Терминал · zsh");
        assert_eq!(rows[2].cmd, "/bin/zsh -l");
        assert_eq!(presentation(&rows[3]).1, "tool --search rust-analyzer");
    }

    #[test]
    fn russian_cpu_values_keep_fractional_percentages() {
        let _ru = crate::nls::test_pack::russian();
        assert_eq!(cpu(2.8), "2,8");
        assert_eq!(cpu(110.), "110,0");
    }
}
