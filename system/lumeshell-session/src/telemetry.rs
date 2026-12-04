use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
const THERMAL_TYPES: &[&str] = &["x86_pkg_temp", "cpu-thermal", "cpu_thermal", "soc_thermal"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuCounters {
    pub total_ticks: u64,
    pub idle_ticks: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryUsage {
    pub used_mb: f64,
    pub total_mb: f64,
    pub percent: u64,
}

fn round_one_decimal(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

fn format_one_decimal(val: f64) -> String {
    let rounded = round_one_decimal(val);
    format!("{rounded:.1}")
}

pub(crate) fn escape_json(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn parse_cpu_counters(stat_text: &str) -> Option<CpuCounters> {
    let first = stat_text.lines().next()?;
    let mut parts = first.split_whitespace();
    if parts.next()? != "cpu" {
        return None;
    }
    let mut ticks = [0u64; 8];
    let mut count = 0usize;
    for field in parts.take(8) {
        ticks[count] = field.parse().ok()?;
        count += 1;
    }
    if count < 4 {
        return None;
    }
    let idle = ticks[3] + if count > 4 { ticks[4] } else { 0 };
    let total: u64 = ticks[..count].iter().sum();
    Some(CpuCounters {
        total_ticks: total,
        idle_ticks: idle,
    })
}

pub fn parse_memory_usage(meminfo_text: &str) -> MemoryUsage {
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;
    for line in meminfo_text.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        if key == "MemTotal" {
            total_kb = val.split_whitespace().next().and_then(|s| s.parse().ok());
        } else if key == "MemAvailable" {
            avail_kb = val.split_whitespace().next().and_then(|s| s.parse().ok());
        }
    }
    let (Some(total), Some(avail)) = (total_kb, avail_kb) else {
        return MemoryUsage {
            used_mb: 0.0,
            total_mb: 0.0,
            percent: 0,
        };
    };
    let used = total.saturating_sub(avail);
    let percent = if total > 0 {
        ((used as f64 * 100.0) / total as f64).round() as u64
    } else {
        0
    };
    MemoryUsage {
        used_mb: round_one_decimal(used as f64 / 1024.0),
        total_mb: round_one_decimal(total as f64 / 1024.0),
        percent,
    }
}

pub fn cpu_frequency_mhz(sys_root: &Path) -> Option<u64> {
    let cpu_root = sys_root.join("devices/system/cpu");
    let entries = fs::read_dir(cpu_root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| {
                    name.starts_with("cpu")
                        && name.len() > 3
                        && name[3..].bytes().all(|b| b.is_ascii_digit())
                })
        })
        .collect();
    dirs.sort();

    let mut khz_values = Vec::new();
    for cpu_dir in dirs {
        let online_path = cpu_dir.join("online");
        if let Ok(online) = fs::read_to_string(online_path) {
            if online.trim() == "0" {
                continue;
            }
        }
        let freq_path = cpu_dir.join("cpufreq/scaling_cur_freq");
        if let Ok(raw) = fs::read_to_string(freq_path) {
            if let Ok(khz) = raw.trim().parse::<u64>() {
                if khz > 0 {
                    khz_values.push(khz);
                }
            }
        }
    }
    if khz_values.is_empty() {
        return None;
    }
    let sum: u64 = khz_values.iter().sum();
    Some(((sum as f64 / khz_values.len() as f64) / 1000.0).round() as u64)
}

pub fn usage_json(
    proc_root: &Path,
    sys_root: &Path,
    previous_total: u64,
    previous_idle: u64,
    event_type: Option<&str>,
) -> (String, u64, u64) {
    let counters = fs::read_to_string(proc_root.join("stat"))
        .ok()
        .and_then(|txt| parse_cpu_counters(&txt))
        .unwrap_or(CpuCounters {
            total_ticks: 0,
            idle_ticks: 0,
        });

    let percent: Option<u64> = if previous_total > 0 && counters.total_ticks > previous_total {
        let delta_total = counters.total_ticks - previous_total;
        let delta_idle = counters.idle_ticks.saturating_sub(previous_idle);
        let busy = delta_total.saturating_sub(delta_idle);
        Some(((busy as f64 * 100.0) / delta_total as f64).round().clamp(0.0, 100.0) as u64)
    } else {
        None
    };

    let freq_json = match cpu_frequency_mhz(sys_root) {
        Some(f) => f.to_string(),
        None => "null".to_string(),
    };
    let pct_json = match percent {
        Some(p) => p.to_string(),
        None => "null".to_string(),
    };
    let mem = fs::read_to_string(proc_root.join("meminfo"))
        .ok()
        .map(|txt| parse_memory_usage(&txt))
        .unwrap_or(MemoryUsage {
            used_mb: 0.0,
            total_mb: 0.0,
            percent: 0,
        });

    let type_prefix = match event_type {
        Some(t) => format!(r#""type":"{}","#, escape_json(t)),
        None => String::new(),
    };
    let json = format!(
        r#"{{{type_prefix}"ok":true,"version":{VERSION},"cpu":{{"percent":{pct_json},"frequency_mhz":{freq_json},"total_ticks":{},"idle_ticks":{}}},"memory":{{"used_mb":{},"total_mb":{},"percent":{}}},"error":null}}"#,
        counters.total_ticks,
        counters.idle_ticks,
        format_one_decimal(mem.used_mb),
        format_one_decimal(mem.total_mb),
        mem.percent
    );
    (json, counters.total_ticks, counters.idle_ticks)
}

fn read_trimmed(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn millis_to_celsius(raw: &str) -> Option<f64> {
    let value: f64 = raw.trim().parse().ok()?;
    Some(if value > 1000.0 {
        value / 1000.0
    } else {
        value
    })
}

fn sorted_prefixed_dirs(base: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut list: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix))
        })
        .collect();
    list.sort();
    list
}

fn sorted_files(dir: &Path, prefix: &str, suffix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut list: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(suffix))
        })
        .collect();
    list.sort();
    list
}

pub fn read_temperature(hwmon_base: &Path, thermal_base: &Path) -> (bool, f64, String) {
    for hwmon in sorted_prefixed_dirs(hwmon_base, "hwmon") {
        if read_trimmed(&hwmon.join("name")) != "k10temp" {
            continue;
        }
        for label in sorted_files(&hwmon, "temp", "_label") {
            if read_trimmed(&label) != "Tctl" {
                continue;
            }
            if let Some(fname) = label.file_name().and_then(|n| n.to_str()) {
                let stem = &fname[..fname.len() - "_label".len()];
                let input_path = hwmon.join(format!("{stem}_input"));
                if let Some(temp) = millis_to_celsius(&read_trimmed(&input_path)) {
                    return (true, temp, "k10temp/Tctl".to_string());
                }
            }
        }
        for input in sorted_files(&hwmon, "temp", "_input") {
            if let Some(temp) = millis_to_celsius(&read_trimmed(&input)) {
                return (true, temp, "k10temp".to_string());
            }
        }
    }

    let zones = sorted_prefixed_dirs(thermal_base, "thermal_zone");
    for zone in &zones {
        let zone_type = read_trimmed(&zone.join("type"));
        if THERMAL_TYPES.contains(&zone_type.as_str()) {
            if let Some(temp) = millis_to_celsius(&read_trimmed(&zone.join("temp"))) {
                return (true, temp, zone_type);
            }
        }
    }
    for zone in &zones {
        let raw = read_trimmed(&zone.join("temp"));
        if raw.is_empty() {
            continue;
        }
        if let Some(temp) = millis_to_celsius(&raw) {
            let ztype = read_trimmed(&zone.join("type"));
            let label = if ztype.is_empty() {
                "thermal".to_string()
            } else {
                ztype
            };
            return (true, temp, label);
        }
    }
    (false, 0.0, String::new())
}

fn read_fan_entry(hwmon: &Path, name: &str) -> Option<(u64, String, Option<u64>)> {
    for input in sorted_files(hwmon, "fan", "_input") {
        let raw = read_trimmed(&input);
        if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
            let rpm: u64 = raw.parse().ok()?;
            let mut pwm_percent = None;
            if (name == "thinkpad" || name == "thinkpad_hwmon")
                && read_trimmed(&hwmon.join("pwm1_enable")) == "1"
            {
                let pwm_raw = read_trimmed(&hwmon.join("pwm1"));
                if !pwm_raw.is_empty() && pwm_raw.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(pwm) = pwm_raw.parse::<u64>() {
                        let clamped = pwm.min(255);
                        pwm_percent = Some(((clamped as f64 * 100.0) / 255.0).round() as u64);
                    }
                }
            }
            return Some((rpm, name.to_string(), pwm_percent));
        }
    }
    None
}

pub fn read_fan(hwmon_base: &Path) -> (bool, u64, String, Option<u64>) {
    let hwmons = sorted_prefixed_dirs(hwmon_base, "hwmon");
    let mut names: BTreeMap<PathBuf, String> = BTreeMap::new();
    for hwmon in &hwmons {
        names.insert(hwmon.clone(), read_trimmed(&hwmon.join("name")));
    }

    for hwmon in &hwmons {
        let name = names.get(hwmon).map(String::as_str).unwrap_or("");
        if name != "thinkpad" && name != "thinkpad_hwmon" {
            continue;
        }
        if let Some((rpm, sensor, pwm)) = read_fan_entry(hwmon, name) {
            return (true, rpm, sensor, pwm);
        }
    }
    for hwmon in &hwmons {
        let raw_name = names.get(hwmon).map(String::as_str).unwrap_or("");
        let name = if raw_name.is_empty() { "hwmon" } else { raw_name };
        if let Some((rpm, sensor, pwm)) = read_fan_entry(hwmon, name) {
            return (true, rpm, sensor, pwm);
        }
    }
    (false, 0, "unavailable".to_string(), None)
}

pub fn sensors_json(hwmon_base: &Path, thermal_base: &Path) -> String {
    let (temp_avail, temp_c, temp_sensor) = read_temperature(hwmon_base, thermal_base);
    let (fan_avail, fan_rpm, fan_sensor, fan_pwm) = read_fan(hwmon_base);
    let pwm_json = match fan_pwm {
        Some(p) => p.to_string(),
        None => "null".to_string(),
    };
    format!(
        r#"{{"ok":true,"version":{VERSION},"temperature":{{"available":{temp_avail},"temp_c":{},"sensor":"{}"}},"fan":{{"available":{fan_avail},"rpm":{fan_rpm},"sensor":"{}","pwm_percent":{pwm_json}}},"error":null}}"#,
        format_one_decimal(temp_c),
        escape_json(&temp_sensor),
        escape_json(&fan_sensor)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lumeshell_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cpu_and_memory_match_python_contract() {
        let dir = temp_dir("usage");
        fs::write(dir.join("stat"), "cpu 100 20 50 700 30 0 0 0 15 0\n").unwrap();
        fs::write(
            dir.join("meminfo"),
            "MemTotal: 8192000 kB\nMemAvailable: 2048000 kB\n",
        )
        .unwrap();
        let cpu0 = dir.join("devices/system/cpu/cpu0/cpufreq");
        fs::create_dir_all(&cpu0).unwrap();
        fs::write(cpu0.join("scaling_cur_freq"), "2400000\n").unwrap();

        let (json, total, idle) = usage_json(&dir, &dir, 800, 700, None);
        assert_eq!(total, 900);
        assert_eq!(idle, 730);
        assert!(json.contains(r#""frequency_mhz":2400"#));
        assert!(json.contains(r#""used_mb":6000.0"#));
        assert!(json.contains(r#""total_mb":8000.0"#));
        assert!(json.contains(r#""percent":75"#));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sensors_prefer_k10temp_tctl_and_thinkpad_fan() {
        let dir = temp_dir("sensors");
        let h0 = dir.join("hwmon0");
        let h1 = dir.join("hwmon1");
        fs::create_dir_all(&h0).unwrap();
        fs::create_dir_all(&h1).unwrap();
        fs::write(h0.join("name"), "k10temp\n").unwrap();
        fs::write(h0.join("temp1_label"), "Tctl\n").unwrap();
        fs::write(h0.join("temp1_input"), "45000\n").unwrap();
        fs::write(h1.join("name"), "thinkpad\n").unwrap();
        fs::write(h1.join("fan1_input"), "2200\n").unwrap();
        fs::write(h1.join("pwm1_enable"), "1\n").unwrap();
        fs::write(h1.join("pwm1"), "128\n").unwrap();

        let out = sensors_json(&dir, &dir.join("thermal"));
        assert!(out.contains(r#""temp_c":45.0,"sensor":"k10temp/Tctl""#));
        assert!(out.contains(r#""rpm":2200,"sensor":"thinkpad","pwm_percent":50"#));

        let _ = fs::remove_dir_all(dir);
    }
}
