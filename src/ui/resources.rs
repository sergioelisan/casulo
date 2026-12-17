//! Editing a VM's vCPUs and memory.

use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Element, Length, Task};

use crate::backend::VmInfo;
use crate::icons::{Icon, icon};
use crate::{App, Message, SEMIBOLD, blocking, config, gib, style};

const MEM_STEP_MIB: u64 = 512;

pub struct ResEdit {
    uuid: String,
    vcpus: u32,
    mem_mib: u64,
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum ResMsg {
    HostLoaded(Result<(u32, u64), String>),
    Open(String),
    Cancel,
    Vcpus(i32),
    /// true = one step up.
    Mem(bool),
    Save,
    Saved(Result<(), String>),
}

impl From<ResMsg> for Message {
    fn from(m: ResMsg) -> Self {
        Message::Res(m)
    }
}

impl App {
    pub(crate) fn load_host(&self) -> Task<Message> {
        Task::perform(blocking(config::host_info), |r| ResMsg::HostLoaded(r).into())
    }

    pub(crate) fn update_res(&mut self, msg: ResMsg) -> Task<Message> {
        let (max_cpus, max_mib) = self.host.map(|(c, m)| (c, m / 1024)).unwrap_or((64, 1 << 20));
        match msg {
            ResMsg::HostLoaded(r) => match r {
                Ok(h) => self.host = Some(h),
                Err(e) => self.error = Some(e),
            },
            ResMsg::Open(uuid) => {
                if let Some(vm) = self.vms.iter().find(|v| v.uuid == uuid) {
                    self.res_edit = Some(ResEdit {
                        uuid,
                        vcpus: vm.config_vcpus,
                        mem_mib: vm.config_memory_kib / 1024,
                        busy: false,
                    });
                }
            }
            ResMsg::Cancel => self.res_edit = None,
            ResMsg::Vcpus(d) => {
                if let Some(e) = &mut self.res_edit {
                    e.vcpus = (e.vcpus as i64 + d as i64).clamp(1, max_cpus as i64) as u32;
                }
            }
            ResMsg::Mem(up) => {
                if let Some(e) = &mut self.res_edit {
                    // Move to the next multiple of the step, so odd values line up.
                    let (m, s) = (e.mem_mib, MEM_STEP_MIB);
                    let next = if up { m - m % s + s } else if m % s != 0 { m - m % s } else { m - s };
                    e.mem_mib = next.clamp(s, max_mib.max(s));
                }
            }
            ResMsg::Save => {
                if let Some(e) = &mut self.res_edit {
                    e.busy = true;
                    let (uuid, vcpus, kib) = (e.uuid.clone(), e.vcpus, e.mem_mib * 1024);
                    return Task::perform(blocking(move || config::set_resources(&uuid, vcpus, kib)), |r| {
                        ResMsg::Saved(r).into()
                    });
                }
            }
            ResMsg::Saved(r) => {
                match r {
                    Ok(()) => self.res_edit = None,
                    Err(err) => {
                        if let Some(e) = &mut self.res_edit {
                            e.busy = false;
                        }
                        self.error = Some(err);
                    }
                }
                return self.refresh();
            }
        }
        Task::none()
    }

    /// The editor, in place of the metrics panel, when open for `vm`.
    pub(crate) fn res_editor<'a>(&'a self, vm: &'a VmInfo) -> Option<Element<'a, Message>> {
        let e = self.res_edit.as_ref().filter(|e| e.uuid == vm.uuid)?;
        let c = self.colors();
        let (max_cpus, max_mib) = self.host.map(|(c, m)| (c, m / 1024)).unwrap_or((64, 1 << 20));

        let stepper = |label: &'a str, value: String, foot: String, minus: Option<ResMsg>, plus: Option<ResMsg>| {
            let b = |i: Icon, m: Option<ResMsg>| {
                let tint = if m.is_some() { c.text } else { c.faint };
                button(icon(i, 16.0, tint)).padding(8).style(style::outline).on_press_maybe(m.map(Message::from))
            };
            column![
                text(label).size(12).style(style::muted),
                row![b(Icon::Minus, minus), text(value).size(20).width(110).align_x(Alignment::Center), b(Icon::Plus, plus)]
                    .spacing(10)
                    .align_y(Alignment::Center),
                text(foot).size(12).style(style::faint),
            ]
            .spacing(8)
            .width(Length::Fill)
        };
        let idle = !e.busy;
        let mem = gib(e.mem_mib * 1024);
        let note = if vm.state.is_on() {
            "A VM está ligada: as mudanças valem a partir do próximo boot."
        } else {
            "As mudanças valem na próxima vez que a VM ligar."
        };
        let changed = e.vcpus != vm.config_vcpus || e.mem_mib * 1024 != vm.config_memory_kib;

        Some(
            container(
                column![
                    row![
                        text("Recursos").size(14).font(SEMIBOLD),
                        space().width(Length::Fill),
                        text(note).size(12).style(style::muted),
                    ]
                    .align_y(Alignment::Center),
                    row![
                        stepper(
                            "Processadores",
                            format!("{} vCPU", e.vcpus),
                            format!("o host tem {max_cpus}"),
                            (idle && e.vcpus > 1).then_some(ResMsg::Vcpus(-1)),
                            (idle && e.vcpus < max_cpus).then_some(ResMsg::Vcpus(1)),
                        ),
                        stepper(
                            "Memória",
                            mem,
                            format!("o host tem {}", gib(max_mib * 1024)),
                            (idle && e.mem_mib > MEM_STEP_MIB).then_some(ResMsg::Mem(false)),
                            (idle && e.mem_mib + MEM_STEP_MIB <= max_mib).then_some(ResMsg::Mem(true)),
                        ),
                        column![
                            space().height(Length::Fill),
                            row![
                                button(text("Cancelar").size(14)).padding([9, 14]).style(style::outline).on_press_maybe(idle.then(|| ResMsg::Cancel.into())),
                                button(text(if e.busy { "Salvando…" } else { "Salvar" }).size(14))
                                    .padding([9, 16])
                                    .style(style::primary)
                                    .on_press_maybe((idle && changed).then(|| ResMsg::Save.into())),
                            ]
                            .spacing(8),
                        ]
                        .align_x(Alignment::End),
                    ]
                    .spacing(24)
                    .height(Length::Fixed(96.0)),
                ]
                .spacing(18),
            )
            .padding([18, 20])
            .style(style::panel)
            .into(),
        )
    }
}
