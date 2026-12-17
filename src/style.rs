//! Visual identity: monochrome, hairlines instead of boxes, color reserved
//! for VM state. Two palettes; every style picks one from the active theme.

use iced::theme::Palette;
use iced::widget::{button, container, rule, scrollable, text, text_input, toggler};
use iced::{Background, Border, Color, Element, Shadow, Theme, Vector, color};

use crate::backend::VmState;

#[derive(Debug, Clone, Copy)]
pub struct Colors {
    pub bg: Color,
    pub sidebar: Color,
    pub hover: Color,
    pub selected: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub green: Color,
    pub amber: Color,
    pub red: Color,
}

pub const DARK: Colors = Colors {
    bg: color!(0x111317),
    sidebar: color!(0x15171c),
    hover: color!(0x1c1f25),
    selected: color!(0x23262d),
    line: color!(0x24272e),
    text: color!(0xe8e9ec),
    muted: color!(0x8b909a),
    faint: color!(0x5a5f69),
    green: color!(0x4ade80),
    amber: color!(0xfbbf24),
    red: color!(0xf87171),
};

pub const LIGHT: Colors = Colors {
    bg: color!(0xffffff),
    sidebar: color!(0xf7f7f8),
    hover: color!(0xefeff1),
    selected: color!(0xe8e8eb),
    line: color!(0xe7e7ea),
    text: color!(0x16181c),
    muted: color!(0x6a6f78),
    faint: color!(0xa3a7ae),
    green: color!(0x16a34a),
    amber: color!(0xd97706),
    red: color!(0xdc2626),
};

pub fn colors(theme: &Theme) -> Colors {
    if theme.extended_palette().is_dark { DARK } else { LIGHT }
}

pub fn theme(dark: bool) -> Theme {
    let c = if dark { DARK } else { LIGHT };
    Theme::custom(
        if dark { "Casulo Noite" } else { "Casulo Dia" },
        Palette {
            background: c.bg,
            text: c.text,
            primary: c.text,
            success: c.green,
            warning: c.amber,
            danger: c.red,
        },
    )
}

pub fn state_color(c: &Colors, state: VmState) -> Color {
    match state {
        VmState::Running => c.green,
        VmState::Paused | VmState::Suspended | VmState::ShuttingDown => c.amber,
        VmState::Crashed => c.red,
        VmState::Shutoff | VmState::Unknown => c.faint,
    }
}

fn radius(r: f32) -> Border {
    Border::default().rounded(r)
}

fn hovered(status: button::Status) -> bool {
    matches!(status, button::Status::Hovered | button::Status::Pressed)
}

// --- surfaces ---------------------------------------------------------------

pub fn window(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default().background(c.bg).color(c.text)
}

pub fn sidebar(t: &Theme) -> container::Style {
    container::Style::default().background(colors(t).sidebar)
}

pub fn panel(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default().border(Border { color: c.line, width: 1.0, radius: 12.0.into() })
}

pub fn search_box(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default()
        .background(c.bg)
        .border(Border { color: c.line, width: 1.0, radius: 8.0.into() })
}

pub fn tooltip(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default()
        .background(c.text)
        .color(c.bg)
        .border(radius(6.0))
        .shadow(Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.18),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        })
}

/// Behind the guest screen: always dark, like a monitor's bezel.
pub fn console_bg(_: &Theme) -> container::Style {
    container::Style::default().background(color!(0x0b0c0e))
}

pub fn backdrop(_: &Theme) -> container::Style {
    container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, 0.45))
}

pub fn modal(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default()
        .background(c.bg)
        .color(c.text)
        .border(Border { color: c.line, width: 1.0, radius: 14.0.into() })
        .shadow(Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.3),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 32.0,
        })
}

pub fn error_bar(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default()
        .background(Color { a: 0.08, ..c.red })
        .color(c.red)
        .border(Border { color: Color { a: 0.25, ..c.red }, width: 1.0, radius: 8.0.into() })
}

// --- text -------------------------------------------------------------------

pub fn plain(t: &Theme) -> text::Style {
    text::Style { color: Some(colors(t).text) }
}

pub fn notice_bar(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default()
        .background(c.hover)
        .color(c.text)
        .border(Border { color: c.line, width: 1.0, radius: 8.0.into() })
}

pub fn muted(t: &Theme) -> text::Style {
    text::Style { color: Some(colors(t).muted) }
}

pub fn faint(t: &Theme) -> text::Style {
    text::Style { color: Some(colors(t).faint) }
}

pub fn danger_text(t: &Theme) -> text::Style {
    text::Style { color: Some(colors(t).red) }
}

pub fn hairline(t: &Theme) -> rule::Style {
    rule::Style { color: colors(t).line, radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true }
}

// --- inputs -----------------------------------------------------------------

/// Borderless input; the surrounding `search_box` draws the frame.
pub fn bare_input(t: &Theme, _: text_input::Status) -> text_input::Style {
    let c = colors(t);
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border::default(),
        icon: c.muted,
        placeholder: c.faint,
        value: c.text,
        selection: Color { a: 0.25, ..c.muted },
    }
}

pub fn toggle(t: &Theme, status: toggler::Status) -> toggler::Style {
    let c = colors(t);
    let (on, disabled) = match status {
        toggler::Status::Active { is_toggled } | toggler::Status::Hovered { is_toggled } => (is_toggled, false),
        toggler::Status::Disabled { is_toggled } => (is_toggled, true),
    };
    let mut s = toggler::default(t, status);
    let track = if on { c.text } else { c.selected };
    s.background = Background::Color(if disabled { Color { a: 0.4, ..track } } else { track });
    s.foreground = Background::Color(if on { c.bg } else { c.muted });
    s.background_border_width = 0.0;
    s.foreground_border_width = 0.0;
    s
}

// --- buttons ----------------------------------------------------------------

/// Filled, inverted: the one main action on screen.
pub fn primary(t: &Theme, status: button::Status) -> button::Style {
    let c = colors(t);
    let a = match status {
        button::Status::Hovered => 0.86,
        button::Status::Pressed => 0.76,
        button::Status::Disabled => 0.35,
        button::Status::Active => 1.0,
    };
    button::Style {
        background: Some(Background::Color(Color { a, ..c.text })),
        text_color: c.bg,
        border: radius(8.0),
        ..button::Style::default()
    }
}

/// Outlined, quiet: secondary actions with text.
pub fn outline(t: &Theme, status: button::Status) -> button::Style {
    let c = colors(t);
    button::Style {
        background: hovered(status).then_some(Background::Color(c.hover)),
        text_color: c.text,
        border: Border { color: c.line, width: 1.0, radius: 8.0.into() },
        ..button::Style::default()
    }
}

/// Invisible until hovered: icon-only buttons.
pub fn ghost(t: &Theme, status: button::Status) -> button::Style {
    let c = colors(t);
    button::Style {
        background: hovered(status).then_some(Background::Color(c.hover)),
        text_color: c.text,
        border: radius(8.0),
        ..button::Style::default()
    }
}

pub fn danger(t: &Theme, status: button::Status) -> button::Style {
    let c = colors(t);
    let a = if hovered(status) { 1.0 } else { 0.9 };
    button::Style {
        background: Some(Background::Color(Color { a, ..c.red })),
        text_color: Color::WHITE,
        border: radius(8.0),
        ..button::Style::default()
    }
}

pub fn list_item(t: &Theme, status: button::Status, selected: bool) -> button::Style {
    let c = colors(t);
    let bg = if selected {
        Some(c.selected)
    } else if hovered(status) {
        Some(c.hover)
    } else {
        None
    };
    button::Style {
        background: bg.map(Background::Color),
        text_color: c.text,
        border: radius(8.0),
        ..button::Style::default()
    }
}

// --- small composites -------------------------------------------------------

/// A small circle in the VM's state color.
/// A choice card (radio-like): outlined, stronger border when selected.
pub fn tabs(t: &Theme) -> container::Style {
    let c = colors(t);
    container::Style::default().background(c.hover).border(radius(8.0))
}

pub fn tab(t: &Theme, status: button::Status, selected: bool) -> button::Style {
    let c = colors(t);
    button::Style {
        background: selected.then_some(Background::Color(c.bg)),
        text_color: if selected || hovered(status) { c.text } else { c.muted },
        border: radius(6.0),
        ..button::Style::default()
    }
}

pub fn danger_outline(t: &Theme, status: button::Status) -> button::Style {
    let c = colors(t);
    button::Style {
        background: hovered(status).then_some(Background::Color(Color { a: 0.08, ..c.red })),
        text_color: c.red,
        border: Border { color: Color { a: 0.4, ..c.red }, width: 1.0, radius: 8.0.into() },
        ..button::Style::default()
    }
}

pub fn code_editor(t: &Theme, _: iced::widget::text_editor::Status) -> iced::widget::text_editor::Style {
    let c = colors(t);
    iced::widget::text_editor::Style {
        background: Background::Color(c.sidebar),
        border: Border { color: c.line, width: 1.0, radius: 8.0.into() },
        placeholder: c.faint,
        value: c.text,
        selection: Color { a: 0.3, ..c.muted },
    }
}

pub fn choice(t: &Theme, status: button::Status, selected: bool) -> button::Style {
    let c = colors(t);
    button::Style {
        background: Some(Background::Color(if hovered(status) || selected { c.hover } else { c.bg })),
        text_color: c.text,
        border: Border { color: if selected { c.text } else { c.line }, width: 1.0, radius: 10.0.into() },
        ..button::Style::default()
    }
}

/// Status dot for a network.
pub fn net_dot<'a, M: 'a>(active: bool, size: f32) -> Element<'a, M> {
    dot(if active { VmState::Running } else { VmState::Shutoff }, size)
}

pub fn dot<'a, M: 'a>(state: VmState, size: f32) -> Element<'a, M> {
    container(text(""))
        .width(size)
        .height(size)
        .style(move |t| {
            container::Style::default()
                .background(state_color(&colors(t), state))
                .border(radius(size / 2.0))
        })
        .into()
}

/// Thin overlay scrollbar that stays invisible until the pointer is over the
/// scrollable area, then fades in; a bit stronger while grabbed.
pub fn scroll<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> scrollable::Scrollable<'a, M> {
    use scrollable::{Direction, Scrollbar};
    scrollable(content)
        .direction(Direction::Vertical(Scrollbar::new().width(6).scroller_width(6).margin(3)))
        .style(scrollbar)
}

pub fn scrollbar(t: &Theme, status: scrollable::Status) -> scrollable::Style {
    let c = colors(t);
    let alpha = match status {
        scrollable::Status::Active { .. } => 0.0,
        scrollable::Status::Hovered { is_vertical_scrollbar_hovered: false, .. } => 0.35,
        _ => 0.6,
    };
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(Color { a: alpha, ..c.muted }),
            border: Border { radius: 3.0.into(), ..Border::default() },
        },
    };
    let base = scrollable::default(t, status);
    scrollable::Style { container: container::Style::default(), vertical_rail: rail, horizontal_rail: rail, gap: None, ..base }
}
