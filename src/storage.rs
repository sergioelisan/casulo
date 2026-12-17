//! Storage pools and their volumes.

use virt::storage_vol::StorageVol;

use crate::backend::with_conn;
use crate::xml;

#[derive(Debug, Clone)]
pub struct Volume {
    pub name: String,
    pub path: String,
    pub capacity: u64,
    pub allocation: u64,
    /// VMs whose config uses this file.
    pub used_by: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PoolInfo {
    pub name: String,
    pub path: String,
    pub active: bool,
    pub autostart: bool,
    pub capacity: u64,
    pub allocation: u64,
    pub available: u64,
    pub volumes: Vec<Volume>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolAction {
    Start,
    Stop,
    Autostart(bool),
    Refresh,
}

pub fn list() -> Result<Vec<PoolInfo>, String> {
    with_conn(|conn| {
        // Every file any VM uses (disks and CD media).
        let mut users: Vec<(String, String)> = Vec::new();
        for d in conn.list_all_domains(0)? {
            let name = d.name()?;
            let x = d.xml_desc(virt::sys::VIR_DOMAIN_XML_INACTIVE).unwrap_or_default();
            if let Ok(doc) = xml::parse(&x) {
                for s in doc.descendants().filter(|n| n.has_tag_name("source")) {
                    if let Some(f) = s.attribute("file") {
                        users.push((f.to_string(), name.clone()));
                    }
                }
            }
        }

        let mut out = Vec::new();
        for pool in conn.list_all_storage_pools(0)? {
            let x = pool.xml_desc(0)?;
            let doc = xml::parse(&x).ok();
            let root = doc.as_ref().map(|d| d.root_element());
            let path = root
                .and_then(|r| xml::child(r, "target"))
                .and_then(|t| xml::child(t, "path"))
                .map(xml::text)
                .unwrap_or("")
                .to_string();
            let active = pool.is_active().unwrap_or(false);
            let info = pool.info()?;
            let mut volumes = Vec::new();
            if active {
                let _ = pool.refresh(0);
                for v in pool.list_all_volumes(0).unwrap_or_default() {
                    let p = v.path().unwrap_or_default();
                    let i = v.info()?;
                    volumes.push(Volume {
                        name: v.name()?,
                        used_by: users.iter().filter(|(f, _)| *f == p).map(|(_, n)| n.clone()).collect(),
                        path: p,
                        capacity: i.capacity,
                        allocation: i.allocation,
                    });
                }
            }
            volumes.sort_by_key(|v| v.name.to_lowercase());
            out.push(PoolInfo {
                name: pool.name()?,
                path,
                active,
                autostart: pool.autostart().unwrap_or(false),
                capacity: info.capacity,
                allocation: info.allocation,
                available: info.available,
                volumes,
            });
        }
        out.sort_by_key(|p| p.name.to_lowercase());
        Ok(out)
    })
}

pub fn pool_action(name: &str, a: PoolAction) -> Result<(), String> {
    with_conn(|conn| {
        let p = conn.lookup_storage_pool_by_name(name)?;
        match a {
            PoolAction::Start => p.create(0),
            PoolAction::Stop => p.destroy(),
            PoolAction::Autostart(on) => p.set_autostart(on),
            PoolAction::Refresh => p.refresh(0),
        }
    })
}

pub fn create_volume(pool: &str, name: &str, size_gib: u64) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') {
        return Err("Nome de arquivo inválido.".into());
    }
    let name = if name.contains('.') { name.to_string() } else { format!("{name}.qcow2") };
    let format = if name.ends_with(".qcow2") { "qcow2" } else { "raw" };
    with_conn(|conn| {
        let p = conn.lookup_storage_pool_by_name(pool)?;
        StorageVol::create_xml(
            &p,
            &format!(
                "<volume><name>{}</name><capacity unit='GiB'>{size_gib}</capacity><target><format type='{format}'/></target></volume>",
                xml::escape(&name)
            ),
            0,
        )
        .map(|_| ())
    })
}

pub fn delete_volume(path: &str) -> Result<(), String> {
    with_conn(|conn| conn.lookup_storage_vol_by_path(path)?.delete(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// cargo test -- --ignored storage_on_libvirt
    #[test]
    #[ignore]
    fn storage_on_libvirt() {
        create_volume("default", "casulo-teste-vol", 1).unwrap();
        let pools = list().unwrap();
        let def = pools.iter().find(|p| p.name == "default").unwrap();
        let v = def.volumes.iter().find(|v| v.name == "casulo-teste-vol.qcow2").unwrap();
        assert_eq!(v.capacity, 1 << 30);
        assert!(v.used_by.is_empty());
        delete_volume(&v.path).unwrap();
        assert!(!list().unwrap().iter().any(|p| p.volumes.iter().any(|v| v.name == "casulo-teste-vol.qcow2")));
        // The user's VMs show up as users of their disks.
        let all: Vec<_> = pools.iter().flat_map(|p| p.volumes.iter()).filter(|v| !v.used_by.is_empty()).collect();
        eprintln!("{:?}", all.iter().map(|v| (&v.name, &v.used_by)).collect::<Vec<_>>());
    }
}
