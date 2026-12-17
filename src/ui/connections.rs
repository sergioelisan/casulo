//! Choosing the libvirt connection: this machine (system or session) or a
//! remote host over SSH.

use iced::widget::{button, column, container, row, space, text, text_input};
use iced::{Alignment, Element, Font, Length, Task};

use crate::icons::{Icon, icon};
use crate::{App, Message, SEMIBOLD, backend, blocking, settings, style};

const BUILT_IN: [(&str, &str); 2] = [
    ("qemu:///system", "Este computador · VMs do sistema (as do virt-manager)"),
    ("qemu:///session", "Este computador · VMs só do seu usuário"),
];

pub struct Connections {
    saved: Vec<String>,
    choice: String,
    new: String,
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum ConnMsg {
    Open,
    Close,
    Choose(String),
    New(String),
    Add,
    Forget(String),
    Connect,
    Connected(String, Result<(), String>),
}

impl From<ConnMsg> for Message {
    fn from(m: ConnMsg) -> Self {
        Message::Conn(m)
    }
}

/// Turns "ana@servidor" into "qemu+ssh://ana@servidor/system".
fn normalize(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.contains(' ') {
        return None;
    }
    if s.contains("://") {
        return Some(s.to_string());
    }
    Some(format!("qemu+ssh://{s}/system"))
}

impl App {
    pub(crate) fn update_conn(&mut self, msg: ConnMsg) -> Task<Message> {
        if let ConnMsg::Open = msg {
            self.connections = Some(Connections { saved: settings::load_connections(), choice: backend::uri(), new: String::new(), busy: false });
            return Task::none();
        }
        let Some(c) = &mut self.connections else { return Task::none() };
        match msg {
            ConnMsg::Open => unreachable!(),
            ConnMsg::Close => {
                if !c.busy {
                    self.connections = None;
                }
            }
            ConnMsg::Choose(u) => c.choice = u,
            ConnMsg::New(v) => c.new = v,
            ConnMsg::Add => {
                if let Some(u) = normalize(&c.new) {
                    if !c.saved.contains(&u) && !BUILT_IN.iter().any(|(b, _)| *b == u) {
                        c.saved.push(u.clone());
                        settings::save_connections(&c.saved);
                    }
                    c.choice = u;
                    c.new.clear();
                }
            }
            ConnMsg::Forget(u) => {
                c.saved.retain(|x| *x != u);
                settings::save_connections(&c.saved);
                if c.choice == u {
                    c.choice = backend::uri();
                }
            }
            ConnMsg::Connect => {
                c.busy = true;
                let uri = c.choice.clone();
                // Probe first, so a bad address does not drop the current one.
                return Task::perform(
                    blocking(move || {
                        // Dropping the probe connection closes it.
                        virt::connect::Connect::open(Some(&uri))
                            .map(drop)
                            .map_err(|e| format!("Não foi possível conectar em {uri}: {}", e.message()))
                            .map(|_| uri)
                    }),
                    |r| match r {
                        Ok(uri) => ConnMsg::Connected(uri, Ok(())).into(),
                        Err(e) => ConnMsg::Connected(String::new(), Err(e)).into(),
                    },
                );
            }
            ConnMsg::Connected(uri, r) => match r {
                Ok(()) => {
                    self.connections = None;
                    return self.switch_connection(&uri);
                }
                Err(e) => {
                    c.busy = false;
                    self.error = Some(e);
                }
            },
        }
        Task::none()
    }

    /// Points everything at another connection and reloads.
    fn switch_connection(&mut self, uri: &str) -> Task<Message> {
        backend::set_uri(uri);
        settings::save_uri(uri);
        self.close_console();
        self.vms.clear();
        self.selected = None;
        self.history.clear();
        self.loaded_once = false;
        self.nets = Default::default();
        self.storage = Default::default();
        self.manage = Default::default();
        self.hw = Default::default();
        self.res_edit = None;
        self.notice = None;
        self.error = None;
        Task::batch([self.refresh(), self.refresh_nets(), self.load_host(), self.load_hw_host()])
    }

    pub(crate) fn conn_dialog<'a>(&'a self, c: &'a Connections) -> Element<'a, Message> {
        let colors = self.colors();
        let idle = !c.busy;
        let current = backend::uri();
        let choice = |uri: String, sub: String, forget: bool| -> Element<'a, Message> {
            let selected = c.choice == uri;
            let here = uri == current;
            let mut title = row![text(uri.clone()).size(14).font(Font::MONOSPACE)].spacing(8).align_y(Alignment::Center);
            if here {
                title = title.push(text("em uso").size(12).style(style::muted));
            }
            let card = button(column![title, text(sub).size(12).style(style::muted)].spacing(3))
                .width(Length::Fill)
                .padding([10, 14])
                .style(move |t, s| style::choice(t, s, selected))
                .on_press_maybe(idle.then(|| ConnMsg::Choose(uri.clone()).into()));
            if forget {
                row![card, self.icon_button(Icon::Trash, "Esquecer", idle.then(|| ConnMsg::Forget(uri.clone()).into()))]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .into()
            } else {
                card.into()
            }
        };

        let mut list = column![].spacing(8);
        for (u, sub) in BUILT_IN {
            list = list.push(choice(u.into(), sub.into(), false));
        }
        for u in &c.saved {
            let sub = if backend::is_local(u) { "Este computador" } else { "Remoto, via SSH" };
            list = list.push(choice(u.clone(), sub.into(), true));
        }

        let can_add = normalize(&c.new).is_some();
        column![
            row![
                text("Conexão").size(20).font(SEMIBOLD).width(Length::Fill),
                button(icon(Icon::Close, 16.0, colors.muted)).padding(6).style(style::ghost).on_press_maybe(idle.then(|| ConnMsg::Close.into())),
            ]
            .align_y(Alignment::Center),
            list,
            column![
                text("Outro host").size(12).style(style::muted),
                row![
                    container(
                        text_input("usuario@servidor ou uma URI do libvirt", &c.new)
                            .on_input(|v| ConnMsg::New(v).into())
                            .on_submit(ConnMsg::Add.into())
                            .size(14)
                            .padding([9, 0])
                            .style(style::bare_input),
                    )
                    .padding([0, 12])
                    .width(Length::Fill)
                    .style(style::search_box),
                    button(text("Adicionar").size(13)).padding([8, 12]).style(style::outline).on_press_maybe(can_add.then(|| ConnMsg::Add.into())),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(
                    "Remotos usam SSH com chave (sem senha). Lá, pastas do Samba, o seletor de arquivos e o console \
                     embutido não funcionam: use o virt-viewer."
                )
                .size(12)
                .style(style::faint),
            ]
            .spacing(6),
            row![
                space().width(Length::Fill),
                button(text("Cancelar").size(14)).padding([9, 16]).style(style::outline).on_press_maybe(idle.then(|| ConnMsg::Close.into())),
                button(text(if c.busy { "Conectando…" } else { "Conectar" }).size(14))
                    .padding([9, 18])
                    .style(style::primary)
                    .on_press_maybe((idle && c.choice != current).then(|| ConnMsg::Connect.into())),
            ]
            .spacing(8),
        ]
        .spacing(18)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_hosts() {
        assert_eq!(normalize("ana@srv").as_deref(), Some("qemu+ssh://ana@srv/system"));
        assert_eq!(normalize("qemu:///session").as_deref(), Some("qemu:///session"));
        assert_eq!(normalize("  "), None);
    }
}
