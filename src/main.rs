#![no_std]
#![no_main]

extern crate alloc;

mod mqtt;
mod tasks;
mod wifi;
mod config;
use esp_backtrace as _;
use alloc::boxed::Box;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{AnyPin, Output, OutputConfig, Pin, Level};
use esp_hal::timer::timg::{MwdtStage, TimerGroup};
use esp_hal::time::Duration as HalDuration;
use esp_hal::interrupt::software::SoftwareInterruptControl;
use embassy_executor::Spawner;
use embassy_time::{Duration, Timer};
use tasks::{ha_task, ps4_task, watchdog_task};
use wifi::init_wifi;

// This macro creates the App Descriptor header that espflash is looking for
esp_bootloader_esp_idf::esp_app_desc!();

#[used]
#[link_section = ".rt_firelink"]
static mut RT_FIRELINK_TRACE: [u8; 256] = [0; 256];


#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let timer0 = timg0.timer0;
    let mut wdt = timg0.wdt;
    let software_interrupt = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timer0, software_interrupt.software_interrupt0);
    esp_alloc::heap_allocator!(size: 120 * 1024);

    // PS4 status line placeholder: GPIO2 (D0).
    let ps4_pin: AnyPin<'static> = peripherals.GPIO2.degrade();

    // Give radio/RTOS a moment before wifi init.
    Timer::after(Duration::from_millis(200)).await;

    let cfg = config::load();
    let wifi = init_wifi(
        spawner,
        peripherals.WIFI,
        cfg.wifi_ssid,
        cfg.wifi_password,
        false,
    )
    .await;
    let wifi = Box::leak(Box::new(wifi));

    wdt.set_timeout(MwdtStage::Stage0, HalDuration::from_millis(2000));
    wdt.enable();

    let rest_led = Output::new(peripherals.GPIO4, Level::Low, OutputConfig::default());

    spawner.spawn(ps4_task(ps4_pin)).ok();
    spawner.spawn(ha_task(wifi, rest_led, cfg)).ok();
    spawner.spawn(watchdog_task(wdt)).ok();

    loop {
        Timer::after(Duration::from_secs(3600)).await;
    }
}
