//! The "Discos" page: storage pools and volumes.

use iced::widget::{button, column, container, row, rule, scrollable, space, text, text_input, toggler};
use iced::{Alignment, Element, Font, Length, Task};

use crate::icons::{Icon, icon};
use crate::storage::{self, PoolAction, PoolInfo};
use crate::{App, Message, SEMIBOLD, blocking, gib, style};

#[derive(Default)]
pub struct Storage {
    pub list: Vec<PoolInfo>,
    selected: Option<String>,
    loading: bool,
    busy: bool,
    confirm: Option<String>,
    new_vol: Option<(String, String, bool)>,
}

#[derive(Debug, Clone)]
pub enum StorageMsg {
    Load,
    Loaded(Result<Vec<PoolInfo>, String>),
    Select(String),
    Pool(String, PoolAction),
    AskDelete(String),
    CancelDelete,
    Delete(String),
    NewVolume,
    VolName(String),
    VolSize(String),
    CreateVolume,
    CancelNew,
    Done(Result<(), String>),
}

impl From<StorageMsg> for Message {
    fn from(m: StorageMsg) -> Self {
        Message::Storage(m)
    }
}

fn bytes(b: u64) -> String {
    gib(b / 1024)
}

impl App {
    pub(crate) fn update_storage(&mut self, msg: StorageMsg) -> Task<Message> {
        let s = &mut self.storage;
        let run = |s: &mut Storage, job: Box<dyn FnOnce() -> Result<(), String> + Send>| {
            s.busy = true;
            Task::perform(blocking(job), |r| StorageMsg::Done(r).into())
        };
        match msg {
            StorageMsg::Load => {
                if !s.loading {
                    s.loading = true;
                    return Task::perform(blocking(storage::list), |r| StorageMsg::Loaded(r).into());
                }
            }
            StorageMsg::Loaded(r) => {
                s.loading = false;
                match r {
                    Ok(l) => {
                        s.list = l;
                        if !s.selected.as_ref().is_some_and(|x| s.list.iter().any(|p| &p.name == x)) {
                            s.selected = s.list.first().map(|p| p.name.clone());
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            StorageMsg::Select(n) => {
                s.selected = Some(n);
                s.confirm = None;
                s.new_vol = None;
            }
            StorageMsg::Pool(n, a) => return run(s, Box::new(move || storage::pool_action(&n, a))),
            StorageMsg::AskDelete(p) => s.confirm = Some(p),
            StorageMsg::CancelDelete => s.confirm = None,
            StorageMsg::Delete(p) => {
                s.confirm = None;
                return run(s, Box::new(move || storage::delete_volume(&p)));
            }
            StorageMsg::NewVolume => s.new_vol = Some((String::new(), "20".into(), false)),
            StorageMsg::VolName(v) => {
                if let Some(n) = &mut s.new_vol {
                    n.0 = v;
                }
            }
            StorageMsg::VolSize(v) => {
                if let Some(n) = &mut s.new_vol {
                    n.1 = v.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
                }
            }
            StorageMsg::CreateVolume => {
                if let (Some(n), Some(pool)) = (&mut s.new_vol, s.selected.clone()) {
                    n.2 = true;
                    let (name, size) = (n.0.clone(), n.1.parse().unwrap_or(0));
                    return run(s, Box::new(move || storage::create_volume(&pool, &name, size)));
                }
            }
            StorageMsg::CancelNew => s.new_vol = None,
            StorageMsg::Done(r) => {
                s.busy = false;
                match r {
                    Ok(()) => s.new_vol = None,
                    Err(e) => {
                        if let Some(n) = &mut s.new_vol {
                            n.2 = false;
                        }
                        self.error = Some(e);
                    }
                }
                return Task::done(StorageMsg::Load.into());
            }
        }
        Task::none()
    }

    /// A thin meter: used share of a pool.
    fn meter<'a>(&self, used: u64, total: u64) -> Element<'a, Message> {
        let c = self.colors();
        let share = if total == 0 { 0.0 } else { (used as f32 / total as f32).clamp(0.0, 1.0) };
        let fill = if share > 0.9 { c.red } else if share > 0.75 { c.amber } else { c.muted };
        container(
            row![
                container(text("")).width(Length::FillPortion((share * 1000.0) as u16)).height(6).style(move |_| {
                    container::Style::default().background(fill).border(iced::Border::default().rounded(3))
                }),
                space().width(Length::FillPortion(((1.0 - share) * 1000.0) as u16)),
            ],
        )
        .height(6)
        .width(Length::Fill)
        .style(move |_| container::Style::default().background(c.line).border(iced::Border::default().rounded(3)))
        .into()
    }

    pub(crate) fn storage_list(&self) -> Element<'_, Message> {
        let needle = self.filter.to_lowercase();
        let items: Vec<Element<'_, Message>> = self
            .storage
            .list
            .iter()
            .filter(|p| needle.is_empty() || p.name.to_lowercase().contains(&needle))
            .map(|p| {
                let selected = self.storage.selected.as_deref() == Some(p.name.as_str());
                let sub = if p.active { format!("{} livres", bytes(p.available)) } else { "Parado".into() };
                button(
                    column![
                        row![style::net_dot(p.active, 8.0), text(&p.name).size(14)].spacing(12).align_y(Alignment::Center),
                        row![space().width(20), text(sub).size(12).style(style::muted)],
                    ]
                    .spacing(1),
                )
                .width(Length::Fill)
                .padding([8, 10])
                .style(move |t, s| style::list_item(t, s, selected))
                .on_press(StorageMsg::Select(p.name.clone()).into())
                .into()
            })
            .collect();
        if items.is_empty() {
            return container(text(if self.storage.loading { "Carregando…" } else { "Nenhum pool." }).size(13).style(style::muted))
                .padding([4, 10])
                .height(Length::Fill)
                .into();
        }
        scrollable(column(items).spacing(2)).height(Length::Fill).into()
    }

    pub(crate) fn storage_panel(&self) -> Element<'_, Message> {
        let s = &self.storage;
        let Some(p) = s.selected.as_ref().and_then(|n| s.list.iter().find(|p| &p.name == n)) else {
            return container(text("Nenhum pool de armazenamento.").size(14).style(style::muted)).center(Length::Fill).into();
        };
        let c = self.colors();
        let idle = !s.busy;
        let act = |a: PoolAction| idle.then(|| StorageMsg::Pool(p.name.clone(), a).into());

        let header = row![
            column![
                text(&p.name).size(26).font(SEMIBOLD),
                row![
                    style::net_dot(p.active, 7.0),
                    text(if p.active { "Ativo" } else { "Parado" }).size(13).style(style::muted),
                    text("·").size(13).style(style::faint),
                    text(&p.path).size(13).font(Font::MONOSPACE).style(style::muted),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            ]
            .spacing(6),
            space().width(Length::Fill),
            row![
                self.icon_button(Icon::Reload, "Atualizar a lista de arquivos", act(PoolAction::Refresh).filter(|_| p.active)),
                space().width(6),
                button(
                    row![icon(Icon::Power, 15.0, c.bg), text(if p.active { "Parar" } else { "Ativar" }).size(14)].spacing(8).align_y(Alignment::Center)
                )
                .padding([9, 16])
                .style(style::primary)
                .on_press_maybe(act(if p.active { PoolAction::Stop } else { PoolAction::Start })),
            ]
            .align_y(Alignment::Center),
        ]
        .align_y(Alignment::Center);

        let name = p.name.clone();
        let usage = container(
            column![
                row![
                    text(format!("{} usados de {}", bytes(p.allocation), bytes(p.capacity))).size(16),
                    space().width(Length::Fill),
                    text(format!("{} livres", bytes(p.available))).size(13).style(style::muted),
                ]
                .align_y(Alignment::Center),
                self.meter(p.allocation, p.capacity),
                row![
                    toggler(p.autostart)
                        .size(16)
                        .style(style::toggle)
                        .on_toggle_maybe(idle.then_some(move |v| StorageMsg::Pool(name.clone(), PoolAction::Autostart(v)).into())),
                    text("Ativar junto com o host").size(13).style(style::muted),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .padding([16, 20])
        .style(style::panel);

        let mut vols = column![
            row![
                text("Arquivos").size(13).font(SEMIBOLD),
                space().width(Length::Fill),
                button(row![icon(Icon::Plus, 14.0, c.text), text("Novo disco").size(13)].spacing(6).align_y(Alignment::Center))
                    .padding([6, 12])
                    .style(style::outline)
                    .on_press_maybe((p.active && s.new_vol.is_none() && idle).then(|| StorageMsg::NewVolume.into())),
            ]
            .align_y(Alignment::Center)
        ]
        .spacing(10);

        if let Some((n, size, busy)) = &s.new_vol {
            let ok = !n.trim().is_empty() && size.parse::<u64>().is_ok_and(|x| x > 0) && !busy;
            vols = vols.push(
                row![
                    container(text_input("nome do arquivo (.qcow2)", n).on_input(|v| StorageMsg::VolName(v).into()).size(14).padding([7, 0]).style(style::bare_input))
                        .padding([0, 10])
                        .width(Length::Fill)
                        .style(style::search_box),
                    container(text_input("GiB", size).on_input(|v| StorageMsg::VolSize(v).into()).size(14).padding([7, 0]).style(style::bare_input))
                        .padding([0, 10])
                        .width(90)
                        .style(style::search_box),
                    text("GiB").size(13).style(style::muted),
                    button(text("Cancelar").size(13)).padding([7, 12]).style(style::outline).on_press(StorageMsg::CancelNew.into()),
                    button(text(if *busy { "Criando…" } else { "Criar" }).size(13)).padding([7, 14]).style(style::primary).on_press_maybe(ok.then(|| StorageMsg::CreateVolume.into())),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        let rows: Vec<Element<'_, Message>> = p
            .volumes
            .iter()
            .map(|v| {
                let iso = v.name.to_lowercase().ends_with(".iso");
                let used = if v.used_by.is_empty() { "sem uso".to_string() } else { format!("usado por {}", v.used_by.join(", ")) };
                let size = if iso { bytes(v.capacity) } else { format!("{} de {}", bytes(v.allocation), bytes(v.capacity)) };
                let end: Element<'_, Message> = if s.confirm.as_deref() == Some(v.path.as_str()) {
                    row![
                        text("Apagar o arquivo? Não dá para desfazer.").size(12).style(style::danger_text),
                        button(text("Cancelar").size(13)).padding([5, 10]).style(style::outline).on_press(StorageMsg::CancelDelete.into()),
                        button(text("Apagar").size(13)).padding([5, 10]).style(style::danger).on_press(StorageMsg::Delete(v.path.clone()).into()),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    row![
                        text(size).size(12).font(Font::MONOSPACE).style(style::muted),
                        self.icon_button(
                            Icon::Trash,
                            if v.used_by.is_empty() { "Apagar arquivo" } else { "Em uso: remova da VM antes" },
                            (idle && v.used_by.is_empty()).then(|| StorageMsg::AskDelete(v.path.clone()).into()),
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into()
                };
                column![
                    rule::horizontal(1).style(style::hairline),
                    row![
                        icon(if iso { Icon::Disc } else { Icon::Disk }, 18.0, c.muted),
                        column![text(&v.name).size(14), text(used).size(12).style(style::faint)].spacing(3).width(Length::Fill),
                        end,
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center)
                    .padding([6, 4]),
                ]
                .into()
            })
            .collect();
        vols = if rows.is_empty() {
            vols.push(text(if p.active { "Nenhum arquivo" } else { "Ative o pool para ver os arquivos." }).size(13).style(style::faint))
        } else {
            vols.push(column(rows))
        };

        column![header, usage, vols].spacing(28).into()
    }
}
