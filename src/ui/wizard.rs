//! The host-side Samba setup wizard.

use iced::widget::{
    button, column, container, row, space, text, text_input,
};
use iced::{Alignment, Element, Font, Length};

use crate::icons::{Icon, icon};
use crate::{App, Message, SEMIBOLD, Step, Wizard, samba, style};

impl App {
    pub(crate) fn wizard_view<'a>(&'a self, w: &'a Wizard) -> Element<'a, Message> {
        let c = self.colors();
        let step = w.step.unwrap_or(Step::Check);
        let checks = self.samba.as_ref().map(|s| s.checks.clone()).unwrap_or_default();
        let user = samba::user();
        let (host, subnet) = match &w.subnet {
            Some(Ok((ip, net))) => (ip.clone(), net.clone()),
            Some(Err(_)) => ("192.168.122.1".into(), "?".into()),
            None => ("192.168.122.1".into(), "…".into()),
        };

        let (n, title) = match step {
            Step::Check => (1, "Diagnóstico"),
            Step::Password => (2, "Senha para as VMs"),
            Step::Review => (3, "Revisar e aplicar"),
            Step::Done => (4, "Pronto"),
        };
        let header = row![
            column![
                text(format!("SAMBA NO HOST · PASSO {n} DE 4")).size(11).style(style::faint),
                text(title).size(20).font(SEMIBOLD),
            ]
            .spacing(4)
            .width(Length::Fill),
            button(icon(Icon::Close, 16.0, c.muted))
                .padding(6)
                .style(style::ghost)
                .on_press_maybe((!w.busy).then_some(Message::CloseWizard)),
        ]
        .align_y(Alignment::Start);

        let progress = row((1..=4).map(|i| {
            container(text(""))
                .width(Length::Fill)
                .height(3)
                .style(move |_| {
                    container::Style::default()
                        .background(if i <= n { c.text } else { c.line })
                        .border(iced::Border::default().rounded(2))
                })
                .into()
        }))
        .spacing(6);

        let check_row = |ok: bool, label: String, detail: String| -> Element<'a, Message> {
            row![
                icon(if ok { Icon::Check } else { Icon::Circle }, 18.0, if ok { c.green } else { c.faint }),
                text(label).size(14).width(Length::Fill),
                text(detail).size(12).font(Font::MONOSPACE).style(style::muted),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .padding([7, 0])
            .into()
        };
        let checklist = |k: &samba::Checks| -> Element<'a, Message> {
            column![
                check_row(k.installed, "Samba instalado".into(), String::new()),
                check_row(
                    k.running,
                    "Serviço smbd rodando".into(),
                    if k.running { "ativo" } else { "parado" }.into()
                ),
                check_row(k.usershares, "Compartilhamentos de usuário".into(), String::new()),
                check_row(
                    !k.hosts_allow.is_empty(),
                    "Acesso só do host e das VMs".into(),
                    if k.hosts_allow.is_empty() { "toda a rede".into() } else { k.hosts_allow.clone() },
                ),
                check_row(
                    k.in_group && k.group_active,
                    format!("{user} no grupo sambashare"),
                    if k.in_group && !k.group_active { "vale após reiniciar".into() } else { String::new() },
                ),
                check_row(k.password, "Senha do Samba definida".into(), String::new()),
            ]
            .into()
        };

        let primary = |label: &'a str, msg: Option<Message>| {
            button(text(label).size(14)).padding([9, 18]).style(style::primary).on_press_maybe(msg)
        };
        let secondary = |label: &'a str, msg: Option<Message>| {
            button(text(label).size(14)).padding([9, 16]).style(style::outline).on_press_maybe(msg)
        };
        let idle = !w.busy;

        let (body, back, next): (Element<'a, Message>, Element<'a, Message>, Element<'a, Message>) = match step {
            Step::Check => {
                let intro = if checks.ready() {
                    "Está tudo configurado. Você pode seguir para trocar a senha do Samba."
                } else {
                    "O Casulo compartilha pastas com as VMs pelo Samba do host. Isto é o que já está pronto:"
                };
                let next: Element<'a, Message> = if !checks.installed {
                    primary(if w.busy { "Instalando…" } else { "Instalar Samba" }, idle.then_some(Message::InstallSamba)).into()
                } else {
                    primary("Próximo", idle.then_some(Message::WizardStep(Step::Password))).into()
                };
                (
                    column![text(intro).size(13).style(style::muted), checklist(&checks)].spacing(12).into(),
                    secondary("Verificar de novo", idle.then_some(Message::Recheck)).into(),
                    next,
                )
            }
            Step::Password => {
                let field = |ph: &'a str, v: &'a str, f: fn(String) -> Message| {
                    container(
                        text_input(ph, v)
                            .secure(true)
                            .on_input(f)
                            .size(14)
                            .padding([9, 0])
                            .style(style::bare_input),
                    )
                    .padding([0, 12])
                    .style(style::search_box)
                };
                let mismatch = !w.confirm.is_empty() && w.password != w.confirm;
                let valid = !w.password.is_empty() && w.password == w.confirm;
                (
                    column![
                        text(format!(
                            "As VMs entram nas pastas com o usuário {user} e esta senha. Ela é só do Samba: \
                             não muda a sua senha de login."
                        ))
                        .size(13)
                        .style(style::muted),
                        column![
                            text("Usuário").size(12).style(style::muted),
                            text(user.clone()).size(14).font(Font::MONOSPACE),
                        ]
                        .spacing(4),
                        field("Senha", &w.password, Message::WizardPassword),
                        field("Repita a senha", &w.confirm, Message::WizardConfirm),
                        text(if mismatch { "As senhas não conferem." } else { "" }).size(12).style(style::danger_text),
                    ]
                    .spacing(12)
                    .into(),
                    secondary("Voltar", Some(Message::WizardStep(Step::Check))).into(),
                    primary("Próximo", valid.then_some(Message::WizardStep(Step::Review))).into(),
                )
            }
            Step::Review => {
                let item = |ok: bool, what: String| -> Element<'a, Message> {
                    row![
                        text(if ok { "já ok" } else { "muda" })
                            .size(11)
                            .font(Font::MONOSPACE)
                            .width(44)
                            .style(if ok { style::faint } else { style::muted }),
                        text(what).size(13),
                    ]
                    .spacing(10)
                    .into()
                };
                let net_error = matches!(&w.subnet, Some(Err(_)));
                let mut col = column![
                    text("Com a senha de administrador, o Casulo vai:").size(13).style(style::muted),
                    column![
                        item(false, "Guardar uma cópia em /etc/samba/smb.conf.casulo.bak (só na primeira vez)".into()),
                        item(checks.usershares, "Ligar os compartilhamentos de usuário (usershare max shares = 100)".into()),
                        item(
                            subnet.split(' ').all(|n| checks.hosts_allow.contains(n)),
                            format!("Aceitar só este computador e as redes das VMs: {subnet} (hosts allow)"),
                        ),
                        item(checks.in_group, format!("Colocar {user} no grupo sambashare")),
                        item(false, format!("Definir a senha do Samba de {user}")),
                        item(false, "Reiniciar o serviço smbd".into()),
                    ]
                    .spacing(8),
                    text("O acesso restrito vale para o Samba inteiro: impressoras ou pastas que você compartilhe \
                          pela rede local deixam de ser acessíveis por outros computadores.")
                        .size(12)
                        .style(style::faint),
                ]
                .spacing(14);
                if let Some(Err(e)) = &w.subnet {
                    col = col.push(text(format!("Não deu para descobrir a rede das VMs: {e}")).size(12).style(style::danger_text));
                }
                (
                    col.into(),
                    secondary("Voltar", idle.then_some(Message::WizardStep(Step::Password))).into(),
                    primary(
                        if w.busy { "Aplicando…" } else { "Aplicar" },
                        (idle && !net_error && w.subnet.is_some()).then_some(Message::ApplySetup),
                    )
                    .into(),
                )
            }
            Step::Done => {
                let note = if checks.ready() {
                    format!(
                        "Tudo pronto. Adicione pastas na seção Pastas compartilhadas de qualquer VM. No Windows: \
                         Explorador de Arquivos → Mapear unidade de rede → \\\\{host}\\nome, marcando \
                         \"Conectar usando credenciais diferentes\", com o usuário {user} e a senha que você definiu."
                    )
                } else if checks.in_group && !checks.group_active && checks.problem().is_some_and(|p| p.contains("reiniciar")) {
                    "Configuração aplicada. Falta só uma coisa: reinicie o computador para o grupo \
                     sambashare valer (no GNOME, sair e entrar na sessão não basta). Depois, abra o Casulo e adicione as pastas."
                        .into()
                } else {
                    "Ainda falta algo: confira os itens abaixo ou use Verificar de novo.".into()
                };
                (
                    column![text(note).size(13).style(style::muted), checklist(&checks)].spacing(12).into(),
                    secondary("Verificar de novo", Some(Message::Recheck)).into(),
                    primary("Concluir", Some(Message::CloseWizard)).into(),
                )
            }
        };

        let mut content = column![header, progress, body].spacing(22);
        if let Some(e) = &w.error {
            content = content.push(container(text(e.clone()).size(13)).padding([8, 12]).width(Length::Fill).style(style::error_bar));
        }
        content.push(row![back, space().width(Length::Fill), next].align_y(Alignment::Center)).into()
    }
}
