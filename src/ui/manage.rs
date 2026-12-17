//! VM management in the panel: CD media, snapshots, rename, clone, XML
//! editing and deletion.

use std::collections::HashMap;

use iced::widget::{button, column, container, row, rule, space, text, text_editor, text_input};
use iced::{Alignment, Element, Font, Length, Task};

use crate::backend::VmInfo;
use crate::hardware::{Applied, DevKind};
use crate::icons::{Icon, icon};
use crate::manage::{self, Snapshot};
use crate::{App, Message, SEMIBOLD, blocking, gib, pick_file, style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapOp {
    Revert,
    Delete,
}

/// An inline text field for rename / clone / new snapshot.
pub struct Field {
    uuid: String,
    value: String,
    extra: String,
    busy: bool,
}

pub struct DeleteDialog {
    pub uuid: String,
    name: String,
    disks: Option<Vec<(String, u64)>>,
    with_disks: bool,
    busy: bool,
}

pub struct XmlEdit {
    pub uuid: String,
    content: text_editor::Content,
    original: String,
    busy: bool,
}

#[derive(Default)]
pub struct Manage {
    snaps: HashMap<String, Vec<Snapshot>>,
    snap_form: Option<Field>,
    ask_snap: Option<(String, String, SnapOp)>,
    rename: Option<Field>,
    clone: Option<Field>,
    pub delete: Option<DeleteDialog>,
    pub xml: Option<XmlEdit>,
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum ManageMsg {
    SnapsLoaded(String, Result<Vec<Snapshot>, String>),
    NewSnap(String),
    SnapName(String),
    SnapDesc(String),
    CreateSnap,
    AskSnap(String, String, SnapOp),
    CancelAskSnap,
    DoSnap,
    StartRename(String),
    RenameText(String),
    Rename,
    StartClone(String),
    CloneText(String),
    Clone,
    CancelField,
    /// Result of rename / clone / snapshot operations.
    Done(String, Result<(), String>),
    OpenDelete(String),
    DisksLoaded(Result<Vec<(String, u64)>, String>),
    DeleteDisks(bool),
    Delete,
    Deleted(Result<Vec<String>, String>),
    CloseDelete,
    OpenXml(String),
    XmlLoaded(String, Result<String, String>),
    XmlEdit(text_editor::Action),
    SaveXml,
    XmlSaved(Result<(), String>),
    CloseXml,
    PickIso(String, String),
    Media(String, String, Option<String>),
    MediaDone(Result<Applied, String>),
}

impl From<ManageMsg> for Message {
    fn from(m: ManageMsg) -> Self {
        Message::Manage(m)
    }
}

fn field(uuid: String, value: String) -> Option<Field> {
    Some(Field { uuid, value, extra: String::new(), busy: false })
}

/// "16/12/2026 23:40" from a Unix time, in local time.
fn when(t: i64) -> String {
    std::process::Command::new("date")
        .args(["-d", &format!("@{t}"), "+%d/%m/%Y %H:%M"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

impl App {
    pub(crate) fn load_snaps(&self, uuid: String) -> Task<Message> {
        Task::perform(blocking({
            let u = uuid.clone();
            move || manage::snapshots(&u)
        }), move |r| ManageMsg::SnapsLoaded(uuid.clone(), r).into())
    }

    pub(crate) fn update_manage(&mut self, msg: ManageMsg) -> Task<Message> {
        let m = &mut self.manage;
        match msg {
            ManageMsg::SnapsLoaded(uuid, r) => match r {
                Ok(s) => {
                    m.snaps.insert(uuid, s);
                }
                Err(e) => self.error = Some(e),
            },
            ManageMsg::NewSnap(uuid) => {
                let name = format!("Snapshot {}", when(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)));
                m.snap_form = field(uuid, name);
            }
            ManageMsg::SnapName(v) => {
                if let Some(f) = &mut m.snap_form {
                    f.value = v;
                }
            }
            ManageMsg::SnapDesc(v) => {
                if let Some(f) = &mut m.snap_form {
                    f.extra = v;
                }
            }
            ManageMsg::CreateSnap => {
                if let Some(f) = &mut m.snap_form {
                    f.busy = true;
                    let (u, n, d) = (f.uuid.clone(), f.value.clone(), f.extra.clone());
                    let id = u.clone();
                    return Task::perform(blocking(move || manage::create_snapshot(&u, &n, &d)), move |r| {
                        ManageMsg::Done(id.clone(), r).into()
                    });
                }
            }
            ManageMsg::AskSnap(u, n, op) => m.ask_snap = Some((u, n, op)),
            ManageMsg::CancelAskSnap => m.ask_snap = None,
            ManageMsg::DoSnap => {
                if let Some((u, n, op)) = m.ask_snap.take() {
                    m.busy = true;
                    let id = u.clone();
                    return Task::perform(
                        blocking(move || match op {
                            SnapOp::Revert => manage::revert_snapshot(&u, &n),
                            SnapOp::Delete => manage::delete_snapshot(&u, &n),
                        }),
                        move |r| ManageMsg::Done(id.clone(), r).into(),
                    );
                }
            }
            ManageMsg::StartRename(uuid) => {
                let name = self.vms.iter().find(|v| v.uuid == uuid).map(|v| v.name.clone()).unwrap_or_default();
                m.clone = None;
                m.rename = field(uuid, name);
            }
            ManageMsg::RenameText(v) => {
                if let Some(f) = &mut m.rename {
                    f.value = v;
                }
            }
            ManageMsg::Rename => {
                if let Some(f) = &mut m.rename {
                    f.busy = true;
                    let (u, n) = (f.uuid.clone(), f.value.clone());
                    let id = u.clone();
                    return Task::perform(blocking(move || manage::rename(&u, &n)), move |r| ManageMsg::Done(id.clone(), r).into());
                }
            }
            ManageMsg::StartClone(uuid) => {
                let name = self.vms.iter().find(|v| v.uuid == uuid).map(|v| format!("{} (cópia)", v.name)).unwrap_or_default();
                m.rename = None;
                m.clone = field(uuid, name);
            }
            ManageMsg::CloneText(v) => {
                if let Some(f) = &mut m.clone {
                    f.value = v;
                }
            }
            ManageMsg::Clone => {
                if let Some(f) = &mut m.clone {
                    f.busy = true;
                    let (u, n) = (f.uuid.clone(), f.value.clone());
                    let id = u.clone();
                    return Task::perform(blocking(move || manage::clone_vm(&u, &n)), move |r| ManageMsg::Done(id.clone(), r).into());
                }
            }
            ManageMsg::CancelField => {
                m.rename = None;
                m.clone = None;
                m.snap_form = None;
            }
            ManageMsg::Done(uuid, r) => {
                m.busy = false;
                match r {
                    Ok(()) => {
                        m.rename = None;
                        m.clone = None;
                        m.snap_form = None;
                    }
                    Err(e) => {
                        for f in [&mut m.rename, &mut m.clone, &mut m.snap_form].into_iter().flatten() {
                            f.busy = false;
                        }
                        self.error = Some(e);
                    }
                }
                return Task::batch([self.refresh(), self.load_snaps(uuid)]);
            }
            ManageMsg::OpenDelete(uuid) => {
                let name = self.vms.iter().find(|v| v.uuid == uuid).map(|v| v.name.clone()).unwrap_or_default();
                m.delete = Some(DeleteDialog { uuid: uuid.clone(), name, disks: None, with_disks: false, busy: false });
                return Task::perform(blocking(move || manage::disks_of(&uuid)), |r| ManageMsg::DisksLoaded(r).into());
            }
            ManageMsg::DisksLoaded(r) => match (r, &mut m.delete) {
                (Ok(d), Some(dlg)) => dlg.disks = Some(d),
                (Err(e), _) => self.error = Some(e),
                _ => {}
            },
            ManageMsg::DeleteDisks(v) => {
                if let Some(d) = &mut m.delete {
                    d.with_disks = v;
                }
            }
            ManageMsg::Delete => {
                if let Some(d) = &mut m.delete {
                    d.busy = true;
                    let (u, w) = (d.uuid.clone(), d.with_disks);
                    return Task::perform(blocking(move || manage::delete_vm(&u, w)), |r| ManageMsg::Deleted(r).into());
                }
            }
            ManageMsg::Deleted(r) => {
                match r {
                    Ok(kept) => {
                        if let Some(d) = m.delete.take() {
                            if self.console.as_ref().is_some_and(|c| c.uuid == d.uuid) {
                                self.close_console();
                            }
                        }
                        if !kept.is_empty() {
                            self.notice = Some(format!("VM apagada. Ficaram no host: {}", kept.join("; ")));
                        }
                    }
                    Err(e) => {
                        if let Some(d) = &mut m.delete {
                            d.busy = false;
                        }
                        self.error = Some(e);
                    }
                }
                return self.refresh();
            }
            ManageMsg::CloseDelete => {
                if !m.delete.as_ref().is_some_and(|d| d.busy) {
                    m.delete = None;
                }
            }
            ManageMsg::OpenXml(uuid) => {
                let u = uuid.clone();
                return Task::perform(blocking(move || manage::config_of(&u)), move |r| ManageMsg::XmlLoaded(uuid.clone(), r).into());
            }
            ManageMsg::XmlLoaded(uuid, r) => match r {
                Ok(x) => m.xml = Some(XmlEdit { uuid, content: text_editor::Content::with_text(&x), original: x, busy: false }),
                Err(e) => self.error = Some(e),
            },
            ManageMsg::XmlEdit(a) => {
                if let Some(x) = &mut m.xml {
                    if !x.busy {
                        x.content.perform(a);
                    }
                }
            }
            ManageMsg::SaveXml => {
                if let Some(x) = &mut m.xml {
                    x.busy = true;
                    let text = x.content.text();
                    return Task::perform(blocking(move || manage::save_config(&text)), |r| ManageMsg::XmlSaved(r).into());
                }
            }
            ManageMsg::XmlSaved(r) => {
                match r {
                    Ok(()) => m.xml = None,
                    Err(e) => {
                        if let Some(x) = &mut m.xml {
                            x.busy = false;
                        }
                        self.error = Some(e);
                    }
                }
                return self.refresh();
            }
            ManageMsg::CloseXml => m.xml = None,
            ManageMsg::PickIso(uuid, dev) => {
                return Task::perform(blocking(|| pick_file("Imagem de CD/DVD", "Imagens ISO | *.iso *.ISO")), move |r| match r {
                    Ok(Some(p)) => ManageMsg::Media(uuid.clone(), dev.clone(), Some(p)).into(),
                    Ok(None) => Message::DismissNotice,
                    Err(e) => ManageMsg::MediaDone(Err(e)).into(),
                });
            }
            ManageMsg::Media(uuid, dev, iso) => {
                m.busy = true;
                return Task::perform(blocking(move || manage::set_media(&uuid, &dev, iso.as_deref())), |r| ManageMsg::MediaDone(r).into());
            }
            ManageMsg::MediaDone(r) => {
                m.busy = false;
                match r {
                    Ok(Applied::NextBoot) => self.notice = Some("Mídia trocada na configuração: vale no próximo boot.".into()),
                    Ok(Applied::Now) => {}
                    Err(e) => self.error = Some(e),
                }
                return self.refresh();
            }
        }
        Task::none()
    }

    /// Insert/eject buttons for a CD/DVD row.
    pub(crate) fn media_buttons<'a>(&'a self, vm: &'a VmInfo, dev: &'a crate::hardware::Device) -> Option<Element<'a, Message>> {
        if dev.kind != DevKind::Cdrom || dev.pending == crate::hardware::Pending::Remove {
            return None;
        }
        let idle = !self.manage.busy;
        let empty = dev.title == "Sem mídia";
        let mut r = row![self.icon_button(Icon::Disc, if empty { "Inserir ISO…" } else { "Trocar ISO…" }, idle.then(|| ManageMsg::PickIso(vm.uuid.clone(), dev.xml.clone()).into()))];
        if !empty {
            r = r.push(self.icon_button(Icon::Eject, "Ejetar", idle.then(|| ManageMsg::Media(vm.uuid.clone(), dev.xml.clone(), None).into())));
        }
        Some(r.into())
    }

    fn inline_field<'a>(&self, label: &'a str, f: &'a Field, on: fn(String) -> ManageMsg, submit: ManageMsg, verb: &'a str) -> Element<'a, Message> {
        row![
            text(label).size(13).style(style::muted),
            container(
                text_input("", &f.value)
                    .on_input(move |s| on(s).into())
                    .on_submit(submit.clone().into())
                    .size(14)
                    .padding([7, 0])
                    .style(style::bare_input),
            )
            .padding([0, 10])
            .width(Length::Fill)
            .style(style::search_box),
            button(text("Cancelar").size(13)).padding([7, 12]).style(style::outline).on_press_maybe((!f.busy).then(|| ManageMsg::CancelField.into())),
            button(text(if f.busy { "Aguarde…" } else { verb }).size(13))
                .padding([7, 14])
                .style(style::primary)
                .on_press_maybe((!f.busy && !f.value.trim().is_empty()).then(|| submit.into())),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// Snapshots section.
    pub(crate) fn snapshots_view<'a>(&'a self, vm: &'a VmInfo) -> Element<'a, Message> {
        let c = self.colors();
        let m = &self.manage;
        let head = row![
            text("Snapshots").size(13).font(SEMIBOLD),
            space().width(Length::Fill),
            button(row![icon(Icon::Plus, 14.0, c.text), text("Criar snapshot").size(13)].spacing(6).align_y(Alignment::Center))
                .padding([6, 12])
                .style(style::outline)
                .on_press_maybe((m.snap_form.is_none() && !m.busy).then(|| ManageMsg::NewSnap(vm.uuid.clone()).into())),
        ]
        .align_y(Alignment::Center);
        let mut col = column![head].spacing(10);

        if let Some(f) = m.snap_form.as_ref().filter(|f| f.uuid == vm.uuid) {
            let note = if vm.state.is_on() {
                "A VM está ligada: o snapshot guarda também a memória, e ela fica pausada por alguns segundos."
            } else {
                "Guarda o estado dos discos da VM desligada."
            };
            col = col.push(
                container(
                    column![
                        self.inline_field("Nome", f, ManageMsg::SnapName, ManageMsg::CreateSnap, "Criar"),
                        container(
                            text_input("Descrição (opcional)", &f.extra)
                                .on_input(|s| ManageMsg::SnapDesc(s).into())
                                .size(13)
                                .padding([7, 0])
                                .style(style::bare_input),
                        )
                        .padding([0, 10])
                        .style(style::search_box),
                        text(note).size(12).style(style::faint),
                    ]
                    .spacing(10),
                )
                .padding(14)
                .style(style::panel),
            );
        }

        let list = m.snaps.get(&vm.uuid);
        let rows: Vec<Element<'a, Message>> = list
            .map(|l| l.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|s| {
                let asking = m.ask_snap.as_ref().filter(|(u, n, _)| *u == vm.uuid && *n == s.name).map(|a| a.2);
                let end: Element<'a, Message> = match asking {
                    Some(op) => {
                        let (q, verb) = match op {
                            SnapOp::Revert => ("Voltar a este ponto? O estado atual se perde.", "Reverter"),
                            SnapOp::Delete => ("Apagar este snapshot?", "Apagar"),
                        };
                        row![
                            text(q).size(12).style(style::danger_text),
                            button(text("Cancelar").size(13)).padding([5, 10]).style(style::outline).on_press(ManageMsg::CancelAskSnap.into()),
                            button(text(verb).size(13)).padding([5, 10]).style(style::danger).on_press(ManageMsg::DoSnap.into()),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .into()
                    }
                    None => {
                        let idle = !m.busy;
                        row![
                            self.icon_button(Icon::Reload, "Reverter para este snapshot", idle.then(|| ManageMsg::AskSnap(vm.uuid.clone(), s.name.clone(), SnapOp::Revert).into())),
                            self.icon_button(Icon::Trash, "Apagar snapshot", idle.then(|| ManageMsg::AskSnap(vm.uuid.clone(), s.name.clone(), SnapOp::Delete).into())),
                        ]
                        .into()
                    }
                };
                let mut title = row![text(&s.name).size(14)].spacing(8).align_y(Alignment::Center);
                if s.current {
                    title = title.push(text("atual").size(12).style(style::muted));
                }
                let state = if s.state == "running" { "com a VM ligada" } else { "com a VM desligada" };
                let mut sub = format!("{} · {state}", when(s.created));
                if !s.description.is_empty() {
                    sub = format!("{sub} · {}", s.description);
                }
                column![
                    rule::horizontal(1).style(style::hairline),
                    row![
                        icon(Icon::Clock, 18.0, c.muted),
                        column![title, text(sub).size(12).style(style::faint)].spacing(3).width(Length::Fill),
                        end,
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center)
                    .padding([6, 4]),
                ]
                .into()
            })
            .collect();
        col = match list {
            None => col.push(text("Carregando…").size(13).style(style::faint)),
            Some(_) if rows.is_empty() => col.push(text("Nenhum").size(13).style(style::faint)),
            Some(_) => col.push(column(rows)),
        };
        col.into()
    }

    /// Rename, clone, XML and delete.
    pub(crate) fn manage_view<'a>(&'a self, vm: &'a VmInfo) -> Element<'a, Message> {
        let m = &self.manage;
        let off = !vm.state.is_on();
        let mut col = column![text("Gerenciar").size(13).font(SEMIBOLD)].spacing(10);

        if let Some(f) = m.rename.as_ref().filter(|f| f.uuid == vm.uuid) {
            col = col.push(self.inline_field("Novo nome", f, ManageMsg::RenameText, ManageMsg::Rename, "Renomear"));
        } else if let Some(f) = m.clone.as_ref().filter(|f| f.uuid == vm.uuid) {
            col = col.push(self.inline_field("Nome da cópia", f, ManageMsg::CloneText, ManageMsg::Clone, if f.busy { "Copiando…" } else { "Clonar" }));
            if f.busy {
                col = col.push(text("Copiando os discos: pode levar alguns minutos.").size(12).style(style::faint));
            }
        } else {
            let action = |i: Icon, label: &'a str, msg: Option<Message>| {
                let c = self.colors();
                button(row![icon(i, 15.0, if msg.is_some() { c.text } else { c.faint }), text(label).size(13)].spacing(7).align_y(Alignment::Center))
                    .padding([7, 12])
                    .style(style::outline)
                    .on_press_maybe(msg)
            };
            col = col.push(
                row![
                    action(Icon::Edit, "Renomear", off.then(|| ManageMsg::StartRename(vm.uuid.clone()).into())),
                    action(Icon::Copy, "Clonar", off.then(|| ManageMsg::StartClone(vm.uuid.clone()).into())),
                    action(Icon::Code, "Editar XML", Some(ManageMsg::OpenXml(vm.uuid.clone()).into())),
                    space().width(Length::Fill),
                    button(row![icon(Icon::Trash, 15.0, self.colors().red), text("Apagar VM").size(13)].spacing(7).align_y(Alignment::Center))
                        .padding([7, 12])
                        .style(style::danger_outline)
                        .on_press(ManageMsg::OpenDelete(vm.uuid.clone()).into()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            if !off {
                col = col.push(text("Renomear e clonar pedem a VM desligada.").size(12).style(style::faint));
            }
        }
        col.into()
    }

    /// The delete confirmation, in the modal layer.
    pub(crate) fn delete_dialog<'a>(&'a self, d: &'a DeleteDialog) -> Element<'a, Message> {
        let c = self.colors();
        let vm_on = self.vms.iter().any(|v| v.uuid == d.uuid && v.state.is_on());
        let choice = |selected: bool, title: String, sub: String, msg: ManageMsg| {
            button(column![text(title).size(14), text(sub).size(12).style(style::muted)].spacing(3))
                .width(Length::Fill)
                .padding([10, 14])
                .style(move |t, s| style::choice(t, s, selected))
                .on_press_maybe((!d.busy).then(|| msg.into()))
        };
        let mut col = column![
            row![
                text(format!("Apagar {}?", d.name)).size(20).font(SEMIBOLD).width(Length::Fill),
                button(icon(Icon::Close, 16.0, c.muted)).padding(6).style(style::ghost).on_press_maybe((!d.busy).then(|| ManageMsg::CloseDelete.into())),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(16);
        if vm_on {
            col = col.push(text("A VM está ligada e será desligada à força.").size(13).style(style::danger_text));
        }
        let disks = d.disks.as_deref().unwrap_or_default();
        let total: u64 = disks.iter().map(|x| x.1).sum();
        col = col.push(
            column![
                choice(!d.with_disks, "Só a VM".into(), "Os arquivos de disco continuam no host.".into(), ManageMsg::DeleteDisks(false)),
                choice(
                    d.with_disks,
                    "A VM e os discos".into(),
                    if disks.is_empty() { "Ela não tem discos.".into() } else { format!("Libera {} no host. Não dá para desfazer.", gib(total / 1024)) },
                    ManageMsg::DeleteDisks(true),
                ),
            ]
            .spacing(8),
        );
        if d.with_disks {
            for (p, size) in disks {
                col = col.push(text(format!("{p} · {}", gib(size / 1024))).size(12).font(Font::MONOSPACE).style(style::faint));
            }
        }
        col.push(
            row![
                space().width(Length::Fill),
                button(text("Cancelar").size(14)).padding([9, 16]).style(style::outline).on_press_maybe((!d.busy).then(|| ManageMsg::CloseDelete.into())),
                button(text(if d.busy { "Apagando…" } else { "Apagar" }).size(14))
                    .padding([9, 18])
                    .style(style::danger)
                    .on_press_maybe((!d.busy && d.disks.is_some()).then(|| ManageMsg::Delete.into())),
            ]
            .spacing(8),
        )
        .into()
    }

    /// The XML editor page.
    pub(crate) fn xml_view<'a>(&'a self, x: &'a XmlEdit, vm: &'a VmInfo) -> Element<'a, Message> {
        let c = self.colors();
        let changed = x.content.text().trim_end() != x.original.trim_end();
        column![
            row![
                button(row![icon(Icon::Back, 15.0, c.text), text("Voltar").size(13)].spacing(6).align_y(Alignment::Center))
                    .padding([6, 10])
                    .style(style::ghost)
                    .on_press_maybe((!x.busy).then(|| ManageMsg::CloseXml.into())),
                text(format!("XML de {}", vm.name)).size(15).font(SEMIBOLD),
                text(if vm.state.is_on() { "VM ligada: as mudanças valem no próximo boot" } else { "" }).size(12).style(style::muted),
                space().width(Length::Fill),
                button(text(if x.busy { "Salvando…" } else { "Salvar" }).size(14))
                    .padding([8, 16])
                    .style(style::primary)
                    .on_press_maybe((!x.busy && changed).then(|| ManageMsg::SaveXml.into())),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text_editor(&x.content)
                .on_action(|a| ManageMsg::XmlEdit(a).into())
                .font(Font::MONOSPACE)
                .size(13)
                .height(Length::Fill)
                .style(style::code_editor),
            text("O libvirt confere o XML ao salvar; se algo estiver errado, nada muda e o erro aparece acima.")
                .size(12)
                .style(style::faint),
        ]
        .spacing(12)
        .padding([20, 28])
        .into()
    }
}
