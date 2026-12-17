//! Creating a VM from a few choices, with defaults per system that work
//! out of the box (no extra drivers needed during install).

use virt::storage_vol::StorageVol;

use crate::backend::with_conn;
use crate::xml::escape;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsKind {
    Win11,
    Win10,
    Win7,
    Linux,
}

impl OsKind {
    pub const ALL: [OsKind; 4] = [OsKind::Win11, OsKind::Win10, OsKind::Win7, OsKind::Linux];

    pub fn label(self) -> &'static str {
        match self {
            OsKind::Win11 => "Windows 11",
            OsKind::Win10 => "Windows 10",
            OsKind::Win7 => "Windows 7",
            OsKind::Linux => "Linux",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            OsKind::Win11 => "UEFI com Secure Boot e TPM 2.0",
            OsKind::Win10 => "BIOS, disco SATA e rede Intel",
            OsKind::Win7 => "Máquina i440fx e USB 1.1",
            OsKind::Linux => "Disco e rede VirtIO",
        }
    }

    /// (vCPUs, memory MiB, disk GiB) to start from.
    pub fn defaults(self) -> (u32, u64, u64) {
        match self {
            OsKind::Win11 => (4, 8192, 80),
            OsKind::Win10 => (4, 6144, 64),
            OsKind::Win7 => (2, 2048, 40),
            OsKind::Linux => (2, 4096, 30),
        }
    }

    fn windows(self) -> bool {
        self != OsKind::Linux
    }

    fn osinfo(self) -> &'static str {
        match self {
            OsKind::Win11 => "http://microsoft.com/win/11",
            OsKind::Win10 => "http://microsoft.com/win/10",
            OsKind::Win7 => "http://microsoft.com/win/7",
            OsKind::Linux => "http://libosinfo.org/linux/2022",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewVm {
    pub name: String,
    pub os: OsKind,
    pub iso: Option<String>,
    pub vcpus: u32,
    pub memory_mib: u64,
    pub disk_gib: u64,
    pub pool: String,
    pub network: String,
}

pub fn domain_xml(vm: &NewVm, disk: &str) -> String {
    let os = vm.os;
    let win = os.windows();
    let (disk_dev, disk_bus) = if win { ("sda", "sata") } else { ("vda", "virtio") };
    let machine = if os == OsKind::Win7 { "pc" } else { "q35" };
    let firmware = if os == OsKind::Win11 {
        "<os firmware='efi'><type arch='x86_64' machine='q35'>hvm</type>\
         <firmware><feature enabled='yes' name='secure-boot'/><feature enabled='yes' name='enrolled-keys'/></firmware>\
         <boot dev='hd'/><boot dev='cdrom'/></os>"
            .to_string()
    } else {
        format!("<os><type arch='x86_64' machine='{machine}'>hvm</type><boot dev='hd'/><boot dev='cdrom'/></os>")
    };
    let hyperv = if win {
        "<hyperv mode='custom'><relaxed state='on'/><vapic state='on'/><spinlocks state='on' retries='8191'/>\
         <vpindex state='on'/><runtime state='on'/><synic state='on'/><stimer state='on'/><frequencies state='on'/>\
         <tlbflush state='on'/><ipi state='on'/></hyperv>"
    } else {
        ""
    };
    let smm = if os == OsKind::Win11 { "<smm state='on'/>" } else { "" };
    let clock = if win {
        "<clock offset='localtime'><timer name='rtc' tickpolicy='catchup'/><timer name='pit' tickpolicy='delay'/>\
         <timer name='hpet' present='no'/><timer name='hypervclock' present='yes'/></clock>"
    } else {
        "<clock offset='utc'><timer name='rtc' tickpolicy='catchup'/><timer name='pit' tickpolicy='delay'/>\
         <timer name='hpet' present='no'/></clock>"
    };
    let usb = if os == OsKind::Win7 { "<controller type='usb' model='piix3-uhci'/>" } else { "<controller type='usb' model='qemu-xhci' ports='15'/>" };
    let nic = if win { "e1000e" } else { "virtio" };
    let nic = if os == OsKind::Win7 { "e1000" } else { nic };
    let sound = if os == OsKind::Win7 { "ich6" } else { "ich9" };
    let tpm = if os == OsKind::Win11 { "<tpm model='tpm-crb'><backend type='emulator' version='2.0'/></tpm>" } else { "" };
    let cdrom_bus = if os == OsKind::Win7 { "ide" } else { "sata" };
    let cdrom_dev = if os == OsKind::Win7 { "hdc" } else { "sdb" };
    // Windows 7 on i440fx: IDE for both, it has no AHCI driver at install.
    let (disk_dev, disk_bus) = if os == OsKind::Win7 { ("hda", "ide") } else { (disk_dev, disk_bus) };
    let iso = vm.iso.as_ref().map(|p| format!("<source file='{}'/>", escape(p))).unwrap_or_default();

    format!(
        "<domain type='kvm'>\
<name>{name}</name>\
<metadata><libosinfo:libosinfo xmlns:libosinfo='http://libosinfo.org/xmlns/libvirt/domain/1.0'><libosinfo:os id='{osinfo}'/></libosinfo:libosinfo></metadata>\
<memory unit='MiB'>{mem}</memory><currentMemory unit='MiB'>{mem}</currentMemory>\
<vcpu placement='static'>{vcpus}</vcpu>\
{firmware}\
<features><acpi/><apic/>{hyperv}{smm}<vmport state='off'/></features>\
<cpu mode='host-passthrough' check='none' migratable='on'/>\
{clock}\
<on_poweroff>destroy</on_poweroff><on_reboot>restart</on_reboot><on_crash>destroy</on_crash>\
<pm><suspend-to-mem enabled='no'/><suspend-to-disk enabled='no'/></pm>\
<devices>\
<disk type='file' device='disk'><driver name='qemu' type='qcow2' discard='unmap'/><source file='{disk}'/><target dev='{disk_dev}' bus='{disk_bus}'/></disk>\
<disk type='file' device='cdrom'><driver name='qemu' type='raw'/>{iso}<target dev='{cdrom_dev}' bus='{cdrom_bus}'/><readonly/></disk>\
{usb}\
<interface type='network'><source network='{net}'/><model type='{nic}'/></interface>\
<channel type='spicevmc'><target type='virtio' name='com.redhat.spice.0'/></channel>\
<input type='tablet' bus='usb'/>\
<graphics type='spice' autoport='yes'><listen type='address'/><image compression='off'/></graphics>\
<graphics type='vnc'><listen type='none'/></graphics>\
<sound model='{sound}'/><audio id='1' type='spice'/>\
<video><model type='qxl' ram='65536' vram='65536' vgamem='16384' heads='1' primary='yes'/></video>\
<redirdev bus='usb' type='spicevmc'/><redirdev bus='usb' type='spicevmc'/>\
{tpm}\
<memballoon model='virtio'/>\
</devices></domain>",
        name = escape(vm.name.trim()),
        osinfo = os.osinfo(),
        mem = vm.memory_mib,
        vcpus = vm.vcpus,
        disk = escape(disk),
        net = escape(&vm.network),
    )
}

/// Creates the disk and defines the VM. Returns its UUID.
pub fn create(vm: &NewVm) -> Result<String, String> {
    let name = vm.name.trim();
    if name.is_empty() || name.contains('/') {
        return Err("Dê um nome à VM.".into());
    }
    if with_conn(|conn| Ok(conn.lookup_domain_by_name(name).is_ok()))? {
        return Err(format!("Já existe uma VM chamada {name}."));
    }

    let disk = with_conn(|conn| {
        let pool = conn.lookup_storage_pool_by_name(&vm.pool)?;
        let base: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        let taken = pool.list_volumes().unwrap_or_default();
        let file = (1..)
            .map(|n| if n == 1 { format!("{base}.qcow2") } else { format!("{base}-{n}.qcow2") })
            .find(|f| !taken.contains(f))
            .expect("a free name exists");
        let vol = StorageVol::create_xml(
            &pool,
            &format!(
                "<volume><name>{}</name><capacity unit='GiB'>{}</capacity><target><format type='qcow2'/></target></volume>",
                escape(&file),
                vm.disk_gib
            ),
            0,
        )?;
        vol.path()
    })?;

    let def = domain_xml(vm, &disk);
    let r = with_conn(|conn| conn.define_domain_xml(&def)?.uuid_string());
    if r.is_err() {
        // Don't leave an orphan disk behind.
        let _ = with_conn(|conn| conn.lookup_storage_vol_by_path(&disk)?.delete(0));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(os: OsKind) -> NewVm {
        NewVm {
            name: "teste".into(),
            os,
            iso: Some("/iso/a.iso".into()),
            vcpus: 2,
            memory_mib: 2048,
            disk_gib: 1,
            pool: "default".into(),
            network: "default".into(),
        }
    }

    #[test]
    fn xml_parses_and_fits_os() {
        for os in OsKind::ALL {
            let x = domain_xml(&spec(os), "/vm/teste.qcow2");
            crate::xml::parse(&x).unwrap();
            assert!(x.contains("<graphics type='vnc'><listen type='none'/></graphics>"));
        }
        let w11 = domain_xml(&spec(OsKind::Win11), "/d");
        assert!(w11.contains("firmware='efi'") && w11.contains("tpm-crb") && w11.contains("<smm state='on'/>"));
        let w7 = domain_xml(&spec(OsKind::Win7), "/d");
        assert!(w7.contains("machine='pc'") && w7.contains("piix3-uhci") && w7.contains("bus='ide'"));
        let lx = domain_xml(&spec(OsKind::Linux), "/d");
        assert!(lx.contains("bus='virtio'") && !lx.contains("hyperv"));
    }

    /// Defines each kind (and boots Windows 11, to exercise UEFI + TPM),
    /// then deletes everything.
    /// cargo test -- --ignored create_on_libvirt
    #[test]
    #[ignore]
    fn create_on_libvirt() {
        for os in OsKind::ALL {
            let mut s = spec(os);
            s.name = format!("casulo-teste-criar-{}", os.label().replace(' ', "").to_lowercase());
            s.iso = None;
            let uuid = create(&s).unwrap_or_else(|e| panic!("{}: {e}", os.label()));
            let r = if os == OsKind::Win11 { crate::backend::perform(&uuid, crate::backend::Action::Start) } else { Ok(()) };
            let kept = crate::manage::delete_vm(&uuid, true).unwrap();
            r.unwrap_or_else(|e| panic!("ligar {}: {e}", os.label()));
            assert!(kept.is_empty(), "{kept:?}");
        }
    }
}
