//! Encrypted UDP pointer channel.

use parking_lot::Mutex;
use prost::Message;
use relay_core::proto::v1::{PointerPacket, pointer_packet};
use relay_core::udp_crypto::Opener;
use relay_platform::Platform;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

/// The UDP session of the currently authenticated phone.
pub struct UdpSession {
    pub opener: Opener,
    pub peer_ip: IpAddr,
    pub last_ack: Option<Instant>,
}

pub type UdpSlot = Arc<Mutex<Option<UdpSession>>>;

const ACK_EVERY: Duration = Duration::from_millis(1000);

pub async fn run(socket: UdpSocket, slot: UdpSlot, platform: Arc<dyn Platform>) {
    let mut buf = [0u8; 2048];
    loop {
        let (n, from) = match socket.recv_from(&mut buf).await {
            Ok(v) => v,
            Err(e) => {
                tracing::debug!("udp recv: {e}");
                continue;
            }
        };
        let (packet, ack) = {
            let mut guard = slot.lock();
            let Some(session) = guard.as_mut() else {
                continue;
            };
            if from.ip() != session.peer_ip {
                continue;
            }
            let Some(plain) = session.opener.open(&buf[..n]) else {
                continue;
            };
            let ack = session.last_ack.is_none_or(|t| t.elapsed() >= ACK_EVERY);
            if ack {
                session.last_ack = Some(Instant::now());
            }
            (PointerPacket::decode(plain.as_slice()).ok(), ack)
        };
        if ack {
            send_ack(&socket, from).await;
        }
        match packet.and_then(|p| p.payload) {
            Some(pointer_packet::Payload::Move(m)) => {
                platform.move_pointer(f64::from(m.dx), f64::from(m.dy))
            }
            Some(pointer_packet::Payload::Scroll(s)) => {
                platform.scroll(f64::from(s.dx), f64::from(s.dy))
            }
            None => {}
        }
    }
}

async fn send_ack(socket: &UdpSocket, to: SocketAddr) {
    let _ = socket.send_to(&[0x01], to).await;
}
