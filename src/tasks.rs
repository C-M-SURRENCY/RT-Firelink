use embassy_executor::task;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{with_timeout, Duration, Ticker, Timer};
use crate::wifi::WifiStack;
use esp_hal::gpio::{AnyPin, Input, InputConfig, Pull, Output, Level};
use esp_hal::timer::timg::Wdt;
use esp_hal::peripherals::TIMG0;
use crate::{config::Config, mqtt};

#[derive(Copy, Clone)]
pub struct Ps4Event {
    pub state: Ps4State,
}

#[derive(Copy, Clone, Eq, PartialEq)]
pub enum Ps4State {
    Idle,
    Breathing,
    Solid,
    Transitioning,
}


struct Ps4StateMachine {
    state: Ps4State,
    last_level: bool,
    last_sample_ms: u64,
    last_edge_ms: u64,
    last_rise_ms: u64,
    last_high_ms: u64,
    last_period_ms: u64,
    high_run_ms: u64,
    low_run_ms: u64,
    transition_until_ms: u64,
}

impl Ps4StateMachine {
    const SAMPLE_MS: u64 = 50;
    const SOLID_MIN_MS: u64 = 1000;
    const IDLE_MIN_MS: u64 = 3000;
    const BREATH_PERIOD_MIN_MS: u64 = 1200;
    const BREATH_PERIOD_MAX_MS: u64 = 6000;
    const BREATH_HIGH_MAX_MS: u64 = 400;
    const TRANSITION_HOLD_MS: u64 = 2000;

    fn new() -> Self {
        Self {
            state: Ps4State::Idle,
            last_level: false,
            last_sample_ms: 0,
            last_edge_ms: 0,
            last_rise_ms: 0,
            last_high_ms: 0,
            last_period_ms: 0,
            high_run_ms: 0,
            low_run_ms: 0,
            transition_until_ms: 0,
        }
    }

    fn update(&mut self, now_ms: u64, level: bool) -> Option<Ps4State> {
        let dt = now_ms.saturating_sub(self.last_sample_ms);
        self.last_sample_ms = now_ms;

        if level {
            self.high_run_ms = self.high_run_ms.saturating_add(dt);
            self.low_run_ms = 0;
        } else {
            self.low_run_ms = self.low_run_ms.saturating_add(dt);
            self.high_run_ms = 0;
        }

        if level != self.last_level {
            if level {
                if self.last_rise_ms != 0 {
                    self.last_period_ms = now_ms.saturating_sub(self.last_rise_ms);
                }
                self.last_rise_ms = now_ms;
            } else if self.last_level {
                self.last_high_ms = now_ms.saturating_sub(self.last_edge_ms);
            }

            self.last_edge_ms = now_ms;
            self.last_level = level;
        }

        let mut next_state = self.state;
        if self.high_run_ms >= Self::SOLID_MIN_MS {
            next_state = Ps4State::Solid;
        } else if self.low_run_ms >= Self::IDLE_MIN_MS {
            next_state = Ps4State::Idle;
        } else if self.last_period_ms >= Self::BREATH_PERIOD_MIN_MS
            && self.last_period_ms <= Self::BREATH_PERIOD_MAX_MS
            && self.last_high_ms > 0
            && self.last_high_ms <= Self::BREATH_HIGH_MAX_MS
        {
            next_state = Ps4State::Breathing;
        } else if now_ms >= self.transition_until_ms {
            next_state = Ps4State::Transitioning;
        }

        if next_state != self.state {
            self.state = next_state;
            if next_state == Ps4State::Transitioning {
                self.transition_until_ms = now_ms + Self::TRANSITION_HOLD_MS;
            }
            return Some(next_state);
        }

        None
    }
}

pub static PS4_EVENTS: Channel<CriticalSectionRawMutex, Ps4Event, 16> = Channel::new();

#[task]
pub async fn ps4_task(mut pin: AnyPin<'static>) {
    let mut machine = Ps4StateMachine::new();
    let mut ticker = Ticker::every(Duration::from_millis(Ps4StateMachine::SAMPLE_MS));
    let mut now_ms: u64 = 0;
    let input = Input::new(pin.reborrow(), InputConfig::default().with_pull(Pull::Down));

    loop {
        ticker.next().await;
        now_ms = now_ms.wrapping_add(Ps4StateMachine::SAMPLE_MS);

        let level = input.is_high();
        if let Some(state) = machine.update(now_ms, level) {
            let event = Ps4Event { state };
            PS4_EVENTS.send(event).await;
        }
    }
}

#[task]
pub async fn ha_task(wifi: &'static WifiStack, mut rest_led: Output<'static>, cfg: Config) {
    const CLIENT_ID: &str = "rt-firelink";
    const STATE_TOPIC: &str = "homeassistant/sensor/ps4/state";
    const DISCOVERY_TOPIC: &str = "homeassistant/sensor/ps4/config";
    const DISCOVERY_PAYLOAD: &str = r#"{"name":"PS4 State","state_topic":"homeassistant/sensor/ps4/state","unique_id":"ps4_state","device":{"identifiers":["rt-firelink"],"name":"RT Firelink","manufacturer":"Custom","model":"ESP32-C3"}}"#;

    let mut discovery_sent = false;
    loop {
        let event = PS4_EVENTS.receive().await;
        let state = match event.state {
            Ps4State::Idle => "off",
            Ps4State::Breathing => "rest",
            Ps4State::Solid => "on",
            Ps4State::Transitioning => "transition",
        };
        if event.state == Ps4State::Breathing {
            rest_led.set_level(Level::High);
        } else {
            rest_led.set_level(Level::Low);
        }

        match with_timeout(Duration::from_secs(10), wifi.wait_for_connected()).await {
            Ok(_) => {}
            Err(_) => continue,
        }

        if !discovery_sent {
            let res = mqtt::publish(
                wifi,
                cfg.mqtt_broker_host,
                cfg.mqtt_broker_port,
                CLIENT_ID,
                cfg.mqtt_username,
                cfg.mqtt_password,
                DISCOVERY_TOPIC,
                DISCOVERY_PAYLOAD.as_bytes(),
                true,
            )
            .await;
            discovery_sent = true;
            let _ = res;
        }

        let mut published = false;
        for _ in 0..3 {
            let res = mqtt::publish(
                wifi,
                cfg.mqtt_broker_host,
                cfg.mqtt_broker_port,
                CLIENT_ID,
                cfg.mqtt_username,
                cfg.mqtt_password,
                STATE_TOPIC,
                state.as_bytes(),
                true,
            )
            .await
            ;
            if res.is_ok() {
                published = true;
                break;
            }
            Timer::after(Duration::from_secs(2)).await;
        }

        let _ = published;
    }
}

#[task]
pub async fn watchdog_task(mut wdt: Wdt<TIMG0<'static>>) {
    let mut ticker = Ticker::every(Duration::from_millis(500));
    loop {
        ticker.next().await;
        wdt.feed();
    }
}

// Queue stays in SystemState; no public alias needed here.
