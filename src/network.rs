//! libvirt virtual networks: list, start/stop, autostart, create, delete.

use virt::network::Network;

use crate::backend::with_conn;
use crate::xml;

#[derive(Debug, Clone)]
pub struct NetInfo {
    pub name: String,
    pub active: bool,
    pub autostart: bool,
    pub persistent: bool,
    pub bridge: String,
    /// nat, route, open, bridge, isolated…
    pub mode: String,
    /// Host address and prefix length.
    pub ip: Option<(String, u8)>,
    pub dhcp: Option<(String, String)>,
    /// Names of the VMs with an interface on this network.
    pub vms: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetAction {
    Start,
    Stop,
    Autostart(bool),
    Delete,
}

impl NetInfo {
    pub fn mode_label(&self) -> &str {
        match self.mode.as_str() {
            "nat" => "NAT",
            "route" => "Roteada",
            "open" => "Aberta",
            "bridge" => "Bridge do host",
            "isolated" => "Isolada",
            other => other,
        }
    }
}

pub fn list() -> Result<Vec<NetInfo>, String> {
    with_conn(|conn| {
        // Who uses what, from every domain's interfaces.
        let mut users: Vec<(String, String)> = Vec::new();
        for dom in conn.list_all_domains(0)? {
            let name = dom.name()?;
            let x = dom.xml_desc(0).unwrap_or_default();
            if let Ok(doc) = xml::Document::parse(&x) {
                for iface in doc.descendants().filter(|n| n.has_tag_name("interface")) {
                    if iface.attribute("type") == Some("network") {
                        if let Some(net) = xml::child_attr(iface, "source", "network") {
                            users.push((net.to_string(), name.clone()));
                        }
                    }
                }
            }
        }

        let mut nets = Vec::new();
        for net in conn.list_all_networks(0)? {
            nets.push(describe(&net, &users)?);
        }
        nets.sort_by_key(|n| n.name.to_lowercase());
        Ok(nets)
    })
}

fn describe(net: &Network, users: &[(String, String)]) -> Result<NetInfo, virt::error::Error> {
    let name = net.name()?;
    let x = net.xml_desc(0)?;
    let mut info = NetInfo {
        active: net.is_active().unwrap_or(false),
        autostart: net.autostart().unwrap_or(false),
        persistent: net.is_persistent().unwrap_or(true),
        bridge: String::new(),
        mode: "isolated".into(),
        ip: None,
        dhcp: None,
        vms: users.iter().filter(|(n, _)| *n == name).map(|(_, v)| v.clone()).collect(),
        name,
    };
    if let Ok(doc) = xml::Document::parse(&x) {
        let root = doc.root_element();
        info.bridge = xml::child_attr(root, "bridge", "name").unwrap_or("").to_string();
        if let Some(fwd) = xml::child(root, "forward") {
            info.mode = fwd.attribute("mode").unwrap_or("nat").to_string();
        }
        info.ip = ip_of(root);
        if let Some(ip) = ipv4(root) {
            if let Some(range) = xml::child(ip, "dhcp").and_then(|d| xml::child(d, "range")) {
                info.dhcp = Some((
                    range.attribute("start").unwrap_or("").to_string(),
                    range.attribute("end").unwrap_or("").to_string(),
                ));
            }
        }
    }
    Ok(info)
}

fn ipv4<'a, 'i>(root: xml::Node<'a, 'i>) -> Option<xml::Node<'a, 'i>> {
    xml::children(root, "ip").find(|i| i.attribute("family").is_none_or(|f| f == "ipv4"))
}

fn ip_of(root: xml::Node) -> Option<(String, u8)> {
    let ip = ipv4(root)?;
    let prefix = match (ip.attribute("prefix"), ip.attribute("netmask")) {
        (Some(p), _) => p.parse().unwrap_or(24),
        (None, Some(m)) => mask_bits(m),
        _ => 24,
    };
    Some((ip.attribute("address")?.to_string(), prefix))
}

/// The host's IPv4 address and prefix length in a network's XML.
pub fn parse_ip(x: &str) -> Option<(String, u8)> {
    ip_of(xml::parse(x).ok()?.root_element())
}

fn mask_bits(mask: &str) -> u8 {
    mask.split('.').map(|o| o.parse::<u8>().map(|b| b.count_ones() as u8).unwrap_or(0)).sum()
}

pub fn perform(name: &str, action: NetAction) -> Result<(), String> {
    with_conn(|conn| {
        let net = conn.lookup_network_by_name(name)?;
        match action {
            NetAction::Start => net.create()?,
            NetAction::Stop => net.destroy()?,
            NetAction::Autostart(on) => net.set_autostart(on)?,
            NetAction::Delete => {
                if net.is_active()? {
                    net.destroy()?;
                }
                if net.is_persistent()? {
                    net.undefine()?;
                }
            }
        }
        Ok(())
    })
}

/// Parses "a.b.c.d/nn" into (host address = first usable, prefix).
pub fn parse_cidr(cidr: &str) -> Result<(std::net::Ipv4Addr, u8), String> {
    let bad = || format!("Faixa inválida: {cidr}. Use algo como 192.168.100.0/24");
    let (addr, prefix) = cidr.trim().split_once('/').ok_or_else(bad)?;
    let addr: std::net::Ipv4Addr = addr.parse().map_err(|_| bad())?;
    let prefix: u8 = prefix.parse().map_err(|_| bad())?;
    if !(8..=30).contains(&prefix) {
        return Err("O prefixo da faixa deve ficar entre /8 e /30.".into());
    }
    let mask = u32::MAX << (32 - prefix);
    Ok((std::net::Ipv4Addr::from(u32::from(addr) & mask), prefix))
}

/// The XML for a new network: NAT (VMs reach the internet) or isolated.
pub fn new_network_xml(name: &str, cidr: &str, nat: bool) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("Use só letras, números, - e _ no nome da rede.".into());
    }
    let (net, prefix) = parse_cidr(cidr)?;
    let base = u32::from(net);
    let size = 1u32 << (32 - prefix);
    let host = std::net::Ipv4Addr::from(base + 1);
    let start = std::net::Ipv4Addr::from(base + 2);
    let end = std::net::Ipv4Addr::from(base + size - 2);
    let mask = std::net::Ipv4Addr::from(u32::MAX << (32 - prefix));
    let forward = if nat { "<forward mode='nat'/>" } else { "" };
    Ok(format!(
        "<network><name>{}</name>{forward}<bridge stp='on' delay='0'/>\
         <ip address='{host}' netmask='{mask}'><dhcp><range start='{start}' end='{end}'/></dhcp></ip></network>",
        xml::escape(name)
    ))
}

pub fn create(name: &str, cidr: &str, nat: bool) -> Result<(), String> {
    let def = new_network_xml(name, cidr, nat)?;
    with_conn(|conn| {
        let net = conn.define_network_xml(&def)?;
        net.create()?;
        net.set_autostart(true)?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_network_xml() {
        let x = new_network_xml("lab", "10.20.30.77/24", true).unwrap();
        assert!(x.contains("<forward mode='nat'/>"));
        assert!(x.contains("address='10.20.30.1' netmask='255.255.255.0'"));
        assert!(x.contains("start='10.20.30.2' end='10.20.30.254'"));
        assert!(!new_network_xml("lab", "10.0.0.0/24", false).unwrap().contains("forward"));
        assert!(new_network_xml("a b", "10.0.0.0/24", true).is_err());
        assert!(new_network_xml("ok", "10.0.0.0/31", true).is_err());
        assert!(new_network_xml("ok", "nope", true).is_err());
    }

    /// cargo test -- --ignored networks_on_libvirt
    #[test]
    #[ignore]
    fn networks_on_libvirt() {
        const NAME: &str = "casulo-teste";
        let find = || list().unwrap().into_iter().find(|n| n.name == NAME);
        let _ = perform(NAME, NetAction::Delete);
        create(NAME, "10.250.250.0/24", false).unwrap();
        let n = find().unwrap();
        assert!(n.active && n.autostart && n.mode == "isolated");
        assert_eq!(n.ip, Some(("10.250.250.1".into(), 24)));
        perform(NAME, NetAction::Autostart(false)).unwrap();
        perform(NAME, NetAction::Stop).unwrap();
        let n = find().unwrap();
        assert!(!n.active && !n.autostart);
        perform(NAME, NetAction::Start).unwrap();
        perform(NAME, NetAction::Delete).unwrap();
        assert!(find().is_none());
    }

    #[test]
    fn parses_ip() {
        let x = "<network><name>default</name><ip family='ipv6' address='fd00::1' prefix='64'/>\
                 <ip address='192.168.122.1' netmask='255.255.255.0'><dhcp/></ip></network>";
        assert_eq!(parse_ip(x), Some(("192.168.122.1".into(), 24)));
    }

    #[test]
    fn mask_to_prefix() {
        assert_eq!(mask_bits("255.255.255.0"), 24);
        assert_eq!(mask_bits("255.255.0.0"), 16);
    }
}
