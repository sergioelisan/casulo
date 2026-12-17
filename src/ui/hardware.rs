//! A VM's hardware: the device list with removal, and the "add hardware"
//! dialog.

use iced::widget::{button, column, container, row, rule, scrollable, space, text, text_input};
use iced::{Alignment, Element, Font, Length, Task};

use crate::backend::VmInfo;
use crate::hardware::{self, Applied, DevKind, Device, Host, NewDevice, Pending};
use crate::icons::{Icon, icon};
use crate::{App, Message, SEMIBOLD, blocking, gib, pick_file, style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddKind {
    Disk,
    Cdrom,
    Nic,
    Usb,
    Pci,
}

#[derive(Default)]
pub struct Hw {
    pub host: Option<Host>,
    pub dialog: Option<AddDialog>,
    /// (vm uuid, device key) awaiting confirmation.
    confirm: Option<(String, String)>,
    /// (vm uuid, device key) about to move to VirtIO.
    confirm_virtio: Option<(String, String)>,
    busy: bool,
}

pub struct AddDialog {
    uuid: String,
    kind: Option<AddKind>,
    new_disk: bool,
    pool: String,
    size_gib: String,
    virtio: bool,
    file: Option<String>,
    network: String,
    model: String,
    usb: Option<usize>,
    pci: Option<usize>,
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum HwMsg {
    HostLoaded(Result<Host, String>),
    Open(String),
    Close,
    Kind(Option<AddKind>),
    NewDisk(bool),
    Pool(String),
    Size(String),
    Virtio(bool),
    PickFile,
    FilePicked(Result<Option<String>, String>),
    Network(String),
    Model(String),
    Usb(usize),
    Pci(usize),
    Submit,
    Added(Result<Applied, String>),
    AskRemove(String, String),
    CancelRemove,
    Remove(String, String),
    Removed(Result<Applied, String>),
    AskVirtio(String, String),
    CancelVirtio,
    ToVirtio(String, String),
    VirtioDone(Result<Option<String>, String>),
}

impl From<HwMsg> for Message {
    fn from(m: HwMsg) -> Self {
        Message::Hw(m)
    }
}

const MODELS: [(&str, &str); 3] = [
    ("e1000e", "Intel e1000e: funciona no Windows sem drivers"),
    ("virtio", "VirtIO: mais rápida, precisa dos drivers virtio-win"),
    ("rtl8139", "Realtek 8139: para sistemas antigos"),
];

impl App {
    pub(crate) fn load_hw_host(&self) -> Task<Message> {
        Task::perform(blocking(hardware::host), |r| HwMsg::HostLoaded(r).into())
    }

    pub(crate) fn update_hw(&mut self, msg: HwMsg) -> Task<Message> {
        let hw = &mut self.hw;
        let d = hw.dialog.as_mut();
        match msg {
            HwMsg::HostLoaded(r) => match r {
                Ok(h) => hw.host = Some(h),
                Err(e) => self.error = Some(e),
            },
            HwMsg::Open(uuid) => {
                let vm = self.vms.iter().find(|v| v.uuid == uuid);
                // Default the pool to the one holding the VM's first disk.
                let first_disk = vm.and_then(|v| v.hardware.iter().find(|d| d.kind == DevKind::Disk));
                let pools = hw.host.as_ref().map(|h| h.pools.clone()).unwrap_or_default();
                let pool = first_disk
                    .and_then(|d| pools.iter().find(|p| d.detail.starts_with(&format!("{}/", p.path))))
                    .or(pools.first())
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let network = self
                    .nets
                    .list
                    .iter()
                    .find(|n| n.name == "default")
                    .or(self.nets.list.first())
                    .map(|n| n.name.clone())
                    .unwrap_or_default();
                let windows = vm.and_then(|v| v.os.as_deref()).is_some_and(|o| o.starts_with("Windows"));
                hw.dialog = Some(AddDialog {
                    uuid,
                    kind: None,
                    new_disk: true,
                    pool,
                    size_gib: "20".into(),
                    virtio: !windows,
                    file: None,
                    network,
                    model: if windows { "e1000e" } else { "virtio" }.into(),
                    usb: None,
                    pci: None,
                    busy: false,
                });
                // Devices come and go: list them fresh.
                return self.load_hw_host();
            }
            HwMsg::Close => {
                if !d.is_some_and(|d| d.busy) {
                    hw.dialog = None;
                }
            }
            HwMsg::Kind(k) => {
                if let Some(d) = d {
                    d.kind = k;
                    d.file = None;
                }
            }
            HwMsg::NewDisk(v) => {
                if let Some(d) = d {
                    d.new_disk = v;
                }
            }
            HwMsg::Pool(v) => {
                if let Some(d) = d {
                    d.pool = v;
                }
            }
            HwMsg::Size(v) => {
                if let Some(d) = d {
                    d.size_gib = v.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
                }
            }
            HwMsg::Virtio(v) => {
                if let Some(d) = d {
                    d.virtio = v;
                }
            }
            HwMsg::PickFile => {
                let iso = d.is_some_and(|d| d.kind == Some(AddKind::Cdrom));
                return Task::perform(
                    blocking(move || {
                        if iso {
                            pick_file("Imagem de CD/DVD", "Imagens ISO | *.iso *.ISO")
                        } else {
                            pick_file("Imagem de disco", "Imagens de disco | *.qcow2 *.img *.raw *.vmdk *.vdi")
                        }
                    }),
                    |r| HwMsg::FilePicked(r).into(),
                );
            }
            HwMsg::FilePicked(r) => match r {
                Ok(Some(path)) => {
                    if let Some(d) = d {
                        d.file = Some(path);
                    }
                }
                Ok(None) => {}
                Err(e) => self.error = Some(e),
            },
            HwMsg::Network(v) => {
                if let Some(d) = d {
                    d.network = v;
                }
            }
            HwMsg::Model(v) => {
                if let Some(d) = d {
                    d.model = v;
                }
            }
            HwMsg::Usb(i) => {
                if let Some(d) = d {
                    d.usb = Some(i);
                }
            }
            HwMsg::Pci(i) => {
                if let Some(d) = d {
                    d.pci = Some(i);
                }
            }
            HwMsg::Submit => {
                let host = hw.host.clone().unwrap_or_default();
                let Some(d) = d else { return Task::none() };
                let Some(dev) = new_device(d, &host) else { return Task::none() };
                d.busy = true;
                let uuid = d.uuid.clone();
                return Task::perform(blocking(move || hardware::add(&uuid, dev)), |r| HwMsg::Added(r).into());
            }
            HwMsg::Added(r) => {
                match r {
                    Ok(applied) => {
                        hw.dialog = None;
                        if applied == Applied::NextBoot {
                            self.notice = Some("Hardware adicionado. A VM está ligada: ele entra no próximo boot.".into());
                        }
                    }
                    Err(e) => {
                        if let Some(d) = d {
                            d.busy = false;
                        }
                        self.error = Some(e);
                    }
                }
                return self.refresh();
            }
            HwMsg::AskVirtio(uuid, key) => {
                hw.confirm = None;
                hw.confirm_virtio = Some((uuid, key));
            }
            HwMsg::CancelVirtio => hw.confirm_virtio = None,
            HwMsg::ToVirtio(uuid, key) => {
                hw.confirm_virtio = None;
                hw.busy = true;
                return Task::perform(blocking(move || hardware::to_virtio(&uuid, &key)), |r| HwMsg::VirtioDone(r).into());
            }
            HwMsg::VirtioDone(r) => {
                hw.busy = false;
                match r {
                    Ok(Some(snap)) => {
                        self.notice = Some(format!(
                            "Disco mudado para VirtIO. Se o Windows não ligar (tela azul INACCESSIBLE_BOOT_DEVICE), \
                             reverta o snapshot \"{snap}\" em Snapshots."
                        ))
                    }
                    Ok(None) => self.notice = Some("Placa de rede mudada para VirtIO (o MAC continua o mesmo).".into()),
                    Err(e) => self.error = Some(e),
                }
                let uuid = self.selected.clone();
                let mut tasks = vec![self.refresh()];
                if let Some(u) = uuid {
                    tasks.push(self.load_snaps(u));
                }
                return Task::batch(tasks);
            }
            HwMsg::AskRemove(uuid, key) => {
                hw.confirm_virtio = None;
                hw.confirm = Some((uuid, key));
            }
            HwMsg::CancelRemove => hw.confirm = None,
            HwMsg::Remove(uuid, key) => {
                hw.confirm = None;
                let Some(dev) = self.vms.iter().find(|v| v.uuid == uuid).and_then(|v| v.hardware.iter().find(|d| d.key == key))
                else {
                    return Task::none();
                };
                let (xml, pending) = (dev.xml.clone(), dev.pending);
                hw.busy = true;
                return Task::perform(blocking(move || hardware::remove(&uuid, &xml, pending)), |r| {
                    HwMsg::Removed(r).into()
                });
            }
            HwMsg::Removed(r) => {
                hw.busy = false;
                match r {
                    Ok(Applied::NextBoot) => {
                        self.notice = Some("Removido da configuração. A VM está ligada: ele sai no próximo boot.".into())
                    }
                    Ok(Applied::Now) => {}
                    Err(e) => self.error = Some(e),
                }
                return self.refresh();
            }
        }
        Task::none()
    }

    /// Storage, network and passthrough sections of the VM panel.
    pub(crate) fn hardware_view<'a>(&'a self, vm: &'a VmInfo) -> Element<'a, Message> {
        let c = self.colors();
        let host = self.hw.host.as_ref();

        let item = |d: &'a Device| -> Element<'a, Message> {
            let i = match d.kind {
                DevKind::Disk => Icon::Disk,
                DevKind::Cdrom => Icon::Disc,
                DevKind::Nic => Icon::Network,
                DevKind::Usb => Icon::Usb,
                DevKind::Pci => Icon::Chip,
            };
            let title = host.and_then(|h| h.describe(d)).unwrap_or_else(|| d.title.clone());
            let mut head = row![text(title).size(14)].spacing(8).align_y(Alignment::Center);
            match d.pending {
                Pending::Add => head = head.push(text("entra no próximo boot").size(12).style(style::muted)),
                Pending::Remove => head = head.push(text("sai no próximo boot").size(12).style(style::muted)),
                Pending::No => {}
            }
            let confirming = self.hw.confirm.as_ref().is_some_and(|(u, k)| *u == vm.uuid && *k == d.key);
            let to_virtio = self.hw.confirm_virtio.as_ref().is_some_and(|(u, k)| *u == vm.uuid && *k == d.key);
            // The VirtIO question is long: it gets a line of its own below.
            let ask_virtio: Option<Element<'a, Message>> = to_virtio.then(|| {
                let what = if d.kind == DevKind::Disk {
                    "Mudar este disco para VirtIO? O Casulo cria um snapshot antes. O Windows precisa do driver VirtIO já carregado."
                } else {
                    "Mudar esta placa para VirtIO? O Windows precisa do driver de rede VirtIO."
                };
                container(
                    row![
                        text(what).size(12).width(Length::Fill),
                        button(text("Cancelar").size(13)).padding([5, 10]).style(style::outline).on_press(HwMsg::CancelVirtio.into()),
                        button(text("Mudar").size(13))
                            .padding([5, 10])
                            .style(style::primary)
                            .on_press(HwMsg::ToVirtio(vm.uuid.clone(), d.key.clone()).into()),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([8, 12])
                .width(Length::Fill)
                .style(style::notice_bar)
                .into()
            });
            let end: Element<'a, Message> = if confirming {
                let what = if d.kind == DevKind::Disk { "Remover? O arquivo continua no host." } else { "Remover?" };
                row![
                    text(what).size(12).style(style::danger_text),
                    button(text("Cancelar").size(13)).padding([5, 10]).style(style::outline).on_press(HwMsg::CancelRemove.into()),
                    button(text("Remover").size(13))
                        .padding([5, 10])
                        .style(style::danger)
                        .on_press(HwMsg::Remove(vm.uuid.clone(), d.key.clone()).into()),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into()
            } else {
                let can = !self.hw.busy && d.pending != Pending::Remove;
                let virtio: Option<Element<'a, Message>> = d.can_virtio().then(|| {
                    let off = !vm.state.is_on();
                    self.icon_button(
                        Icon::Speed,
                        if off { "Mudar para VirtIO (mais rápido)" } else { "Mudar para VirtIO: desligue a VM antes" },
                        (can && off).then(|| HwMsg::AskVirtio(vm.uuid.clone(), d.key.clone()).into()),
                    )
                });
                row![
                    virtio,
                    self.media_buttons(vm, d),
                    text(&d.tag).size(12).font(Font::MONOSPACE).style(style::muted),
                    self.icon_button(Icon::Close, "Remover", can.then(|| HwMsg::AskRemove(vm.uuid.clone(), d.key.clone()).into())),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            };
            column![
                rule::horizontal(1).style(style::hairline),
                row![
                    icon(i, 18.0, c.muted),
                    column![head, text(&d.detail).size(12).font(Font::MONOSPACE).style(style::faint)]
                        .spacing(3)
                        .width(Length::Fill),
                    end,
                ]
                .spacing(14)
                .align_y(Alignment::Center)
                .padding([6, 4]),
                ask_virtio,
            ]
            .spacing(4)
            .into()
        };

        let add = || {
            button(
                row![icon(Icon::Plus, 14.0, c.text), text("Adicionar hardware").size(13)].spacing(6).align_y(Alignment::Center),
            )
            .padding([6, 12])
            .style(style::outline)
            .on_press(HwMsg::Open(vm.uuid.clone()).into())
        };
        let section = |title: &'a str, kinds: &[DevKind], show_empty: bool| -> Option<Element<'a, Message>> {
            let rows: Vec<_> = vm.hardware.iter().filter(|d| kinds.contains(&d.kind)).map(item).collect();
            if rows.is_empty() && !show_empty {
                return None;
            }
            let mut head = row![text(title).size(13).font(SEMIBOLD), space().width(Length::Fill)].align_y(Alignment::Center);
            if kinds.contains(&DevKind::Disk) {
                head = head.push(add());
            }
            let mut col = column![head].spacing(10);
            col = if rows.is_empty() { col.push(text("Nenhum").size(13).style(style::faint)) } else { col.push(column(rows)) };
            Some(col.into())
        };

        let mut col = column![].spacing(28);
        for s in [
            section("Armazenamento", &[DevKind::Disk, DevKind::Cdrom], true),
            section("Rede", &[DevKind::Nic], true),
            section("Dispositivos do host", &[DevKind::Usb, DevKind::Pci], false),
        ]
        .into_iter()
        .flatten()
        {
            col = col.push(s);
        }
        col.into()
    }

    /// The "add hardware" dialog body (shown in the modal layer).
    pub(crate) fn hw_dialog<'a>(&'a self, d: &'a AddDialog) -> Element<'a, Message> {
        let c = self.colors();
        let host = self.hw.host.as_ref();
        let idle = !d.busy;

        let header = |title: &'a str| {
            row![
                text(title).size(20).font(SEMIBOLD).width(Length::Fill),
                button(icon(Icon::Close, 16.0, c.muted)).padding(6).style(style::ghost).on_press_maybe(idle.then(|| HwMsg::Close.into())),
            ]
            .align_y(Alignment::Center)
        };
        let choice = |selected: bool, title: String, sub: String, msg: HwMsg| {
            button(column![text(title).size(14), text(sub).size(12).style(style::muted)].spacing(3))
                .width(Length::Fill)
                .padding([10, 14])
                .style(move |t, s| style::choice(t, s, selected))
                .on_press_maybe(idle.then(|| msg.into()))
        };
        let label = |s: &'a str| text(s).size(12).style(style::muted);

        let Some(kind) = d.kind else {
            let kind = |k: AddKind, i: Icon, title: &'a str, sub: &'a str| {
                button(
                    row![icon(i, 20.0, c.muted), column![text(title).size(14), text(sub).size(12).style(style::muted)].spacing(3)]
                        .spacing(14)
                        .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([12, 14])
                .style(|t, s| style::choice(t, s, false))
                .on_press(HwMsg::Kind(Some(k)).into())
            };
            return column![
                header("Adicionar hardware"),
                column![
                    kind(AddKind::Disk, Icon::Disk, "Disco", "Um disco novo ou uma imagem que já existe"),
                    kind(AddKind::Cdrom, Icon::Disc, "Unidade de CD/DVD", "Vazia ou com uma imagem ISO"),
                    kind(AddKind::Nic, Icon::Network, "Placa de rede", "Ligada a uma rede virtual"),
                    kind(AddKind::Usb, Icon::Usb, "Dispositivo USB", "Passa um dispositivo do host para a VM"),
                    kind(AddKind::Pci, Icon::Chip, "Dispositivo PCI", "Passa uma placa do host para a VM (avançado)"),
                ]
                .spacing(8),
            ]
            .spacing(20)
            .into();
        };

        let file_row = |placeholder: &'a str| -> Element<'a, Message> {
            let name = d.file.as_deref().unwrap_or(placeholder);
            row![
                container(text(name).size(13).font(Font::MONOSPACE).style(if d.file.is_some() { style::plain } else { style::faint }))
                    .padding([9, 12])
                    .width(Length::Fill)
                    .style(style::search_box),
                button(text("Escolher…").size(13)).padding([8, 12]).style(style::outline).on_press_maybe(idle.then(|| HwMsg::PickFile.into())),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        };
        let bus = || -> Element<'a, Message> {
            column![
                label("Barramento"),
                row![
                    choice(!d.virtio, "SATA".into(), "Funciona em qualquer sistema".into(), HwMsg::Virtio(false)),
                    choice(d.virtio, "VirtIO".into(), "Mais rápido; Windows precisa de drivers".into(), HwMsg::Virtio(true)),
                ]
                .spacing(8),
            ]
            .spacing(6)
            .into()
        };

        let (title, body, ready): (&str, Element<'a, Message>, bool) = match kind {
            AddKind::Disk => {
                let mut col = column![row![
                    choice(d.new_disk, "Disco novo".into(), "Cria um arquivo qcow2".into(), HwMsg::NewDisk(true)),
                    choice(!d.new_disk, "Imagem existente".into(), "Usa um arquivo que você já tem".into(), HwMsg::NewDisk(false)),
                ]
                .spacing(8)]
                .spacing(16);
                let ready = if d.new_disk {
                    let pools = host.map(|h| h.pools.as_slice()).unwrap_or_default();
                    let pool_rows: Vec<Element<'a, Message>> = pools
                        .iter()
                        .map(|p| {
                            choice(d.pool == p.name, p.name.clone(), format!("{} · {} livres", p.path, gib(p.available / 1024)), HwMsg::Pool(p.name.clone()))
                                .into()
                        })
                        .collect();
                    col = col.push(column![label("Onde criar"), column(pool_rows).spacing(6)].spacing(6)).push(
                        column![
                            label("Tamanho (GiB)"),
                            container(
                                text_input("20", &d.size_gib)
                                    .on_input(|s| HwMsg::Size(s).into())
                                    .size(14)
                                    .padding([9, 0])
                                    .style(style::bare_input),
                            )
                            .padding([0, 12])
                            .width(140)
                            .style(style::search_box),
                            text("O arquivo cresce conforme o uso, até esse limite.").size(12).style(style::faint),
                        ]
                        .spacing(6),
                    );
                    d.size_gib.parse::<u64>().is_ok_and(|n| n > 0) && !d.pool.is_empty()
                } else {
                    col = col.push(column![label("Arquivo"), file_row("nenhum arquivo escolhido")].spacing(6));
                    d.file.is_some()
                };
                ("Disco", col.push(bus()).into(), ready)
            }
            AddKind::Cdrom => (
                "Unidade de CD/DVD",
                column![
                    label("Imagem ISO (opcional)"),
                    file_row("unidade vazia"),
                    text("Uma unidade SATA nova só entra no próximo boot se a VM estiver ligada.").size(12).style(style::faint),
                ]
                .spacing(6)
                .into(),
                true,
            ),
            AddKind::Nic => {
                let nets: Vec<Element<'a, Message>> = self
                    .nets
                    .list
                    .iter()
                    .map(|n| {
                        let sub = format!(
                            "{} · {}",
                            n.mode_label(),
                            if n.active { "ativa" } else { "parada" }
                        );
                        choice(d.network == n.name, n.name.clone(), sub, HwMsg::Network(n.name.clone())).into()
                    })
                    .collect();
                let models: Vec<Element<'a, Message>> = MODELS
                    .iter()
                    .map(|(m, sub)| choice(d.model == *m, m.to_string(), sub.to_string(), HwMsg::Model(m.to_string())).into())
                    .collect();
                (
                    "Placa de rede",
                    column![
                        column![label("Rede"), column(nets).spacing(6)].spacing(6),
                        column![label("Modelo"), column(models).spacing(6)].spacing(6),
                    ]
                    .spacing(16)
                    .into(),
                    !d.network.is_empty(),
                )
            }
            AddKind::Usb => {
                let rows: Vec<Element<'a, Message>> = host
                    .map(|h| h.usb.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(i, u)| choice(d.usb == Some(i), u.name.clone(), format!("{}:{}", u.vendor, u.product), HwMsg::Usb(i)).into())
                    .collect();
                let list: Element<'a, Message> = if rows.is_empty() {
                    text(if host.is_some() { "Nenhum dispositivo USB encontrado." } else { "Procurando dispositivos…" })
                        .size(13)
                        .style(style::faint)
                        .into()
                } else {
                    scrollable(column(rows).spacing(6).padding(iced::Padding { right: 14.0, ..Default::default() })).height(Length::Fixed(300.0)).into()
                };
                (
                    "Dispositivo USB",
                    column![
                        list,
                        text("Enquanto estiver na VM, o dispositivo some do host.").size(12).style(style::faint),
                    ]
                    .spacing(10)
                    .into(),
                    d.usb.is_some(),
                )
            }
            AddKind::Pci => {
                let rows: Vec<Element<'a, Message>> = host
                    .map(|h| h.pci.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let group = p.iommu_group.map(|g| format!(" · grupo IOMMU {g}")).unwrap_or_default();
                        choice(d.pci == Some(i), p.name.clone(), format!("{} · {}{group}", p.addr, p.class), HwMsg::Pci(i)).into()
                    })
                    .collect();
                (
                    "Dispositivo PCI",
                    column![
                        scrollable(column(rows).spacing(6).padding(iced::Padding { right: 14.0, ..Default::default() })).height(Length::Fixed(300.0)),
                        text(
                            "A placa sai do host enquanto a VM estiver ligada. Passar a placa de vídeo, o controlador \
                             de disco ou a rede que o host usa pode travar o computador. Todos os dispositivos do \
                             mesmo grupo IOMMU vão junto."
                        )
                        .size(12)
                        .style(style::danger_text),
                    ]
                    .spacing(10)
                    .into(),
                    d.pci.is_some(),
                )
            }
        };

        column![
            header(title),
            body,
            row![
                button(text("Voltar").size(14)).padding([9, 16]).style(style::outline).on_press_maybe(idle.then(|| HwMsg::Kind(None).into())),
                space().width(Length::Fill),
                button(text(if d.busy { "Adicionando…" } else { "Adicionar" }).size(14))
                    .padding([9, 18])
                    .style(style::primary)
                    .on_press_maybe((idle && ready).then(|| HwMsg::Submit.into())),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(20)
        .into()
    }
}

/// The device the dialog describes, if it is complete.
fn new_device(d: &AddDialog, host: &Host) -> Option<NewDevice> {
    Some(match d.kind? {
        AddKind::Disk if d.new_disk => NewDevice::NewDisk {
            pool: d.pool.clone(),
            size_gib: d.size_gib.parse().ok().filter(|n| *n > 0)?,
            virtio: d.virtio,
        },
        AddKind::Disk => NewDevice::DiskFile { path: d.file.clone()?, virtio: d.virtio },
        AddKind::Cdrom => NewDevice::Cdrom { iso: d.file.clone() },
        AddKind::Nic => NewDevice::Nic { network: d.network.clone(), model: d.model.clone() },
        AddKind::Usb => {
            let u = host.usb.get(d.usb?)?;
            NewDevice::Usb { vendor: u.vendor.clone(), product: u.product.clone() }
        }
        AddKind::Pci => NewDevice::Pci { addr: host.pci.get(d.pci?)?.addr.clone() },
    })
}
