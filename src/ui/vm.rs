//! The selected VM: header, metrics and devices.

use iced::widget::{
    button, column, container, row, rule, scrollable, space, text, toggler,
};
use iced::{Alignment, Element, Length};

use crate::backend::{Action, VmInfo, VmState};
use crate::icons::{Icon, icon};
use crate::{App, Message, Page, SEMIBOLD, gib, short_uuid, style};

impl App {
    pub(crate) fn main_panel(&self) -> Element<'_, Message> {
        let c = self.colors();
        let vm = self.selected.as_ref().and_then(|s| self.vms.iter().find(|v| &v.uuid == s));

        if let Some(x) = self.manage.xml.as_ref().filter(|_| self.page == Page::Vms) {
            if let Some(xvm) = self.vms.iter().find(|v| v.uuid == x.uuid) {
                let mut col = column![];
                if let Some(err) = &self.error {
                    col = col.push(
                        container(row![
                            text(err).size(13).width(Length::Fill),
                            button(icon(Icon::Close, 14.0, c.red)).padding(4).style(style::ghost).on_press(Message::DismissError),
                        ]
                        .align_y(Alignment::Center))
                        .padding([6, 14])
                        .width(Length::Fill)
                        .style(style::error_bar),
                    );
                }
                return col.push(self.xml_view(x, xvm)).into();
            }
        }
        if let Some(con) = self.console.as_ref().filter(|_| self.page == Page::Vms) {
            if let Some(cvm) = self.vms.iter().find(|v| v.uuid == con.uuid) {
                let mut col = column![];
                if let Some(err) = &self.error {
                    col = col.push(
                        container(row![
                            text(err).size(13).width(Length::Fill),
                            button(icon(Icon::Close, 14.0, c.red)).padding(4).style(style::ghost).on_press(Message::DismissError),
                        ]
                        .align_y(Alignment::Center))
                        .padding([6, 14])
                        .width(Length::Fill)
                        .style(style::error_bar),
                    );
                }
                return col.push(self.console_view(con, cvm)).into();
            }
        }

        let mut content = column![].spacing(28);

        if let Some(err) = &self.error {
            content = content.push(
                container(
                    row![
                        text(err).size(13).width(Length::Fill),
                        button(icon(Icon::Close, 14.0, c.red))
                            .padding(4)
                            .style(style::ghost)
                            .on_press(Message::DismissError),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(iced::Padding { left: 14.0, ..iced::Padding::new(8.0) })
                .width(Length::Fill)
                .style(style::error_bar),
            );
        }

        if let Some(note) = &self.notice {
            content = content.push(
                container(
                    row![
                        text(note).size(13).width(Length::Fill),
                        button(icon(Icon::Close, 14.0, c.muted))
                            .padding(4)
                            .style(style::ghost)
                            .on_press(Message::DismissNotice),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(iced::Padding { left: 14.0, ..iced::Padding::new(8.0) })
                .width(Length::Fill)
                .style(style::notice_bar),
            );
        }

        match vm {
            _ if self.page == Page::Networks => content = content.push(self.net_panel()),
            _ if self.page == Page::Storage => content = content.push(self.storage_panel()),
            None => {
                let msg = if self.loaded_once { "Selecione uma máquina virtual" } else { "Conectando ao libvirt…" };
                content = content.push(
                    container(
                        column![icon(Icon::Logo, 44.0, c.faint), text(msg).size(14).style(style::muted)]
                            .spacing(14)
                            .align_x(Alignment::Center),
                    )
                    .center(Length::Fill),
                );
            }
            Some(vm) => {
                content = content.push(self.header(vm)).push(self.metrics(vm)).push(self.activity(vm)).push(self.hardware_view(vm)).push(self.snapshots_view(vm)).push(crate::backend::is_local(&crate::backend::uri()).then(|| self.shares(vm))).push(self.manage_view(vm));
            }
        }

        // Room on the right so the scrollbar never covers the content.
        let content = content.padding(iced::Padding { right: 18.0, ..Default::default() });
        container(scrollable(content).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([28, 40])
            .into()
    }

    pub(crate) fn header<'a>(&self, vm: &'a VmInfo) -> Element<'a, Message> {
        let c = self.colors();
        let busy = self.busy.contains(&vm.uuid);
        let s = vm.state;
        let act = |a: Action| (!busy).then(|| Message::Act(vm.uuid.clone(), a));

        let mut subtitle = row![style::dot(s, 7.0), text(vm.label()).size(13).style(style::muted)]
            .spacing(7)
            .align_y(Alignment::Center);
        if let Some(os) = &vm.os {
            subtitle = subtitle
                .push(text("·").size(13).style(style::faint))
                .push(text(os).size(13).style(style::muted));
        }
        let title = column![text(&vm.name).size(26).font(SEMIBOLD), subtitle].spacing(6);

        let primary = |i: Icon, label: &'a str, msg: Option<Message>| {
            let label = if busy { "Aguarde…" } else { label };
            button(row![icon(i, 15.0, c.bg), text(label).size(14)].spacing(8).align_y(Alignment::Center))
                .padding([9, 16])
                .style(style::primary)
                .on_press_maybe(msg)
        };

        let asking = self.confirm.as_ref().filter(|(u, _)| *u == vm.uuid).map(|(_, a)| *a);
        let actions: Element<_> = if let Some(a) = asking {
            let (question, verb) = match a {
                Action::DiscardSaved => ("Descartar o estado hibernado? É como tirar da tomada.", "Descartar"),
                _ => ("Forçar desligamento? Dados não salvos serão perdidos.", "Forçar"),
            };
            row![
                text(question).size(13).style(style::danger_text),
                button(text("Cancelar").size(14)).padding([9, 14]).style(style::outline).on_press(Message::CancelAsk),
                button(text(verb).size(14)).padding([9, 14]).style(style::danger).on_press_maybe(act(a)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else if s.is_on() {
            let running = s == VmState::Running;
            let pause = if s == VmState::Paused {
                self.icon_button(Icon::Play, "Retomar", act(Action::Resume))
            } else {
                self.icon_button(Icon::Pause, "Pausar", act(Action::Pause).filter(|_| running))
            };
            row![
                pause,
                self.icon_button(Icon::Reload, "Reiniciar", act(Action::Reboot).filter(|_| running)),
                self.icon_button(Icon::Hibernate, "Hibernar (salva a memória e desliga)", act(Action::Hibernate).filter(|_| running)),
                self.icon_button(Icon::Desktop, "Console no Casulo (VNC)", Some(crate::ui::console::ConsoleMsg::Open(vm.uuid.clone()).into())),
                self.icon_button(Icon::External, "Abrir no virt-viewer (SPICE)", Some(Message::OpenConsole(vm.name.clone()))),
                self.icon_button(
                    Icon::Bolt,
                    "Forçar desligamento",
                    (!busy).then(|| Message::Ask(vm.uuid.clone(), Action::ForceOff)),
                ),
                space().width(6),
                primary(Icon::Power, "Desligar", act(Action::Shutdown).filter(|_| running)),
            ]
            .spacing(2)
            .align_y(Alignment::Center)
            .into()
        } else if vm.saved {
            row![
                self.icon_button(
                    Icon::Trash,
                    "Descartar o estado hibernado",
                    (!busy).then(|| Message::Ask(vm.uuid.clone(), Action::DiscardSaved)),
                ),
                space().width(6),
                primary(Icon::Play, "Retomar", act(Action::Start)),
            ]
            .spacing(2)
            .align_y(Alignment::Center)
            .into()
        } else {
            primary(Icon::Play, "Ligar", act(Action::Start)).into()
        };

        row![title, space().width(Length::Fill), actions].align_y(Alignment::Center).into()
    }

    pub(crate) fn metrics<'a>(&'a self, vm: &'a VmInfo) -> Element<'a, Message> {
        if let Some(editor) = self.res_editor(vm) {
            return editor;
        }
        let c = self.colors();
        let busy = self.busy.contains(&vm.uuid);

        let edit = || {
            button(icon(Icon::Edit, 13.0, c.faint))
                .padding(2)
                .style(style::ghost)
                .on_press(Message::from(crate::ui::resources::ResMsg::Open(vm.uuid.clone())))
        };
        let cell = |i: Icon, label: &'a str, value: Element<'a, Message>, foot: String| -> Element<'a, Message> {
            let mut head = row![icon(i, 15.0, c.muted), text(label).size(12).style(style::muted)]
                .spacing(7)
                .align_y(Alignment::Center);
            if matches!(i, Icon::Cpu | Icon::Memory) {
                head = head.push(space().width(Length::Fill)).push(edit());
            }
            column![
                head,
                value,
                text(foot).size(12).style(style::faint),
            ]
            .spacing(8)
            .padding([16, 20])
            .width(Length::Fill)
            .into()
        };
        let big = |s: String| -> Element<'a, Message> { text(s).size(20).into() };

        let cpu = self.history.get(&vm.uuid).map(|h| h.cpu_now()).unwrap_or(0.0);
        let cpu_value = if vm.state == VmState::Running { format!("{cpu:.0}%") } else { "—".into() };
        let on = vm.state.is_on();
        let mem_foot = if on && vm.config_memory_kib != vm.max_memory_kib {
            format!("{} no próximo boot", gib(vm.config_memory_kib))
        } else if vm.max_memory_kib != vm.memory_kib {
            format!("máximo {}", gib(vm.max_memory_kib))
        } else {
            "atribuída".into()
        };
        let cpu_foot = if on && vm.config_vcpus != vm.vcpus {
            format!("{} vCPU · {} no próximo boot", vm.vcpus, vm.config_vcpus)
        } else {
            format!("{} vCPU", vm.vcpus)
        };

        let uuid = vm.uuid.clone();
        let autostart = row![
            toggler(vm.autostart)
                .size(18)
                .style(style::toggle)
                .on_toggle_maybe((!busy).then_some(move |on| Message::Autostart(uuid.clone(), on))),
            text(if vm.autostart { "Ligado" } else { "Desligado" }).size(16),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let divider = || rule::vertical(1).style(style::hairline);

        container(
            row![
                cell(Icon::Cpu, "Processador", big(cpu_value), cpu_foot),
                divider(),
                cell(Icon::Memory, "Memória", big(gib(vm.memory_kib)), mem_foot),
                divider(),
                cell(Icon::Apps, "Sistema", big(vm.os.clone().unwrap_or_else(|| "—".into())), short_uuid(&vm.uuid)),
                divider(),
                cell(Icon::Clock, "Início automático", autostart.into(), "junto com o host".into()),
            ]
            .height(Length::Fixed(104.0)),
        )
        .style(style::panel)
        .into()
    }

}
