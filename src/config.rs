#[derive(Clone, Copy)]
pub struct Config {
    pub wifi_ssid: &'static str,
    pub wifi_password: &'static str,
    pub mqtt_broker_host: &'static str,
    pub mqtt_broker_port: u16,
    pub mqtt_username: &'static str,
    pub mqtt_password: &'static str,
}

const CONFIG_TOML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/device_config.toml"));

pub fn load() -> Config {
    let wifi_ssid = get_str("wifi_ssid", "admin");
    let wifi_password = get_str("wifi_password", "password");
    let mqtt_broker_host = get_str("mqtt_broker_host", "192.168.86.20");
    let mqtt_broker_port = get_u16("mqtt_broker_port", 1883);
    let mqtt_username = get_str("mqtt_username", "mqtt");
    let mqtt_password = get_str("mqtt_password", "yourpassword");

    Config {
        wifi_ssid,
        wifi_password,
        mqtt_broker_host,
        mqtt_broker_port,
        mqtt_username,
        mqtt_password,
    }
}

fn get_str(key: &str, default: &'static str) -> &'static str {
    match find_value(key) {
        Some(v) if !v.is_empty() => v,
        _ => default,
    }
}

fn get_u16(key: &str, default: u16) -> u16 {
    match find_value(key) {
        Some(v) => v.parse::<u16>().unwrap_or(default),
        None => default,
    }
}

fn find_value(key: &str) -> Option<&'static str> {
    for line in CONFIG_TOML.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line.split_once('=')?;
        if k.trim() != key {
            continue;
        }
        let mut v = v.trim();
        if let Some(stripped) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            v = stripped;
        }
        return Some(v);
    }
    None
}
