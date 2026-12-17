mod backend;
mod config;
mod console;
mod create;
mod events;
mod hardware;
mod network;
mod vnc;
mod xml;
#[cfg(test)]
mod shots;
mod icons;
mod keymap;
mod manage;
mod samba;
mod settings;
mod storage;
mod style;
mod ui;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use iced::font::Weight;
use iced::widget::{
    center, container, mouse_area, opaque, row, rule, stack,
};
use iced::{Element, Font, Length, Subscription, Task};

use backend::{Action, VmInfo};
use samba::Samba;
use style::Colors;

const REFRESH: Duration = Duration::from_secs(2);
const SEMIBOLD: Font = Font { weight: Weight::Semibold, ..Font::DEFAULT };

fn main() -> iced::Result {
    events::init();
    if let Some(uri) = settings::load_uri() {
        backend::set_uri(&uri);
    }
    iced::application(App::new, App::update, App::view)
        .title("Casulo")
        .theme(|app: &App| style::theme(app.dark))
        .subscription(App::subscription)
        .window(iced::window::Settings {
            size: iced::Size::new(1100.0, 700.0),
            // Must match the .desktop file basename so the dock groups the
            // running window under the launcher icon instead of a new one.
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: "casulo".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Vms,
    Networks,
    Storage,
}

#[derive(Debug, Clone)]
enum Message {
    Tick,
    Page(Page),
    Libvirt(events::Event),
    Net(ui::networks::NetMsg),
    Res(ui::resources::ResMsg),
    Hw(ui::hardware::HwMsg),
    Console(ui::console::ConsoleMsg),
    Manage(ui::manage::ManageMsg),
    Create(ui::create::CreateMsg),
    Storage(ui::storage::StorageMsg),
    Conn(ui::connections::ConnMsg),
    DismissNotice,
    Loaded(Result<Vec<VmInfo>, String>),
    Select(String),
    Filter(String),
    Act(String, Action),
    /// Asks to confirm a destructive action.
    Ask(String, Action),
    CancelAsk,
    ActionDone(String, Result<(), String>),
    Autostart(String, bool),
    OpenConsole(String),
    SambaLoaded(Result<Samba, String>),
    SambaDone(Result<(), String>),
    PickFolder,
    FolderPicked(Result<Option<String>, String>),
    RemoveShare(String),
    ShareReadOnly(String, bool),
    OpenWizard,
    CloseWizard,
    WizardStep(Step),
    WizardPassword(String),
    WizardConfirm(String),
    WizardSubnet(Result<(String, String), String>),
    Recheck,
    InstallSamba,
    ApplySetup,
    SetupDone(Result<(), String>),
    Copy(String),
    ToggleTheme,
    DismissError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Check,
    Password,
    Review,
    Done,
}

/// The host-side Samba setup wizard.
#[derive(Default)]
struct Wizard {
    step: Option<Step>,
    password: String,
    confirm: String,
    /// The host's IP and the VM network, e.g. (192.168.122.1, 192.168.122.0/24).
    subnet: Option<Result<(String, String), String>>,
    busy: bool,
    error: Option<String>,
}

struct App {
    dark: bool,
    page: Page,
    nets: ui::networks::Nets,
    /// Host CPUs and memory (KiB).
    host: Option<(u32, u64)>,
    res_edit: Option<ui::resources::ResEdit>,
    hw: ui::hardware::Hw,
    console: Option<ui::console::Console>,
    manage: ui::manage::Manage,
    creating: Option<ui::create::CreateWizard>,
    storage: ui::storage::Storage,
    connections: Option<ui::connections::Connections>,
    /// A neutral message (not an error), e.g. "takes effect at next boot".
    notice: Option<String>,
    vms: Vec<VmInfo>,
    selected: Option<String>,
    filter: String,
    error: Option<String>,
    loading: bool,
    /// A change arrived while loading: load again when done.
    reload: bool,
    loaded_once: bool,
    connected: bool,
    busy: HashSet<String>,
    confirm: Option<(String, Action)>,
    /// Recent CPU, disk and network rates per VM.
    history: HashMap<String, ui::activity::History>,
    samba: Option<Samba>,
    samba_busy: bool,
    wizard: Option<Wizard>,
}

/// Runs blocking libvirt work off the UI thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| format!("tarefa interna falhou: {e}"))?
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let mut app = App {
            dark: settings::load_dark(),
            page: Page::Vms,
            nets: Default::default(),
            host: None,
            res_edit: None,
            hw: Default::default(),
            console: None,
            manage: Default::default(),
            creating: None,
            storage: Default::default(),
            connections: None,
            notice: None,
            vms: Vec::new(),
            selected: None,
            filter: String::new(),
            error: None,
            loading: false,
            reload: false,
            loaded_once: false,
            connected: false,
            busy: HashSet::new(),
            confirm: None,
            history: HashMap::new(),
            samba: None,
            samba_busy: false,
            wizard: None,
        };
        let task = Task::batch([app.refresh(), app.refresh_samba(), app.refresh_nets(), app.load_host(), app.load_hw_host()]);
        (app, task)
    }

    fn colors(&self) -> Colors {
        if self.dark { style::DARK } else { style::LIGHT }
    }

    fn refresh(&mut self) -> Task<Message> {
        if self.loading {
            self.reload = true;
            return Task::none();
        }
        self.loading = true;
        Task::perform(blocking(backend::list_vms), Message::Loaded)
    }

    fn refresh_samba(&mut self) -> Task<Message> {
        Task::perform(blocking(samba::load), Message::SambaLoaded)
    }

    fn samba_job(&mut self, job: impl FnOnce() -> Result<(), String> + Send + 'static) -> Task<Message> {
        self.samba_busy = true;
        Task::perform(blocking(job), Message::SambaDone)
    }

    fn run_action(
        &mut self,
        uuid: String,
        job: impl FnOnce(&str) -> Result<(), String> + Send + 'static,
    ) -> Task<Message> {
        self.busy.insert(uuid.clone());
        let id = uuid.clone();
        Task::perform(blocking(move || job(&id)), move |r| {
            Message::ActionDone(uuid.clone(), r)
        })
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => return Task::batch([self.refresh(), self.refresh_nets()]),
            Message::Page(p) => {
                self.page = p;
                if p == Page::Storage {
                    return Task::done(ui::storage::StorageMsg::Load.into());
                }
            }
            Message::Libvirt(ev) => {
                return match ev {
                    events::Event::Domain => self.refresh(),
                    // VMs list which networks they use, and vice versa.
                    events::Event::Network => Task::batch([self.refresh_nets(), self.refresh()]),
                };
            }
            Message::Net(m) => return self.update_net(m),
            Message::Res(m) => return self.update_res(m),
            Message::Hw(m) => return self.update_hw(m),
            Message::Console(m) => return self.update_console(m),
            Message::Manage(m) => return self.update_manage(m),
            Message::Create(m) => return self.update_create(m),
            Message::Storage(m) => return self.update_storage(m),
            Message::Conn(m) => return self.update_conn(m),
            Message::DismissNotice => self.notice = None,
            Message::Loaded(result) => {
                self.loading = false;
                let again = std::mem::take(&mut self.reload);
                self.loaded_once = true;
                match result {
                    Ok(vms) => {
                        self.connected = true;
                        ui::activity::sample(&mut self.history, &vms);
                        self.vms = vms;
                        let still_exists = self
                            .selected
                            .as_ref()
                            .is_some_and(|s| self.vms.iter().any(|v| &v.uuid == s));
                        if !still_exists {
                            self.selected = self.vms.first().map(|v| v.uuid.clone());
                            if let Some(u) = self.selected.clone() {
                                return self.load_snaps(u);
                            }
                        }
                    }
                    Err(e) => {
                        self.connected = false;
                        self.error = Some(e);
                    }
                }
                if again {
                    return self.refresh();
                }
            }
            Message::Select(uuid) => {
                if self.console.as_ref().is_some_and(|c| c.uuid != uuid) {
                    self.close_console();
                }
                self.confirm = None;
                self.selected = Some(uuid.clone());
                return self.load_snaps(uuid);
            }
            Message::Filter(f) => self.filter = f,
            Message::Ask(uuid, a) => self.confirm = Some((uuid, a)),
            Message::CancelAsk => self.confirm = None,
            Message::Act(uuid, action) => {
                self.confirm = None;
                return self.run_action(uuid, move |id| backend::perform(id, action));
            }
            Message::Autostart(uuid, on) => {
                return self.run_action(uuid, move |id| backend::set_autostart(id, on));
            }
            Message::ActionDone(uuid, result) => {
                self.busy.remove(&uuid);
                if let Err(e) = result {
                    self.error = Some(e);
                }
                return self.refresh();
            }
            Message::OpenConsole(name) => {
                let spawned = std::process::Command::new("virt-viewer")
                    .args(["--connect", &backend::uri(), "--wait", &name])
                    .spawn();
                if let Err(e) = spawned {
                    self.error = Some(if e.kind() == std::io::ErrorKind::NotFound {
                        "O console usa o virt-viewer, que não está instalado: sudo apt install virt-viewer".into()
                    } else {
                        format!("Falha ao abrir o console: {e}")
                    });
                }
            }
            Message::SambaLoaded(result) => match result {
                Ok(smb) => self.samba = Some(smb),
                Err(e) => self.error = Some(e),
            },
            Message::SambaDone(result) => {
                self.samba_busy = false;
                match result {
                    Ok(()) => {}
                    Err(e) => self.error = Some(e),
                }
                return self.refresh_samba();
            }
            Message::PickFolder => {
                self.samba_busy = true;
                return Task::perform(blocking(pick_folder), Message::FolderPicked);
            }
            Message::FolderPicked(picked) => {
                self.samba_busy = false;
                match picked {
                    Ok(Some(dir)) => return self.samba_job(move || samba::add(&dir)),
                    Ok(None) => {}
                    Err(e) => self.error = Some(e),
                }
            }
            Message::RemoveShare(name) => return self.samba_job(move || samba::remove(&name)),
            Message::ShareReadOnly(name, ro) => return self.samba_job(move || samba::set_read_only(&name, ro)),
            Message::OpenWizard => {
                self.wizard = Some(Wizard { step: Some(Step::Check), ..Wizard::default() });
                let subnet = Task::perform(
                    blocking(|| {
                        // Every libvirt network, so VMs on any of them get in.
                        let nets = network::list()?;
                        let subnets: Vec<String> =
                            nets.iter().filter_map(|n| n.ip.as_ref().and_then(|(ip, p)| samba::subnet(ip, *p))).collect();
                        if subnets.is_empty() {
                            return Err("Nenhuma rede do libvirt tem IPv4.".into());
                        }
                        let host = nets
                            .iter()
                            .find(|n| n.name == "default")
                            .or(nets.first())
                            .and_then(|n| n.ip.as_ref().map(|(ip, _)| ip.clone()))
                            .unwrap_or_default();
                        Ok((host, subnets.join(" ")))
                    }),
                    Message::WizardSubnet,
                );
                return Task::batch([subnet, self.refresh_samba()]);
            }
            Message::CloseWizard => {
                if !self.wizard.as_ref().is_some_and(|w| w.busy) {
                    self.wizard = None;
                }
            }
            Message::WizardStep(step) => {
                if let Some(w) = &mut self.wizard {
                    w.step = Some(step);
                    w.error = None;
                }
            }
            Message::WizardPassword(p) => {
                if let Some(w) = &mut self.wizard {
                    w.password = p;
                }
            }
            Message::WizardConfirm(p) => {
                if let Some(w) = &mut self.wizard {
                    w.confirm = p;
                }
            }
            Message::WizardSubnet(r) => {
                if let Some(w) = &mut self.wizard {
                    w.subnet = Some(r);
                }
            }
            Message::Recheck => return self.refresh_samba(),
            Message::InstallSamba => {
                if let Some(w) = &mut self.wizard {
                    w.busy = true;
                    w.error = None;
                }
                return Task::perform(blocking(samba::install), Message::SetupDone);
            }
            Message::ApplySetup => {
                let Some(w) = &mut self.wizard else { return Task::none() };
                let Some(Ok((_, subnet))) = w.subnet.clone() else { return Task::none() };
                let password = w.password.clone();
                w.busy = true;
                w.error = None;
                return Task::perform(blocking(move || samba::setup(&password, &subnet)), Message::SetupDone);
            }
            Message::SetupDone(result) => {
                if let Some(w) = &mut self.wizard {
                    w.busy = false;
                    match result {
                        Ok(()) => {
                            if w.step == Some(Step::Review) {
                                w.step = Some(Step::Done);
                                w.password.clear();
                                w.confirm.clear();
                            }
                        }
                        Err(e) => w.error = Some(e),
                    }
                }
                return self.refresh_samba();
            }
            Message::Copy(t) => return iced::clipboard::write(t),
            Message::ToggleTheme => {
                self.dark = !self.dark;
                settings::save_dark(self.dark);
            }
            Message::DismissError => self.error = None,
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::time::every(REFRESH).map(|_| Message::Tick),
            Subscription::run(events::stream).map(Message::Libvirt),
            self.console_subscription(),
        ])
    }

    // ------------------------------------------------------------------ view

    fn view(&self) -> Element<'_, Message> {
        let full = self.console.as_ref().is_some_and(|c| c.fullscreen);
        let layout: Element<'_, Message> = if full {
            self.main_panel()
        } else {
            row![self.sidebar(), rule::vertical(1).style(style::hairline), self.main_panel()].into()
        };
        let base = container(layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(style::window);

        let (dialog, close) = if let Some(w) = &self.wizard {
            (self.wizard_view(w), Message::CloseWizard)
        } else if let Some(d) = &self.hw.dialog {
            (self.hw_dialog(d), ui::hardware::HwMsg::Close.into())
        } else if let Some(c) = &self.connections {
            (self.conn_dialog(c), ui::connections::ConnMsg::Close.into())
        } else if let Some(w) = &self.creating {
            (self.create_dialog(w), ui::create::CreateMsg::Close.into())
        } else if let Some(d) = &self.manage.delete {
            (self.delete_dialog(d), ui::manage::ManageMsg::CloseDelete.into())
        } else {
            return base.into();
        };
        let card = container(dialog).width(560).padding(28).style(style::modal);
        // Clicks on the card must not reach the backdrop.
        let layer = mouse_area(center(opaque(card)).style(style::backdrop)).on_press(close);
        stack![base, opaque(layer)].into()
    }

}


/// Opens the desktop's folder picker. Ok(None) when the user cancels.
fn pick_folder() -> Result<Option<String>, String> {
    zenity(&["--file-selection", "--directory", "--title=Pasta para compartilhar"])
}

/// Opens the desktop's file picker with a filter like "ISO | *.iso *.ISO".
fn pick_file(title: &str, filter: &str) -> Result<Option<String>, String> {
    zenity(&["--file-selection", &format!("--title={title}"), &format!("--file-filter={filter}")])
}

fn zenity(args: &[&str]) -> Result<Option<String>, String> {
    let out = std::process::Command::new("zenity")
        .args(args)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "O seletor de arquivos usa o zenity, que não está instalado: sudo apt install zenity".into()
            } else {
                format!("Falha ao abrir o seletor de arquivos: {e}")
            }
        })?;
    let dir = String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string();
    Ok((out.status.success() && !dir.is_empty()).then_some(dir))
}

fn gib(kib: u64) -> String {
    let g = kib as f64 / 1024.0 / 1024.0;
    if g >= 1.0 { format!("{g:.1} GiB") } else { format!("{} MiB", kib / 1024) }
}

fn short_uuid(uuid: &str) -> String {
    uuid.split('-').next().unwrap_or(uuid).to_string()
}
