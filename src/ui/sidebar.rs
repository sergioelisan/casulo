//! The left column: brand, search and the VM list.

use iced::widget::{
    button, column, container, row, scrollable, space, text, text_input, tooltip,
};
use iced::{Alignment, Element, Font, Length};

use crate::backend::{self, VmInfo};
use crate::icons::{Icon, icon};
use crate::ui::networks::NetMsg;
use crate::{App, Message, Page, SEMIBOLD, style};

impl App {
    pub(crate) fn icon_button<'a>(&self, i: Icon, tip: &'a str, msg: Option<Message>) -> Element<'a, Message> {
        let c = self.colors();
        let tint = if msg.is_some() { c.text } else { c.faint };
        let b = button(icon(i, 18.0, tint)).padding(9).style(style::ghost).on_press_maybe(msg);
        tooltip(b, container(text(tip).size(12)).padding([5, 9]).style(style::tooltip), tooltip::Position::Bottom)
            .gap(6)
            .into()
    }

    pub(crate) fn sidebar(&self) -> Element<'_, Message> {
        let c = self.colors();

        let brand = row![
            icon(Icon::Logo, 22.0, c.text),
            text("Casulo").size(18).font(SEMIBOLD),
            space().width(Length::Fill),
            self.icon_button(
                if self.dark { Icon::Sun } else { Icon::Moon },
                if self.dark { "Modo dia" } else { "Modo noite" },
                Some(Message::ToggleTheme),
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let search = container(
            row![
                icon(Icon::Search, 15.0, c.faint),
                text_input("Buscar", &self.filter)
                    .on_input(Message::Filter)
                    .size(14)
                    .padding([8, 0])
                    .style(style::bare_input),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([0, 10])
        .style(style::search_box);

        let tab = |label: &'static str, page: Page| {
            let selected = self.page == page;
            button(text(label).size(13).width(Length::Fill).align_x(Alignment::Center))
                .width(Length::Fill)
                .padding([6, 8])
                .style(move |t, s| style::tab(t, s, selected))
                .on_press(Message::Page(page))
        };
        let tabs = container(row![tab("Máquinas", Page::Vms), tab("Redes", Page::Networks), tab("Discos", Page::Storage)].spacing(2))
            .padding(2)
            .style(style::tabs);

        let caption = match self.page {
            Page::Vms => {
                let running = self.vms.iter().filter(|v| v.state.is_on()).count();
                row![
                    text("MÁQUINAS").size(11).style(style::faint),
                    space().width(Length::Fill),
                    text(format!("{running} de {} ligadas", self.vms.len())).size(11).style(style::faint),
                    space().width(8),
                    button(icon(Icon::Plus, 13.0, c.muted))
                        .padding(2)
                        .style(style::ghost)
                        .on_press(crate::ui::create::CreateMsg::Open.into()),
                ]
                .align_y(Alignment::Center)
            }
            Page::Storage => {
                let n = self.storage.list.len();
                row![
                    text("ARMAZENAMENTO").size(11).style(style::faint),
                    space().width(Length::Fill),
                    text(format!("{n} {}", if n == 1 { "pool" } else { "pools" })).size(11).style(style::faint),
                ]
                .align_y(Alignment::Center)
            }
            Page::Networks => {
                let active = self.nets.list.iter().filter(|n| n.active).count();
                row![
                    text("REDES").size(11).style(style::faint),
                    space().width(Length::Fill),
                    text(format!("{active} de {} ativas", self.nets.list.len())).size(11).style(style::faint),
                    space().width(8),
                    button(icon(Icon::Plus, 13.0, c.muted))
                        .padding(2)
                        .style(style::ghost)
                        .on_press(NetMsg::New.into()),
                ]
                .align_y(Alignment::Center)
            }
        }
        .padding([0, 10]);

        let needle = self.filter.to_lowercase();
        let items: Vec<_> = self
            .vms
            .iter()
            .filter(|v| needle.is_empty() || v.name.to_lowercase().contains(&needle))
            .map(|vm| self.vm_item(vm))
            .collect();

        let list: Element<_> = if self.page == Page::Networks {
            self.net_list()
        } else if self.page == Page::Storage {
            self.storage_list()
        } else if items.is_empty() {
            let msg = if !self.loaded_once {
                "Conectando…"
            } else if self.vms.is_empty() {
                "Nenhuma máquina virtual."
            } else {
                "Nada encontrado."
            };
            container(text(msg).size(13).style(style::muted)).padding([4, 10]).height(Length::Fill).into()
        } else {
            scrollable(column(items).spacing(2)).height(Length::Fill).into()
        };

        let footer_row = row![
            container(text(""))
                .width(6)
                .height(6)
                .style(move |_| {
                    container::Style::default()
                        .background(if self.connected { c.green } else { c.red })
                        .border(iced::Border::default().rounded(3))
                }),
            text(backend::uri()).size(11).font(Font::MONOSPACE).style(style::faint),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        ;
        let footer = button(footer_row)
            .width(Length::Fill)
            .padding([6, 10])
            .style(|t, s| style::list_item(t, s, false))
            .on_press(crate::ui::connections::ConnMsg::Open.into());

        container(column![brand, tabs, search, caption, list, footer].spacing(14))
            .width(260)
            .height(Length::Fill)
            .padding([18, 14])
            .style(style::sidebar)
            .into()
    }

    pub(crate) fn vm_item<'a>(&self, vm: &'a VmInfo) -> Element<'a, Message> {
        let selected = self.selected.as_deref() == Some(vm.uuid.as_str());
        let subtitle = match &vm.os {
            Some(os) => format!("{} · {}", vm.label(), os),
            None => vm.label().to_string(),
        };
        let content = row![
            style::dot(vm.state, 8.0),
            column![text(&vm.name).size(14), text(subtitle).size(12).style(style::muted)].spacing(1),
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        button(content)
            .width(Length::Fill)
            .padding([8, 10])
            .style(move |t, s| style::list_item(t, s, selected))
            .on_press(Message::Select(vm.uuid.clone()))
            .into()
    }

}
