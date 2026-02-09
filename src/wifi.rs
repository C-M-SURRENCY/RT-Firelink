use alloc::boxed::Box;
use embassy_executor::Spawner;
use embassy_net::dns::DnsQueryType;
use embassy_net::tcp::{ConnectError, TcpSocket};
use embassy_net::{IpAddress, Runner, Stack, StackResources, StaticConfigV4};
use embassy_time::{Duration, Timer};
use esp_hal::{peripherals::WIFI, rng::Rng};
use esp_radio::{
    init,
    wifi::{
        self, ClientConfig, ModeConfig, ScanConfig, ScanTypeConfig, WifiController, WifiDevice,
        WifiEvent,
    },
    Controller,
};

pub struct WifiStack {
    pub stack: Stack<'static>,
}

impl WifiStack {
    pub async fn wait_for_connected(&self) -> Option<StaticConfigV4> {
        while !self.stack.is_link_up() {
            Timer::after(Duration::from_millis(500)).await;
        }

        loop {
            if let Some(config) = self.stack.config_v4() {
                return Some(config);
            }
            Timer::after(Duration::from_millis(500)).await;
        }
    }

    pub async fn dns_query(
        &self,
        addr: &str,
        query_type: DnsQueryType,
    ) -> Result<IpAddress, embassy_net::dns::Error> {
        let res = self.stack.dns_query(addr, query_type).await?;
        Ok(res[0])
    }

    pub async fn make_and_connect_tcp_socket<'a>(
        &self,
        addr: IpAddress,
        port: u16,
        rx_buffer: &'a mut [u8],
        tx_buffer: &'a mut [u8],
    ) -> Result<TcpSocket<'a>, ConnectError> {
        let mut socket = TcpSocket::new(self.stack, rx_buffer, tx_buffer);
        socket.connect((addr, port)).await?;
        Ok(socket)
    }
}

pub async fn init_wifi(
    spawner: Spawner,
    wifi: WIFI<'static>,
    ssid: &'static str,
    password: &'static str,
    do_scan: bool,
) -> WifiStack {
    let rng = Rng::new();
    let init: &'static Controller<'static> = Box::leak(Box::new(init().unwrap()));
    let (controller, interfaces) = wifi::new(&init, wifi, Default::default()).unwrap();
    let wifi_interface = interfaces.sta;

    let config = embassy_net::Config::dhcpv4(Default::default());
    let seed = (rng.random() as u64) << 32 | rng.random() as u64;

    let (stack, runner) = embassy_net::new(
        wifi_interface,
        config,
        Box::leak(Box::new(StackResources::<3>::new())),
        seed,
    );

    let mut controller = controller;
    if do_scan {
        scan_networks(&mut controller, ssid, password).await;
    }

    spawner.spawn(connection(controller, ssid, password)).ok();
    spawner.spawn(net_task(runner)).ok();

    WifiStack { stack }
}

#[embassy_executor::task]
async fn net_task(mut runner: Runner<'static, WifiDevice<'static>>) {
    runner.run().await
}

#[embassy_executor::task]
async fn connection(mut controller: WifiController<'static>, ssid: &'static str, password: &'static str) {
    let client_config = ModeConfig::Client(
        ClientConfig::default()
            .with_ssid(ssid.try_into().unwrap())
            .with_password(password.try_into().unwrap()),
    );

    loop {
        if !matches!(controller.is_started(), Ok(true)) {
            controller.set_config(&client_config).unwrap();
            controller.start_async().await.unwrap();
        }

        unsafe {
            // Necessary to be able to establish a connection on esp32c3
            let _ = esp_wifi_sys::include::esp_wifi_set_max_tx_power(36);
        }

        match controller.connect_async().await {
            Ok(_) => match esp_radio::wifi::sta_state() {
                wifi::WifiStaState::Connected => {
                    controller.wait_for_event(WifiEvent::StaDisconnected).await;
                    Timer::after(Duration::from_millis(5000)).await;
                }
                _ => {}
            },
            Err(_) => {
                Timer::after(Duration::from_millis(5000)).await;
            }
        }
    }
}

async fn scan_networks(
    controller: &mut WifiController<'static>,
    ssid: &'static str,
    password: &'static str,
) {
    let client_config = ModeConfig::Client(
        ClientConfig::default()
            .with_ssid(ssid.try_into().unwrap())
            .with_password(password.try_into().unwrap()),
    );

    controller.set_config(&client_config).ok();
    controller.start_async().await.ok();

    let scan_cfg = ScanConfig::default()
        .with_show_hidden(true)
        .with_scan_type(ScanTypeConfig::Active {
            min: core::time::Duration::from_millis(10),
            max: core::time::Duration::from_millis(20),
        })
        .with_max(20);

    let _ = controller.scan_with_config_async(scan_cfg).await;
}
