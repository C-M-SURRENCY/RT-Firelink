#![allow(dead_code)]

use embassy_net::dns::DnsQueryType;
use embassy_net::{IpAddress, Ipv4Address};
use embassy_time::{with_timeout, Duration, TimeoutError};
use crate::wifi::WifiStack;

#[derive(Debug)]
pub enum MqttError {
    Dns,
    Connect,
    Io,
    Protocol,
    Timeout,
}

pub async fn publish(
    wifi: &WifiStack,
    broker_host: &str,
    broker_port: u16,
    client_id: &str,
    username: &str,
    password: &str,
    topic: &str,
    payload: &[u8],
    retain: bool,
) -> Result<(), MqttError> {
    let broker_ip = match parse_ipv4(broker_host) {
        Some(ip) => IpAddress::Ipv4(ip),
        None => wifi
            .dns_query(broker_host, DnsQueryType::A)
            .await
            .map_err(|_| MqttError::Dns)?,
    };

    let mut rx_buf = [0u8; 1024];
    let mut tx_buf = [0u8; 1024];
    let mut socket = wifi
        .make_and_connect_tcp_socket(broker_ip, broker_port, &mut rx_buf, &mut tx_buf)
        .await
        .map_err(|_| MqttError::Connect)?;

    mqtt_connect(&mut socket, client_id, username, password).await?;
    mqtt_publish(&mut socket, topic, payload, retain).await?;
    mqtt_disconnect(&mut socket).await?;
    socket.close();
    Ok(())
}

fn parse_ipv4(host: &str) -> Option<Ipv4Address> {
    let mut parts = host.split('.');
    let a = parts.next()?.parse::<u8>().ok()?;
    let b = parts.next()?.parse::<u8>().ok()?;
    let c = parts.next()?.parse::<u8>().ok()?;
    let d = parts.next()?.parse::<u8>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(Ipv4Address::new(a, b, c, d))
}

async fn mqtt_connect(
    socket: &mut embassy_net::tcp::TcpSocket<'_>,
    client_id: &str,
    username: &str,
    password: &str,
) -> Result<(), MqttError> {
    let mut buf = [0u8; 256];
    let len = encode_connect_packet(&mut buf, client_id, username, password, 30);
    write_all(socket, &buf[..len]).await?;
    socket.flush().await.map_err(|_| MqttError::Io)?;

    let mut connack = [0u8; 4];
    read_exact_timeout(socket, &mut connack, Duration::from_secs(5)).await?;
    if connack[0] != 0x20 || connack[1] != 0x02 || connack[3] != 0x00 {
        return Err(MqttError::Protocol);
    }
    Ok(())
}

async fn mqtt_publish(
    socket: &mut embassy_net::tcp::TcpSocket<'_>,
    topic: &str,
    payload: &[u8],
    retain: bool,
) -> Result<(), MqttError> {
    let mut buf = [0u8; 512];
    let len = encode_publish_packet(&mut buf, topic, payload, retain);
    write_all(socket, &buf[..len]).await?;
    socket.flush().await.map_err(|_| MqttError::Io)?;
    Ok(())
}

async fn mqtt_disconnect(
    socket: &mut embassy_net::tcp::TcpSocket<'_>,
) -> Result<(), MqttError> {
    let buf = [0xE0u8, 0x00u8];
    write_all(socket, &buf).await?;
    socket.flush().await.map_err(|_| MqttError::Io)?;
    Ok(())
}

fn encode_connect_packet(
    buf: &mut [u8],
    client_id: &str,
    username: &str,
    password: &str,
    keep_alive_sec: u16,
) -> usize {
    let mut i = 0;
    buf[i] = 0x10;
    i += 1;

    let mut vh_payload = [0u8; 192];
    let mut j = 0;
    j += encode_str(&mut vh_payload[j..], "MQTT");
    vh_payload[j] = 0x04;
    j += 1;
    let mut flags = 0x02; // clean session
    if !username.is_empty() {
        flags |= 0x80;
    }
    if !password.is_empty() {
        flags |= 0x40;
    }
    vh_payload[j] = flags;
    j += 1;
    vh_payload[j] = (keep_alive_sec >> 8) as u8;
    vh_payload[j + 1] = (keep_alive_sec & 0xFF) as u8;
    j += 2;
    j += encode_str(&mut vh_payload[j..], client_id);
    if !username.is_empty() {
        j += encode_str(&mut vh_payload[j..], username);
    }
    if !password.is_empty() {
        j += encode_str(&mut vh_payload[j..], password);
    }

    i += encode_remaining_len(&mut buf[i..], j);
    buf[i..i + j].copy_from_slice(&vh_payload[..j]);
    i + j
}

fn encode_publish_packet(buf: &mut [u8], topic: &str, payload: &[u8], retain: bool) -> usize {
    let mut i = 0;
    buf[i] = if retain { 0x31 } else { 0x30 };
    i += 1;

    let mut header = [0u8; 256];
    let mut h = 0;
    h += encode_str(&mut header[h..], topic);
    header[h..h + payload.len()].copy_from_slice(payload);
    h += payload.len();

    i += encode_remaining_len(&mut buf[i..], h);
    buf[i..i + h].copy_from_slice(&header[..h]);
    i + h
}

fn encode_str(buf: &mut [u8], s: &str) -> usize {
    let len = s.len();
    buf[0] = ((len >> 8) & 0xFF) as u8;
    buf[1] = (len & 0xFF) as u8;
    buf[2..2 + len].copy_from_slice(s.as_bytes());
    2 + len
}

fn encode_remaining_len(buf: &mut [u8], mut len: usize) -> usize {
    let mut i = 0;
    loop {
        let mut encoded = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            encoded |= 0x80;
        }
        buf[i] = encoded;
        i += 1;
        if len == 0 {
            break;
        }
    }
    i
}

async fn write_all(
    socket: &mut embassy_net::tcp::TcpSocket<'_>,
    mut data: &[u8],
) -> Result<(), MqttError> {
    while !data.is_empty() {
        let n = socket.write(data).await.map_err(|_| MqttError::Io)?;
        if n == 0 {
            return Err(MqttError::Io);
        }
        data = &data[n..];
    }
    Ok(())
}

async fn read_exact_timeout(
    socket: &mut embassy_net::tcp::TcpSocket<'_>,
    buf: &mut [u8],
    timeout: Duration,
) -> Result<(), MqttError> {
    let mut offset = 0;
    while offset < buf.len() {
        let read_fut = socket.read(&mut buf[offset..]);
        let res = with_timeout(timeout, read_fut).await;
        match res {
            Ok(Ok(0)) => return Err(MqttError::Io),
            Ok(Ok(n)) => offset += n,
            Ok(Err(_)) => return Err(MqttError::Io),
            Err(TimeoutError) => return Err(MqttError::Timeout),
        }
    }
    Ok(())
}
