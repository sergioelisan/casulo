//! Thin, blocking layer over libvirt. Everything here is called from
//! `tokio::task::spawn_blocking`, never from the UI thread.

use std::sync::Mutex;

use virt::connect::Connect;
use virt::domain::{Domain, DomainState};
use virt::enumutil::Enum;

pub const DEFAULT_URI: &str = "qemu:///system";

static URI: Mutex<String> = Mutex::new(String::new());

/// The libvirt connection in use.
pub fn uri() -> String {
    let u = URI.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if u.is_empty() { DEFAULT_URI.into() } else { u }
}

/// Switches to another libvirt URI; the next call connects there.
pub fn set_uri(u: &str) {
    *URI.lock().unwrap_or_else(|e| e.into_inner()) = u.trim().to_string();
    *CONN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Whether the connection is to this machine (qemu:///…), where host-side
/// features (Samba, file pickers, the embedded console) make sense.
pub fn is_local(uri: &str) -> bool {
    uri.split_once("://").is_some_and(|(_, rest)| rest.starts_with('/'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmState {
    Running,
    Paused,
    Shutoff,
    ShuttingDown,
    Crashed,
    Suspended,
    Unknown,
}

impl VmState {
    pub fn label(self) -> &'static str {
        match self {
            VmState::Running => "Executando",
            VmState::Paused => "Pausada",
            VmState::Shutoff => "Desligada",
            VmState::ShuttingDown => "Desligando…",
            VmState::Crashed => "Travou",
            VmState::Suspended => "Suspensa",
            VmState::Unknown => "Desconhecido",
        }
    }

    pub fn is_on(self) -> bool {
        matches!(
            self,
            VmState::Running | VmState::Paused | VmState::ShuttingDown | VmState::Suspended
        )
    }
}

#[derive(Debug, Clone)]
pub struct VmInfo {
    pub uuid: String,
    pub name: String,
    pub state: VmState,
    pub vcpus: u32,
    pub memory_kib: u64,
    pub max_memory_kib: u64,
    pub cpu_time_ns: u64,
    pub autostart: bool,
    pub os: Option<String>,
    /// The host's address on the VM's first libvirt network.
    pub host_ip: Option<String>,
    /// vCPUs and memory in the persistent config: what the next boot gets.
    pub config_vcpus: u32,
    pub config_memory_kib: u64,
    /// Whether the embedded console can show this VM.
    pub vnc: crate::console::Vnc,
    /// Cumulative I/O counters, while running.
    pub io: Option<Io>,
    /// Off with a hibernated state: the next start resumes it.
    pub saved: bool,
    /// Devices from the config, marked against the running guest.
    pub hardware: Vec<crate::hardware::Device>,
}

/// Cumulative bytes since the VM started (network from the guest's view).
#[derive(Debug, Clone, Copy, Default)]
pub struct Io {
    pub disk_read: u64,
    pub disk_write: u64,
    pub net_rx: u64,
    pub net_tx: u64,
}

/// Sums block and interface counters over the running guest's devices.
fn read_io(dom: &Domain, live: &str) -> Option<Io> {
    let doc = crate::xml::parse(live).ok()?;
    let devices = crate::xml::child(doc.root_element(), "devices")?;
    let mut io = Io::default();
    for d in crate::xml::children(devices, "disk") {
        // Empty CD drives have no source and no stats.
        if crate::xml::child(d, "source").is_none() {
            continue;
        }
        if let Some(t) = crate::xml::child_attr(d, "target", "dev") {
            if let Ok(s) = dom.block_stats(t) {
                io.disk_read += s.rd_bytes.max(0) as u64;
                io.disk_write += s.wr_bytes.max(0) as u64;
            }
        }
    }
    for i in crate::xml::children(devices, "interface") {
        if let Some(t) = crate::xml::child_attr(i, "target", "dev") {
            if let Ok(s) = dom.interface_stats(t) {
                io.net_rx += s.rx_bytes.max(0) as u64;
                io.net_tx += s.tx_bytes.max(0) as u64;
            }
        }
    }
    Some(io)
}

impl VmInfo {
    pub fn label(&self) -> &'static str {
        if self.saved { "Hibernada" } else { self.state.label() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Shutdown,
    Reboot,
    ForceOff,
    Pause,
    Resume,
    /// Managed save: memory to disk, VM off; the next start resumes it.
    Hibernate,
    /// Throws away a hibernated state (like pulling the plug).
    DiscardSaved,
}

static CONN: Mutex<Option<Connect>> = Mutex::new(None);

/// Runs `f` with a shared connection, opening (or re-opening) it as needed.
pub(crate) fn with_conn<T>(f: impl FnOnce(&Connect) -> Result<T, virt::error::Error>) -> Result<T, String> {
    let mut guard = CONN.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let uri = uri();
        let conn = Connect::open(Some(&uri))
            .map_err(|e| format!("Não foi possível conectar em {uri}: {}", e.message()))?;
        *guard = Some(conn);
    }
    let conn = guard.as_ref().expect("connection was just set");
    match f(conn) {
        Ok(v) => Ok(v),
        Err(e) => {
            if !conn.is_alive().unwrap_or(false) {
                // Drop the dead connection; the next call reconnects.
                *guard = None;
            }
            Err(e.message().to_string())
        }
    }
}

pub fn list_vms() -> Result<Vec<VmInfo>, String> {
    with_conn(|conn| {
        let mut vms = Vec::new();
        for dom in conn.list_all_domains(0)? {
            vms.push(describe(conn, &dom)?);
        }
        vms.sort_by_key(|v| v.name.to_lowercase());
        Ok(vms)
    })
}

pub fn perform(uuid: &str, action: Action) -> Result<(), String> {
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        match action {
            Action::Start => dom.create()?,
            Action::Shutdown => dom.shutdown()?,
            Action::Reboot => dom.reboot(0)?,
            Action::ForceOff => dom.destroy()?,
            Action::Pause => dom.suspend()?,
            Action::Resume => dom.resume()?,
            Action::Hibernate => dom.managed_save(0)?,
            Action::DiscardSaved => dom.managed_save_remove(0)?,
        }
        Ok(())
    })
}

pub fn set_autostart(uuid: &str, enabled: bool) -> Result<(), String> {
    with_conn(|conn| {
        conn.lookup_domain_by_uuid_string(uuid)?.set_autostart(enabled)
    })
}

fn describe(conn: &Connect, dom: &Domain) -> Result<VmInfo, virt::error::Error> {
    let info = dom.info()?;
    let state = match info.state {
        Enum::Known(DomainState::Running | DomainState::Blocked) => VmState::Running,
        Enum::Known(DomainState::Paused) => VmState::Paused,
        Enum::Known(DomainState::Shutoff) => VmState::Shutoff,
        Enum::Known(DomainState::Shutdown) => VmState::ShuttingDown,
        Enum::Known(DomainState::Crashed) => VmState::Crashed,
        Enum::Known(DomainState::PMSuspended) => VmState::Suspended,
        _ => VmState::Unknown,
    };
    let xml = dom.xml_desc(0).unwrap_or_default();
    let host_ip = first_network(&xml).and_then(|n| network_ip(conn, &n).map(|(ip, _)| ip));

    let config = dom.xml_desc(virt::sys::VIR_DOMAIN_XML_INACTIVE).unwrap_or_default();
    let (config_vcpus, config_memory_kib) =
        parse_resources(&config).unwrap_or((info.nr_virt_cpu, info.max_mem));

    let on = !matches!(state, VmState::Shutoff | VmState::Crashed | VmState::Unknown);
    let hardware = crate::hardware::devices(&config, on.then_some(xml.as_str()));

    let saved = state == VmState::Shutoff && dom.has_managed_save(0).unwrap_or(false);

    let io = if state == VmState::Running { read_io(dom, &xml) } else { None };

    let vnc = crate::console::state(&config, on.then_some(xml.as_str()));

    Ok(VmInfo {
        vnc,
        io,
        saved,
        hardware,
        config_vcpus,
        config_memory_kib,
        uuid: dom.uuid_string()?,
        name: dom.name()?,
        state,
        vcpus: info.nr_virt_cpu,
        memory_kib: info.memory,
        max_memory_kib: info.max_mem,
        cpu_time_ns: info.cpu_time,
        autostart: dom.autostart().unwrap_or(false),
        os: parse_os(&xml),
        host_ip,
    })
}

/// The host's IPv4 address and prefix length on a libvirt network.
pub fn network_ip(conn: &Connect, name: &str) -> Option<(String, u8)> {
    let xml = conn.lookup_network_by_name(name).ok()?.xml_desc(0).ok()?;
    crate::network::parse_ip(&xml)
}

/// (vcpus, memory KiB) from a domain XML.
fn parse_resources(xml: &str) -> Option<(u32, u64)> {
    let doc = crate::xml::parse(xml).ok()?;
    let root = doc.root_element();
    let vcpus = crate::xml::text(crate::xml::child(root, "vcpu")?).parse().ok()?;
    let mem = crate::xml::child(root, "memory")?;
    let kib = to_kib(crate::xml::text(mem).parse().ok()?, mem.attribute("unit").unwrap_or("KiB"));
    Some((vcpus, kib))
}

/// Converts a libvirt memory amount to KiB.
pub fn to_kib(value: u64, unit: &str) -> u64 {
    match unit {
        "b" | "bytes" => value / 1024,
        "KB" => value * 1000 / 1024,
        "k" | "KiB" => value,
        "MB" => value * 1_000_000 / 1024,
        "M" | "MiB" => value * 1024,
        "GB" => value * 1_000_000_000 / 1024,
        "G" | "GiB" => value * 1024 * 1024,
        "TB" => value * 1_000_000_000_000 / 1024,
        "T" | "TiB" => value * 1024 * 1024 * 1024,
        _ => value,
    }
}

fn parse_os(xml: &str) -> Option<String> {
    let doc = crate::xml::parse(xml).ok()?;
    let os = doc.descendants().find(|n| n.tag_name().name() == "os" && n.tag_name().namespace().is_some_and(|ns| ns.contains("libosinfo")))?;
    let id = os.attribute("id")?.to_string();
    // e.g. http://microsoft.com/win/10 -> "win 10"
    let tail = id.split("://").nth(1).unwrap_or(&id);
    let tail = tail.split_once('/').map(|(_, t)| t).unwrap_or(tail);
    Some(pretty_os(&tail.replace('/', " ")))
}

fn pretty_os(raw: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("win ", "Windows "),
        ("ubuntu ", "Ubuntu "),
        ("debian ", "Debian "),
        ("fedora ", "Fedora "),
        ("rhel ", "RHEL "),
        ("centos ", "CentOS "),
        ("arch ", "Arch "),
        ("opensuse ", "openSUSE "),
        ("freebsd ", "FreeBSD "),
        ("macos ", "macOS "),
    ];
    for (prefix, name) in NAMES {
        if let Some(rest) = raw.strip_prefix(prefix) {
            return format!("{name}{rest}");
        }
    }
    let mut c = raw.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The libvirt network of the domain's first network interface.
fn first_network(xml: &str) -> Option<String> {
    let doc = crate::xml::parse(xml).ok()?;
    doc.descendants()
        .filter(|n| n.has_tag_name("interface") && n.attribute("type") == Some("network"))
        .find_map(|n| crate::xml::child_attr(n, "source", "network").map(String::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<domain type='kvm'>
  <metadata>
    <libosinfo:libosinfo xmlns:libosinfo="http://libosinfo.org/xmlns/libvirt/domain/1.0">
      <libosinfo:os id="http://microsoft.com/win/10"/>
    </libosinfo:libosinfo>
  </metadata>
  <devices>
    <disk type='file' device='disk'>
      <driver name='qemu' type='qcow2'/>
      <source file='/var/lib/libvirt/images/win10.qcow2'/>
      <target dev='sda' bus='sata'/>
    </disk>
    <disk type='file' device='cdrom'>
      <target dev='sdb' bus='sata'/>
      <readonly/>
    </disk>
    <interface type='network'>
      <mac address='52:54:00:aa:bb:cc'/>
      <source network='default'/>
      <model type='e1000e'/>
    </interface>
  </devices>
</domain>"#;

    #[test]
    fn parses_os() {
        assert_eq!(parse_os(XML).as_deref(), Some("Windows 10"));
    }

    /// cargo test -- --ignored hibernate_on_libvirt
    #[test]
    #[ignore]
    fn hibernate_on_libvirt() {
        let xml = "<domain type='kvm'><name>casulo-teste-hiberna</name><memory unit='MiB'>128</memory>\
                   <vcpu>1</vcpu><os><type arch='x86_64' machine='q35'>hvm</type></os><devices/></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let vm = || list_vms().unwrap().into_iter().find(|v| v.uuid == uuid).unwrap();
        let r = std::panic::catch_unwind(|| {
            perform(&uuid, Action::Start).unwrap();
            perform(&uuid, Action::Hibernate).unwrap();
            let v = vm();
            assert!(v.saved && v.state == VmState::Shutoff && v.label() == "Hibernada");
            perform(&uuid, Action::Start).unwrap();
            let v = vm();
            assert!(!v.saved && v.state == VmState::Running);
            perform(&uuid, Action::Hibernate).unwrap();
            perform(&uuid, Action::DiscardSaved).unwrap();
            assert!(!vm().saved);
        });
        let _ = with_conn(|c| {
            let d = c.lookup_domain_by_uuid_string(&uuid)?;
            let _ = d.destroy();
            let _ = d.managed_save_remove(0);
            d.undefine()
        });
        r.unwrap();
    }

    /// cargo test -- --ignored switches_connection
    #[test]
    #[ignore]
    fn switches_connection() {
        let system = list_vms().unwrap().len();
        set_uri("qemu:///session");
        let session = list_vms();
        set_uri(DEFAULT_URI);
        eprintln!("system: {system} VMs, session: {:?}", session.as_ref().map(|v| v.len()));
        session.unwrap();
        assert_eq!(list_vms().unwrap().len(), system);
    }

    #[test]
    fn tells_local_uris() {
        assert!(is_local("qemu:///system"));
        assert!(is_local("qemu:///session"));
        assert!(!is_local("qemu+ssh://ana@servidor/system"));
    }

    #[test]
    fn parses_resources() {
        let x = "<domain><memory unit='GiB'>4</memory><vcpu placement='static'>6</vcpu></domain>";
        assert_eq!(parse_resources(x), Some((6, 4 * 1024 * 1024)));
    }


    #[test]
    fn finds_first_network() {
        assert_eq!(first_network(XML).as_deref(), Some("default"));
    }
}
