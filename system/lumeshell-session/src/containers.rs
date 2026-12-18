use crate::bounded;
use crate::paths;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

pub const DISTROBOX_BUNDLED_VERSION: &str = "1.8.2.5";
pub const DISTROBOX_BUNDLED_SHA256: &str =
    "0c3bc4785ee3be3b89f93abb7cc0a9f60e56989e81319af140a4b60403b18f80";
const DISTROBOX_BUNDLED_URL: &str =
    "https://github.com/89luca89/distrobox/archive/refs/tags/1.8.2.5.tar.gz";

const POSIX_FIND_AND_CONCAT_DESKTOP_FILES: &str = r#"set -eu

base16FunctionDefinition="$(cat <<'EOF'
base16() (
  set -eu;
  if [ "$#" -eq 0 ]; then
    cat
  else
    printf '%s' "$1"
  fi | od -vt x1 -A n | tr -d '[[:space:]]'
)
EOF
)"

eval "$base16FunctionDefinition"

dumpDesktopFiles() {
  if ! [ -d "$1" ]; then
    return
  fi

  find "$1" -name '*.desktop' -not -exec grep -q '^[[:space:]]*NoDisplay[[:space:]]*=[[:space:]]*true[[:space:]]*$' '{}' \; -exec sh -c "$base16FunctionDefinition;"'printf '\''"%s"="%s"\n'\'' "$(base16 "$1")" "$(base16 <"$1")"' - '{}' \;
}

printf 'home_dir="%s"\n' "$(base16 "$HOME")"

printf '[system]\n'
dumpDesktopFiles /usr/share/applications

printf '[user]\n'
dumpDesktopFiles "$HOME/.local/share/applications"

set +eu"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeKind {
    Podman,
    Docker,
}

impl RuntimeKind {
    pub fn binary(self) -> &'static str {
        match self {
            Self::Podman => "podman",
            Self::Docker => "docker",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistroMetadata {
    pub id: &'static str,
    pub label: &'static str,
    pub color: &'static str,
    pub package_manager: &'static str,
    pub installable_ext: Option<&'static str>,
}

const KNOWN_DISTROS: &[DistroMetadata] = &[
    DistroMetadata { id: "alma", label: "AlmaLinux", color: "#dadada", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "alpine", label: "Alpine", color: "#2147ea", package_manager: "apk", installable_ext: Some(".apk") },
    DistroMetadata { id: "amazon", label: "Amazon Linux", color: "#de5412", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "arch", label: "Arch Linux", color: "#12aaff", package_manager: "pacman", installable_ext: Some(".pkg.tar.zst") },
    DistroMetadata { id: "azurelinux", label: "Azure Linux", color: "#0078d4", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "centos", label: "CentOS", color: "#ff6600", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "clearlinux", label: "Clear Linux", color: "#56bbff", package_manager: "unknown", installable_ext: None },
    DistroMetadata { id: "crystal", label: "Crystal Linux", color: "#8839ef", package_manager: "unknown", installable_ext: None },
    DistroMetadata { id: "debian", label: "Debian", color: "#da5555", package_manager: "apt", installable_ext: Some(".deb") },
    DistroMetadata { id: "deepin", label: "Deepin", color: "#0050ff", package_manager: "apt", installable_ext: Some(".deb") },
    DistroMetadata { id: "fedora", label: "Fedora", color: "#3b6db3", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "gentoo", label: "Gentoo", color: "#daaada", package_manager: "unknown", installable_ext: None },
    DistroMetadata { id: "kali", label: "Kali Linux", color: "#4e6cf2", package_manager: "apt", installable_ext: Some(".deb") },
    DistroMetadata { id: "mageia", label: "Mageia", color: "#b612b6", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "mint", label: "Linux Mint", color: "#6fbd20", package_manager: "apt", installable_ext: Some(".deb") },
    DistroMetadata { id: "neon", label: "KDE neon", color: "#27ae60", package_manager: "apt", installable_ext: Some(".deb") },
    DistroMetadata { id: "opensuse", label: "openSUSE", color: "#73ba25", package_manager: "zypper", installable_ext: Some(".rpm") },
    DistroMetadata { id: "oracle", label: "Oracle Linux", color: "#ff0000", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "redhat", label: "Red Hat", color: "#ff6662", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "rhel", label: "RHEL", color: "#ff6662", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "rocky", label: "Rocky Linux", color: "#10b981", package_manager: "dnf", installable_ext: Some(".rpm") },
    DistroMetadata { id: "slackware", label: "Slackware", color: "#6145a7", package_manager: "unknown", installable_ext: None },
    DistroMetadata { id: "ubuntu", label: "Ubuntu", color: "#ff4400", package_manager: "apt", installable_ext: Some(".deb") },
    DistroMetadata { id: "vanilla", label: "Vanilla OS", color: "#7f11e0", package_manager: "unknown", installable_ext: None },
    DistroMetadata { id: "void", label: "Void Linux", color: "#478061", package_manager: "unknown", installable_ext: None },
];

const RECOMMENDED_DISTROS: &[(&str, &str, &str)] = &[
    ("Arch Linux", "arch", "quay.io/toolbx/arch-toolbox:latest"),
    ("Ubuntu", "ubuntu", "quay.io/toolbx/ubuntu-toolbox:latest"),
    ("Fedora", "fedora", "quay.io/fedora/fedora-toolbox:latest"),
    ("Debian", "debian", "quay.io/toolbx-images/debian-toolbox:latest"),
    ("Alpine", "alpine", "quay.io/toolbx-images/alpine-toolbox:latest"),
    ("openSUSE Tumbleweed", "opensuse", "registry.opensuse.org/opensuse/distrobox:latest"),
    ("Kali Linux", "kali", "docker.io/kalilinux/kali-rolling:latest"),
    ("Rocky Linux", "rocky", "quay.io/toolbx-images/rockylinux-toolbox:latest"),
    ("AlmaLinux", "alma", "quay.io/toolbx-images/almalinux-toolbox:latest"),
    ("Void Linux", "void", "ghcr.io/void-linux/void-glibc-full:latest"),
];

pub fn parse_compatibility_images(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.contains(' ')
            || !trimmed.contains('/')
        {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn read_cached_compatibility_images() -> Vec<String> {
    let dir = paths::cache_home().join("distrobox");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut latest: Option<PathBuf> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_file() && name_str.starts_with("distrobox-compatibility-") {
            latest = Some(path);
        }
    }
    let Some(file_path) = latest else {
        return Vec::new();
    };
    fs::read_to_string(file_path)
        .map(|s| parse_compatibility_images(&s))
        .unwrap_or_default()
}

pub fn known_distro_by_image(image: &str) -> Option<&'static DistroMetadata> {
    let lower = image.to_ascii_lowercase();
    KNOWN_DISTROS.iter().find(|d| lower.contains(d.id))
}

pub fn bundled_distrobox_dir() -> PathBuf {
    paths::data_dir().join("distrobox-bundled")
}

pub fn bundled_distrobox_bin() -> PathBuf {
    bundled_distrobox_dir().join("distrobox")
}

pub fn is_valid_container_name(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    value.len() <= 128
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn is_safe_arg(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.chars().any(|c| c == '\0' || c.is_control())
}

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

fn run_bounded_cmd(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let out = bounded::run_command_bounded(program, args, timeout, true)?;
    if out.timed_out {
        return Err(format!("{program} excedeu o tempo limite"));
    }
    if out.output_exceeded {
        return Err(format!("{program} excedeu o limite de saída (64 KiB)"));
    }
    if out.exit_code != 0 {
        let stderr = out.stderr_text();
        let stdout = out.stdout_text();
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else if let Some(fail) = out.failure {
            fail.trim().to_string()
        } else {
            format!("código de saída {}", out.exit_code)
        };
        return Err(detail);
    }
    Ok(out.stdout_text())
}

pub fn parse_distrobox_version(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((_, rhs)) = trimmed.split_once(':') {
            let ver = rhs.trim();
            if !ver.is_empty() && ver.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return Some(ver.to_string());
            }
        }
        if let Some(rest) = trimmed.strip_prefix("distrobox version") {
            let ver = rest.trim();
            if !ver.is_empty() {
                return Some(ver.to_string());
            }
        }
        if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn probe_distrobox_version(bin: &Path) -> Option<String> {
    let bin_str = bin.to_string_lossy();
    if let Ok(out) = run_bounded_cmd(bin_str.as_ref(), &["version"], Duration::from_secs(2)) {
        if let Some(v) = parse_distrobox_version(&out) {
            return Some(v);
        }
    }
    if let Ok(out) = run_bounded_cmd(bin_str.as_ref(), &["--version"], Duration::from_secs(2)) {
        if let Some(v) = parse_distrobox_version(&out) {
            return Some(v);
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct DistroboxBinaryInfo {
    pub available: bool,
    pub source: &'static str,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub bundled_installed: bool,
    pub bundled_path: PathBuf,
    pub bundled_version: Option<String>,
}

pub fn resolve_distrobox() -> DistroboxBinaryInfo {
    let bundled_path = bundled_distrobox_bin();
    let version_file = bundled_distrobox_dir().join("VERSION");
    let bundled_installed = is_executable_file(&bundled_path);
    let bundled_version = if bundled_installed {
        fs::read_to_string(&version_file)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| probe_distrobox_version(&bundled_path))
    } else {
        None
    };

    if let Some(sys_bin) = paths::which("distrobox") {
        let ver = probe_distrobox_version(&sys_bin);
        return DistroboxBinaryInfo {
            available: true,
            source: "system",
            path: Some(sys_bin),
            version: ver,
            bundled_installed,
            bundled_path,
            bundled_version,
        };
    }

    if bundled_installed {
        return DistroboxBinaryInfo {
            available: true,
            source: "bundled",
            path: Some(bundled_path.clone()),
            version: bundled_version.clone(),
            bundled_installed,
            bundled_path,
            bundled_version,
        };
    }

    DistroboxBinaryInfo {
        available: false,
        source: "none",
        path: None,
        version: None,
        bundled_installed: false,
        bundled_path,
        bundled_version: None,
    }
}

fn detect_runtime() -> Option<(RuntimeKind, String)> {
    for kind in [RuntimeKind::Podman, RuntimeKind::Docker] {
        if paths::which(kind.binary()).is_none() {
            continue;
        }
        if let Ok(ver) = run_bounded_cmd(kind.binary(), &["--version"], Duration::from_secs(2)) {
            if kind == RuntimeKind::Podman {
                return Some((kind, ver));
            }
            if run_bounded_cmd(kind.binary(), &["info", "--format", "{{.ServerVersion}}"], Duration::from_secs(2)).is_ok() {
                return Some((kind, ver));
            }
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct ParsedStats {
    pub id: String,
    pub name: String,
    pub cpu_percent: String,
    pub mem_usage: String,
    pub mem_percent: String,
    pub net_io: String,
    pub block_io: String,
    pub pids: String,
}

#[derive(Deserialize)]
struct RawStatsEntry {
    #[serde(rename = "id", alias = "ID", alias = "Container", default)]
    id: String,
    #[serde(rename = "name", alias = "Name", default)]
    name: String,
    #[serde(rename = "cpu_percent", alias = "CPUPerc", alias = "CPU", default)]
    cpu_percent: String,
    #[serde(rename = "mem_usage", alias = "MemUsage", default)]
    mem_usage: String,
    #[serde(rename = "mem_percent", alias = "MemPerc", default)]
    mem_percent: String,
    #[serde(rename = "net_io", alias = "NetIO", default)]
    net_io: String,
    #[serde(rename = "block_io", alias = "BlockIO", default)]
    block_io: String,
    #[serde(rename = "pids", alias = "PIDs", default)]
    pids: String,
}

pub fn parse_stats_json(raw: &str) -> Vec<ParsedStats> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let entries: Vec<RawStatsEntry> = if trimmed.starts_with('[') {
        serde_json::from_str(trimmed).unwrap_or_default()
    } else {
        trimmed
            .lines()
            .filter_map(|line| {
                let t = line.trim();
                if t.is_empty() {
                    None
                } else {
                    serde_json::from_str::<RawStatsEntry>(t).ok()
                }
            })
            .collect()
    };

    entries
        .into_iter()
        .map(|e| ParsedStats {
            id: e.id.trim().to_string(),
            name: e.name.trim().trim_start_matches('/').to_string(),
            cpu_percent: e.cpu_percent.trim().to_string(),
            mem_usage: e.mem_usage.trim().to_string(),
            mem_percent: e.mem_percent.trim().to_string(),
            net_io: e.net_io.trim().to_string(),
            block_io: e.block_io.trim().to_string(),
            pids: e.pids.trim().to_string(),
        })
        .collect()
}

fn parse_labels_value(val: Option<&Value>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(v) = val else {
        return map;
    };
    if let Some(obj) = v.as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                map.insert(k.clone(), s.to_string());
            } else {
                map.insert(k.clone(), v.to_string());
            }
        }
    } else if let Some(raw) = v.as_str() {
        for pair in raw.split(',') {
            if let Some((k, val)) = pair.split_once('=') {
                let key = k.trim();
                if !key.is_empty() {
                    map.insert(key.to_string(), val.trim().to_string());
                }
            }
        }
    }
    map
}

fn extract_ports(obj: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(ports_arr) = obj.get("Ports").and_then(Value::as_array) {
        for item in ports_arr {
            if let Some(p) = item.as_object() {
                let host_port = p.get("host_port").or_else(|| p.get("hostPort")).and_then(Value::as_u64);
                let container_port = p
                    .get("container_port")
                    .or_else(|| p.get("containerPort"))
                    .and_then(Value::as_u64);
                let proto = p.get("protocol").and_then(Value::as_str).unwrap_or("tcp");
                if let (Some(hp), Some(cp)) = (host_port, container_port) {
                    out.push(format!("{hp}:{cp}/{proto}"));
                } else if let Some(cp) = container_port {
                    out.push(format!("{cp}/{proto}"));
                }
            }
        }
    }
    if out.is_empty() {
        if let Some(s) = obj.get("Ports").and_then(Value::as_str) {
            for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                out.push(part.to_string());
            }
        } else if let Some(exposed) = obj.get("ExposedPorts").and_then(Value::as_object) {
            for (port, protos) in exposed {
                if let Some(arr) = protos.as_array() {
                    for proto in arr.iter().filter_map(Value::as_str) {
                        out.push(format!("{port}/{proto}"));
                    }
                } else {
                    out.push(port.clone());
                }
            }
        }
    }
    out
}

pub fn parse_ps_json(raw: &str) -> Vec<Value> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<Value>>(trimmed).unwrap_or_default()
    } else {
        trimmed
            .lines()
            .filter_map(|line| {
                let t = line.trim();
                if t.is_empty() {
                    None
                } else {
                    serde_json::from_str::<Value>(t).ok()
                }
            })
            .collect()
    }
}

pub fn parse_images_json(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let items = if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<Value>>(trimmed).unwrap_or_default()
    } else {
        trimmed
            .lines()
            .filter_map(|line| {
                let t = line.trim();
                if t.is_empty() {
                    None
                } else {
                    serde_json::from_str::<Value>(t).ok()
                }
            })
            .collect()
    };

    let mut set = HashSet::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        if let Some(names) = obj.get("Names").and_then(Value::as_array) {
            for n in names.iter().filter_map(Value::as_str) {
                if !n.is_empty() && n != "<none>:<none>" {
                    set.insert(n.to_string());
                }
            }
        }
        if let Some(tags) = obj.get("RepoTags").and_then(Value::as_array) {
            for n in tags.iter().filter_map(Value::as_str) {
                if !n.is_empty() && n != "<none>:<none>" {
                    set.insert(n.to_string());
                }
            }
        }
        if let (Some(repo), Some(tag)) = (
            obj.get("Repository").and_then(Value::as_str),
            obj.get("Tag").and_then(Value::as_str),
        ) {
            if repo != "<none>" && tag != "<none>" {
                set.insert(format!("{repo}:{tag}"));
            }
        }
    }
    let mut out: Vec<String> = set.into_iter().collect();
    out.sort();
    out
}

fn normalize_container(
    entry: &Value,
    stats_list: &[ParsedStats],
) -> Option<Value> {
    let obj = entry.as_object()?;
    let id = obj
        .get("Id")
        .or_else(|| obj.get("ID"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() {
        return None;
    }
    let short_id = id.chars().take(12).collect::<String>();

    let name = if let Some(arr) = obj.get("Names").and_then(Value::as_array) {
        arr.first()
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim_start_matches('/')
            .to_string()
    } else if let Some(s) = obj.get("Names").and_then(Value::as_str) {
        s.split(',')
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('/')
            .to_string()
    } else {
        short_id.clone()
    };

    let image = obj
        .get("Image")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let raw_state = obj
        .get("State")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let status = obj
        .get("Status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let state = if raw_state == "running" || status.starts_with("Up") {
        "running"
    } else if raw_state == "paused" {
        "paused"
    } else if raw_state == "created" || status.starts_with("Created") {
        "created"
    } else if raw_state == "exited" || raw_state == "stopped" || status.starts_with("Exited") {
        "exited"
    } else {
        "other"
    };
    let running = state == "running";

    let labels = parse_labels_value(obj.get("Labels"));
    let is_distrobox = labels
        .get("manager")
        .is_some_and(|v| v == "distrobox")
        || labels.keys().any(|k| k.starts_with("distrobox."));

    let distro = known_distro_by_image(&image).map(|d| {
        json!({
            "id": d.id,
            "label": d.label,
            "color": d.color,
            "packageManager": d.package_manager,
            "installableExt": d.installable_ext,
        })
    });

    let networks: Vec<String> = obj
        .get("Networks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();

    let mounts_count = obj
        .get("Mounts")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);

    let created_at = obj
        .get("CreatedAt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let started_epoch = obj.get("StartedAt").and_then(Value::as_i64).unwrap_or(0);
    let exited_epoch = obj.get("ExitedAt").and_then(Value::as_i64).unwrap_or(0);
    let created_epoch = obj.get("Created").and_then(Value::as_i64).unwrap_or(0);
    let last_activity_epoch = started_epoch.max(exited_epoch).max(created_epoch);

    let command_str = match obj.get("Command") {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };

    let matched_stats = if running {
        stats_list
            .iter()
            .find(|s| (!s.name.is_empty() && s.name == name) || (!s.id.is_empty() && id.starts_with(&s.id)))
            .map(|s| {
                json!({
                    "cpuPercent": s.cpu_percent,
                    "memUsage": s.mem_usage,
                    "memPercent": s.mem_percent,
                    "netIo": s.net_io,
                    "blockIo": s.block_io,
                    "pids": s.pids,
                })
            })
    } else {
        None
    };

    Some(json!({
        "id": id,
        "shortId": short_id,
        "name": name,
        "image": image,
        "state": state,
        "status": status,
        "running": running,
        "isDistrobox": is_distrobox,
        "distro": distro,
        "createdAt": created_at,
        "lastActivityEpoch": last_activity_epoch,
        "ports": extract_ports(obj),
        "networks": networks,
        "mountsCount": mounts_count,
        "command": command_str,
        "stats": matched_stats,
    }))
}

pub fn status_json() -> Value {
    let distrobox = resolve_distrobox();
    let db_json = json!({
        "available": distrobox.available,
        "source": distrobox.source,
        "path": distrobox.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        "version": distrobox.version.unwrap_or_default(),
        "bundledInstalled": distrobox.bundled_installed,
        "bundledPath": distrobox.bundled_path.to_string_lossy().to_string(),
        "bundledVersion": distrobox.bundled_version.unwrap_or_default(),
    });

    let recommended: Vec<Value> = RECOMMENDED_DISTROS
        .iter()
        .map(|(label, distro_id, image)| {
            let color = KNOWN_DISTROS
                .iter()
                .find(|d| d.id == *distro_id)
                .map(|d| d.color)
                .unwrap_or("#7aa2f7");
            json!({
                "label": label,
                "distroId": distro_id,
                "image": image,
                "color": color,
            })
        })
        .collect();

    let compatible_images = read_cached_compatibility_images();

    let Some((runtime, runtime_version)) = detect_runtime() else {
        return json!({
            "ok": true,
            "version": 1,
            "error": Value::Null,
            "available": false,
            "runtime": "none",
            "runtimeVersion": "",
            "podmanInstalled": paths::which("podman").is_some(),
            "dockerInstalled": paths::which("docker").is_some(),
            "distrobox": db_json,
            "containers": [],
            "downloadedImages": [],
            "recommendedDistros": recommended,
            "compatibleImages": compatible_images,
        });
    };

    let bin = runtime.binary();
    let raw_ps = match run_bounded_cmd(
        bin,
        &["ps", "-a", "--no-trunc", "--format", "json"],
        Duration::from_secs(4),
    ) {
        Ok(out) => out,
        Err(err) => {
            return json!({
                "ok": false,
                "version": 1,
                "error": format!("Falha ao listar containers ({bin}): {err}"),
                "available": false,
                "runtime": bin,
                "runtimeVersion": runtime_version,
                "podmanInstalled": paths::which("podman").is_some(),
                "dockerInstalled": paths::which("docker").is_some(),
                "distrobox": db_json,
                "containers": [],
                "downloadedImages": [],
                "recommendedDistros": recommended,
                "compatibleImages": compatible_images,
            });
        }
    };

    let entries = parse_ps_json(&raw_ps);
    let any_running = entries.iter().any(|entry| {
        entry
            .get("State")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("running"))
    });

    let stats_list = if any_running {
        run_bounded_cmd(
            bin,
            &["stats", "--no-stream", "--format", "json"],
            Duration::from_secs(4),
        )
        .map(|s| parse_stats_json(&s))
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut containers: Vec<Value> = entries
        .iter()
        .filter_map(|e| normalize_container(e, &stats_list))
        .collect();

    containers.sort_by(|a, b| {
        let a_run = a.get("running").and_then(Value::as_bool).unwrap_or(false);
        let b_run = b.get("running").and_then(Value::as_bool).unwrap_or(false);
        let a_dbx = a.get("isDistrobox").and_then(Value::as_bool).unwrap_or(false);
        let b_dbx = b.get("isDistrobox").and_then(Value::as_bool).unwrap_or(false);
        let a_name = a.get("name").and_then(Value::as_str).unwrap_or("");
        let b_name = b.get("name").and_then(Value::as_str).unwrap_or("");
        b_run
            .cmp(&a_run)
            .then_with(|| b_dbx.cmp(&a_dbx))
            .then_with(|| a_name.cmp(b_name))
    });

    let downloaded_images = run_bounded_cmd(bin, &["images", "--format", "json"], Duration::from_secs(3))
        .map(|s| parse_images_json(&s))
        .unwrap_or_default();

    json!({
        "ok": true,
        "version": 1,
        "error": Value::Null,
        "available": true,
        "runtime": bin,
        "runtimeVersion": runtime_version,
        "podmanInstalled": paths::which("podman").is_some(),
        "dockerInstalled": paths::which("docker").is_some(),
        "distrobox": db_json,
        "containers": containers,
        "downloadedImages": downloaded_images,
        "recommendedDistros": recommended,
        "compatibleImages": compatible_images,
    })
}

fn err_response(msg: impl Into<String>) -> (Value, i32) {
    let message = msg.into();
    (
        json!({
            "ok": false,
            "version": 1,
            "error": message,
        }),
        1,
    )
}

fn ok_response(message: impl Into<String>) -> (Value, i32) {
    (
        json!({
            "ok": true,
            "version": 1,
            "error": Value::Null,
            "message": message.into(),
        }),
        0,
    )
}

fn is_distrobox_container(runtime: RuntimeKind, name: &str) -> bool {
    let Ok(raw) = run_bounded_cmd(
        runtime.binary(),
        &["inspect", "--format", "{{ json .Config.Labels }}", name],
        Duration::from_secs(2),
    ) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    let labels = parse_labels_value(Some(&val));
    labels.get("manager").is_some_and(|v| v == "distrobox")
        || labels.keys().any(|k| k.starts_with("distrobox."))
}

fn is_distrobox_setup_pending(name: &str) -> bool {
    let Some((runtime, _)) = detect_runtime() else {
        return false;
    };
    let Ok(running) = run_bounded_cmd(
        runtime.binary(),
        &["inspect", "--format", "{{.State.Running}}", name],
        Duration::from_secs(2),
    ) else {
        return false;
    };
    if running.trim() != "true" {
        return false;
    }
    run_bounded_cmd(
        runtime.binary(),
        &["exec", name, "test", "-e", "/.containersetupdone"],
        Duration::from_secs(2),
    )
    .is_err()
}

pub fn lifecycle_action(action: &str, name: &str) -> (Value, i32) {
    if !is_valid_container_name(name) {
        return err_response("Nome de container inválido.");
    }
    let Some((runtime, _)) = detect_runtime() else {
        return err_response("Nenhum runtime (Podman ou Docker) disponível.");
    };
    let dbx = resolve_distrobox();
    let use_dbx = dbx.available && is_distrobox_container(runtime, name);

    let res = match action {
        "start" => run_bounded_cmd(runtime.binary(), &["start", name], Duration::from_secs(15)),
        "stop" => {
            if use_dbx {
                let bin = dbx.path.as_ref().unwrap().to_string_lossy().to_string();
                run_bounded_cmd(&bin, &["stop", "--yes", name], Duration::from_secs(20))
            } else {
                run_bounded_cmd(runtime.binary(), &["stop", name], Duration::from_secs(20))
            }
        }
        "restart" => run_bounded_cmd(runtime.binary(), &["restart", name], Duration::from_secs(20)),
        "remove" => {
            if use_dbx {
                let bin = dbx.path.as_ref().unwrap().to_string_lossy().to_string();
                run_bounded_cmd(&bin, &["rm", "--force", name], Duration::from_secs(20))
            } else {
                run_bounded_cmd(runtime.binary(), &["rm", "--force", name], Duration::from_secs(20))
            }
        }
        _ => return err_response("Ação desconhecida."),
    };

    match res {
        Ok(_) => {
            let verb = match action {
                "start" => "iniciado",
                "stop" => "parado",
                "restart" => "reiniciado",
                "remove" => "removido",
                _ => "atualizado",
            };
            ok_response(format!("Container {name} {verb}."))
        }
        Err(err) => err_response(format!("Falha ao executar {action} em {name}: {err}")),
    }
}

pub fn decode_hex_bytes(hex_str: &str) -> Result<Vec<u8>, String> {
    let bytes = hex_str.as_bytes();
    if bytes.len() % 2 != 0 {
        return Err("hex string com tamanho ímpar".to_string());
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let s = std::str::from_utf8(pair).map_err(|e| e.to_string())?;
        let b = u8::from_str_radix(s, 16).map_err(|e| e.to_string())?;
        out.push(b);
    }
    Ok(out)
}

pub fn decode_desktop_files_dump(
    raw: &str,
    host_home: Option<&Path>,
) -> Result<BTreeMap<String, String>, String> {
    let mut container_home: Option<PathBuf> = None;
    let mut system_map: BTreeMap<String, String> = BTreeMap::new();
    let mut user_map: BTreeMap<String, String> = BTreeMap::new();
    let mut section = "";

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t == "[system]" {
            section = "system";
            continue;
        }
        if t == "[user]" {
            section = "user";
            continue;
        }
        let Some((lhs, rhs)) = t.split_once('=') else {
            continue;
        };
        let key = lhs.trim().trim_matches('"');
        let val = rhs.trim().trim_matches('"');
        if section.is_empty() && key == "home_dir" {
            let decoded = decode_hex_bytes(val)?;
            container_home = Some(PathBuf::from(String::from_utf8_lossy(&decoded).to_string()));
            continue;
        }
        let path_bytes = decode_hex_bytes(key)?;
        let content_bytes = decode_hex_bytes(val)?;
        let path_str = String::from_utf8_lossy(&path_bytes).to_string();
        let content_str = String::from_utf8(content_bytes).map_err(|e| e.to_string())?;
        match section {
            "system" => {
                system_map.insert(path_str, content_str);
            }
            "user" => {
                user_map.insert(path_str, content_str);
            }
            _ => {}
        }
    }

    let same_home = match (host_home, container_home.as_deref()) {
        (Some(h), Some(c)) => h == c,
        _ => false,
    };
    if !same_home {
        system_map.extend(user_map);
    }
    Ok(system_map)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDesktopEntry {
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub comment: String,
    pub categories: String,
    pub terminal: bool,
}

pub fn parse_desktop_entry(content: &str) -> Option<ParsedDesktopEntry> {
    let mut in_main = false;
    let mut entry_type = String::new();
    let mut name = String::new();
    let mut exec = String::new();
    let mut icon = String::new();
    let mut comment = String::new();
    let mut categories = String::new();
    let mut no_display = false;
    let mut terminal = false;

    for line in content.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            in_main = t == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "Type" => entry_type = val.to_string(),
            "Name" if name.is_empty() => name = val.to_string(),
            "Exec" => exec = val.to_string(),
            "Icon" => icon = val.to_string(),
            "Comment" if comment.is_empty() => comment = val.to_string(),
            "Categories" => categories = val.to_string(),
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if no_display || entry_type != "Application" || name.is_empty() || exec.is_empty() {
        return None;
    }
    Some(ParsedDesktopEntry {
        name,
        exec,
        icon,
        comment,
        categories,
        terminal,
    })
}

pub fn parse_exported_binaries_output(output: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.contains('|') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('|').collect();
        if parts.len() < 2 {
            continue;
        }
        let source_path = parts[0].trim().trim_matches('\'').to_string();
        let exported_path = parts[1].trim().to_string();
        if exported_path.is_empty() {
            continue;
        }
        let name = Path::new(&source_path)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                Path::new(&exported_path)
                    .file_name()
                    .and_then(|s| s.to_str())
            })
            .unwrap_or(&exported_path)
            .to_string();
        out.push((name, source_path, exported_path));
    }
    out
}

fn host_applications_dir() -> PathBuf {
    paths::env_or_xdg_data_applications()
}

pub fn list_exports_json(name: &str) -> (Value, i32) {
    if !is_valid_container_name(name) {
        return err_response("Nome de container inválido.");
    }
    if is_distrobox_setup_pending(name) {
        return err_response(format!(
            "Container {name} ainda está concluindo a instalação inicial (distrobox-init). Acompanhe em 'Entrar no Terminal' e tente novamente em instantes."
        ));
    }
    let dbx = resolve_distrobox();
    let Some(dbx_bin) = dbx.path else {
        return err_response("Distrobox não disponível.");
    };
    let dbx_str = dbx_bin.to_string_lossy().to_string();

    let raw_apps = match run_bounded_cmd(
        &dbx_str,
        &["enter", name, "--", "sh", "-c", POSIX_FIND_AND_CONCAT_DESKTOP_FILES],
        Duration::from_secs(20),
    ) {
        Ok(s) => s,
        Err(err) => {
            return err_response(format!("Falha ao listar apps exportáveis: {err}"));
        }
    };

    let host_home = paths::home_dir();
    let desktop_map = match decode_desktop_files_dump(&raw_apps, Some(&host_home)) {
        Ok(m) => m,
        Err(err) => {
            return err_response(format!("Falha ao decodificar arquivos .desktop: {err}"));
        }
    };

    let apps_dir = host_applications_dir();
    let exported_names: HashSet<String> = fs::read_dir(&apps_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();

    let mut apps: Vec<Value> = desktop_map
        .into_iter()
        .filter_map(|(path, content)| {
            let parsed = parse_desktop_entry(&content)?;
            let file_name = Path::new(&path).file_name()?.to_str()?;
            let exported_as = format!("{name}-{file_name}");
            let exported = exported_names.contains(&exported_as);
            Some(json!({
                "name": parsed.name,
                "exec": parsed.exec,
                "icon": parsed.icon,
                "comment": parsed.comment,
                "categories": parsed.categories,
                "terminal": parsed.terminal,
                "desktopPath": path,
                "exported": exported,
            }))
        })
        .collect();

    apps.sort_by(|a, b| {
        let ae = a.get("exported").and_then(Value::as_bool).unwrap_or(false);
        let be = b.get("exported").and_then(Value::as_bool).unwrap_or(false);
        let an = a.get("name").and_then(Value::as_str).unwrap_or("");
        let bn = b.get("name").and_then(Value::as_str).unwrap_or("");
        be.cmp(&ae).then_with(|| an.to_lowercase().cmp(&bn.to_lowercase()))
    });

    let binaries_raw = run_bounded_cmd(
        &dbx_str,
        &["enter", name, "--", "distrobox-export", "--list-binaries"],
        Duration::from_secs(12),
    )
    .unwrap_or_default();

    let binaries: Vec<Value> = parse_exported_binaries_output(&binaries_raw)
        .into_iter()
        .map(|(bin_name, source_path, exported_path)| {
            json!({
                "name": bin_name,
                "sourcePath": source_path,
                "exportedPath": exported_path,
            })
        })
        .collect();

    (
        json!({
            "ok": true,
            "version": 1,
            "error": Value::Null,
            "container": name,
            "apps": apps,
            "binaries": binaries,
        }),
        0,
    )
}

pub fn export_action(action: &str, container: &str, target: &str) -> (Value, i32) {
    if !is_valid_container_name(container) {
        return err_response("Nome de container inválido.");
    }
    if !is_safe_arg(target) {
        return err_response("Caminho ou binário inválido.");
    }
    if is_distrobox_setup_pending(container) {
        return err_response(format!(
            "Container {container} ainda está concluindo a instalação inicial (distrobox-init). Aguarde o término antes de exportar."
        ));
    }
    let dbx = resolve_distrobox();
    let Some(dbx_bin) = dbx.path else {
        return err_response("Distrobox não disponível.");
    };
    let dbx_str = dbx_bin.to_string_lossy().to_string();

    let res = match action {
        "export-app" => run_bounded_cmd(
            &dbx_str,
            &["enter", "--name", container, "--", "distrobox-export", "--app", target],
            Duration::from_secs(20),
        ),
        "unexport-app" => run_bounded_cmd(
            &dbx_str,
            &["enter", "--name", container, "--", "distrobox-export", "-d", "--app", target],
            Duration::from_secs(20),
        ),
        "export-bin" => {
            let resolved = if target.contains('/') {
                target.to_string()
            } else {
                match run_bounded_cmd(
                    &dbx_str,
                    &["enter", "--name", container, "--", "which", target],
                    Duration::from_secs(12),
                ) {
                    Ok(out) if !out.trim().is_empty() => out.trim().to_string(),
                    Ok(_) => return err_response(format!("Binário '{target}' não encontrado no container.")),
                    Err(e) => return err_response(format!("Falha ao localizar '{target}': {e}")),
                }
            };
            run_bounded_cmd(
                &dbx_str,
                &["enter", "--name", container, "--", "distrobox-export", "--bin", &resolved],
                Duration::from_secs(20),
            )
        }
        "unexport-bin" => run_bounded_cmd(
            &dbx_str,
            &["enter", "--name", container, "--", "distrobox-export", "-d", "--bin", target],
            Duration::from_secs(20),
        ),
        _ => return err_response("Ação de exportação desconhecida."),
    };

    match res {
        Ok(_) => ok_response(format!("Operação '{action}' concluída em {container}.")),
        Err(err) => err_response(format!("Falha em {action}: {err}")),
    }
}

pub fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn install_bundled_distrobox_from_tarball(
    tarball_path: &Path,
    dest_dir: &Path,
    expected_sha256: Option<&str>,
) -> Result<(), String> {
    if let Some(expected) = expected_sha256 {
        let actual = sha256_file_hex(tarball_path)?;
        if actual != expected {
            return Err(format!(
                "Checksum SHA-256 inválido do tarball (esperado {expected}, obtido {actual})"
            ));
        }
    }

    let parent = dest_dir
        .parent()
        .ok_or_else(|| "Diretório destino inválido".to_string())?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;

    let staging = parent.join(format!("distrobox-staging-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;

    let tarball_str = tarball_path.to_string_lossy().to_string();
    let staging_str = staging.to_string_lossy().to_string();
    let extract_res = run_bounded_cmd(
        "tar",
        &["-xzf", &tarball_str, "-C", &staging_str, "--strip-components=1"],
        Duration::from_secs(30),
    );
    if let Err(err) = extract_res {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Falha ao extrair Distrobox: {err}"));
    }

    let extracted_bin = staging.join("distrobox");
    if !extracted_bin.is_file() {
        let _ = fs::remove_dir_all(&staging);
        return Err("Arquivo 'distrobox' ausente no pacote extraído.".to_string());
    }

    fs::write(
        staging.join("VERSION"),
        format!("{DISTROBOX_BUNDLED_VERSION}\n"),
    )
    .map_err(|e| e.to_string())?;

    let backup = parent.join(format!("distrobox-backup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&backup);
    if dest_dir.exists() {
        if let Err(e) = fs::rename(dest_dir, &backup) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Falha ao preparar atualização: {e}"));
        }
    }
    if let Err(e) = fs::rename(&staging, dest_dir) {
        if backup.exists() {
            let _ = fs::rename(&backup, dest_dir);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Falha ao instalar diretório Distrobox: {e}"));
    }
    let _ = fs::remove_dir_all(&backup);
    Ok(())
}

pub fn install_bundled_distrobox() -> (Value, i32) {
    if paths::which("curl").is_none() || paths::which("tar").is_none() {
        return err_response("Instalação local requer 'curl' e 'tar' disponíveis.");
    }
    let base_dir = paths::data_dir();
    if let Err(e) = fs::create_dir_all(&base_dir) {
        return err_response(format!("Falha ao criar pasta de dados: {e}"));
    }
    let tmp_tar = base_dir.join(format!("distrobox-{}.tar.gz", std::process::id()));
    let tmp_str = tmp_tar.to_string_lossy().to_string();

    if let Err(err) = run_bounded_cmd(
        "curl",
        &["-fsSL", "--max-time", "60", "-o", &tmp_str, DISTROBOX_BUNDLED_URL],
        Duration::from_secs(65),
    ) {
        let _ = fs::remove_file(&tmp_tar);
        return err_response(format!("Falha ao baixar Distrobox: {err}"));
    }

    let dest = bundled_distrobox_dir();
    let res = install_bundled_distrobox_from_tarball(&tmp_tar, &dest, Some(DISTROBOX_BUNDLED_SHA256));
    let _ = fs::remove_file(&tmp_tar);

    match res {
        Ok(()) => (
            json!({
                "ok": true,
                "version": 1,
                "error": Value::Null,
                "message": format!("Distrobox {DISTROBOX_BUNDLED_VERSION} instalado em {}.", dest.display()),
                "bundledPath": bundled_distrobox_bin().to_string_lossy().to_string(),
                "bundledVersion": DISTROBOX_BUNDLED_VERSION,
            }),
            0,
        ),
        Err(err) => err_response(err),
    }
}

pub fn compatibility_action() -> (Value, i32) {
    let dbx = resolve_distrobox();
    let Some(dbx_bin) = dbx.path else {
        return err_response("Distrobox não disponível.");
    };
    let dbx_str = dbx_bin.to_string_lossy().to_string();
    match run_bounded_cmd(&dbx_str, &["create", "--compatibility"], Duration::from_secs(20)) {
        Ok(raw) => {
            let images = parse_compatibility_images(&raw);
            (
                json!({
                    "ok": true,
                    "version": 1,
                    "error": Value::Null,
                    "message": format!("{} imagens compatíveis carregadas.", images.len()),
                    "images": images,
                }),
                0,
            )
        }
        Err(err) => err_response(format!("Falha ao consultar lista do Distrobox: {err}")),
    }
}

pub fn run_cli(args: &[String]) -> ExitCode {
    let action = args.first().map(String::as_str).unwrap_or("status");
    let arg1 = args.get(1).map(String::as_str).unwrap_or("");
    let arg2 = args.get(2).map(String::as_str).unwrap_or("");

    let (value, code) = match action {
        "status" => (status_json(), 0),
        "compatibility" => compatibility_action(),
        "start" | "stop" | "restart" | "remove" => lifecycle_action(action, arg1),
        "exports" => list_exports_json(arg1),
        "export-app" | "unexport-app" | "export-bin" | "unexport-bin" => {
            export_action(action, arg1, arg2)
        }
        "install-distrobox" => install_bundled_distrobox(),
        _ => err_response(format!("Ação de container desconhecida: {action}")),
    };

    println!(
        "{}",
        serde_json::to_string(&value).unwrap_or_else(|_| r#"{"ok":false,"version":1}"#.to_string())
    );
    ExitCode::from(code.clamp(0, 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::process::Command;

    fn temp_test_dir(label: &str) -> PathBuf {
        env::temp_dir().join(format!(
            "lume_containers_test_{label}_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ))
    }

    #[test]
    fn validates_container_names() {
        assert!(is_valid_container_name("arch-dev"));
        assert!(is_valid_container_name("saboresia_postgres.1"));
        assert!(!is_valid_container_name(""));
        assert!(!is_valid_container_name("-flag"));
        assert!(!is_valid_container_name("bad name"));
        assert!(!is_valid_container_name("bad;rm"));
    }

    #[test]
    fn parses_v1_and_v2_distrobox_versions() {
        assert_eq!(parse_distrobox_version("distrobox: 1.8.2.5"), Some("1.8.2.5".into()));
        assert_eq!(
            parse_distrobox_version("distrobox version 2.0.0-rc.4"),
            Some("2.0.0-rc.4".into())
        );
        assert_eq!(parse_distrobox_version("Error: unknown"), None);
    }

    #[test]
    fn parses_podman_and_docker_ps_and_stats_json() {
        let podman_raw = r#"[
          {
            "Id": "6df504ebbcea3ad188",
            "Image": "docker.io/library/postgres:16-alpine",
            "Labels": null,
            "Names": ["saboresia-postgres"],
            "Networks": ["saboresia-net"],
            "Mounts": ["/var/lib/postgresql/data"],
            "State": "running",
            "Status": "Up 31 hours",
            "CreatedAt": "31 hours ago",
            "Created": 1797443778,
            "StartedAt": 1797443778,
            "ExitedAt": -62135596800,
            "Command": ["postgres"]
          },
          {
            "Id": "abcdef123456",
            "Image": "quay.io/toolbx/arch-toolbox:latest",
            "Labels": {"manager": "distrobox"},
            "Names": ["archbox"],
            "State": "exited",
            "Status": "Exited (0) 2 hours ago"
          }
        ]"#;
        let stats_raw = r#"[
          {
            "id": "6df504ebbcea",
            "name": "saboresia-postgres",
            "cpu_percent": "0.17%",
            "mem_usage": "5.8MB / 15.94GB",
            "mem_percent": "0.04%",
            "net_io": "82MB / 63MB",
            "block_io": "1GB / 164MB",
            "pids": "7"
          }
        ]"#;

        let stats = parse_stats_json(stats_raw);
        let parsed: Vec<Value> = parse_ps_json(podman_raw)
            .iter()
            .filter_map(|e| normalize_container(e, &stats))
            .collect();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0]["name"], "saboresia-postgres");
        assert_eq!(parsed[0]["running"], true);
        assert_eq!(parsed[0]["isDistrobox"], false);
        assert_eq!(parsed[0]["stats"]["cpuPercent"], "0.17%");
        assert_eq!(parsed[1]["name"], "archbox");
        assert_eq!(parsed[1]["running"], false);
        assert_eq!(parsed[1]["isDistrobox"], true);
        assert_eq!(parsed[1]["distro"]["id"], "arch");
    }

    #[test]
    fn decodes_hex_desktop_dump_and_respects_same_home_filter() {
        let to_hex = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
        let desktop = "[Desktop Entry]\nType=Application\nName=Neovim\nExec=nvim %F\nIcon=nvim\n";
        let dump = format!(
            "home_dir=\"{}\"\n[system]\n\"{}\"=\"{}\"\n[user]\n\"{}\"=\"{}\"\n",
            to_hex("/home/user"),
            to_hex("/usr/share/applications/nvim.desktop"),
            to_hex(desktop),
            to_hex("/home/user/.local/share/applications/custom.desktop"),
            to_hex(desktop),
        );

        let same = decode_desktop_files_dump(&dump, Some(Path::new("/home/user"))).unwrap();
        assert_eq!(same.len(), 1);
        assert!(same.contains_key("/usr/share/applications/nvim.desktop"));

        let diff = decode_desktop_files_dump(&dump, Some(Path::new("/home/other"))).unwrap();
        assert_eq!(diff.len(), 2);
    }

    #[test]
    fn parses_exported_binaries_lines() {
        let out = "'/usr/bin/vim' | /home/user/.local/bin/vim\n/usr/bin/htop|/home/user/.local/bin/htop\n";
        let parsed = parse_exported_binaries_output(out);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "vim");
        assert_eq!(parsed[0].1, "/usr/bin/vim");
        assert_eq!(parsed[1].0, "htop");
    }

    #[test]
    fn installs_bundled_distrobox_from_tarball_with_checksum() {
        let root = temp_test_dir("bundle");
        let src_dir = root.join("distrobox-1.8.2.5");
        let dest_dir = root.join("distrobox-bundled");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(src_dir.join("distrobox"), "#!/bin/sh\necho distrobox: 1.8.2.5\n").unwrap();
        fs::set_permissions(src_dir.join("distrobox"), fs::Permissions::from_mode(0o755)).unwrap();

        let tarball = root.join("dbx.tar.gz");
        let status = Command::new("tar")
            .args([
                "-czf",
                &tarball.to_string_lossy(),
                "-C",
                &root.to_string_lossy(),
                "distrobox-1.8.2.5",
            ])
            .status()
            .unwrap();
        assert!(status.success());

        let checksum = sha256_file_hex(&tarball).unwrap();
        install_bundled_distrobox_from_tarball(&tarball, &dest_dir, Some(&checksum)).unwrap();
        assert!(is_executable_file(&dest_dir.join("distrobox")));
        assert_eq!(
            fs::read_to_string(dest_dir.join("VERSION")).unwrap().trim(),
            DISTROBOX_BUNDLED_VERSION
        );
        assert!(install_bundled_distrobox_from_tarball(&tarball, &dest_dir, Some("deadbeef")).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_compatibility_images_filtering_duplicates_and_noise() {
        let raw = "\n# comment\nquay.io/fedora/fedora-toolbox:latest\nquay.io/fedora/fedora-toolbox:latest\ninvalid line\nquay.io/toolbx/arch-toolbox:latest\n";
        let parsed = parse_compatibility_images(raw);
        assert_eq!(
            parsed,
            vec![
                "quay.io/fedora/fedora-toolbox:latest".to_string(),
                "quay.io/toolbx/arch-toolbox:latest".to_string(),
            ]
        );
    }
}
