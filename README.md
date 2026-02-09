# RT Firelink (ESP32-C3 PS4 State → Home Assistant)

RT Firelink reads a PS4 status signal on a GPIO pin, infers the console state
(off/rest/on/transition), publishes it to Home Assistant over MQTT, and drives
a dedicated "rest" LED on a separate pin.

## Features
- **Bare‑metal `no_std`** Rust for ESP32‑C3
- **State machine** for PS4 power state detection
- **MQTT publish** with Home Assistant auto‑discovery
- **Rest LED output** (GPIO4)
- **Watchdog** enabled

## Hardware
- Board: ESP32‑C3 (XIAO/Seed Studio class)
- PS4 status input: `GPIO2` (D0 on XIAO ESP32‑C3)
- Rest LED output: `GPIO4`
- Power: 3.3V

## PS4 State Mapping
- `off` → Idle
- `rest` → Breathing
- `on` → Solid
- `transition` → Boot/noisy period

## MQTT
The device publishes:
- **Discovery**: `homeassistant/sensor/ps4/config` (retained)
- **State**: `homeassistant/sensor/ps4/state` (retained)

Payload values: `off`, `rest`, `on`, `transition`

Current broker settings live in `device_config.toml`.
Use `device_config.example.toml` as a template, then rename it to
`device_config.toml` (remove the `.example` suffix) before compiling.
- `mqtt_broker_host`
- `mqtt_broker_port`
- `mqtt_username`
- `mqtt_password`

### Home Assistant Setup
1. Install and start **Mosquitto broker** add‑on.
2. Create an MQTT user (`mqtt` / `yourpassword`) or update the firmware with your credentials.
3. Add the MQTT integration in Home Assistant.
4. Power the ESP32‑C3. Home Assistant should auto‑discover the sensor.

## Build and Flash
```
cargo build --release
espflash flash --min-chip-rev 0.4 --port COM8 target\riscv32imc-unknown-none-elf\release\rt-firelink
```

Monitor (optional):
```
espflash monitor --port COM8 --baud 115200 --log-format serial
```

## Notes
- This build has **no logging** for maximum efficiency.
- Wi‑Fi SSID/password and MQTT broker/credentials are loaded from `device_config.toml`
  at build time.

## Files of Interest
- `src/main.rs`: startup, tasks, and GPIO wiring
- `src/tasks.rs`: PS4 state machine + MQTT publishing + rest LED logic
- `src/mqtt.rs`: minimal MQTT v3.1.1 client
- `src/wifi.rs`: Wi‑Fi init and connection
