//! A VM's devices: listing them from the config, adding and removing.
//! Changes go to the config and, when the VM runs and QEMU allows it,
//! to the running guest too.

use virt::domain::Domain;
use virt::storage_vol::StorageVol;
use virt::sys;

use crate::backend::with_conn;
use crate::xml;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevKind {
    Disk,
    Cdrom,
    Nic,
    Usb,
    Pci,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    No,
    /// In the config only: attached at the next boot.
    Add,
    /// In the running guest only: gone at the next boot.
    Remove,
}

#[derive(Debug, Clone)]
pub struct Device {
    pub kind: DevKind,
    pub title: String,
    pub detail: String,
    pub tag: String,
    /// Identity across live and config XML (target dev, MAC, host address).
    pub key: String,
    /// The element as libvirt wrote it, for detaching.
    pub xml: String,
    pub pending: Pending,
    /// Disk bus (sata, virtio…) or NIC model (e1000e, virtio…).
    pub bus: String,
}

impl Device {
    /// Whether "switch to VirtIO" applies: emulated disks and NICs.
    pub fn can_virtio(&self) -> bool {
        match self.kind {
            DevKind::Disk => matches!(self.bus.as_str(), "sata" | "ide" | "scsi" | "usb"),
            DevKind::Nic => self.bus != "virtio" && !self.bus.is_empty(),
            _ => false,
        }
    }
}

/// Devices in `config`; with `live` (VM running), marks the differences.
pub fn devices(config: &str, live: Option<&str>) -> Vec<Device> {
    let mut out = parse(config);
    if let Some(live) = live {
        let running = parse(live);
        for d in &mut out {
            if !running.iter().any(|r| r.key == d.key) {
                d.pending = Pending::Add;
            }
        }
        for mut r in running {
            if !out.iter().any(|d| d.key == r.key) {
                r.pending = Pending::Remove;
                out.push(r);
            }
        }
    }
    out
}

fn parse(x: &str) -> Vec<Device> {
    let Ok(doc) = xml::parse(x) else { return Vec::new() };
    let Some(devs) = xml::child(doc.root_element(), "devices") else { return Vec::new() };
    let mut out = Vec::new();
    for n in devs.children().filter(|n| n.is_element()) {
        let elem = x[n.range()].to_string();
        let dev = match n.tag_name().name() {
            "disk" => {
                let device = n.attribute("device").unwrap_or("disk");
                let kind = match device {
                    "cdrom" => DevKind::Cdrom,
                    "disk" => DevKind::Disk,
                    _ => continue,
                };
                let source = xml::child(n, "source").and_then(|s| {
                    s.attribute("file").or(s.attribute("dev")).or(s.attribute("volume")).or(s.attribute("name"))
                });
                let target = xml::child_attr(n, "target", "dev").unwrap_or("").to_string();
                let bus = xml::child_attr(n, "target", "bus").unwrap_or("");
                let (title, detail) = match source {
                    Some(src) => (src.rsplit('/').next().unwrap_or(src).to_string(), src.to_string()),
                    None => ("Sem mídia".into(), "unidade de CD/DVD".into()),
                };
                Device {
                    kind,
                    title,
                    detail,
                    tag: format!("{target} · {}", bus_label(bus)),
                    key: format!("disk:{target}"),
                    xml: elem,
                    pending: Pending::No,
                    bus: bus.to_string(),
                }
            }
            "interface" => {
                let mac = xml::child_attr(n, "mac", "address").unwrap_or("").to_string();
                let source = xml::child(n, "source")
                    .and_then(|s| s.attribute("network").or(s.attribute("bridge")).or(s.attribute("dev")))
                    .unwrap_or("usuário");
                Device {
                    kind: DevKind::Nic,
                    title: format!("Rede {source}"),
                    detail: mac.clone(),
                    tag: xml::child_attr(n, "model", "type").unwrap_or("").to_string(),
                    key: format!("nic:{mac}"),
                    xml: elem,
                    pending: Pending::No,
                    bus: xml::child_attr(n, "model", "type").unwrap_or("").to_string(),
                }
            }
            "hostdev" => {
                let Some(src) = xml::child(n, "source") else { continue };
                match n.attribute("type") {
                    Some("usb") => {
                        let v = xml::child_attr(src, "vendor", "id").unwrap_or("");
                        let p = xml::child_attr(src, "product", "id").unwrap_or("");
                        let id = format!("{}:{}", hex4(v), hex4(p));
                        Device {
                            kind: DevKind::Usb,
                            title: format!("USB {id}"),
                            detail: "dispositivo USB do host".into(),
                            tag: id.clone(),
                            key: format!("usb:{id}"),
                            xml: elem,
                            pending: Pending::No,
                            bus: String::new(),
                        }
                    }
                    Some("pci") => {
                        let Some(a) = xml::child(src, "address") else { continue };
                        let addr = pci_addr(
                            a.attribute("domain").unwrap_or("0"),
                            a.attribute("bus").unwrap_or("0"),
                            a.attribute("slot").unwrap_or("0"),
                            a.attribute("function").unwrap_or("0"),
                        );
                        Device {
                            kind: DevKind::Pci,
                            title: format!("PCI {addr}"),
                            detail: "dispositivo PCI do host".into(),
                            tag: addr.clone(),
                            key: format!("pci:{addr}"),
                            xml: elem,
                            pending: Pending::No,
                            bus: String::new(),
                        }
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        out.push(dev);
    }
    out
}

fn bus_label(bus: &str) -> &str {
    match bus {
        "sata" => "SATA",
        "virtio" => "VirtIO",
        "scsi" => "SCSI",
        "ide" => "IDE",
        "usb" => "USB",
        other => other,
    }
}

fn num(s: &str) -> u32 {
    match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).unwrap_or(0),
        None => s.parse().unwrap_or(0),
    }
}

fn hex4(s: &str) -> String {
    format!("{:04x}", num(s))
}

/// "0000:03:00.0" from libvirt's address attributes (hex or decimal).
fn pci_addr(domain: &str, bus: &str, slot: &str, function: &str) -> String {
    format!("{:04x}:{:02x}:{:02x}.{:x}", num(domain), num(bus), num(slot), num(function))
}

// --- Host side -------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct HostUsb {
    pub vendor: String,
    pub product: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct HostPci {
    /// 0000:03:00.0
    pub addr: String,
    pub name: String,
    pub class: String,
    pub iommu_group: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Pool {
    pub name: String,
    pub path: String,
    pub available: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Host {
    pub usb: Vec<HostUsb>,
    pub pci: Vec<HostPci>,
    pub pools: Vec<Pool>,
}

impl Host {
    /// A readable name for a device in a VM's list.
    pub fn describe(&self, d: &Device) -> Option<String> {
        match d.kind {
            DevKind::Usb => self.usb.iter().find(|u| format!("{}:{}", u.vendor, u.product) == d.tag).map(|u| u.name.clone()),
            DevKind::Pci => self.pci.iter().find(|p| p.addr == d.tag).map(|p| p.name.clone()),
            _ => None,
        }
    }
}

pub fn host() -> Result<Host, String> {
    with_conn(|conn| {
        let mut host = Host::default();
        for dev in conn.list_all_node_devices(0)? {
            let Ok(x) = dev.xml_desc(0) else { continue };
            let Ok(doc) = xml::parse(&x) else { continue };
            let Some(cap) = xml::child(doc.root_element(), "capability") else { continue };
            let vendor = xml::child(cap, "vendor");
            let product = xml::child(cap, "product");
            let vendor_name = vendor.map(xml::text).unwrap_or("");
            let product_name = product.map(xml::text).unwrap_or("");
            match cap.attribute("type") {
                Some("usb_device") => {
                    let v = hex4(vendor.and_then(|n| n.attribute("id")).unwrap_or("0"));
                    let p = hex4(product.and_then(|n| n.attribute("id")).unwrap_or("0"));
                    // Root hubs belong to the host controller.
                    if v == "1d6b" {
                        continue;
                    }
                    let name = match (vendor_name, product_name) {
                        ("", "") => format!("Dispositivo {v}:{p}"),
                        (v, "") => v.to_string(),
                        ("", p) => p.to_string(),
                        (v, p) => format!("{p} ({v})"),
                    };
                    host.usb.push(HostUsb { vendor: v, product: p, name });
                }
                Some("pci") => {
                    let class = xml::child(cap, "class").map(xml::text).unwrap_or("0");
                    let class_num = num(class);
                    // Bridges (0x06) and devices outside any IOMMU group
                    // (like the IOMMU itself) cannot be passed through.
                    let group = xml::child(cap, "iommuGroup").and_then(|g| g.attribute("number")).and_then(|n| n.parse().ok());
                    if class_num >> 16 == 0x06 || group.is_none() {
                        continue;
                    }
                    let get = |n: &str| xml::child(cap, n).map(xml::text).unwrap_or("0").to_string();
                    let addr = pci_addr(&get("domain"), &get("bus"), &get("slot"), &get("function"));
                    host.pci.push(HostPci {
                        addr,
                        name: if product_name.is_empty() { vendor_name.to_string() } else { format!("{product_name} ({vendor_name})") },
                        class: pci_class(class_num).into(),
                        iommu_group: group,
                    });
                }
                _ => {}
            }
        }
        host.usb.sort_by(|a, b| a.name.cmp(&b.name));
        host.pci.sort_by(|a, b| a.addr.cmp(&b.addr));

        for pool in conn.list_all_storage_pools(sys::VIR_CONNECT_LIST_STORAGE_POOLS_ACTIVE)? {
            let Ok(x) = pool.xml_desc(0) else { continue };
            let Ok(doc) = xml::parse(&x) else { continue };
            let root = doc.root_element();
            if root.attribute("type") != Some("dir") {
                continue;
            }
            let path = xml::child(root, "target").and_then(|t| xml::child(t, "path")).map(xml::text).unwrap_or("");
            let available = pool.info().map(|i| i.available).unwrap_or(0);
            host.pools.push(Pool { name: pool.name()?, path: path.to_string(), available });
        }
        Ok(host)
    })
}

fn pci_class(class: u32) -> &'static str {
    match class >> 16 {
        0x01 => "Armazenamento",
        0x02 => "Rede",
        0x03 => "Vídeo",
        0x04 => "Multimídia",
        0x0c => match (class >> 8) & 0xff {
            0x03 => "Controladora USB",
            _ => "Barramento",
        },
        0x08 => "Sistema",
        0x10 => "Criptografia",
        0x11 => "Processamento de sinal",
        0x12 => "Acelerador",
        0x13 => "Instrumentação",
        _ => "Outro",
    }
}

// --- Adding and removing ---------------------------------------------------

#[derive(Debug, Clone)]
pub enum NewDevice {
    /// A new qcow2 volume in a storage pool.
    NewDisk { pool: String, size_gib: u64, virtio: bool },
    /// An existing image file.
    DiskFile { path: String, virtio: bool },
    /// A CD/DVD drive, optionally with an ISO.
    Cdrom { iso: Option<String> },
    Nic { network: String, model: String },
    Usb { vendor: String, product: String },
    Pci { addr: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// In effect now (or the VM is off and it is simply saved).
    Now,
    /// Saved; the running guest gets it at the next boot.
    NextBoot,
}

fn config_xml(dom: &Domain) -> Result<String, virt::error::Error> {
    dom.xml_desc(sys::VIR_DOMAIN_XML_INACTIVE)
}

/// The first free target name (sda, sdb…; vda… for VirtIO) across the
/// config and the running guest.
fn free_target(xmls: &[&str], prefix: &str) -> String {
    let used: Vec<String> = xmls.iter().flat_map(|x| parse(x)).map(|d| d.key).collect();
    for c in 'a'..='z' {
        let t = format!("{prefix}{c}");
        if !used.contains(&format!("disk:{t}")) {
            return t;
        }
    }
    format!("{prefix}aa")
}

pub fn add(uuid: &str, dev: NewDevice) -> Result<Applied, String> {
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        let config = config_xml(&dom)?;
        let live = if dom.is_active()? { Some(dom.xml_desc(0)?) } else { None };
        let mut xmls = vec![config.as_str()];
        if let Some(l) = &live {
            xmls.push(l);
        }
        let disk = |path: &str, virtio: bool, format: &str| {
            let (prefix, bus) = if virtio { ("vd", "virtio") } else { ("sd", "sata") };
            format!(
                "<disk type='file' device='disk'><driver name='qemu' type='{format}' discard='unmap'/>\
                 <source file='{}'/><target dev='{}' bus='{bus}'/></disk>",
                xml::escape(path),
                free_target(&xmls, prefix)
            )
        };

        let device_xml = match &dev {
            NewDevice::NewDisk { pool, size_gib, virtio } => {
                let pool = conn.lookup_storage_pool_by_name(pool)?;
                let name = free_volume_name(&pool, &dom.name()?);
                let vol = StorageVol::create_xml(
                    &pool,
                    &format!(
                        "<volume><name>{}</name><capacity unit='GiB'>{size_gib}</capacity>\
                         <target><format type='qcow2'/></target></volume>",
                        xml::escape(&name)
                    ),
                    0,
                )?;
                disk(&vol.path()?, *virtio, "qcow2")
            }
            NewDevice::DiskFile { path, virtio } => {
                let format = if path.ends_with(".qcow2") { "qcow2" } else { "raw" };
                disk(path, *virtio, format)
            }
            NewDevice::Cdrom { iso } => format!(
                "<disk type='file' device='cdrom'><driver name='qemu' type='raw'/>{}\
                 <target dev='{}' bus='sata'/><readonly/></disk>",
                iso.as_ref().map(|p| format!("<source file='{}'/>", xml::escape(p))).unwrap_or_default(),
                free_target(&xmls, "sd")
            ),
            NewDevice::Nic { network, model } => format!(
                "<interface type='network'><source network='{}'/><model type='{}'/></interface>",
                xml::escape(network),
                xml::escape(model)
            ),
            NewDevice::Usb { vendor, product } => format!(
                "<hostdev mode='subsystem' type='usb' managed='yes'><source>\
                 <vendor id='0x{vendor}'/><product id='0x{product}'/></source></hostdev>"
            ),
            NewDevice::Pci { addr } => {
                let (domain, rest) = addr.split_once(':').unwrap_or(("0000", addr));
                let (bus, rest) = rest.split_once(':').unwrap_or(("00", rest));
                let (slot, function) = rest.split_once('.').unwrap_or((rest, "0"));
                format!(
                    "<hostdev mode='subsystem' type='pci' managed='yes'><source>\
                     <address domain='0x{domain}' bus='0x{bus}' slot='0x{slot}' function='0x{function}'/>\
                     </source></hostdev>"
                )
            }
        };

        if live.is_some() {
            let both = sys::VIR_DOMAIN_AFFECT_LIVE | sys::VIR_DOMAIN_AFFECT_CONFIG;
            if dom.attach_device_flags(&device_xml, both).is_ok() {
                return Ok(Applied::Now);
            }
            dom.attach_device_flags(&device_xml, sys::VIR_DOMAIN_AFFECT_CONFIG)?;
            return Ok(Applied::NextBoot);
        }
        dom.attach_device_flags(&device_xml, sys::VIR_DOMAIN_AFFECT_CONFIG)?;
        Ok(Applied::Now)
    })
}

fn free_volume_name(pool: &virt::storage_pool::StoragePool, vm: &str) -> String {
    let base: String = vm.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let taken = pool.list_volumes().unwrap_or_default();
    (2..)
        .map(|n| format!("{base}-{n}.qcow2"))
        .find(|n| !taken.contains(n))
        .expect("an unused name exists")
}

/// Removes `device_xml` (as listed by [`devices`]). The image of a disk is
/// kept on the host.
pub fn remove(uuid: &str, device_xml: &str, pending: Pending) -> Result<Applied, String> {
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        let active = dom.is_active()?;
        let live = sys::VIR_DOMAIN_AFFECT_LIVE;
        let config = sys::VIR_DOMAIN_AFFECT_CONFIG;
        match pending {
            // Only in the config: nothing to unplug.
            Pending::Add => dom.detach_device_flags(device_xml, config).map(|_| Applied::Now),
            // Already gone from the config: unplug from the guest if it lets us.
            Pending::Remove => Ok(match dom.detach_device_flags(device_xml, live) {
                Ok(()) => Applied::Now,
                Err(_) => Applied::NextBoot,
            }),
            Pending::No if active => {
                if dom.detach_device_flags(device_xml, live | config).is_ok() {
                    Ok(Applied::Now)
                } else {
                    dom.detach_device_flags(device_xml, config)?;
                    Ok(Applied::NextBoot)
                }
            }
            Pending::No => dom.detach_device_flags(device_xml, config).map(|_| Applied::Now),
        }
    })
}

// --- Switching to VirtIO ------------------------------------------------------

/// The config with the device `key` moved to VirtIO: a disk gets a vdX
/// target on the virtio bus (its old controller address dropped, so libvirt
/// assigns a PCI one); a NIC gets the virtio model, keeping its MAC.
pub fn virtio_xml(config: &str, key: &str) -> Result<String, String> {
    let doc = xml::parse(config)?;
    let devices = xml::child(doc.root_element(), "devices").ok_or("a VM não tem <devices>")?;
    let target_of = |n: xml::Node| xml::child_attr(n, "target", "dev").unwrap_or("").to_string();
    let mac_of = |n: xml::Node| xml::child_attr(n, "mac", "address").unwrap_or("").to_string();
    let elem = devices
        .children()
        .filter(|n| n.is_element())
        .find(|n| match n.tag_name().name() {
            "disk" => format!("disk:{}", target_of(*n)) == key,
            "interface" => format!("nic:{}", mac_of(*n)) == key,
            _ => false,
        })
        .ok_or("dispositivo não encontrado na configuração")?;

    // Edits inside the element, applied back to front so offsets hold.
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    if elem.has_tag_name("disk") {
        let target = xml::child(elem, "target").ok_or("o disco não tem <target>")?;
        let new_dev = free_target(&[config], "vd");
        edits.push((target.range(), format!("<target dev='{new_dev}' bus='virtio'/>")));
        if let Some(addr) = xml::child(elem, "address") {
            edits.push((addr.range(), String::new()));
        }
    } else {
        match xml::child(elem, "model") {
            Some(m) => edits.push((m.range(), "<model type='virtio'/>".into())),
            None => {
                let end = elem.range().end - "</interface>".len();
                edits.push((end..end, "<model type='virtio'/>".into()));
            }
        }
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = config.to_string();
    for (range, with) in edits {
        out = if with.is_empty() { xml::remove(&out, range) } else { xml::replace(&out, range, &with) };
    }
    Ok(out)
}

/// Moves a device of a powered-off VM to VirtIO. For a disk, a snapshot is
/// taken first (and nothing changes if it can't be): its name is returned.
pub fn to_virtio(uuid: &str, key: &str) -> Result<Option<String>, String> {
    let (active, config) = with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        Ok((dom.is_active()?, config_xml(&dom)?))
    })?;
    if active {
        return Err("Desligue a VM antes de mudar para VirtIO.".into());
    }
    let new = virtio_xml(&config, key)?;
    let snapshot = if key.starts_with("disk:") {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let name = format!("Antes do VirtIO {stamp}");
        crate::manage::create_snapshot(uuid, &name, "Criado pelo Casulo antes de mudar o disco para VirtIO.")
            .map_err(|e| format!("Não consegui criar o snapshot de segurança, então nada foi alterado: {e}"))?;
        Some(name)
    } else {
        None
    };
    with_conn(|conn| conn.define_domain_xml(&new).map(|_| ()))?;
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "<domain><devices>\
        <disk type='file' device='disk'><source file='/vm/a.qcow2'/><target dev='sda' bus='sata'/></disk>\
        <disk type='file' device='cdrom'><target dev='sdb' bus='sata'/><readonly/></disk>\
        <interface type='network'><mac address='52:54:00:00:00:01'/><source network='default'/><model type='e1000e'/></interface>\
        <hostdev mode='subsystem' type='usb' managed='yes'><source><vendor id='0x0bda'/><product id='0xa725'/></source></hostdev>\
        <hostdev mode='subsystem' type='pci' managed='yes'><source><address domain='0x0000' bus='0x03' slot='0x00' function='0x1'/></source></hostdev>\
        <video><model type='qxl'/></video>\
        </devices></domain>";

    #[test]
    fn lists_devices() {
        let d = devices(CONFIG, None);
        let kinds: Vec<_> = d.iter().map(|x| x.kind).collect();
        assert_eq!(kinds, [DevKind::Disk, DevKind::Cdrom, DevKind::Nic, DevKind::Usb, DevKind::Pci]);
        assert_eq!(d[0].title, "a.qcow2");
        assert_eq!(d[0].tag, "sda · SATA");
        assert_eq!(d[1].title, "Sem mídia");
        assert_eq!(d[3].tag, "0bda:a725");
        assert_eq!(d[4].tag, "0000:03:00.1");
        assert!(d[2].xml.starts_with("<interface") && d[2].xml.ends_with("</interface>"));
    }

    #[test]
    fn marks_pending() {
        let live = "<domain><devices>\
            <disk type='file' device='disk'><source file='/vm/a.qcow2'/><target dev='sda' bus='sata'/></disk>\
            <disk type='file' device='disk'><source file='/vm/old.qcow2'/><target dev='sdc' bus='sata'/></disk>\
            </devices></domain>";
        let d = devices(CONFIG, Some(live));
        assert_eq!(d[0].pending, Pending::No);
        assert_eq!(d[1].pending, Pending::Add);
        let old = d.iter().find(|x| x.title == "old.qcow2").unwrap();
        assert_eq!(old.pending, Pending::Remove);
    }

    /// cargo test -- --ignored hardware_on_libvirt
    #[test]
    #[ignore]
    fn hardware_on_libvirt() {
        let xml = "<domain type='kvm'><name>casulo-teste-hw</name><memory unit='MiB'>256</memory>\
                   <vcpu>1</vcpu><os><type arch='x86_64' machine='q35'>hvm</type></os><devices/></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let hw = || crate::backend::list_vms().unwrap().into_iter().find(|v| v.uuid == uuid).unwrap().hardware;

        let result = std::panic::catch_unwind(|| {
            add(&uuid, NewDevice::NewDisk { pool: "default".into(), size_gib: 1, virtio: true }).unwrap();
            add(&uuid, NewDevice::Cdrom { iso: None }).unwrap();
            add(&uuid, NewDevice::Nic { network: "default".into(), model: "e1000e".into() }).unwrap();
            let h = hw();
            let tags: Vec<_> = h.iter().map(|d| (d.kind, d.tag.clone())).collect();
            eprintln!("{tags:?}");
            assert_eq!(h.len(), 3);
            assert_eq!(h[0].tag, "vda · VirtIO");
            assert_eq!(h[1].tag, "sda · SATA");
            for d in &h {
                assert_eq!(remove(&uuid, &d.xml, d.pending).unwrap(), Applied::Now);
            }
            assert!(hw().is_empty());
            h[0].detail.clone()
        });
        let _ = with_conn(|c| {
            if let Ok(path) = &result {
                c.lookup_storage_vol_by_path(path)?.delete(0)?;
            }
            c.lookup_domain_by_uuid_string(&uuid)?.undefine()
        });
        result.unwrap();
    }

    #[test]
    fn moves_to_virtio() {
        let x = "<domain><devices>\n    <disk type='file' device='disk'>\n      <source file='/vm/a.qcow2'/>\n      \
                 <target dev='sda' bus='sata'/>\n      <address type='drive' controller='0' bus='0' target='0' unit='0'/>\n    \
                 </disk>\n    <interface type='network'><mac address='52:54:00:00:00:01'/><source network='default'/>\
                 <model type='e1000'/></interface>\n  </devices></domain>";
        let out = virtio_xml(x, "disk:sda").unwrap();
        assert!(out.contains("<target dev='vda' bus='virtio'/>"));
        assert!(!out.contains("type='drive'"));
        assert!(out.contains("/vm/a.qcow2"));
        let d = devices(&out, None);
        assert_eq!(d[0].tag, "vda · VirtIO");
        assert!(!d[0].can_virtio());

        let out = virtio_xml(x, "nic:52:54:00:00:00:01").unwrap();
        assert!(out.contains("<model type='virtio'/>") && out.contains("52:54:00:00:00:01"));
        assert!(virtio_xml(x, "disk:sdz").is_err());
    }

    /// cargo test -- --ignored virtio_on_libvirt
    #[test]
    #[ignore]
    fn virtio_on_libvirt() {
        let xml = "<domain type='kvm'><name>casulo-teste-virtio</name><memory unit='MiB'>128</memory>\
                   <vcpu>1</vcpu><os><type arch='x86_64' machine='q35'>hvm</type></os><devices/></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let hw = || crate::backend::list_vms().unwrap().into_iter().find(|v| v.uuid == uuid).unwrap().hardware;
        let r = std::panic::catch_unwind(|| {
            add(&uuid, NewDevice::NewDisk { pool: "default".into(), size_gib: 1, virtio: false }).unwrap();
            add(&uuid, NewDevice::Nic { network: "default".into(), model: "e1000e".into() }).unwrap();
            let h = hw();
            assert!(h.iter().all(|d| d.can_virtio()));
            let snap = to_virtio(&uuid, &h[0].key).unwrap();
            assert!(snap.is_some());
            to_virtio(&uuid, &h[1].key).unwrap();
            let h2 = hw();
            assert_eq!(h2[0].tag, "vda · VirtIO");
            assert_eq!(h2[1].tag, "virtio");
            assert_eq!(h2[1].key, h[1].key, "MAC mantido");
            assert_eq!(crate::manage::snapshots(&uuid).unwrap().len(), 1);
            // The VM still boots with the moved disk.
            crate::backend::perform(&uuid, crate::backend::Action::Start).unwrap();
        });
        let _ = crate::manage::delete_vm(&uuid, true);
        r.unwrap();
    }

    #[test]
    fn picks_free_target() {
        assert_eq!(free_target(&[CONFIG], "sd"), "sdc");
        assert_eq!(free_target(&[CONFIG], "vd"), "vda");
    }
}

