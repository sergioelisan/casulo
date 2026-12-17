//! Shared folders over Samba "usershares": `net usershare` creates shares
//! without root once the user is in the `sambashare` group. The guests reach
//! them at \\<host ip on the libvirt network>\<name> with the user's Samba
//! password, so files they write belong to the user.
//!
//! A one-time setup, run as root through pkexec, enables usershares,
//! limits smbd to localhost and the VM network, adds the user to
//! `sambashare` and sets their Samba password.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Comment stamped on our shares, so we never touch anyone else's.
const MARK: &str = "Casulo";
const GROUP: &str = "sambashare";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    /// Setup still needed; the reason is shown to the user.
    NeedsSetup(String),
    Ready,
}

#[derive(Debug, Clone)]
pub struct SmbShare {
    pub name: String,
    pub path: String,
    pub read_only: bool,
}

/// Each piece of the host setup, for the wizard's checklist.
#[derive(Debug, Clone, Default)]
pub struct Checks {
    pub installed: bool,
    pub running: bool,
    pub usershares: bool,
    /// The `hosts allow` value; empty means open to the whole LAN.
    pub hosts_allow: String,
    pub in_group: bool,
    /// Whether this session can use the group: it has it already, or `sg`
    /// exists to borrow it. Otherwise it takes a new login.
    pub group_active: bool,
    pub password: bool,
}

impl Checks {
    pub fn ready(&self) -> bool {
        self.problem().is_none()
    }

    /// The first thing still missing, phrased for the user.
    pub fn problem(&self) -> Option<&'static str> {
        Some(if !self.installed {
            "o Samba não está instalado"
        } else if !self.usershares {
            "os compartilhamentos de usuário do Samba estão desligados"
        } else if self.hosts_allow.is_empty() {
            "o Samba aceita conexões de toda a rede local"
        } else if !self.in_group {
            "seu usuário não está no grupo sambashare"
        } else if !self.group_active {
            "o grupo sambashare só vale depois de reiniciar o computador"
        } else if !self.password {
            "falta definir a senha do Samba"
        } else if !self.running {
            "o serviço do Samba (smbd) está parado"
        } else {
            return None;
        })
    }
}

#[derive(Debug, Clone)]
pub struct Samba {
    pub status: Status,
    pub checks: Checks,
    pub shares: Vec<SmbShare>,
}

pub fn user() -> String {
    std::env::var("USER").unwrap_or_else(|_| "root".into())
}

pub fn load() -> Result<Samba, String> {
    let checks = checks();
    let status = match checks.problem() {
        None => Status::Ready,
        Some(_) if !checks.installed => Status::NotInstalled,
        Some(why) => Status::NeedsSetup(why.into()),
    };
    let shares = if status == Status::Ready { list()? } else { Vec::new() };
    Ok(Samba { status, checks, shares })
}

fn checks() -> Checks {
    if !Path::new("/usr/sbin/smbd").exists() {
        return Checks::default();
    }
    Checks {
        installed: true,
        running: Command::new("systemctl")
            .args(["is-active", "--quiet", "smbd"])
            .status()
            .is_ok_and(|s| s.success()),
        usershares: param("usershare max shares").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) > 0,
        hosts_allow: param("hosts allow").unwrap_or_default(),
        in_group: in_group_db(),
        group_active: in_group_now() || has_sg(),
        password: marker().is_some_and(|m| m.exists()),
    }
}

/// Installs Samba through pkexec + apt.
pub fn install() -> Result<(), String> {
    let out = Command::new("pkexec")
        .args(["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "install", "-y", "samba"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Falha ao executar o pkexec: {e}"))?;
    pkexec_result(&out, "A instalação do Samba falhou")
}

fn pkexec_result(out: &Output, what: &str) -> Result<(), String> {
    match out.status.code() {
        Some(0) => Ok(()),
        // pkexec: 126 = dialog dismissed, 127 = not authorized.
        Some(126 | 127) => Err("Operação cancelada: a senha de administrador não foi confirmada.".into()),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr);
            let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            Err(format!("{what}: {last}"))
        }
    }
}

/// A global smb.conf parameter, as smbd sees it.
fn param(name: &str) -> Option<String> {
    let out = Command::new("testparm")
        .args(["-s", "--parameter-name", name])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Membership as recorded in /etc/group (takes effect without re-login via sg).
fn in_group_db() -> bool {
    Command::new("getent")
        .args(["group", GROUP])
        .output()
        .ok()
        .map(|o| {
            let line = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let members = line.rsplit(':').next().unwrap_or("");
            members.split(',').any(|m| m == user())
        })
        .unwrap_or(false)
}

/// Whether this process already carries the group (false until re-login).
fn in_group_now() -> bool {
    Command::new("id")
        .arg("-Gn")
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|g| g == GROUP))
}

fn has_sg() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("sg").is_file()))
}

fn marker() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("casulo").join("samba-ready"))
}

/// Runs `net usershare …`, through `sg` when the group is not active yet.
fn net(args: &[&str]) -> Result<String, String> {
    let out: Output = if in_group_now() {
        Command::new("net").arg("usershare").args(args).output()
    } else if !has_sg() {
        return Err("O grupo sambashare só passa a valer depois de reiniciar o computador (no GNOME, \
                    sair e entrar na sessão não basta). Depois disso, as pastas compartilhadas funcionam."
            .into());
    } else {
        let cmd = std::iter::once("net usershare".to_string())
            .chain(args.iter().map(|a| quote(a)))
            .collect::<Vec<_>>()
            .join(" ");
        Command::new("sg").args([GROUP, "-c", &cmd]).output()
    }
    .map_err(|e| format!("Falha ao executar o net do Samba: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = format!("{} {}", stdout.trim(), err.trim());
        Err(format!("Samba: {}", msg.trim()))
    }
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn list() -> Result<Vec<SmbShare>, String> {
    Ok(parse_info(&net(&["info"])?)
        .into_iter()
        .filter(|i| i.comment == MARK)
        .map(|i| SmbShare {
            // usershare_acl=DOMAIN\user:R, → read-only for us.
            read_only: !i.acl.split(',').any(|e| e.ends_with(":F")),
            name: i.name,
            path: i.path,
        })
        .collect())
}

struct Info {
    name: String,
    comment: String,
    path: String,
    acl: String,
}

/// Every share in `net usershare info` output.
fn parse_info(out: &str) -> Vec<Info> {
    let mut shares = Vec::new();
    for block in out.split('[').skip(1) {
        let Some((name, body)) = block.split_once(']') else { continue };
        let field = |key: &str| {
            body.lines()
                .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
                .unwrap_or("")
                .to_string()
        };
        shares.push(Info {
            name: name.to_string(),
            comment: field("comment"),
            path: field("path"),
            acl: field("usershare_acl"),
        });
    }
    shares
}

pub fn add(dir: &str) -> Result<(), String> {
    let meta = std::fs::metadata(dir).map_err(|e| format!("{dir}: {e}"))?;
    if !meta.is_dir() {
        return Err(format!("{dir} não é uma pasta"));
    }
    let taken: Vec<String> = parse_info(&net(&["info"])?).into_iter().map(|s| s.name).collect();
    let name = unique_name(dir, &taken);
    put(&name, dir, false)
}

/// Creates or replaces a share (adding an existing name rewrites it).
fn put(name: &str, dir: &str, read_only: bool) -> Result<(), String> {
    let acl = format!("{}:{}", user(), if read_only { "R" } else { "F" });
    net(&["add", name, dir, MARK, &acl, "guest_ok=n"]).map(|_| ())
}

pub fn set_read_only(name: &str, read_only: bool) -> Result<(), String> {
    let info = parse_info(&net(&["info", name])?);
    let share = info.iter().find(|i| i.name == name && i.comment == MARK).ok_or("Compartilhamento não encontrado.")?;
    put(name, &share.path.clone(), read_only)
}

/// Whether a `hosts allow` value admits `ip` (entries like 10.0.0.0/24,
/// 127., or plain addresses).
pub fn allows(hosts_allow: &str, ip: &str) -> bool {
    let Ok(addr) = ip.parse::<std::net::Ipv4Addr>() else { return false };
    hosts_allow.split([' ', ',', '\t']).filter(|e| !e.is_empty()).any(|e| {
        if let Some((net, prefix)) = e.split_once('/') {
            let (Ok(net), Ok(p)) = (net.parse::<std::net::Ipv4Addr>(), prefix.parse::<u8>()) else { return false };
            let mask = if p == 0 { 0 } else { u32::MAX << (32 - p.min(32)) };
            u32::from(addr) & mask == u32::from(net) & mask
        } else if e.ends_with('.') {
            ip.starts_with(e)
        } else {
            e == ip
        }
    })
}

pub fn remove(name: &str) -> Result<(), String> {
    net(&["delete", name]).map(|_| ())
}

/// A share name from the folder's name, unique (ignoring case) among `taken`.
fn unique_name(dir: &str, taken: &[String]) -> String {
    let base: String = dir
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(40)
        .collect();
    let base = if base.trim_matches('_').is_empty() { "pasta".to_string() } else { base };
    let used = |n: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    let mut name = base.clone();
    let mut n = 2;
    while used(&name) {
        name = format!("{base}{n}");
        n += 1;
    }
    name
}

/// "192.168.122.1", 24 -> "192.168.122.0/24".
pub fn subnet(ip: &str, prefix: u8) -> Option<String> {
    let addr: std::net::Ipv4Addr = ip.parse().ok()?;
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix.min(32)) };
    let net = std::net::Ipv4Addr::from(u32::from(addr) & mask);
    Some(format!("{net}/{prefix}"))
}

const SETUP: &str = r#"set -eu
user="$1"; subnet="$2"
IFS= read -r pw
conf=/etc/samba/smb.conf
[ -f "$conf.casulo.bak" ] || cp -p "$conf" "$conf.casulo.bak"
tmp=$(mktemp)
cp -p "$conf" "$tmp"
set_global() {
  if grep -Eq "^[[:space:]]*$1[[:space:]]*=" "$tmp"; then
    sed -i -E "s|^[[:space:]]*$1[[:space:]]*=.*|   $1 = $2|" "$tmp"
  else
    sed -i "/^\[global\]/a\\   $1 = $2" "$tmp"
  fi
}
set_global "usershare max shares" 100
set_global "hosts allow" "127.0.0.1 ::1 $subnet"
if ! testparm -s "$tmp" >/dev/null 2>&1; then
  rm -f "$tmp"; echo "a configuração gerada do Samba é inválida" >&2; exit 1
fi
cat "$tmp" > "$conf"; rm -f "$tmp"
usermod -aG sambashare "$user"
printf '%s\n%s\n' "$pw" "$pw" | smbpasswd -s -a "$user" >/dev/null
smbpasswd -e "$user" >/dev/null
systemctl restart smbd
"#;

/// The one-time root setup, through pkexec (graphical admin prompt).
pub fn setup(password: &str, subnet: &str) -> Result<(), String> {
    use std::io::Write;
    if password.is_empty() {
        return Err("Escolha uma senha para as VMs acessarem as pastas.".into());
    }
    let mut child = Command::new("pkexec")
        .args(["/bin/sh", "-c", SETUP, "casulo-samba", &user(), subnet])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Falha ao executar o pkexec: {e}"))?;
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(format!("{password}\n").as_bytes())
        .map_err(|e| format!("Falha ao enviar a senha: {e}"))?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    pkexec_result(&out, "A configuração do Samba falhou")?;
    if let Some(m) = marker() {
        if let Some(dir) = m.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(m, "");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usershare_info() {
        let out = "[docs]\npath=/home/u/Docs\ncomment=Casulo\nusershare_acl=Everyone:F,\nguest_ok=n\n\
                   [outro]\npath=/srv/x\ncomment=\nusershare_acl=Everyone:R,\nguest_ok=y\n";
        let s = parse_info(out);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].name.as_str(), s[0].comment.as_str(), s[0].path.as_str()), ("docs", "Casulo", "/home/u/Docs"));
        assert_eq!(s[0].acl, "Everyone:F,");
        assert_eq!(s[1].comment, "");
    }

    /// Creates, toggles and removes a share of a temp folder.
    /// cargo test -- --ignored shares_on_samba
    #[test]
    #[ignore]
    fn shares_on_samba() {
        let dir = std::env::temp_dir().join("casulo-teste-share");
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.to_str().unwrap().to_string();
        add(&dir).unwrap();
        let find = || list().unwrap().into_iter().find(|s| s.path == dir);
        let s = find().unwrap();
        assert!(!s.read_only);
        set_read_only(&s.name, true).unwrap();
        assert!(find().unwrap().read_only);
        remove(&s.name).unwrap();
        assert!(find().is_none());
    }

    #[test]
    fn checks_hosts_allow() {
        let h = "127.0.0.1 ::1 192.168.122.0/24 10.1.";
        assert!(allows(h, "192.168.122.1"));
        assert!(allows(h, "10.1.2.3"));
        assert!(allows(h, "127.0.0.1"));
        assert!(!allows(h, "192.168.100.1"));
    }

    #[test]
    fn names_are_unique_and_safe() {
        let taken = vec!["Meus_Docs".to_string()];
        assert_eq!(unique_name("/home/u/Meus Docs/", &taken), "Meus_Docs2");
        assert_eq!(unique_name("/home/u/fotos", &taken), "fotos");
        assert_eq!(unique_name("/", &taken), "pasta");
        assert_eq!(unique_name("/x/MEUS_DOCS", &taken), "MEUS_DOCS2");
    }

    #[test]
    fn computes_subnet() {
        assert_eq!(subnet("192.168.122.1", 24).as_deref(), Some("192.168.122.0/24"));
        assert_eq!(subnet("10.1.2.3", 16).as_deref(), Some("10.1.0.0/16"));
    }

    #[test]
    fn quotes_for_shell() {
        assert_eq!(quote("a b'c"), r"'a b'\''c'");
    }
}
