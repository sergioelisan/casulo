//! "New VM" wizard: system and installer, resources, network; then create.

use iced::widget::{button, column, container, row, space, text, text_input, toggler};
use iced::{Alignment, Element, Font, Length, Task};

use crate::create::{self, NewVm, OsKind};
use crate::icons::{Icon, icon};
use crate::ui::console::ConsoleMsg;
use crate::{App, Message, SEMIBOLD, blocking, gib, pick_file, style};

pub struct CreateWizard {
    step: u8,
    spec: NewVm,
    disk: String,
    start: bool,
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum CreateMsg {
    Open,
    Close,
    Step(u8),
    Os(OsKind),
    Name(String),
    PickIso,
    Iso(Option<String>),
    Vcpus(i32),
    Mem(bool),
    Disk(String),
    Pool(String),
    Network(String),
    Start(bool),
    Create,
    Created(Result<String, String>),
}

impl From<CreateMsg> for Message {
    fn from(m: CreateMsg) -> Self {
        Message::Create(m)
    }
}

impl App {
    pub(crate) fn update_create(&mut self, msg: CreateMsg) -> Task<Message> {
        let (max_cpus, max_mib) = self.host.map(|(c, m)| (c, m / 1024)).unwrap_or((64, 1 << 20));
        if let CreateMsg::Open = msg {
            let os = OsKind::Win10;
            let (vcpus, mem, disk) = os.defaults();
            let pool = self.hw.host.as_ref().and_then(|h| {
                h.pools.iter().find(|p| p.name != "default").or(h.pools.first()).map(|p| p.name.clone())
            });
            let network = self.nets.list.iter().find(|n| n.name == "default").or(self.nets.list.first()).map(|n| n.name.clone());
            self.creating = Some(CreateWizard {
                step: 1,
                spec: NewVm {
                    name: String::new(),
                    os,
                    iso: None,
                    vcpus: vcpus.min(max_cpus),
                    memory_mib: mem.min(max_mib),
                    disk_gib: disk,
                    pool: pool.unwrap_or_default(),
                    network: network.unwrap_or_default(),
                },
                disk: disk.to_string(),
                start: true,
                busy: false,
            });
            return Task::batch([self.load_hw_host(), self.refresh_nets()]);
        }
        let Some(w) = &mut self.creating else { return Task::none() };
        match msg {
            CreateMsg::Open => unreachable!(),
            CreateMsg::Close => {
                if !w.busy {
                    self.creating = None;
                }
            }
            CreateMsg::Step(s) => w.step = s,
            CreateMsg::Os(os) => {
                w.spec.os = os;
                let (c, m, d) = os.defaults();
                w.spec.vcpus = c.min(max_cpus);
                w.spec.memory_mib = m.min(max_mib);
                w.spec.disk_gib = d;
                w.disk = d.to_string();
            }
            CreateMsg::Name(v) => w.spec.name = v,
            CreateMsg::PickIso => {
                return Task::perform(blocking(|| pick_file("Instalador do sistema", "Imagens ISO | *.iso *.ISO")), |r| match r {
                    Ok(p) => CreateMsg::Iso(p).into(),
                    Err(e) => CreateMsg::Created(Err(e)).into(),
                });
            }
            CreateMsg::Iso(p) => {
                if p.is_some() {
                    // Suggest a name from the ISO when there is none yet.
                    if w.spec.name.is_empty() {
                        w.spec.name = w.spec.os.label().replace(' ', "");
                    }
                    w.spec.iso = p;
                }
            }
            CreateMsg::Vcpus(d) => w.spec.vcpus = (w.spec.vcpus as i64 + d as i64).clamp(1, max_cpus as i64) as u32,
            CreateMsg::Mem(up) => {
                let (m, s) = (w.spec.memory_mib, 512);
                let next = if up { m - m % s + s } else if m % s != 0 { m - m % s } else { m - s };
                w.spec.memory_mib = next.clamp(s, max_mib.max(s));
            }
            CreateMsg::Disk(v) => {
                w.disk = v.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
                w.spec.disk_gib = w.disk.parse().unwrap_or(0);
            }
            CreateMsg::Pool(p) => w.spec.pool = p,
            CreateMsg::Network(n) => w.spec.network = n,
            CreateMsg::Start(v) => w.start = v,
            CreateMsg::Create => {
                w.busy = true;
                let spec = w.spec.clone();
                let start = w.start;
                return Task::perform(
                    blocking(move || {
                        let uuid = create::create(&spec)?;
                        if start {
                            crate::backend::perform(&uuid, crate::backend::Action::Start)?;
                        }
                        Ok(uuid)
                    }),
                    |r| CreateMsg::Created(r).into(),
                );
            }
            CreateMsg::Created(r) => match r {
                Ok(uuid) => {
                    let start = w.start;
                    self.creating = None;
                    self.selected = Some(uuid.clone());
                    let mut tasks = vec![self.refresh()];
                    if start {
                        // Straight to the installer.
                        tasks.push(Task::done(ConsoleMsg::Open(uuid).into()));
                    }
                    return Task::batch(tasks);
                }
                Err(e) => {
                    w.busy = false;
                    self.error = Some(e);
                }
            },
        }
        Task::none()
    }

    pub(crate) fn create_dialog<'a>(&'a self, w: &'a CreateWizard) -> Element<'a, Message> {
        let c = self.colors();
        let s = &w.spec;
        let idle = !w.busy;
        let label = |t: &'a str| text(t).size(12).style(style::muted);
        let choice = |selected: bool, title: String, sub: String, msg: CreateMsg| {
            button(column![text(title).size(14), text(sub).size(12).style(style::muted)].spacing(3))
                .width(Length::Fill)
                .padding([10, 14])
                .style(move |t, st| style::choice(t, st, selected))
                .on_press_maybe(idle.then(|| msg.into()))
        };
        let input = |ph: &'a str, v: &'a str, f: fn(String) -> CreateMsg, width: f32| {
            container(text_input(ph, v).on_input(move |x| f(x).into()).size(14).padding([9, 0]).style(style::bare_input))
                .padding([0, 12])
                .width(width)
                .style(style::search_box)
        };
        let stepper = |value: String, minus: Option<CreateMsg>, plus: Option<CreateMsg>| {
            let b = |i: Icon, m: Option<CreateMsg>| {
                button(icon(i, 16.0, if m.is_some() { c.text } else { c.faint })).padding(8).style(style::outline).on_press_maybe(m.map(Message::from))
            };
            row![b(Icon::Minus, minus), text(value).size(18).width(100).align_x(Alignment::Center), b(Icon::Plus, plus)]
                .spacing(10)
                .align_y(Alignment::Center)
        };
        let (max_cpus, max_mib) = self.host.map(|(c, m)| (c, m / 1024)).unwrap_or((64, 1 << 20));

        let (title, body, ok): (&str, Element<'a, Message>, bool) = match w.step {
            1 => {
                let kind = |k: OsKind| -> Element<'a, Message> { choice(s.os == k, k.label().into(), k.note().into(), CreateMsg::Os(k)).into() };
                let [a, b, cc, d] = OsKind::ALL;
                let iso = s.iso.as_deref().unwrap_or("nenhum: dá para inserir depois");
                (
                    "Nova máquina virtual",
                    column![
                        column![label("Sistema"), column![row![kind(a), kind(b)].spacing(8), row![kind(cc), kind(d)].spacing(8)].spacing(8)].spacing(6),
                        column![
                            label("Instalador (ISO)"),
                            row![
                                container(text(iso).size(13).font(Font::MONOSPACE).style(if s.iso.is_some() { style::plain } else { style::faint }))
                                    .padding([9, 12])
                                    .width(Length::Fill)
                                    .style(style::search_box),
                                button(text("Escolher…").size(13)).padding([8, 12]).style(style::outline).on_press(CreateMsg::PickIso.into()),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        ]
                        .spacing(6),
                        column![label("Nome"), input("ex.: Win10-trabalho", &s.name, CreateMsg::Name, 300.0)].spacing(6),
                    ]
                    .spacing(18)
                    .into(),
                    !s.name.trim().is_empty() && !s.name.contains('/'),
                )
            }
            2 => {
                let pools = self.hw.host.as_ref().map(|h| h.pools.as_slice()).unwrap_or_default();
                let pool_rows: Vec<Element<'a, Message>> = pools
                    .iter()
                    .map(|p| choice(s.pool == p.name, p.name.clone(), format!("{} · {} livres", p.path, gib(p.available / 1024)), CreateMsg::Pool(p.name.clone())).into())
                    .collect();
                (
                    "Recursos",
                    column![
                        row![
                            column![
                                label("Processadores"),
                                stepper(
                                    format!("{} vCPU", s.vcpus),
                                    (s.vcpus > 1).then_some(CreateMsg::Vcpus(-1)),
                                    (s.vcpus < max_cpus).then_some(CreateMsg::Vcpus(1)),
                                ),
                                text(format!("o host tem {max_cpus}")).size(12).style(style::faint),
                            ]
                            .spacing(6)
                            .width(Length::Fill),
                            column![
                                label("Memória"),
                                stepper(gib(s.memory_mib * 1024), (s.memory_mib > 512).then_some(CreateMsg::Mem(false)), (s.memory_mib + 512 <= max_mib).then_some(CreateMsg::Mem(true))),
                                text(format!("o host tem {}", gib(max_mib * 1024))).size(12).style(style::faint),
                            ]
                            .spacing(6)
                            .width(Length::Fill),
                        ],
                        column![
                            label("Disco (GiB)"),
                            input("64", &w.disk, CreateMsg::Disk, 140.0),
                            text("O arquivo cresce conforme o uso, até esse limite.").size(12).style(style::faint),
                        ]
                        .spacing(6),
                        column![label("Onde criar o disco"), column(pool_rows).spacing(6)].spacing(6),
                    ]
                    .spacing(18)
                    .into(),
                    s.disk_gib > 0 && !s.pool.is_empty(),
                )
            }
            _ => {
                let nets: Vec<Element<'a, Message>> = self
                    .nets
                    .list
                    .iter()
                    .map(|n| {
                        choice(s.network == n.name, n.name.clone(), format!("{} · {}", n.mode_label(), if n.active { "ativa" } else { "parada" }), CreateMsg::Network(n.name.clone())).into()
                    })
                    .collect();
                let summary = format!(
                    "{} · {} vCPU · {} de memória · disco de {} GiB em {}",
                    s.os.label(),
                    s.vcpus,
                    gib(s.memory_mib * 1024),
                    s.disk_gib,
                    s.pool
                );
                (
                    "Rede e revisão",
                    column![
                        column![label("Rede"), column(nets).spacing(6)].spacing(6),
                        column![label("Resumo"), text(summary).size(13)].spacing(6),
                        row![
                            toggler(w.start).size(18).style(style::toggle).on_toggle(|v| CreateMsg::Start(v).into()),
                            text("Ligar e abrir o console ao criar").size(14),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(18)
                    .into(),
                    !s.network.is_empty(),
                )
            }
        };

        let back: Element<'a, Message> = if w.step > 1 {
            button(text("Voltar").size(14)).padding([9, 16]).style(style::outline).on_press_maybe(idle.then(|| CreateMsg::Step(w.step - 1).into())).into()
        } else {
            space().into()
        };
        let next: Element<'a, Message> = if w.step < 3 {
            button(text("Próximo").size(14)).padding([9, 18]).style(style::primary).on_press_maybe(ok.then(|| CreateMsg::Step(w.step + 1).into())).into()
        } else {
            button(text(if w.busy { "Criando…" } else { "Criar VM" }).size(14))
                .padding([9, 18])
                .style(style::primary)
                .on_press_maybe((idle && ok).then(|| CreateMsg::Create.into()))
                .into()
        };

        column![
            row![
                column![text(format!("NOVA VM · PASSO {} DE 3", w.step)).size(11).style(style::faint), text(title).size(20).font(SEMIBOLD)]
                    .spacing(4)
                    .width(Length::Fill),
                button(icon(Icon::Close, 16.0, c.muted)).padding(6).style(style::ghost).on_press_maybe(idle.then(|| CreateMsg::Close.into())),
            ]
            .align_y(Alignment::Start),
            body,
            row![back, space().width(Length::Fill), next].align_y(Alignment::Center),
        ]
        .spacing(22)
        .into()
    }
}
