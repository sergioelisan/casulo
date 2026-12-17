//! Outline icons in the spirit of Ant Design's "Outlined" set: 24px grid,
//! 1.75px round strokes, simple geometry. Drawn in black and tinted at
//! render time, so one SVG serves both themes.

use iced::widget::{Svg, svg};
use iced::{Color, Length};

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Logo,
    Play,
    Pause,
    Power,
    Reload,
    Bolt,
    Desktop,
    Search,
    Sun,
    Moon,
    Cpu,
    Memory,
    Apps,
    Clock,
    Disk,
    Disc,
    Close,
    Folder,
    Plus,
    Copy,
    Check,
    Circle,
    Settings,
    Trash,
    Network,
    Minus,
    Edit,
    Usb,
    Chip,
    Hibernate,
    Back,
    Keyboard,
    Expand,
    Shrink,
    Eject,
    Code,
    Speed,
    External,
}

fn body(icon: Icon) -> &'static str {
    match icon {
        Icon::Logo => r#"<path d="M12 2.5v1.5"/><ellipse cx="12" cy="13" rx="6" ry="8.5"/><path d="M6.4 10c3.7 1.5 7.5 1.5 11.2 0"/><path d="M6.1 14c3.9 1.7 7.9 1.7 11.8 0"/><path d="M7.4 18c3 1.2 6.2 1.2 9.2 0"/>"#,
        Icon::Play => r#"<path d="M8 5.5v13l10.5-6.5z"/>"#,
        Icon::Pause => r#"<path d="M9 6v12M15 6v12"/>"#,
        Icon::Power => r#"<path d="M12 3.5v8"/><path d="M6.7 6.8a7.5 7.5 0 1 0 10.6 0"/>"#,
        Icon::Reload => r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3"/><path d="M19.5 4v4h-4"/>"#,
        Icon::Bolt => r#"<path d="M13 2.5 5.5 13h6l-1 8.5L18 11h-6z"/>"#,
        Icon::Desktop => r#"<rect x="3" y="4" width="18" height="12.5" rx="2"/><path d="M8.5 20.5h7M12 16.5v4"/>"#,
        Icon::Search => r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>"#,
        Icon::Sun => r#"<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M4.6 4.6 6 6M18 18l1.4 1.4M2.5 12h2M19.5 12h2M4.6 19.4 6 18M18 6l1.4-1.4"/>"#,
        Icon::Moon => r#"<path d="M20 14.5A8.5 8.5 0 1 1 9.5 4a6.8 6.8 0 0 0 10.5 10.5z"/>"#,
        Icon::Cpu => r#"<rect x="7" y="7" width="10" height="10" rx="1.5"/><path d="M9.5 3.5V7M14.5 3.5V7M9.5 17v3.5M14.5 17v3.5M3.5 9.5H7M3.5 14.5H7M17 9.5h3.5M17 14.5h3.5"/>"#,
        Icon::Memory => r#"<rect x="3" y="7" width="18" height="10" rx="1.5"/><path d="M7.5 10.5v3M12 10.5v3M16.5 10.5v3M7 17v2.5M17 17v2.5"/>"#,
        Icon::Apps => r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.2"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.2"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.2"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.2"/>"#,
        Icon::Clock => r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>"#,
        Icon::Disk => r#"<path d="M3.5 13.5 6.5 5h11l3 8.5"/><rect x="3.5" y="13.5" width="17" height="6.5" rx="1.8"/><path d="M16.5 16.8h.01"/>"#,
        Icon::Disc => r#"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="2.5"/>"#,
        Icon::Close => r#"<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>"#,
        Icon::Folder => r#"<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>"#,
        Icon::Plus => r#"<path d="M12 5.5v13M5.5 12h13"/>"#,
        Icon::Check => r#"<circle cx="12" cy="12" r="8.5"/><path d="m8.5 12.2 2.4 2.4 4.6-4.9"/>"#,
        Icon::Circle => r#"<circle cx="12" cy="12" r="8.5"/>"#,
        Icon::Settings => r#"<circle cx="12" cy="12" r="3"/><path d="M12 2.8l1.6 2.3 2.7-.6.6 2.7 2.3 1.6-1.2 2.5 1.2 2.5-2.3 1.6-.6 2.7-2.7-.6L12 21.2l-1.6-2.3-2.7.6-.6-2.7-2.3-1.6 1.2-2.5-1.2-2.5 2.3-1.6.6-2.7 2.7.6z"/>"#,
        Icon::Trash => r#"<path d="M4.5 6.5h15M9.5 6.5V4.5h5v2M6.5 6.5l1 13h9l1-13M10 10.5v5.5M14 10.5v5.5"/>"#,
        Icon::Network => r#"<rect x="9" y="3.5" width="6" height="5" rx="1"/><rect x="3" y="15.5" width="6" height="5" rx="1"/><rect x="15" y="15.5" width="6" height="5" rx="1"/><path d="M12 8.5v3.5M6 15.5V12h12v3.5"/>"#,
        Icon::Minus => r#"<path d="M5.5 12h13"/>"#,
        Icon::Edit => r#"<path d="M4.5 19.5h4l10-10a2.8 2.8 0 0 0-4-4l-10 10z"/><path d="m13 7 4 4"/>"#,
        Icon::Usb => r#"<path d="M12 21V4.5"/><path d="m9.5 7 2.5-3 2.5 3"/><path d="M12 17.5 7.5 14v-3"/><path d="m12 15 4.5-3V9.5"/><circle cx="7.5" cy="9.8" r="1.2"/><rect x="15.3" y="7.3" width="2.4" height="2.4" rx=".4"/><circle cx="12" cy="20" r="1.3"/>"#,
        Icon::Chip => r#"<rect x="3.5" y="6.5" width="17" height="11" rx="1.5"/><path d="M7 17.5v3M11 17.5v3M15 17.5v3M7.5 10h4v4h-4z"/><path d="M14.5 10.5h3M14.5 13.5h3"/>"#,
        Icon::Hibernate => r#"<path d="M12 3.5v10"/><path d="m8 9.5 4 4 4-4"/><path d="M4.5 14.5v3a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-3"/>"#,
        Icon::Back => r#"<path d="M14.5 6 8.5 12l6 6"/>"#,
        Icon::Keyboard => r#"<rect x="2.5" y="6" width="19" height="12" rx="2"/><path d="M6 9.5h.01M9.3 9.5h.01M12.6 9.5h.01M15.9 9.5h.01M18 9.5h.01M6.5 12.5h.01M17.5 12.5h.01M8 15h8"/>"#,
        Icon::Expand => r#"<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>"#,
        Icon::Shrink => r#"<path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5"/>"#,
        Icon::Eject => r#"<path d="M12 5.5 5 13h14z"/><path d="M5 17.5h14"/>"#,
        Icon::Code => r#"<path d="m8.5 7.5-5 4.5 5 4.5M15.5 7.5l5 4.5-5 4.5M13.5 5l-3 14"/>"#,
        Icon::Speed => r#"<path d="M4.5 16.5a7.5 7.5 0 1 1 15 0"/><path d="m12 16.5 3.5-5"/><path d="M4.5 19.5h15"/>"#,
        Icon::External => r#"<path d="M13.5 4.5h6v6"/><path d="M19.5 4.5 11 13"/><path d="M17.5 13.5v4a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2h4"/>"#,
        Icon::Copy => r#"<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5v-2a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>"#,
    }
}

fn handle(icon: Icon) -> svg::Handle {
    let doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        body(icon)
    );
    svg::Handle::from_memory(doc.into_bytes())
}

/// An icon of `size` px tinted with `color`.
pub fn icon<'a>(icon: Icon, size: f32, color: Color) -> Svg<'a> {
    svg(handle(icon))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_, _| svg::Style { color: Some(color) })
}
