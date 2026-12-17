//! Whole-VM management: CD media, deleting, renaming, cloning and
//! snapshots.

use virt::connect::Connect;
use virt::domain::Domain;
use virt::storage_pool::StoragePool;
use virt::storage_vol::StorageVol;
use virt::sys;

use crate::backend::with_conn;
use crate::hardware::Applied;
use crate::xml;

fn config_xml(dom: &Domain) -> Result<String, virt::error::Error> {
    dom.xml_desc(sys::VIR_DOMAIN_XML_INACTIVE)
}

// --- CD/DVD media ----------------------------------------------------------

/// The cdrom element `device_xml` with `iso` inserted (or ejected: None).
pub fn with_media(device_xml: &str, iso: Option<&str>) -> Result<String, String> {
    let doc = xml::parse(device_xml)?;
    let disk = doc.root_element();
    let mut out = match xml::child(disk, "source") {
        Some(src) => xml::replace(device_xml, src.range(), ""),
        None => device_xml.to_string(),
    };
    if let Some(path) = iso {
        let doc = xml::parse(&out)?;
        out = xml::append_child(&out, doc.root_element(), &format!("<source file='{}'/>", xml::escape(path)))?;
    }
    Ok(out)
}

/// Inserts or ejects the disc of a CD/DVD drive.
pub fn set_media(uuid: &str, device_xml: &str, iso: Option<&str>) -> Result<Applied, String> {
    let new = with_media(device_xml, iso)?;
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        let (live, config) = (sys::VIR_DOMAIN_AFFECT_LIVE, sys::VIR_DOMAIN_AFFECT_CONFIG);
        if dom.is_active()? {
            if dom.update_device_flags(&new, live | config).is_ok() {
                return Ok(Applied::Now);
            }
            dom.update_device_flags(&new, config)?;
            return Ok(Applied::NextBoot);
        }
        dom.update_device_flags(&new, config).map(|_| Applied::Now)
    })
}

// --- Disks of a VM ---------------------------------------------------------

/// Image files of the VM's hard disks (not CD/DVD media).
pub fn disk_files(config: &str) -> Vec<String> {
    let Ok(doc) = xml::parse(config) else { return Vec::new() };
    doc.descendants()
        .filter(|n| n.has_tag_name("disk") && n.attribute("device") == Some("disk"))
        .filter_map(|n| xml::child_attr(n, "source", "file").map(String::from))
        .collect()
}

/// (path, bytes on disk) of each hard disk, for the delete dialog.
pub fn disks_of(uuid: &str) -> Result<Vec<(String, u64)>, String> {
    let config = with_conn(|conn| config_xml(&conn.lookup_domain_by_uuid_string(uuid)?))?;
    Ok(disk_files(&config)
        .into_iter()
        .map(|p| {
            let size = std::fs::metadata(&p).map(|m| std::os::unix::fs::MetadataExt::blocks(&m) * 512).unwrap_or(0);
            (p, size)
        })
        .collect())
}

/// Other VMs using `path`, so it is never deleted from under them.
fn users_of(conn: &Connect, path: &str, except: &str) -> Vec<String> {
    let mut out = Vec::new();
    for d in conn.list_all_domains(0).unwrap_or_default() {
        if d.uuid_string().ok().as_deref() == Some(except) {
            continue;
        }
        if config_xml(&d).is_ok_and(|x| disk_files(&x).iter().any(|f| f == path)) {
            out.push(d.name().unwrap_or_default());
        }
    }
    out
}

fn delete_file(conn: &Connect, path: &str) -> Result<(), String> {
    match conn.lookup_storage_vol_by_path(path) {
        Ok(vol) => vol.delete(0).map_err(|e| e.message().to_string()),
        Err(_) => std::fs::remove_file(path).map_err(|e| e.to_string()),
    }
}

/// Deletes a VM (powering it off first). With `delete_disks`, its hard disk
/// images go too, except ones another VM uses. Returns what was kept and why.
pub fn delete_vm(uuid: &str, delete_disks: bool) -> Result<Vec<String>, String> {
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        let files = disk_files(&config_xml(&dom)?);
        if dom.is_active()? {
            dom.destroy()?;
        }
        let flags = sys::VIR_DOMAIN_UNDEFINE_MANAGED_SAVE
            | sys::VIR_DOMAIN_UNDEFINE_SNAPSHOTS_METADATA
            | sys::VIR_DOMAIN_UNDEFINE_NVRAM
            | sys::VIR_DOMAIN_UNDEFINE_CHECKPOINTS_METADATA;
        if dom.undefine_flags(flags).is_err() {
            dom.undefine()?;
        }
        let mut kept = Vec::new();
        if delete_disks {
            for f in files {
                let users = users_of(conn, &f, uuid);
                if !users.is_empty() {
                    kept.push(format!("{f} (usado por {})", users.join(", ")));
                } else if let Err(e) = delete_file(conn, &f) {
                    kept.push(format!("{f} ({e})"));
                }
            }
        }
        Ok(kept)
    })
}

// --- Rename and clone ------------------------------------------------------

fn check_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.len() > 64 {
        return Err("Nome inválido.".into());
    }
    Ok(name)
}

pub fn rename(uuid: &str, new_name: &str) -> Result<(), String> {
    let new_name = check_name(new_name)?.to_string();
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        dom.rename(&new_name, 0)
    })
}

/// The pool whose directory holds `path`.
fn pool_of(conn: &Connect, path: &str) -> Option<StoragePool> {
    let dir = std::path::Path::new(path).parent()?.to_str()?.to_string();
    conn.list_all_storage_pools(0).ok()?.into_iter().find(|p| {
        p.xml_desc(0).ok().and_then(|x| {
            let doc = xml::parse(&x).ok()?;
            let target = xml::child(doc.root_element(), "target")?;
            Some(xml::text(xml::child(target, "path")?) == dir)
        }) == Some(true)
    })
}

/// A file name for a copy of `src` belonging to `vm`, free in `dir`.
fn copy_name(src: &str, vm: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let ext = std::path::Path::new(src).extension().and_then(|e| e.to_str()).unwrap_or("qcow2");
    let base: String = vm.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    (1..)
        .map(|n| if n == 1 { format!("{base}.{ext}") } else { format!("{base}-{n}.{ext}") })
        .find(|n| !taken(n))
        .expect("a free name exists")
}

/// The clone's XML: new name, no UUID or MACs (libvirt makes new ones),
/// disks pointing at their copies, a fresh NVRAM file.
pub fn clone_xml(config: &str, name: &str, disk_map: &[(String, String)]) -> Result<String, String> {
    let mut out = config.to_string();
    let edit = |out: &mut String, f: &dyn Fn(&xml::Document, &str) -> Option<(std::ops::Range<usize>, String)>| -> Result<bool, String> {
        let doc = xml::parse(out)?;
        match f(&doc, out) {
            Some((range, with)) => {
                *out = xml::replace(out, range, &with);
                Ok(true)
            }
            None => Ok(false),
        }
    };
    edit(&mut out, &|d, _| {
        xml::child(d.root_element(), "name").map(|n| (n.range(), format!("<name>{}</name>", xml::escape(name))))
    })?;
    edit(&mut out, &|d, _| xml::child(d.root_element(), "uuid").map(|n| (n.range(), String::new())))?;
    // Every MAC address, one at a time (ranges shift after each edit).
    while edit(&mut out, &|d, _| {
        d.descendants().find(|n| n.has_tag_name("mac") && n.parent().is_some_and(|p| p.has_tag_name("interface"))).map(|n| (n.range(), String::new()))
    })? {}
    for (from, to) in disk_map {
        edit(&mut out, &|d, _| {
            d.descendants()
                .find(|n| n.has_tag_name("source") && n.attribute("file") == Some(from.as_str()) && n.parent().is_some_and(|p| p.attribute("device") == Some("disk")))
                .map(|n| (n.range(), format!("<source file='{}'/>", xml::escape(to))))
        })?;
    }
    // UEFI variables: let libvirt create a new file from the template.
    edit(&mut out, &|d, x| {
        let n = d.descendants().find(|n| n.has_tag_name("nvram"))?;
        let r = n.range();
        let tag = &x[r.clone()];
        let open_end = tag.find('>')?;
        let open = tag[..open_end].trim_end_matches('/');
        Some((r, format!("{open}/>")))
    })?;
    Ok(out)
}

/// Copies a powered-off VM: disks are fully copied (through libvirt when
/// they live in a storage pool).
pub fn clone_vm(uuid: &str, new_name: &str) -> Result<(), String> {
    let new_name = check_name(new_name)?.to_string();
    let (active, config) = with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        Ok((dom.is_active()?, config_xml(&dom)?))
    })?;
    if active {
        return Err("Desligue a VM antes de clonar.".into());
    }
    let mut map = Vec::new();
    for src in disk_files(&config) {
        map.push((src.clone(), copy_disk(&src, &new_name)?));
    }
    let new_xml = clone_xml(&config, &new_name, &map)?;
    with_conn(|conn| conn.define_domain_xml(&new_xml).map(|_| ()))
}

/// Copies one disk image for the VM `vm`, returning the copy's path.
fn copy_disk(src: &str, vm: &str) -> Result<String, String> {
    let in_pool = with_conn(|conn| {
        let (Some(pool), Ok(vol)) = (pool_of(conn, src), conn.lookup_storage_vol_by_path(src)) else {
            return Ok(None);
        };
        let names = pool.list_volumes().unwrap_or_default();
        let name = copy_name(src, vm, &|n| names.iter().any(|x| x == n));
        let format = if src.ends_with(".qcow2") { "qcow2" } else { "raw" };
        let capacity = vol.info()?.capacity;
        let new = StorageVol::create_xml_from(
            &pool,
            &format!(
                "<volume><name>{}</name><capacity>{capacity}</capacity><target><format type='{format}'/></target></volume>",
                xml::escape(&name)
            ),
            &vol,
            0,
        )?;
        Ok(Some(new.path()?))
    })?;
    if let Some(path) = in_pool {
        return Ok(path);
    }
    let dir = std::path::Path::new(src).parent().ok_or("caminho de disco inválido")?;
    let name = copy_name(src, vm, &|n| dir.join(n).exists());
    let to = dir.join(name);
    std::fs::copy(src, &to).map_err(|e| format!("Falha ao copiar {src}: {e}"))?;
    Ok(to.to_string_lossy().to_string())
}

// --- Snapshots ---------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub name: String,
    pub description: String,
    /// Unix time.
    pub created: i64,
    /// The VM state saved: "running" includes memory.
    pub state: String,
    pub current: bool,
}

pub fn snapshots(uuid: &str) -> Result<Vec<Snapshot>, String> {
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        let mut out = Vec::new();
        for s in dom.list_all_snapshots(0)? {
            let x = s.xml_desc(0)?;
            let Ok(doc) = xml::parse(&x) else { continue };
            let root = doc.root_element();
            let get = |n: &str| xml::child(root, n).map(xml::text).unwrap_or("").to_string();
            out.push(Snapshot {
                name: s.name()?,
                description: get("description"),
                created: get("creationTime").parse().unwrap_or(0),
                state: get("state"),
                current: s.is_current(0).unwrap_or(false),
            });
        }
        out.sort_by_key(|s| std::cmp::Reverse(s.created));
        Ok(out)
    })
}

pub fn create_snapshot(uuid: &str, name: &str, description: &str) -> Result<(), String> {
    let name = check_name(name)?.to_string();
    let x = format!(
        "<domainsnapshot><name>{}</name><description>{}</description></domainsnapshot>",
        xml::escape(&name),
        xml::escape(description.trim())
    );
    with_conn(|conn| conn.lookup_domain_by_uuid_string(uuid)?.create_snapshot_xml(&x, 0).map(|_| ()))
}

pub fn revert_snapshot(uuid: &str, name: &str) -> Result<(), String> {
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        Domain::lookup_snapshot_by_name(&dom, name, 0)?.revert(0)
    })
}

pub fn delete_snapshot(uuid: &str, name: &str) -> Result<(), String> {
    with_conn(|conn| {
        let dom = conn.lookup_domain_by_uuid_string(uuid)?;
        Domain::lookup_snapshot_by_name(&dom, name, 0)?.delete(0)
    })
}

// --- XML ---------------------------------------------------------------------

pub fn config_of(uuid: &str) -> Result<String, String> {
    with_conn(|conn| config_xml(&conn.lookup_domain_by_uuid_string(uuid)?))
}

/// Saves an edited config. libvirt validates it and keeps the UUID.
pub fn save_config(xml: &str) -> Result<(), String> {
    xml::parse(xml)?;
    with_conn(|conn| conn.define_domain_xml(xml).map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_media() {
        let cd = "<disk type='file' device='cdrom'><driver name='qemu' type='raw'/><target dev='sdb' bus='sata'/><readonly/></disk>";
        let with = with_media(cd, Some("/iso/w&10.iso")).unwrap();
        assert!(with.contains("<source file='/iso/w&amp;10.iso'/>"));
        let other = with_media(&with, Some("/iso/b.iso")).unwrap();
        assert!(other.contains("/iso/b.iso") && !other.contains("w&amp;10"));
        let ejected = with_media(&other, None).unwrap();
        assert!(!ejected.contains("<source"));
    }

    #[test]
    fn builds_clone_xml() {
        let x = "<domain><name>Win10</name><uuid>abc</uuid><os><nvram template='/t.fd'>/var/nvram/Win10_VARS.fd</nvram></os><devices>\
                 <disk type='file' device='disk'><source file='/vm/Win10.qcow2'/><target dev='sda'/></disk>\
                 <disk type='file' device='cdrom'><source file='/iso/x.iso'/><target dev='sdb'/></disk>\
                 <interface type='network'><mac address='52:54:00:00:00:01'/><source network='default'/></interface>\
                 <interface type='network'><mac address='52:54:00:00:00:02'/><source network='default'/></interface>\
                 </devices></domain>";
        let out = clone_xml(x, "Copia", &[("/vm/Win10.qcow2".into(), "/vm/Copia.qcow2".into())]).unwrap();
        assert!(out.contains("<name>Copia</name>"));
        assert!(!out.contains("<uuid>") && !out.contains("<mac"));
        assert!(out.contains("/vm/Copia.qcow2") && out.contains("/iso/x.iso"));
        assert!(out.contains("<nvram template='/t.fd'/>"));
    }

    #[test]
    fn names_copies() {
        assert_eq!(copy_name("/vm/a.qcow2", "Win 10", &|n| n == "Win_10.qcow2"), "Win_10-2.qcow2");
    }

    /// A snapshot of a running VM (with memory), reverted while running.
    /// cargo test -- --ignored running_snapshot_on_libvirt
    #[test]
    #[ignore]
    fn running_snapshot_on_libvirt() {
        use crate::hardware::{self, NewDevice};
        let xml = "<domain type='kvm'><name>casulo-teste-snap</name><memory unit='MiB'>128</memory><vcpu>1</vcpu>\
                   <os><type arch='x86_64' machine='q35'>hvm</type></os><devices/></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let r = std::panic::catch_unwind(|| {
            hardware::add(&uuid, NewDevice::NewDisk { pool: "default".into(), size_gib: 1, virtio: true }).unwrap();
            crate::backend::perform(&uuid, crate::backend::Action::Start).unwrap();
            create_snapshot(&uuid, "ligada", "").unwrap();
            let s = snapshots(&uuid).unwrap();
            eprintln!("{s:?}");
            assert_eq!(s[0].state, "running");
            revert_snapshot(&uuid, "ligada").unwrap();
            delete_snapshot(&uuid, "ligada").unwrap();
        });
        let _ = delete_vm(&uuid, true);
        r.unwrap();
    }

    /// Clone, rename, snapshots and delete on throwaway VMs with a real disk.
    /// cargo test -- --ignored manage_on_libvirt
    #[test]
    #[ignore]
    fn manage_on_libvirt() {
        use crate::hardware::{self, NewDevice};
        let xml = "<domain type='kvm'><name>casulo-teste-gerencia</name><memory unit='MiB'>128</memory><vcpu>1</vcpu>\
                   <os><type arch='x86_64' machine='q35'>hvm</type></os><devices/></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let r = std::panic::catch_unwind(|| {
            hardware::add(&uuid, NewDevice::NewDisk { pool: "default".into(), size_gib: 1, virtio: true }).unwrap();
            hardware::add(&uuid, NewDevice::Cdrom { iso: None }).unwrap();

            // Media: insert a (fake) ISO in the drive, then eject.
            let cd = crate::backend::list_vms().unwrap().into_iter().find(|v| v.uuid == uuid).unwrap()
                .hardware.into_iter().find(|d| d.kind == hardware::DevKind::Cdrom).unwrap();
            let iso = std::env::temp_dir().join("casulo-teste.iso");
            std::fs::write(&iso, vec![0u8; 2048]).unwrap();
            set_media(&uuid, &cd.xml, Some(iso.to_str().unwrap())).unwrap();
            assert!(config_of(&uuid).unwrap().contains("casulo-teste.iso"));
            let cd = crate::backend::list_vms().unwrap().into_iter().find(|v| v.uuid == uuid).unwrap()
                .hardware.into_iter().find(|d| d.kind == hardware::DevKind::Cdrom).unwrap();
            set_media(&uuid, &cd.xml, None).unwrap();
            assert!(!config_of(&uuid).unwrap().contains("casulo-teste.iso"));

            // Snapshots of the powered-off VM.
            create_snapshot(&uuid, "um", "primeiro").unwrap();
            create_snapshot(&uuid, "dois", "").unwrap();
            let s = snapshots(&uuid).unwrap();
            assert_eq!(s.len(), 2);
            assert!(s.iter().any(|x| x.name == "dois" && x.current));
            revert_snapshot(&uuid, "um").unwrap();
            delete_snapshot(&uuid, "dois").unwrap();
            assert_eq!(snapshots(&uuid).unwrap().len(), 1);

            rename(&uuid, "casulo-teste-gerencia2").unwrap();
            clone_vm(&uuid, "casulo-teste-clone").unwrap();
            let clone = crate::backend::list_vms().unwrap().into_iter().find(|v| v.name == "casulo-teste-clone").unwrap();
            let cfiles = disk_files(&config_of(&clone.uuid).unwrap());
            let ofiles = disk_files(&config_of(&uuid).unwrap());
            assert_eq!(cfiles.len(), 1);
            assert_ne!(cfiles, ofiles);
            assert!(delete_vm(&clone.uuid, true).unwrap().is_empty());
            assert!(!std::path::Path::new(&cfiles[0]).exists() || with_conn(|c| c.lookup_storage_vol_by_path(&cfiles[0])).is_err());
        });
        let _ = delete_vm(&uuid, true);
        r.unwrap();
    }
}
