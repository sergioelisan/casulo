//! The embedded console's libvirt side: a listener-less VNC output next to
//! the VM's SPICE one, and the socket into it.

use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use crate::backend::with_conn;
use crate::vnc::{self, Session};
use crate::{config, xml};

/// Whether the VM can show its screen in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vnc {
    /// No VNC output in the config.
    Missing,
    /// In the config, but the running guest started without it.
    NextBoot,
    /// Available; the index among the running guest's <graphics>.
    Ready(u32),
}

/// Index of the VNC output among a domain's <graphics> elements.
pub fn vnc_index(x: &str) -> Option<u32> {
    let doc = xml::parse(x).ok()?;
    let devices = xml::child(doc.root_element(), "devices")?;
    xml::children(devices, "graphics").position(|g| g.attribute("type") == Some("vnc")).map(|i| i as u32)
}

pub fn state(config: &str, live: Option<&str>) -> Vnc {
    match (vnc_index(config), live.map(vnc_index)) {
        (_, Some(Some(i))) => Vnc::Ready(i),
        (Some(_), Some(None)) => Vnc::NextBoot,
        (Some(i), None) => Vnc::Ready(i),
        (None, _) => Vnc::Missing,
    }
}

/// Adds `<graphics type='vnc'><listen type='none'/></graphics>`: reachable
/// only through libvirt, never over the network. SPICE stays as it is.
pub fn enable_vnc(uuid: &str) -> Result<(), String> {
    config::edit_config(uuid, |x| {
        if vnc_index(x).is_some() {
            return Ok(x.to_string());
        }
        let doc = xml::parse(x)?;
        let devices = xml::child(doc.root_element(), "devices").ok_or("a VM não tem <devices>")?;
        xml::append_child(x, devices, "<graphics type='vnc'><listen type='none'/></graphics>")
    })
}

/// Opens the VM's VNC output and does the RFB handshake.
pub fn open(uuid: &str) -> Result<(Arc<Session>, BufReader<UnixStream>), String> {
    let fd = with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        let live = dom.xml_desc(0)?;
        let idx = vnc_index(&live).unwrap_or(0);
        dom.open_graphics_fd(idx, 0)
    })?;
    vnc::connect(fd as i32).map_err(|e| format!("Console: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPICE: &str = "<domain><devices><graphics type='spice' autoport='yes'/><video/></devices></domain>";

    #[test]
    fn finds_and_adds_vnc() {
        assert_eq!(vnc_index(SPICE), None);
        let doc = xml::parse(SPICE).unwrap();
        let dev = xml::child(doc.root_element(), "devices").unwrap();
        let with = xml::append_child(SPICE, dev, "<graphics type='vnc'><listen type='none'/></graphics>").unwrap();
        assert_eq!(vnc_index(&with), Some(1));
        assert_eq!(state(&with, Some(SPICE)), Vnc::NextBoot);
        assert_eq!(state(&with, Some(&with)), Vnc::Ready(1));
        assert_eq!(state(SPICE, None), Vnc::Missing);
    }

    /// Boots a throwaway VM with SPICE + VNC and reads a first frame.
    /// cargo test -- --ignored console_on_libvirt
    #[test]
    #[ignore]
    fn console_on_libvirt() {
        let xml = "<domain type='kvm'><name>casulo-teste-console</name><memory unit='MiB'>128</memory><vcpu>1</vcpu>\
                   <os><type arch='x86_64' machine='q35'>hvm</type></os><devices>\
                   <graphics type='spice' autoport='yes'><listen type='address'/></graphics>\
                   <video><model type='qxl'/></video></devices></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let r = std::panic::catch_unwind(|| {
            enable_vnc(&uuid).unwrap();
            crate::backend::perform(&uuid, crate::backend::Action::Start).unwrap();
            let (s, reader) = open(&uuid).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let s2 = s.clone();
            std::thread::spawn(move || vnc::run(&s2, reader, |u| { let _ = tx.send(u); }));
            let got = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
            let screen = s.screen.lock().unwrap();
            eprintln!("{got:?} {}x{}", screen.width, screen.height);
            assert!(screen.width >= 640 && screen.pixels.len() == (screen.width * screen.height * 4) as usize);
            // SeaBIOS prints text: the frame is not all black.
            drop(screen);
            std::thread::sleep(std::time::Duration::from_secs(2));
            let screen = s.screen.lock().unwrap();
            assert!(screen.pixels.chunks(4).any(|p| p[0] > 100 || p[1] > 100 || p[2] > 100), "tela toda preta");
        });
        let _ = with_conn(|c| {
            let d = c.lookup_domain_by_uuid_string(&uuid)?;
            let _ = d.destroy();
            d.undefine()
        });
        r.unwrap();
    }
}
