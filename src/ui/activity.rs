//! Recent activity of a running VM: CPU, disk and network rates kept as a
//! short history and drawn as sparklines.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{canvas as canvas_widget, column, container, row, rule, text};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, Renderer, Theme};

use crate::backend::{Io, VmInfo, VmState};
use crate::icons::{Icon, icon};
use crate::{App, Message, SEMIBOLD, style};

/// Samples kept per series: two minutes at the 2 s refresh.
const POINTS: usize = 60;
const WINDOW: &str = "últimos 2 min";

#[derive(Default)]
pub struct History {
    last: Option<(Instant, u64, Io)>,
    pub cpu: VecDeque<f32>,
    pub disk_read: VecDeque<f32>,
    pub disk_write: VecDeque<f32>,
    pub net_rx: VecDeque<f32>,
    pub net_tx: VecDeque<f32>,
}

impl History {
    pub fn cpu_now(&self) -> f32 {
        self.cpu.back().copied().unwrap_or(0.0)
    }
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() == POINTS {
        q.pop_front();
    }
    q.push_back(v);
}

/// Takes a sample from fresh VM data. Readings closer than ~1 s apart are
/// skipped: event-driven refreshes can arrive milliseconds after each other.
pub fn sample(history: &mut HashMap<String, History>, vms: &[VmInfo]) {
    let now = Instant::now();
    history.retain(|uuid, _| vms.iter().any(|v| &v.uuid == uuid));
    for vm in vms {
        let h = history.entry(vm.uuid.clone()).or_default();
        if vm.state != VmState::Running {
            *h = History::default();
            continue;
        }
        let io = vm.io.unwrap_or_default();
        if let Some((t, cpu_ns, prev)) = h.last {
            let dt = now.duration_since(t);
            if dt < Duration::from_millis(900) {
                continue;
            }
            let secs = dt.as_secs_f64();
            let wall_ns = secs * 1e9 * vm.vcpus.max(1) as f64;
            let cpu = (vm.cpu_time_ns.saturating_sub(cpu_ns) as f64 / wall_ns * 100.0).clamp(0.0, 100.0);
            let rate = |a: u64, b: u64| (a.saturating_sub(b) as f64 / secs) as f32;
            push(&mut h.cpu, cpu as f32);
            push(&mut h.disk_read, rate(io.disk_read, prev.disk_read));
            push(&mut h.disk_write, rate(io.disk_write, prev.disk_write));
            push(&mut h.net_rx, rate(io.net_rx, prev.net_rx));
            push(&mut h.net_tx, rate(io.net_tx, prev.net_tx));
        }
        h.last = Some((now, vm.cpu_time_ns, io));
    }
}

/// Bytes per second, compact: 0 B/s, 840 KiB/s, 12.4 MiB/s.
pub fn rate(bps: f32) -> String {
    let units = ["B/s", "KiB/s", "MiB/s", "GiB/s"];
    let mut v = bps.max(0.0);
    let mut u = 0;
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 || v >= 100.0 { format!("{v:.0} {}", units[u]) } else { format!("{v:.1} {}", units[u]) }
}

/// Series colors: categorical slots 1 and 2 of the validated palette,
/// stepped per theme.
pub fn series_colors(dark: bool) -> [Color; 2] {
    if dark {
        [iced::color!(0x338ced), iced::color!(0xe76624)]
    } else {
        [iced::color!(0x257de0), iced::color!(0xf47230)]
    }
}

struct Spark<'a> {
    /// (values, color, name shown on hover; empty for a lone series)
    series: Vec<(&'a VecDeque<f32>, Color, &'static str)>,
    /// Fixed top of the scale (CPU: 100), or None to fit the data.
    max: Option<f32>,
    format: fn(f32) -> String,
    colors: style::Colors,
}

impl Spark<'_> {
    fn top(&self) -> f32 {
        self.max.unwrap_or_else(|| {
            let m = self.series.iter().flat_map(|(s, _, _)| s.iter().copied()).fold(0.0f32, f32::max);
            // A floor keeps idle noise from filling the chart.
            (m * 1.15).max(64.0 * 1024.0)
        })
    }
}

impl canvas::Program<Message> for Spark<'_> {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let pad = 3.0;
        let top = self.top();
        let x = |i: usize, len: usize| w - (len - 1 - i) as f32 * (w / (POINTS - 1) as f32);
        let y = |v: f32| pad + (h - 2.0 * pad) * (1.0 - (v / top).clamp(0.0, 1.0));

        // Recessive baseline.
        frame.stroke(
            &Path::line(Point::new(0.0, h - 0.5), Point::new(w, h - 0.5)),
            Stroke::default().with_width(1.0).with_color(self.colors.line),
        );

        for (s, color, _) in &self.series {
            if s.len() < 2 {
                continue;
            }
            let line = Path::new(|p| {
                for (i, v) in s.iter().enumerate() {
                    let pt = Point::new(x(i, s.len()), y(*v));
                    if i == 0 { p.move_to(pt) } else { p.line_to(pt) }
                }
            });
            frame.stroke(&line, Stroke::default().with_width(2.0).with_color(*color).with_line_join(canvas::LineJoin::Round));
        }

        // Hover: crosshair, a dot per series, and the values at that moment.
        let len = self.series.iter().map(|(s, _, _)| s.len()).max().unwrap_or(0);
        if let Some(p) = cursor.position_in(bounds).filter(|_| len >= 2) {
            let step = w / (POINTS - 1) as f32;
            let back = ((w - p.x) / step).round() as usize;
            if back < len {
                let i = len - 1 - back;
                let cx = x(i, len);
                frame.stroke(
                    &Path::line(Point::new(cx, 0.0), Point::new(cx, h)),
                    Stroke::default().with_width(1.0).with_color(self.colors.faint),
                );
                let mut label = format!("há {} s", back * 2);
                for (s, color, name) in &self.series {
                    if let Some(v) = s.get(i) {
                        // 2px ring in the surface color keeps the dot off the line.
                        frame.fill(&Path::circle(Point::new(cx, y(*v)), 5.0), self.colors.bg);
                        frame.fill(&Path::circle(Point::new(cx, y(*v)), 4.0), *color);
                        let sep = if name.is_empty() { "" } else { " " };
                        label.push_str(&format!(" · {name}{sep}{}", (self.format)(*v)));
                    }
                }
                let right = cx > w / 2.0;
                frame.fill_text(Text {
                    content: label,
                    position: Point::new(if right { cx - 6.0 } else { cx + 6.0 }, 2.0),
                    color: self.colors.text,
                    size: 11.0.into(),
                    align_x: if right { iced::widget::text::Alignment::Right } else { iced::widget::text::Alignment::Left },
                    ..Text::default()
                });
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _: &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) { mouse::Interaction::Crosshair } else { mouse::Interaction::default() }
    }
}

impl App {
    /// The activity panel for a running VM.
    pub(crate) fn activity<'a>(&'a self, vm: &'a VmInfo) -> Option<Element<'a, Message>> {
        if vm.state != VmState::Running {
            return None;
        }
        let h = self.history.get(&vm.uuid)?;
        let c = self.colors();
        let [c1, c2] = series_colors(self.dark);

        let key = |color: Color, name: &'a str, value: String| {
            row![
                container(text(""))
                    .width(8)
                    .height(8)
                    .style(move |_| container::Style::default().background(color).border(iced::Border::default().rounded(2))),
                text(name).size(12).style(style::muted),
                text(value).size(13),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        };
        let last = |q: &VecDeque<f32>| q.back().copied().unwrap_or(0.0);

        let tile = |i: Icon, label: &'a str, values: Element<'a, Message>, spark: Spark<'a>| -> Element<'a, Message> {
            column![
                row![icon(i, 15.0, c.muted), text(label).size(12).style(style::muted)].spacing(7).align_y(Alignment::Center),
                container(values).height(44),
                canvas_widget(spark).width(Length::Fill).height(56),
            ]
            .spacing(10)
            .padding([16, 20])
            .width(Length::Fill)
            .into()
        };

        let cpu = tile(
            Icon::Cpu,
            "Processador",
            text(format!("{:.0}%", h.cpu_now())).size(20).into(),
            Spark { series: vec![(&h.cpu, c1, "")], max: Some(100.0), format: |v| format!("{v:.0}%"), colors: c },
        );
        let disk = tile(
            Icon::Disk,
            "Disco",
            column![key(c1, "Leitura", rate(last(&h.disk_read))), key(c2, "Escrita", rate(last(&h.disk_write)))]
                .spacing(4)
                .into(),
            Spark { series: vec![(&h.disk_read, c1, "leitura"), (&h.disk_write, c2, "escrita")], max: None, format: rate, colors: c },
        );
        let net = tile(
            Icon::Network,
            "Rede",
            column![key(c1, "Recebido", rate(last(&h.net_rx))), key(c2, "Enviado", rate(last(&h.net_tx)))]
                .spacing(4)
                .into(),
            Spark { series: vec![(&h.net_rx, c1, "recebido"), (&h.net_tx, c2, "enviado")], max: None, format: rate, colors: c },
        );
        let divider = || rule::vertical(1).style(style::hairline);

        Some(
            column![
                row![
                    text("Atividade").size(13).font(SEMIBOLD),
                    iced::widget::space().width(Length::Fill),
                    text(WINDOW).size(12).style(style::faint),
                ],
                container(row![cpu, divider(), disk, divider(), net].height(Length::Shrink)).style(style::panel),
            ]
            .spacing(10)
            .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_rates() {
        assert_eq!(rate(0.0), "0 B/s");
        assert_eq!(rate(1536.0), "1.5 KiB/s");
        assert_eq!(rate(200.0 * 1024.0 * 1024.0), "200 MiB/s");
    }
}
