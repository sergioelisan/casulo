//! Edits to a VM's persistent configuration (the inactive XML). Changes made
//! while the VM runs take effect at its next boot.

use virt::sys;

use crate::backend::with_conn;
use crate::xml;

/// Host CPU count and memory (KiB), to bound what a VM may ask for.
pub fn host_info() -> Result<(u32, u64), String> {
    with_conn(|conn| {
        let n = conn.node_info()?;
        Ok((n.cpus, n.memory))
    })
}

/// Reads the VM's config, lets `edit` rewrite it, and defines the result.
pub fn edit_config(uuid: &str, edit: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    let config = with_conn(|conn| conn.lookup_domain_by_uuid_string(uuid)?.xml_desc(sys::VIR_DOMAIN_XML_INACTIVE))?;
    let new = edit(&config)?;
    with_conn(|conn| conn.define_domain_xml(&new).map(|_| ()))
}

pub fn set_resources(uuid: &str, vcpus: u32, memory_kib: u64) -> Result<(), String> {
    if vcpus == 0 || memory_kib < 128 * 1024 {
        return Err("Use pelo menos 1 vCPU e 128 MiB de memória.".into());
    }
    edit_config(uuid, |x| apply_resources(x, vcpus, memory_kib))
}

/// Sets <vcpu>, <memory> and <currentMemory>, keeping a CPU <topology>
/// consistent with the new count.
pub fn apply_resources(config: &str, vcpus: u32, memory_kib: u64) -> Result<String, String> {
    let mut out = config.to_string();

    // Each edit re-parses, since byte ranges shift after a change.
    let replace_elem = |out: &mut String, name: &str, new: &dyn Fn(xml::Node) -> String| -> Result<bool, String> {
        let doc = xml::parse(out)?;
        let Some(node) = xml::child(doc.root_element(), name) else { return Ok(false) };
        let (range, text) = (node.range(), new(node));
        *out = xml::replace(out, range, &text);
        Ok(true)
    };

    let vcpu_tag = |n: xml::Node| {
        // Keep attributes like placement, drop `current` (it would cap the count).
        let attrs: String = n
            .attributes()
            .filter(|a| a.name() != "current")
            .map(|a| format!(" {}='{}'", a.name(), xml::escape(a.value())))
            .collect();
        format!("<vcpu{attrs}>{vcpus}</vcpu>")
    };
    if !replace_elem(&mut out, "vcpu", &vcpu_tag)? {
        return Err("A configuração da VM não tem <vcpu>.".into());
    }
    if !replace_elem(&mut out, "memory", &|_| format!("<memory unit='KiB'>{memory_kib}</memory>"))? {
        return Err("A configuração da VM não tem <memory>.".into());
    }
    replace_elem(&mut out, "currentMemory", &|_| format!("<currentMemory unit='KiB'>{memory_kib}</currentMemory>"))?;

    // <cpu><topology sockets cores threads/></cpu> must multiply to vcpus.
    let doc = xml::parse(&out)?;
    let topo = xml::child(doc.root_element(), "cpu").and_then(|c| xml::child(c, "topology"));
    if let Some(t) = topo {
        let threads: u32 = t.attribute("threads").and_then(|v| v.parse().ok()).unwrap_or(1);
        let threads = if threads > 0 && vcpus % threads == 0 { threads } else { 1 };
        let dies = if t.attribute("dies").is_some() { " dies='1'" } else { "" };
        let clusters = if t.attribute("clusters").is_some() { " clusters='1'" } else { "" };
        let new = format!("<topology sockets='1'{dies}{clusters} cores='{}' threads='{threads}'/>", vcpus / threads);
        let range = t.range();
        out = xml::replace(&out, range, &new);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<domain type='kvm'>\n  <name>x</name>\n  <memory unit='KiB'>2097152</memory>\n  \
        <currentMemory unit='KiB'>1048576</currentMemory>\n  <vcpu placement='static' current='1'>2</vcpu>\n  \
        <cpu mode='host-passthrough'>\n    <topology sockets='1' dies='1' cores='1' threads='2'/>\n  </cpu>\n</domain>";

    #[test]
    fn sets_resources_and_topology() {
        let out = apply_resources(XML, 4, 4194304).unwrap();
        assert!(out.contains("<vcpu placement='static'>4</vcpu>"));
        assert!(out.contains("<memory unit='KiB'>4194304</memory>"));
        assert!(out.contains("<currentMemory unit='KiB'>4194304</currentMemory>"));
        assert!(out.contains("<topology sockets='1' dies='1' cores='2' threads='2'/>"));
        // Odd count: threads drop to 1.
        let out = apply_resources(XML, 3, 4194304).unwrap();
        assert!(out.contains("cores='3' threads='1'"));
        assert!(out.contains("<name>x</name>"));
    }

    /// cargo test -- --ignored resources_on_libvirt
    #[test]
    #[ignore]
    fn resources_on_libvirt() {
        let xml = "<domain type='kvm'><name>casulo-teste-recursos</name><memory unit='MiB'>256</memory>\
                   <vcpu>1</vcpu><os><type arch='x86_64'>hvm</type></os></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let r = set_resources(&uuid, 2, 512 * 1024);
        let vm = crate::backend::list_vms().unwrap().into_iter().find(|v| v.uuid == uuid).unwrap();
        let _ = with_conn(|c| c.lookup_domain_by_uuid_string(&uuid)?.undefine());
        r.unwrap();
        assert_eq!((vm.config_vcpus, vm.config_memory_kib), (2, 512 * 1024));
    }

    #[test]
    fn without_topology() {
        let xml = "<domain><memory unit='GiB'>2</memory><vcpu>1</vcpu></domain>";
        let out = apply_resources(xml, 2, 1048576).unwrap();
        assert_eq!(out, "<domain><memory unit='KiB'>1048576</memory><vcpu>2</vcpu></domain>");
    }
}
