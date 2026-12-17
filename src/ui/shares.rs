//! Shared folders over Samba.

use iced::widget::{toggler, 
    button, column, container, row, rule, space, text,
};
use iced::{Alignment, Element, Font, Length};

use crate::backend::VmInfo;
use crate::icons::{Icon, icon};
use crate::{App, Message, SEMIBOLD, samba, style};

impl App {
    pub(crate) fn shares<'a>(&self, vm: &'a VmInfo) -> Element<'a, Message> {
        let c = self.colors();
        let busy = self.samba_busy;
        let title = text("Pastas compartilhadas").size(13).font(SEMIBOLD);

        let Some(smb) = &self.samba else {
            return column![title, text("Verificando o Samba…").size(13).style(style::faint)].spacing(10).into();
        };

        match &smb.status {
            samba::Status::NotInstalled => {
                return column![
                    title,
                    row![
                        text("As pastas são compartilhadas pelo Samba, que não está instalado.")
                            .size(13)
                            .style(style::muted)
                            .width(Length::Fill),
                        button(text("Configurar…").size(13))
                            .padding([7, 14])
                            .style(style::primary)
                            .on_press(Message::OpenWizard),
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                ]
                .spacing(10)
                .into();
            }
            samba::Status::NeedsSetup(why) => {
                let card = container(
                    row![
                        column![
                            text(format!("Falta configurar o Samba no host: {why}.")).size(13),
                            text("É uma configuração única, feita por um assistente.")
                                .size(12)
                                .style(style::muted),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                        button(text("Configurar…").size(13))
                            .padding([7, 14])
                            .style(style::primary)
                            .on_press(Message::OpenWizard),
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                )
                .padding(16)
                .width(Length::Fill)
                .style(style::panel);
                return column![title, card].spacing(10).into();
            }
            samba::Status::Ready => {}
        }

        let host = vm.host_ip.clone().unwrap_or_else(|| "192.168.122.1".into());

        let add = button(
            row![icon(Icon::Plus, 14.0, if busy { c.faint } else { c.text }), text("Adicionar pasta").size(13)]
                .spacing(6)
                .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .style(style::outline)
        .on_press_maybe((!busy).then_some(Message::PickFolder));

        let head = row![
            title,
            space().width(Length::Fill),
            self.icon_button(Icon::Settings, "Configuração do Samba", Some(Message::OpenWizard)),
            space().width(6),
            add,
        ]
        .align_y(Alignment::Center);

        let rows: Vec<Element<'a, Message>> = smb
            .shares
            .iter()
            .map(|sh| {
                let unc = format!(r"\\{host}\{}", sh.name);
                column![
                    rule::horizontal(1).style(style::hairline),
                    row![
                        icon(Icon::Folder, 18.0, c.muted),
                        column![
                            text(unc.clone()).size(14).font(Font::MONOSPACE),
                            text(sh.path.clone()).size(12).style(style::faint),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                        row![
                            toggler(sh.read_only)
                                .size(16)
                                .style(style::toggle)
                                .on_toggle_maybe((!busy).then(|| {
                                    let name = sh.name.clone();
                                    move |ro| Message::ShareReadOnly(name.clone(), ro)
                                })),
                            text("Só leitura").size(12).style(style::muted),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        self.icon_button(Icon::Copy, "Copiar endereço", Some(Message::Copy(unc))),
                        self.icon_button(
                            Icon::Close,
                            "Parar de compartilhar",
                            (!busy).then(|| Message::RemoveShare(sh.name.clone())),
                        ),
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center)
                    .padding([6, 4]),
                ]
                .into()
            })
            .collect();

        let mut col = column![head].spacing(10);
        col = if rows.is_empty() {
            col.push(text("Nenhuma").size(13).style(style::faint))
        } else {
            col.push(column(rows))
        };

        let hint = format!(
            r"Valem para todas as VMs. No Windows: Explorador de Arquivos → Mapear unidade de rede → \\{host}\nome, com o usuário {} e a senha do Samba.",
            samba::user()
        );
        let mut col = col.push(text(hint).size(12).style(style::faint));

        // Problems that would keep this VM out, worth more than a hint.
        let net = vm.hardware.iter().find(|d| d.kind == crate::hardware::DevKind::Nic);
        let net_name = net.map(|d| d.title.trim_start_matches("Rede ").to_string());
        let net_info = net_name.as_ref().and_then(|n| self.nets.list.iter().find(|x| &x.name == n));
        let warning = match (&vm.host_ip, net_info) {
            (None, _) => Some("Esta VM não está numa rede virtual do libvirt: ela pode não alcançar as pastas.".to_string()),
            (Some(_), Some(n)) if !n.active => Some(format!("A rede {} desta VM está parada: ative-a na aba Redes.", n.name)),
            (Some(ip), _) if !samba::allows(&smb.checks.hosts_allow, ip) => Some(format!(
                "O Samba não aceita a rede desta VM ({ip}). Abra a configuração do Samba (engrenagem) e aplique de novo."
            )),
            _ => None,
        };
        if let Some(w) = warning {
            col = col.push(text(w).size(12).style(style::danger_text));
        }
        col.into()
    }
}
