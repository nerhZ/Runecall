//! System status cards: battery, local disks, memory, uptime, and local IP.
//!
//! Host access lives behind `UiHost::read_system_status`; this module is pure for deterministic
//! parsing, formatting, and card construction.

use crate::eval::{EvalModule, EvaluationResult};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field<T> {
    Ready(T),
    Unavailable(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryState {
    Charging,
    Discharging,
    Full,
    NotCharging,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatteryInfo {
    pub percent: Option<u8>,
    pub state: BatteryState,
    pub minutes_remaining: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskInfo {
    /// Volume label or device name, for example `OS` or `sda2`.
    pub name: String,
    /// Drive letter (`C:`) or mount point (`/`).
    pub mount: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemStatusInfo {
    pub battery: Field<Option<BatteryInfo>>,
    pub disks: Field<Vec<DiskInfo>>,
    pub memory: Field<MemoryInfo>,
    pub uptime_secs: Field<u64>,
    pub local_ip: Field<String>,
}

impl Default for SystemStatusInfo {
    fn default() -> Self {
        Self {
            battery: Field::Unavailable("Battery status has not been read yet".to_owned()),
            disks: Field::Unavailable("Disk information has not been read yet".to_owned()),
            memory: Field::Unavailable("Memory information has not been read yet".to_owned()),
            uptime_secs: Field::Unavailable("Uptime has not been read yet".to_owned()),
            local_ip: Field::Unavailable("Local IP has not been read yet".to_owned()),
        }
    }
}

/// Deterministic sample values used by headless fixtures and tests.
pub fn sample() -> SystemStatusInfo {
    let gib = 1024 * 1024 * 1024;
    SystemStatusInfo {
        battery: Field::Ready(Some(BatteryInfo {
            percent: Some(82),
            state: BatteryState::Charging,
            minutes_remaining: Some(65),
        })),
        disks: Field::Ready(vec![
            DiskInfo {
                name: "OS".to_owned(),
                mount: "C:".to_owned(),
                total_bytes: 500 * gib,
                free_bytes: 211 * gib,
            },
            DiskInfo {
                name: "Data".to_owned(),
                mount: "D:".to_owned(),
                total_bytes: 1000 * gib,
                free_bytes: 400 * gib,
            },
        ]),
        memory: Field::Ready(MemoryInfo {
            total_bytes: 16 * gib,
            available_bytes: 9 * gib,
        }),
        uptime_secs: Field::Ready(3 * 86400 + 4 * 3600 + 12 * 60),
        local_ip: Field::Ready("192.168.1.42".to_owned()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusQuery {
    Battery,
    Disk,
    Memory,
    Uptime,
    LocalIp,
}

/// Recognise a system status query. Returns `None` for unrelated text.
pub fn parse_query(raw: &str) -> Option<StatusQuery> {
    let key = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    match key.as_str() {
        "battery" | "battery status" | "battery level" => Some(StatusQuery::Battery),
        "disk" | "disks" | "drives" | "volumes" | "disk space" | "free space" | "disk usage"
        | "storage" => Some(StatusQuery::Disk),
        "memory" | "memory usage" | "memory status" | "ram" | "free memory" => {
            Some(StatusQuery::Memory)
        }
        "uptime" | "uptime status" => Some(StatusQuery::Uptime),
        "local ip" | "local ip address" | "lan ip" | "private ip" | "my local ip" => {
            Some(StatusQuery::LocalIp)
        }
        _ => None,
    }
}

/// Build eval cards for a system status query, or `None` when the query is unrelated.
pub fn evaluate(
    query: &str,
    raw_query: &str,
    status: &SystemStatusInfo,
    now_unix: u64,
) -> Option<Vec<EvaluationResult>> {
    let kind = parse_query(query)?;
    let results = match kind {
        StatusQuery::Battery => vec![battery_card(raw_query, &status.battery)],
        StatusQuery::Disk => disk_cards(raw_query, &status.disks),
        StatusQuery::Memory => vec![memory_card(raw_query, &status.memory)],
        StatusQuery::Uptime => vec![uptime_card(raw_query, &status.uptime_secs, now_unix)],
        StatusQuery::LocalIp => vec![local_ip_card(raw_query, &status.local_ip)],
    };
    Some(results)
}

fn status_result(
    raw_query: &str,
    expression: String,
    output: String,
    copy_value: String,
) -> EvaluationResult {
    EvaluationResult::new(
        EvalModule::System,
        raw_query,
        expression,
        output,
        copy_value,
        None,
        Vec::new(),
    )
}

fn battery_card(raw_query: &str, battery: &Field<Option<BatteryInfo>>) -> EvaluationResult {
    match battery {
        Field::Unavailable(message) => status_result(
            raw_query,
            format!("Battery · {message}"),
            "Battery unavailable".to_owned(),
            "Battery unavailable".to_owned(),
        )
        .without_history(),
        Field::Ready(None) => status_result(
            raw_query,
            "System · desktop or AC power".to_owned(),
            "No battery detected".to_owned(),
            "No battery detected".to_owned(),
        ),
        Field::Ready(Some(info)) => {
            let state_label = match info.state {
                BatteryState::Charging => "Charging",
                BatteryState::Discharging => "On battery",
                BatteryState::Full => "Fully charged",
                BatteryState::NotCharging => "Plugged in",
                BatteryState::Unknown => "Battery status",
            };
            let output = match info.percent {
                Some(percent) => format!("{percent}% · {state_label}"),
                None => state_label.to_owned(),
            };
            let detail = battery_detail(info);
            status_result(
                raw_query,
                format!("Battery · {detail}"),
                output.clone(),
                output,
            )
        }
    }
}

fn battery_detail(info: &BatteryInfo) -> String {
    match (info.state, info.minutes_remaining) {
        (BatteryState::Discharging, Some(mins)) => {
            format!("≈ {} remaining", format_minutes(mins))
        }
        (BatteryState::Charging, Some(mins)) => format!("≈ {} until full", format_minutes(mins)),
        (BatteryState::Full, _) => "Fully charged".to_owned(),
        (BatteryState::NotCharging, _) => "Plugged in, not charging".to_owned(),
        (BatteryState::Discharging, None) => "On battery".to_owned(),
        (BatteryState::Charging, None) => "Charging".to_owned(),
        (BatteryState::Unknown, _) => "Status unavailable".to_owned(),
    }
}

fn disk_cards(raw_query: &str, disks: &Field<Vec<DiskInfo>>) -> Vec<EvaluationResult> {
    match disks {
        Field::Unavailable(message) => vec![
            status_result(
                raw_query,
                format!("Storage · {message}"),
                "Disk information unavailable".to_owned(),
                "Disk information unavailable".to_owned(),
            )
            .without_history(),
        ],
        Field::Ready(disks) if disks.is_empty() => vec![status_result(
            raw_query,
            "Storage · no local drives detected".to_owned(),
            "No local drives detected".to_owned(),
            "No local drives detected".to_owned(),
        )],
        Field::Ready(disks) => disks
            .iter()
            .enumerate()
            .map(|(index, disk)| {
                let used = used_percent(disk.total_bytes, disk.free_bytes);
                let free = format_bytes(disk.free_bytes);
                let total = format_bytes(disk.total_bytes);
                let output = format!("{} · {free} free of {total}", disk.mount);
                let expression = if disk.name.trim().is_empty() {
                    format!("{used}% used")
                } else {
                    format!("{used}% used · {}", disk.name.trim())
                };
                let copy = format!("{} · {free} free of {total} ({used}% used)", disk.mount);
                let mut result = status_result(raw_query, expression, output, copy);
                result.id = format!(
                    "eval:system:disk:{index}:{}",
                    disk.mount.to_ascii_lowercase()
                );
                result
            })
            .collect(),
    }
}

fn memory_card(raw_query: &str, memory: &Field<MemoryInfo>) -> EvaluationResult {
    match memory {
        Field::Unavailable(message) => status_result(
            raw_query,
            format!("Memory · {message}"),
            "Memory unavailable".to_owned(),
            "Memory unavailable".to_owned(),
        )
        .without_history(),
        Field::Ready(info) if info.total_bytes == 0 => status_result(
            raw_query,
            "Memory · total size unavailable".to_owned(),
            "Memory unavailable".to_owned(),
            "Memory unavailable".to_owned(),
        )
        .without_history(),
        Field::Ready(info) => {
            let available = info.available_bytes.min(info.total_bytes);
            let used = used_percent(info.total_bytes, available);
            let free = format_bytes(available);
            let total = format_bytes(info.total_bytes);
            let output = format!("{free} free of {total}");
            let copy = format!("{free} free of {total} ({used}% used)");
            status_result(
                raw_query,
                format!("{used}% used · {total} RAM"),
                output,
                copy,
            )
        }
    }
}

fn uptime_card(raw_query: &str, uptime: &Field<u64>, now_unix: u64) -> EvaluationResult {
    match uptime {
        Field::Unavailable(message) => status_result(
            raw_query,
            format!("System · {message}"),
            "Uptime unavailable".to_owned(),
            "Uptime unavailable".to_owned(),
        )
        .without_history(),
        Field::Ready(secs) => {
            let output = format_uptime(*secs);
            let boot = boot_time_label(*secs, now_unix);
            let expression = match boot {
                Some(label) => format!("Up since {label}"),
                None => "System uptime".to_owned(),
            };
            status_result(raw_query, expression, output.clone(), output)
        }
    }
}

fn local_ip_card(raw_query: &str, local_ip: &Field<String>) -> EvaluationResult {
    match local_ip {
        Field::Unavailable(message) => status_result(
            raw_query,
            format!("Network · {message}"),
            "Local IP unavailable".to_owned(),
            "Local IP unavailable".to_owned(),
        )
        .without_history(),
        Field::Ready(ip) => status_result(
            raw_query,
            "Local IPv4 address".to_owned(),
            ip.clone(),
            ip.clone(),
        ),
    }
}

pub fn format_minutes(total: u32) -> String {
    let hours = total / 60;
    let minutes = total % 60;
    if hours > 0 && minutes > 0 {
        format!("{hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h")
    } else {
        format!("{minutes}m")
    }
}

pub fn format_uptime(secs: u64) -> String {
    let minutes = secs / 60;
    let days = minutes / (24 * 60);
    let hours = (minutes / 60) % 24;
    let mins = minutes % 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}d {hours}h {mins}m")
        } else {
            format!("{days}d {mins}m")
        }
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

pub fn used_percent(total: u64, free: u64) -> u64 {
    if total == 0 {
        return 0;
    }
    let used = total.saturating_sub(free) as u128;
    ((used * 100 + u128::from(total) / 2) / u128::from(total)) as u64
}

fn boot_time_label(uptime_secs: u64, now_unix: u64) -> Option<String> {
    let boot = now_unix.checked_sub(uptime_secs)?;
    let dt = chrono::DateTime::from_timestamp(boot as i64, 0)?.with_timezone(&chrono::Local);
    Some(dt.format("%a %-d %b %Y %H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(name: &str, mount: &str, total_gib: u64, free_gib: u64) -> DiskInfo {
        let gib = 1024 * 1024 * 1024;
        DiskInfo {
            name: name.to_owned(),
            mount: mount.to_owned(),
            total_bytes: total_gib * gib,
            free_bytes: free_gib * gib,
        }
    }

    #[test]
    fn parses_status_queries() {
        assert_eq!(parse_query("battery"), Some(StatusQuery::Battery));
        assert_eq!(
            parse_query("  Battery   Status "),
            Some(StatusQuery::Battery)
        );
        assert_eq!(parse_query("disk"), Some(StatusQuery::Disk));
        assert_eq!(parse_query("disk space"), Some(StatusQuery::Disk));
        assert_eq!(parse_query("free space"), Some(StatusQuery::Disk));
        assert_eq!(parse_query("drives"), Some(StatusQuery::Disk));
        assert_eq!(parse_query("memory"), Some(StatusQuery::Memory));
        assert_eq!(parse_query(" Free   Memory "), Some(StatusQuery::Memory));
        assert_eq!(parse_query("ram"), Some(StatusQuery::Memory));
        assert_eq!(parse_query("uptime"), Some(StatusQuery::Uptime));
        assert_eq!(parse_query("local ip"), Some(StatusQuery::LocalIp));
        assert_eq!(parse_query(" LAN IP "), Some(StatusQuery::LocalIp));
        assert_eq!(parse_query("my ip"), None);
        assert_eq!(parse_query("battery charging"), None);
        assert_eq!(parse_query("disk cleanup"), None);
    }

    #[test]
    fn formats_bytes_uptime_and_percentages() {
        let gib = 1024 * 1024 * 1024;
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(500 * gib), "500 GB");
        assert_eq!(format_bytes(1536 * gib), "1.50 TB");
        assert_eq!(format_uptime(30), "0m");
        assert_eq!(format_uptime(90), "1m");
        assert_eq!(format_uptime(3 * 3600 + 12 * 60), "3h 12m");
        assert_eq!(format_uptime(3 * 86400 + 4 * 3600 + 12 * 60), "3d 4h 12m");
        assert_eq!(format_minutes(134), "2h 14m");
        assert_eq!(format_minutes(45), "45m");
        assert_eq!(format_minutes(120), "2h");
        assert_eq!(used_percent(500 * gib, 211 * gib), 58);
        assert_eq!(used_percent(0, 0), 0);
    }

    #[test]
    fn builds_battery_cards_for_present_desktop_and_unavailable() {
        let status = SystemStatusInfo {
            battery: Field::Ready(Some(BatteryInfo {
                percent: Some(87),
                state: BatteryState::Charging,
                minutes_remaining: Some(65),
            })),
            ..Default::default()
        };
        let cards = evaluate("battery", "battery", &status, 1_800_000_000).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].module, EvalModule::System);
        assert_eq!(cards[0].formatted_output, "87% · Charging");
        assert_eq!(
            cards[0].normalized_expression,
            "Battery · ≈ 1h 5m until full"
        );
        assert_eq!(cards[0].copy_value, "87% · Charging");

        let desktop = SystemStatusInfo {
            battery: Field::Ready(None),
            ..Default::default()
        };
        let cards = evaluate("battery status", "battery status", &desktop, 0).unwrap();
        assert_eq!(cards[0].formatted_output, "No battery detected");

        let unavailable = SystemStatusInfo::default();
        let cards = evaluate("battery", "battery", &unavailable, 0).unwrap();
        assert_eq!(cards[0].formatted_output, "Battery unavailable");
        assert!(!cards[0].is_history_eligible());
    }

    #[test]
    fn builds_one_disk_card_per_volume() {
        let status = SystemStatusInfo {
            disks: Field::Ready(vec![
                disk("OS", "C:", 500, 211),
                disk("Data", "D:", 1000, 400),
            ]),
            ..Default::default()
        };
        let cards = evaluate("disk", "disk", &status, 0).unwrap();
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].formatted_output, "C: · 211 GB free of 500 GB");
        assert_eq!(cards[0].normalized_expression, "58% used · OS");
        assert_eq!(cards[0].copy_value, "C: · 211 GB free of 500 GB (58% used)");
        assert_eq!(cards[0].module, EvalModule::System);
        assert_ne!(cards[0].id, cards[1].id);
        assert_eq!(cards[1].formatted_output, "D: · 400 GB free of 1000 GB");
        assert_eq!(cards[1].normalized_expression, "60% used · Data");

        let empty = SystemStatusInfo {
            disks: Field::Ready(Vec::new()),
            ..Default::default()
        };
        assert_eq!(
            evaluate("drives", "drives", &empty, 0).unwrap()[0].formatted_output,
            "No local drives detected"
        );
    }

    #[test]
    fn builds_memory_card_for_ready_and_unavailable() {
        let gib = 1024 * 1024 * 1024;
        let status = SystemStatusInfo {
            memory: Field::Ready(MemoryInfo {
                total_bytes: 16 * gib,
                available_bytes: 9 * gib,
            }),
            ..Default::default()
        };
        let cards = evaluate("memory", "memory", &status, 0).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].module, EvalModule::System);
        assert_eq!(cards[0].formatted_output, "9.00 GB free of 16.0 GB");
        assert_eq!(cards[0].normalized_expression, "44% used · 16.0 GB RAM");
        assert_eq!(cards[0].copy_value, "9.00 GB free of 16.0 GB (44% used)");

        let clamped = SystemStatusInfo {
            memory: Field::Ready(MemoryInfo {
                total_bytes: 8 * gib,
                available_bytes: 99 * gib,
            }),
            ..Default::default()
        };
        let cards = evaluate("ram", "ram", &clamped, 0).unwrap();
        assert_eq!(cards[0].formatted_output, "8.00 GB free of 8.00 GB");
        assert_eq!(cards[0].normalized_expression, "0% used · 8.00 GB RAM");

        let unavailable = SystemStatusInfo::default();
        let cards = evaluate("memory", "memory", &unavailable, 0).unwrap();
        assert_eq!(cards[0].formatted_output, "Memory unavailable");
        assert!(!cards[0].is_history_eligible());
    }

    #[test]
    fn builds_uptime_and_local_ip_cards() {
        let status = SystemStatusInfo {
            uptime_secs: Field::Ready(3 * 86400 + 4 * 3600 + 12 * 60),
            local_ip: Field::Ready("192.168.1.42".to_owned()),
            ..Default::default()
        };
        let cards = evaluate("uptime", "uptime", &status, 1_800_000_000).unwrap();
        assert_eq!(cards[0].formatted_output, "3d 4h 12m");
        assert!(cards[0].normalized_expression.starts_with("Up since "));

        let cards = evaluate("local ip", "local ip", &status, 0).unwrap();
        assert_eq!(cards[0].formatted_output, "192.168.1.42");
        assert_eq!(cards[0].normalized_expression, "Local IPv4 address");
        assert_eq!(cards[0].copy_value, "192.168.1.42");
        assert!(evaluate("not a status", "not a status", &status, 0).is_none());
    }
}
