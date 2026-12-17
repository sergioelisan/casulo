//! The "Redes" page: libvirt virtual networks.

use std::collections::HashSet;

use iced::widget::{button, column, container, row, rule, scrollable, space, text, text_input, toggler};
use iced::{Alignment, Element, Length, Task};

use crate::icons::{Icon, icon};
use crate::network::{self, NetAction, NetInfo};
use crate::{App, Message, SEMIBOLD, blocking, style};

#[derive(Default)]
pub struct Nets {
    pub list: Vec<NetInfo>,
    pub selected: Option<String>,
    loading: bool,
    reload: bool,
    busy: HashSet<String>,
    confirm_delete: Option<String>,
    form: Option<NetForm>,
}

struct NetForm {
    name: String,
    cidr: String,
    nat: bool,
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum NetMsg {
    Loaded(Result<Vec<NetInfo>, String>),
    Select(String),
    Act(String, NetAction),
    Done(String, Result<(), String>),
    AskDelete(String),
    CancelDelete,
    New,
    CancelNew,
    FormName(String),
    FormCidr(String),
    FormNat(bool),
    Create,
    Created(Result<String, String>),
}

impl From<NetMsg> for Message {
    fn from(m: NetMsg) -> Self {
        Message::Net(m)
    }
}

impl App {
    pub(crate) fn refresh_nets(&mut self) -> Task<Message> {
        if self.nets.loading {
            self.nets.reload = true;
            return Task::none();
        }
        self.nets.loading = true;
        Task::perform(blocking(network::list), |r| NetMsg::Loaded(r).into())
    }

    pub(crate) fn update_net(&mut self, msg: NetMsg) -> Task<Message> {
        let n = &mut self.nets;
        match msg {
            NetMsg::Loaded(r) => {
                n.loading = false;
                let again = std::mem::take(&mut n.reload);
                match r {
                    Ok(list) => {
                        n.list = list;
                        if !n.selected.as_ref().is_some_and(|s| n.list.iter().any(|x| &x.name == s)) {
                            n.selected = n.list.first().map(|x| x.name.clone());
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
                if again {
                    return self.refresh_nets();
                }
            }
            NetMsg::Select(name) => {
                n.selected = Some(name);
                n.form = None;
                n.confirm_delete = None;
            }
            NetMsg::Act(name, action) => {
                n.confirm_delete = None;
                n.busy.insert(name.clone());
                let id = name.clone();
                return Task::perform(blocking(move || network::perform(&id, action)), move |r| {
                    NetMsg::Done(name.clone(), r).into()
                });
            }
            NetMsg::Done(name, r) => {
                n.busy.remove(&name);
                if let Err(e) = r {
                    self.error = Some(e);
                }
                return self.refresh_nets();
            }
            NetMsg::AskDelete(name) => n.confirm_delete = Some(name),
            NetMsg::CancelDelete => n.confirm_delete = None,
            NetMsg::New => {
                n.form = Some(NetForm { name: String::new(), cidr: free_subnet(&n.list), nat: true, busy: false });
            }
            NetMsg::CancelNew => n.form = None,
            NetMsg::FormName(v) => {
                if let Some(f) = &mut n.form {
                    f.name = v;
                }
            }
            NetMsg::FormCidr(v) => {
                if let Some(f) = &mut n.form {
                    f.cidr = v;
                }
            }
            NetMsg::FormNat(v) => {
                if let Some(f) = &mut n.form {
                    f.nat = v;
                }
            }
            NetMsg::Create => {
                if let Some(f) = &mut n.form {
                    f.busy = true;
                    let (name, cidr, nat) = (f.name.trim().to_string(), f.cidr.clone(), f.nat);
                    return Task::perform(
                        blocking(move || network::create(&name, &cidr, nat).map(|_| name)),
                        |r| NetMsg::Created(r).into(),
                    );
                }
            }
            NetMsg::Created(r) => match r {
                Ok(name) => {
                    n.form = None;
                    n.selected = Some(name);
                    return self.refresh_nets();
                }
                Err(e) => {
                    if let Some(f) = &mut n.form {
                        f.busy = false;
                    }
                    self.error = Some(e);
                }
            },
        }
        Task::none()
    }

    pub(crate) fn net_list(&self) -> Element<'_, Message> {
        let needle = self.filter.to_lowercase();
        let items: Vec<Element<'_, Message>> = self
            .nets
            .list
            .iter()
            .filter(|n| needle.is_empty() || n.name.to_lowercase().contains(&needle))
            .map(|n| {
                let selected = self.nets.form.is_none() && self.nets.selected.as_deref() == Some(n.name.as_str());
                let sub = format!(
                    "{} · {}",
                    if n.active { "Ativa" } else { "Parada" },
                    n.ip.as_ref().map(|(ip, p)| format!("{ip}/{p}")).unwrap_or_else(|| n.mode_label().to_string())
                );
                button(
                    row![
                        style::net_dot(n.active, 8.0),
                        column![text(&n.name).size(14), text(sub).size(12).style(style::muted)].spacing(1),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([8, 10])
                .style(move |t, s| style::list_item(t, s, selected))
                .on_press(NetMsg::Select(n.name.clone()).into())
                .into()
            })
            .collect();
        if items.is_empty() {
            let msg = if self.nets.list.is_empty() { "Nenhuma rede." } else { "Nada encontrado." };
            return container(text(msg).size(13).style(style::muted)).padding([4, 10]).height(Length::Fill).into();
        }
        scrollable(column(items).spacing(2)).height(Length::Fill).into()
    }

    pub(crate) fn net_panel(&self) -> Element<'_, Message> {
        if let Some(f) = &self.nets.form {
            return self.net_form(f);
        }
        let Some(net) = self.nets.selected.as_ref().and_then(|s| self.nets.list.iter().find(|n| &n.name == s)) else {
            return container(text("Nenhuma rede virtual.").size(14).style(style::muted)).center(Length::Fill).into();
        };
        let c = self.colors();
        let busy = self.nets.busy.contains(&net.name);
        let act = |a: NetAction| (!busy).then(|| Message::from(NetMsg::Act(net.name.clone(), a)));

        let title = column![
            text(&net.name).size(26).font(SEMIBOLD),
            row![
                style::net_dot(net.active, 7.0),
                text(if net.active { "Ativa" } else { "Parada" }).size(13).style(style::muted),
                text("·").size(13).style(style::faint),
                text(net.mode_label()).size(13).style(style::muted),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        ]
        .spacing(6);

        let primary = |i: Icon, label: &'static str, msg: Option<Message>| {
            button(row![icon(i, 15.0, c.bg), text(if busy { "Aguarde…" } else { label }).size(14)].spacing(8).align_y(Alignment::Center))
                .padding([9, 16])
                .style(style::primary)
                .on_press_maybe(msg)
        };

        let actions: Element<_> = if self.nets.confirm_delete.as_deref() == Some(net.name.as_str()) {
            let warn = if net.vms.is_empty() {
                "Apagar esta rede?".to_string()
            } else {
                format!("Apagar? {} perde(m) a rede.", net.vms.join(", "))
            };
            row![
                text(warn).size(13).style(style::danger_text),
                button(text("Cancelar").size(14)).padding([9, 14]).style(style::outline).on_press(NetMsg::CancelDelete.into()),
                button(text("Apagar").size(14)).padding([9, 14]).style(style::danger).on_press_maybe(act(NetAction::Delete)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            row![
                self.icon_button(Icon::Trash, "Apagar rede", (!busy).then(|| NetMsg::AskDelete(net.name.clone()).into())),
                space().width(6),
                if net.active {
                    primary(Icon::Power, "Parar", act(NetAction::Stop))
                } else {
                    primary(Icon::Play, "Ativar", act(NetAction::Start))
                },
            ]
            .spacing(2)
            .align_y(Alignment::Center)
            .into()
        };
        let header = row![title, space().width(Length::Fill), actions].align_y(Alignment::Center);

        let cell = |label: &'static str, value: String, foot: String| -> Element<'_, Message> {
            column![
                text(label).size(12).style(style::muted),
                text(value).size(18),
                text(foot).size(12).style(style::faint),
            ]
            .spacing(8)
            .padding([16, 20])
            .width(Length::Fill)
            .into()
        };
        let name = net.name.clone();
        let autostart: iced::widget::Column<'_, Message> = column![
            text("Início automático").size(12).style(style::muted),
            row![
                toggler(net.autostart)
                    .size(18)
                    .style(style::toggle)
                    .on_toggle_maybe((!busy && net.persistent).then_some(move |on| NetMsg::Act(name.clone(), NetAction::Autostart(on)).into())),
                text(if net.autostart { "Ligado" } else { "Desligado" }).size(16),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text("junto com o host").size(12).style(style::faint),
        ]
        .spacing(8)
        .padding([16, 20])
        .width(Length::Fill);
        let divider = || rule::vertical(1).style(style::hairline);
        let metrics = container(
            row![
                cell(
                    "Endereço do host",
                    net.ip.as_ref().map(|(ip, p)| format!("{ip}/{p}")).unwrap_or_else(|| "—".into()),
                    if net.bridge.is_empty() { String::new() } else { format!("bridge {}", net.bridge) },
                ),
                divider(),
                cell(
                    "DHCP",
                    net.dhcp.as_ref().map(|(a, _)| a.rsplit('.').next().map(|s| format!(".{s}")).unwrap_or_default()).map(|s| {
                        let end = net.dhcp.as_ref().map(|(_, b)| b.rsplit('.').next().unwrap_or("").to_string()).unwrap_or_default();
                        format!("{s} – .{end}")
                    }).unwrap_or_else(|| "desligado".into()),
                    net.dhcp.as_ref().map(|(a, b)| format!("{a} a {b}")).unwrap_or_default(),
                ),
                divider(),
                Element::from(autostart),
            ]
            .height(Length::Fixed(104.0)),
        )
        .style(style::panel);

        let vms: Vec<Element<'_, Message>> = net
            .vms
            .iter()
            .map(|v| {
                column![
                    rule::horizontal(1).style(style::hairline),
                    row![icon(Icon::Desktop, 18.0, c.muted), text(v).size(14)]
                        .spacing(14)
                        .align_y(Alignment::Center)
                        .padding([12, 4]),
                ]
                .into()
            })
            .collect();
        let mut used = column![text("Máquinas nesta rede").size(13).font(SEMIBOLD)].spacing(10);
        used = if vms.is_empty() { used.push(text("Nenhuma").size(13).style(style::faint)) } else { used.push(column(vms)) };

        column![header, metrics, used].spacing(28).into()
    }

    fn net_form<'a>(&'a self, f: &'a NetForm) -> Element<'a, Message> {
        let field = |label: &'a str, ph: &'a str, v: &'a str, m: fn(String) -> NetMsg| {
            column![
                text(label).size(12).style(style::muted),
                container(
                    text_input(ph, v)
                        .on_input(move |s| m(s).into())
                        .size(14)
                        .padding([9, 0])
                        .style(style::bare_input),
                )
                .padding([0, 12])
                .width(360)
                .style(style::search_box),
            ]
            .spacing(6)
        };
        let mode = |nat: bool, title: &'a str, sub: &'a str| {
            let selected = f.nat == nat;
            button(column![text(title).size(14), text(sub).size(12).style(style::muted)].spacing(3))
                .width(Length::Fill)
                .padding([12, 14])
                .style(move |t, s| style::choice(t, s, selected))
                .on_press(NetMsg::FormNat(nat).into())
        };
        let preview = network::parse_cidr(&f.cidr)
            .map(|(net, p)| {
                let b = u32::from(net);
                format!(
                    "Host em {}, VMs recebem de {} a {} por DHCP.",
                    std::net::Ipv4Addr::from(b + 1),
                    std::net::Ipv4Addr::from(b + 2),
                    std::net::Ipv4Addr::from(b + (1u32 << (32 - p)) - 2)
                )
            })
            .unwrap_or_else(|e| e);
        let can = !f.busy && !f.name.trim().is_empty() && network::parse_cidr(&f.cidr).is_ok();

        column![
            column![
                text("Nova rede virtual").size(26).font(SEMIBOLD),
                text("Criada ativa e com início automático.").size(13).style(style::muted),
            ]
            .spacing(6),
            field("Nome", "ex.: laboratorio", &f.name, NetMsg::FormName),
            column![
                field("Faixa de endereços", "ex.: 192.168.100.0/24", &f.cidr, NetMsg::FormCidr),
                text(preview).size(12).style(style::faint),
            ]
            .spacing(6),
            column![
                text("Tipo").size(12).style(style::muted),
                row![
                    mode(true, "NAT", "As VMs acessam a internet pelo host"),
                    mode(false, "Isolada", "Só o host e as VMs se enxergam"),
                ]
                .spacing(10)
                .width(560),
            ]
            .spacing(6),
            row![
                button(text("Cancelar").size(14)).padding([9, 16]).style(style::outline).on_press(NetMsg::CancelNew.into()),
                button(text(if f.busy { "Criando…" } else { "Criar rede" }).size(14))
                    .padding([9, 18])
                    .style(style::primary)
                    .on_press_maybe(can.then(|| NetMsg::Create.into())),
            ]
            .spacing(8),
        ]
        .spacing(22)
        .into()
    }
}

/// The first 192.168.N.0/24 (N from 100) no network uses.
fn free_subnet(nets: &[NetInfo]) -> String {
    let used: Vec<String> = nets
        .iter()
        .filter_map(|n| n.ip.as_ref().map(|(ip, _)| ip.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_default()))
        .collect();
    (100..=254)
        .map(|n| format!("192.168.{n}"))
        .find(|p| !used.contains(p))
        .map(|p| format!("{p}.0/24"))
        .unwrap_or_default()
}
