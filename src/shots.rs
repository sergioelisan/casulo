//! Headless screenshots of the real UI, for checking layouts without a
//! display. Reads the live libvirt state; changes nothing.
//!
//!   CASULO_SHOTS=/tmp/shots cargo test shots -- --ignored --nocapture

use std::path::PathBuf;

use iced_test::simulator::Simulator;

use crate::ui::networks::NetMsg;
use crate::ui::resources::ResMsg;
use crate::ui::hardware::{AddKind, HwMsg};
use crate::{App, Message, backend, network, samba, style};

pub struct Harness {
    pub app: App,
    dir: PathBuf,
}

impl Harness {
    pub fn new() -> Self {
        let dir = PathBuf::from(std::env::var("CASULO_SHOTS").unwrap_or_else(|_| "target/shots".into()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mut app, _) = App::new();
        let _ = app.update(Message::Loaded(backend::list_vms()));
        let _ = app.update(Message::Net(NetMsg::Loaded(network::list())));
        let _ = app.update(Message::SambaLoaded(samba::load()));
        let _ = app.update(Message::Res(ResMsg::HostLoaded(crate::config::host_info())));
        let _ = app.update(Message::Hw(HwMsg::HostLoaded(crate::hardware::host())));
        Harness { app, dir }
    }

    pub fn send(&mut self, m: Message) {
        let _ = self.app.update(m);
    }

    /// Clicks the widget showing `label`, feeding the produced messages back.
    pub fn click(&mut self, label: &str) {
        let msgs: Vec<Message> = {
            let mut ui = Simulator::with_size(Default::default(), (1100.0, 760.0), self.app.view());
            ui.click(label).unwrap_or_else(|e| panic!("clicar em {label:?}: {e:?}"));
            ui.into_messages().collect()
        };
        for m in msgs {
            self.send(m);
        }
    }

    pub fn shot(&mut self, name: &str) {
        self.shot_at(name, None);
    }

    /// Like [`shot`], with the mouse at `cursor` (for hover states).
    pub fn shot_at(&mut self, name: &str, cursor: Option<(f32, f32)>) {
        self.shot_sized(name, cursor, 760.0);
    }

    /// A taller window, to see sections far down a page.
    pub fn shot_tall(&mut self, name: &str) {
        self.shot_sized(name, None, 1900.0);
    }

    fn shot_sized(&mut self, name: &str, cursor: Option<(f32, f32)>, height: f32) {
        let mut ui = Simulator::with_size(Default::default(), (1100.0, height), self.app.view());
        if let Some(p) = cursor {
            ui.point_at(p);
        }
        let snap = ui.snapshot(&style::theme(self.app.dark)).unwrap();
        // The renderer's name is appended to the file name (e.g. -wgpu).
        for entry in std::fs::read_dir(&self.dir).unwrap().flatten() {
            if entry.file_name().to_string_lossy().starts_with(&format!("{name}-")) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        snap.matches_image(self.dir.join(name)).unwrap();
        eprintln!("captura: {}/{name}-*.png", self.dir.display());
    }
}

#[test]
#[ignore]
fn shots() {
    let mut h = Harness::new();
    // A few samples, for the activity charts.
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(1000));
        h.send(Message::Loaded(backend::list_vms()));
    }
    h.shot("01-vms");
    h.shot_at("01b-hover", Some((1010.0, 400.0)));
    h.click("Redes");
    h.shot("02-redes");
    h.send(Message::Net(NetMsg::New));
    h.shot("03-nova-rede");
    h.click("Máquinas");
    let uuid = h.app.vms[0].uuid.clone();
    h.send(Message::Res(ResMsg::Open(uuid)));
    h.send(Message::Res(ResMsg::Vcpus(-2)));
    h.send(Message::Res(ResMsg::Mem(true)));
    h.shot("04-recursos");
    h.send(Message::Res(ResMsg::Cancel));
    h.send(Message::Hw(HwMsg::Open(h.app.vms[0].uuid.clone())));
    h.send(Message::Hw(HwMsg::HostLoaded(crate::hardware::host())));
    h.shot("05-add-hw");
    h.send(Message::Hw(HwMsg::Kind(Some(AddKind::Disk))));
    h.shot("06-add-disco");
    h.send(Message::Hw(HwMsg::Kind(Some(AddKind::Usb))));
    h.shot("07-add-usb");
    h.send(Message::Hw(HwMsg::Kind(Some(AddKind::Pci))));
    h.shot("08-add-pci");
    h.send(Message::Hw(HwMsg::Close));
    let u = h.app.vms[0].uuid.clone();
    h.send(Message::Manage(crate::ui::manage::ManageMsg::SnapsLoaded(u.clone(), crate::manage::snapshots(&u))));
    h.send(Message::Manage(crate::ui::manage::ManageMsg::NewSnap(u.clone())));
    h.shot_tall("11-gerenciar");
    h.send(Message::Manage(crate::ui::manage::ManageMsg::XmlLoaded(u.clone(), crate::manage::config_of(&u))));
    h.shot("12-xml");
    h.send(Message::Manage(crate::ui::manage::ManageMsg::CloseXml));
    h.send(Message::Manage(crate::ui::manage::ManageMsg::OpenDelete(u.clone())));
    h.send(Message::Manage(crate::ui::manage::ManageMsg::DisksLoaded(crate::manage::disks_of(&u))));
    h.send(Message::Manage(crate::ui::manage::ManageMsg::DeleteDisks(true)));
    h.shot("13-apagar");
    h.send(Message::Manage(crate::ui::manage::ManageMsg::CloseDelete));
    h.send(Message::Create(crate::ui::create::CreateMsg::Open));
    h.send(Message::Create(crate::ui::create::CreateMsg::Name("Teste".into())));
    h.shot("14-nova-1");
    h.send(Message::Create(crate::ui::create::CreateMsg::Step(2)));
    h.shot("15-nova-2");
    h.send(Message::Create(crate::ui::create::CreateMsg::Step(3)));
    h.shot("16-nova-3");
    h.send(Message::Create(crate::ui::create::CreateMsg::Close));
    h.send(Message::Page(crate::Page::Storage));
    h.send(Message::Storage(crate::ui::storage::StorageMsg::Loaded(crate::storage::list())));
    h.shot("17-discos");
    h.send(Message::Conn(crate::ui::connections::ConnMsg::Open));
    h.send(Message::Conn(crate::ui::connections::ConnMsg::New("ana@servidor".into())));
    h.send(Message::Conn(crate::ui::connections::ConnMsg::Choose("qemu:///session".into())));
    h.shot("18-conexao");
    h.send(Message::Conn(crate::ui::connections::ConnMsg::Close));
    h.send(Message::Page(crate::Page::Vms));
    if let Some(w7) = h.app.vms.iter().find(|v| v.name == "Win7").cloned() {
        h.send(Message::Select(w7.uuid.clone()));
        h.shot("19-virtio");
        let disk = w7.hardware.iter().find(|d| d.can_virtio()).unwrap();
        h.send(Message::Hw(HwMsg::AskVirtio(w7.uuid.clone(), disk.key.clone())));
        h.shot("20-virtio-confirma");
    }
}

/// The embedded console against a throwaway VM (SeaBIOS screen).
#[test]
#[ignore]
fn console_shots() {
    use crate::backend::with_conn;
    use crate::ui::console::{ConsoleMsg, SessionEvent};

    let xml = "<domain type='kvm'><name>casulo-teste-tela</name><memory unit='MiB'>128</memory><vcpu>1</vcpu>\
               <os><type arch='x86_64' machine='q35'>hvm</type></os><devices>\
               <graphics type='spice' autoport='yes'><listen type='address'/></graphics>\
               <graphics type='vnc'><listen type='none'/></graphics>\
               <video><model type='qxl'/></video><input type='tablet' bus='usb'/></devices></domain>";
    let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
    let r = std::panic::catch_unwind(|| {
        backend::perform(&uuid, backend::Action::Start).unwrap();
        let mut h = Harness::new();
        let win10 = h.app.vms.iter().find(|v| v.name == "Win10").map(|v| v.uuid.clone());
        if let Some(w) = win10 {
            h.send(Message::Select(w.clone()));
            h.send(Message::Console(ConsoleMsg::Open(w)));
            h.shot("09-console-sem-vnc");
        }
        h.send(Message::Select(uuid.clone()));
        h.shot_at("21-cabecalho", Some((1004.0, 56.0)));
        h.send(Message::Console(ConsoleMsg::Open(uuid.clone())));
        let (s, reader) = crate::console::open(&uuid).unwrap();
        let s2 = s.clone();
        std::thread::spawn(move || crate::vnc::run(&s2, reader, |_| {}));
        h.send(Message::Console(ConsoleMsg::Session(0, SessionEvent::Connected(s.clone()))));
        std::thread::sleep(std::time::Duration::from_secs(3));
        h.send(Message::Console(ConsoleMsg::Session(0, SessionEvent::Frame)));
        h.shot("10-console");
        s.close();
    });
    let _ = with_conn(|c| {
        let d = c.lookup_domain_by_uuid_string(&uuid)?;
        let _ = d.destroy();
        d.undefine()
    });
    r.unwrap();
}
