//! TLS control server: handshake, pairing, auth, and input dispatch.

use crate::app_state::{self, Shared};
use crate::udp::{UdpSession, UdpSlot};
use anyhow::{Context, Result, bail};
use rand::RngExt;
use relay_core::frame::{read_frame, write_frame};
use relay_core::proto::v1::{
    self as pb, AgentState, AuthResult, ClientMessage, HelloAck, PairResult, Pong, ServerMessage,
    VolumeState, client_message::Payload as C, server_message::Payload as S,
};
use relay_core::udp_crypto::Opener;
use relay_platform::{Button, ButtonAction, Key, KeyTarget, Modifiers, Platform};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const VOLUME_POLL: Duration = Duration::from_millis(500);
const PERMISSION_POLL: Duration = Duration::from_secs(2);

pub struct Server {
    pub state: Shared,
    pub platform: Arc<dyn Platform>,
    pub udp: UdpSlot,
    pub udp_port: u16,
    acceptor: TlsAcceptor,
    /// Id of the session currently in control; older sessions close.
    active: watch::Sender<u64>,
    next_session: AtomicU64,
}

impl Server {
    pub fn new(
        state: Shared,
        platform: Arc<dyn Platform>,
        udp: UdpSlot,
        udp_port: u16,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Arc<Self>> {
        // ring keeps the build free of C toolchain requirements (cmake/nasm);
        // post-quantum key exchange is not needed on a LAN.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
            // TLS 1.2 too: Android 9 (minSdk 28) has no TLS 1.3.
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert_der)],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der)),
            )
            .context("loading TLS identity")?;
        Ok(Arc::new(Self {
            state,
            platform,
            udp,
            udp_port,
            acceptor: TlsAcceptor::from(Arc::new(config)),
            active: watch::channel(0).0,
            next_session: AtomicU64::new(1),
        }))
    }

    pub async fn run(self: Arc<Self>, listener: TcpListener) {
        loop {
            let (tcp, peer) = match listener.accept().await {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!("accept: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            };
            let server = self.clone();
            tokio::spawn(async move {
                if let Err(e) = server.handle(tcp, peer).await {
                    tracing::info!("connection {peer} closed: {e:#}");
                }
            });
        }
    }

    async fn handle(self: Arc<Self>, tcp: TcpStream, peer: SocketAddr) -> Result<()> {
        tcp.set_nodelay(true)?;
        let tls = tokio::time::timeout(HANDSHAKE_TIMEOUT, self.acceptor.accept(tcp))
            .await
            .context("TLS handshake timed out")??;
        let (reader, writer) = tokio::io::split(tls);
        let (tx, rx) = mpsc::channel::<ServerMessage>(64);
        let (in_tx, mut in_rx) = mpsc::channel::<std::io::Result<ClientMessage>>(256);
        let writer_task = tokio::spawn(write_loop(writer, rx));
        let reader_task = tokio::spawn(read_loop(reader, in_tx));

        let result = self.session(&mut in_rx, &tx, peer).await;
        reader_task.abort();
        drop(tx);
        let _ = writer_task.await;
        result
    }

    async fn session(
        &self,
        incoming: &mut Incoming,
        tx: &mpsc::Sender<ServerMessage>,
        peer: SocketAddr,
    ) -> Result<()> {
        // 1. Hello
        let msg = next(incoming, HANDSHAKE_TIMEOUT)
            .await
            .context("no hello")?;
        let Some(C::Hello(hello)) = msg.payload else {
            bail!("expected hello");
        };
        let host_name = self.state.lock().host_name.clone();
        send(
            tx,
            msg.id,
            S::Hello(HelloAck {
                protocol_version: relay_core::PROTOCOL_VERSION,
                app_version: env!("CARGO_PKG_VERSION").to_string(),
                host_name,
                os: current_os() as i32,
            }),
        )
        .await;
        if hello.protocol_version != relay_core::PROTOCOL_VERSION {
            bail!("protocol version mismatch ({})", hello.protocol_version);
        }

        // 2. Pair (optional) then auth
        let device_name = loop {
            let msg = next(incoming, HANDSHAKE_TIMEOUT).await.context("no auth")?;
            match msg.payload {
                Some(C::Pair(req)) => {
                    let name = if req.device_name.is_empty() {
                        hello.device_name.clone()
                    } else {
                        req.device_name.clone()
                    };
                    let result = self.state.lock().pairing.complete_pairing(&req.code, &name);
                    app_state::notify_ui();
                    let reply = match result {
                        Some((token_id, token)) => {
                            tracing::info!("paired new device {name:?}");
                            PairResult {
                                ok: true,
                                token_id,
                                token: token.to_vec(),
                                message: String::new(),
                            }
                        }
                        None => PairResult {
                            ok: false,
                            message: "This pairing code is invalid or expired. Show a new code on the computer and scan again.".into(),
                            ..Default::default()
                        },
                    };
                    let ok = reply.ok;
                    send(tx, msg.id, S::Pair(reply)).await;
                    if !ok {
                        bail!("pairing rejected");
                    }
                }
                Some(C::Auth(req)) => {
                    let device = self
                        .state
                        .lock()
                        .pairing
                        .verify(req.token_id, &req.token)
                        .map(|d| d.name.clone());
                    let Some(name) = device else {
                        send(
                            tx,
                            msg.id,
                            S::Auth(AuthResult {
                                ok: false,
                                message: "This phone is no longer paired. Pair it again.".into(),
                                ..Default::default()
                            }),
                        )
                        .await;
                        bail!("auth rejected");
                    };
                    let key: [u8; 32] = rand::rng().random();
                    *self.udp.lock() = Some(UdpSession {
                        opener: Opener::new(key, req.token_id),
                        peer_ip: peer.ip(),
                        last_ack: None,
                    });
                    send(
                        tx,
                        msg.id,
                        S::Auth(AuthResult {
                            ok: true,
                            udp_port: u32::from(self.udp_port),
                            session_key: key.to_vec(),
                            message: String::new(),
                        }),
                    )
                    .await;
                    break name;
                }
                _ => bail!("expected pair or auth"),
            }
        };

        // 3. Take control; older sessions close.
        let session_id = self.next_session.fetch_add(1, Ordering::Relaxed);
        self.active.send_replace(session_id);
        let mut active_rx = self.active.subscribe();
        {
            let mut st = self.state.lock();
            st.connected = Some(device_name.clone());
        }
        app_state::notify_ui();
        tracing::info!("{device_name:?} connected from {peer}");

        let result = self
            .control_loop(incoming, tx, session_id, &mut active_rx)
            .await;

        if *self.active.borrow() == session_id {
            self.state.lock().connected = None;
            *self.udp.lock() = None;
            app_state::notify_ui();
        }
        tracing::info!("{device_name:?} disconnected");
        result
    }

    async fn control_loop(
        &self,
        incoming: &mut Incoming,
        tx: &mpsc::Sender<ServerMessage>,
        session_id: u64,
        active_rx: &mut watch::Receiver<u64>,
    ) -> Result<()> {
        let mut last_volume = self.platform.volume();
        send_volume(tx, 0, last_volume).await;
        let mut last_permission = self.platform.has_input_permission();
        send(
            tx,
            0,
            S::Agent(AgentState {
                input_permission: last_permission,
            }),
        )
        .await;

        let mut volume_tick = tokio::time::interval(VOLUME_POLL);
        let mut permission_tick = tokio::time::interval(PERMISSION_POLL);
        let mut deadline = Box::pin(tokio::time::sleep(IDLE_TIMEOUT));

        loop {
            tokio::select! {
                msg = incoming.recv() => {
                    let msg = msg.context("connection closed")??;
                    deadline.as_mut().reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
                    if let Some(v) = self.dispatch(msg, tx).await {
                        last_volume = v;
                    }
                }
                _ = volume_tick.tick() => {
                    let v = self.platform.volume();
                    if (v.0 - last_volume.0).abs() > 0.005 || v.1 != last_volume.1 {
                        last_volume = v;
                        send_volume(tx, 0, v).await;
                    }
                }
                _ = permission_tick.tick() => {
                    let p = self.platform.has_input_permission();
                    if p != last_permission {
                        last_permission = p;
                        self.state.lock().has_permission = p;
                        app_state::notify_ui();
                        send(tx, 0, S::Agent(AgentState { input_permission: p })).await;
                    }
                }
                _ = active_rx.changed() => {
                    if *active_rx.borrow() != session_id {
                        bail!("replaced by a newer connection");
                    }
                }
                _ = &mut deadline => bail!("idle timeout"),
            }
        }
    }

    /// Handles one message; returns the new volume when it changed.
    async fn dispatch(
        &self,
        msg: ClientMessage,
        tx: &mpsc::Sender<ServerMessage>,
    ) -> Option<(f32, bool)> {
        let p = &self.platform;
        match msg.payload? {
            C::Move(m) => p.move_pointer(f64::from(m.dx), f64::from(m.dy)),
            C::Scroll(s) => p.scroll(f64::from(s.dx), f64::from(s.dy)),
            C::Button(b) => p.button(button(b.button()), action(b.action())),
            C::Text(t) => p.type_text(&t.text),
            C::Key(k) => {
                let mods = Modifiers(k.modifiers);
                if let Some(c) = k.character.chars().next() {
                    p.key(KeyTarget::Char(c), mods);
                } else if let Some(key) = key(k.key()) {
                    p.key(KeyTarget::Named(key), mods);
                }
            }
            C::VolumeSet(v) => {
                p.set_volume(v.level.clamp(0.0, 1.0));
                return Some(self.push_volume(tx, msg.id).await);
            }
            C::VolumeStep(v) => {
                let (level, _) = p.volume();
                p.set_volume((level + v.delta).clamp(0.0, 1.0));
                return Some(self.push_volume(tx, msg.id).await);
            }
            C::Mute(m) => {
                p.set_muted(m.muted);
                return Some(self.push_volume(tx, msg.id).await);
            }
            C::Ping(_) => send(tx, msg.id, S::Pong(Pong {})).await,
            C::Hello(_) | C::Pair(_) | C::Auth(_) => {}
        }
        None
    }

    async fn push_volume(&self, tx: &mpsc::Sender<ServerMessage>, reply_to: u32) -> (f32, bool) {
        let v = self.platform.volume();
        send_volume(tx, reply_to, v).await;
        v
    }
}

type Incoming = mpsc::Receiver<std::io::Result<ClientMessage>>;

async fn next(incoming: &mut Incoming, timeout: Duration) -> Result<ClientMessage> {
    match tokio::time::timeout(timeout, incoming.recv()).await {
        Ok(Some(msg)) => Ok(msg?),
        Ok(None) => bail!("connection closed"),
        Err(_) => bail!("timed out"),
    }
}

async fn read_loop(
    mut reader: ReadHalf<TlsStream<TcpStream>>,
    tx: mpsc::Sender<std::io::Result<ClientMessage>>,
) {
    loop {
        let msg = read_frame(&mut reader).await;
        let failed = msg.is_err();
        if tx.send(msg).await.is_err() || failed {
            break;
        }
    }
}

async fn write_loop(
    mut writer: WriteHalf<TlsStream<TcpStream>>,
    mut rx: mpsc::Receiver<ServerMessage>,
) {
    while let Some(msg) = rx.recv().await {
        if let Err(e) = write_frame(&mut writer, &msg).await {
            tracing::debug!("write: {e}");
            break;
        }
    }
}

async fn send(tx: &mpsc::Sender<ServerMessage>, reply_to: u32, payload: S) {
    let _ = tx
        .send(ServerMessage {
            reply_to,
            payload: Some(payload),
        })
        .await;
}

async fn send_volume(tx: &mpsc::Sender<ServerMessage>, reply_to: u32, (level, muted): (f32, bool)) {
    send(tx, reply_to, S::Volume(VolumeState { level, muted })).await;
}

fn current_os() -> pb::Os {
    if cfg!(target_os = "macos") {
        pb::Os::Macos
    } else if cfg!(windows) {
        pb::Os::Windows
    } else {
        pb::Os::Unspecified
    }
}

fn button(b: pb::Button) -> Button {
    match b {
        pb::Button::Left => Button::Left,
        pb::Button::Right => Button::Right,
        pb::Button::Middle => Button::Middle,
    }
}

fn action(a: pb::ButtonAction) -> ButtonAction {
    match a {
        pb::ButtonAction::Click => ButtonAction::Click,
        pb::ButtonAction::Down => ButtonAction::Down,
        pb::ButtonAction::Up => ButtonAction::Up,
        pb::ButtonAction::DoubleClick => ButtonAction::DoubleClick,
    }
}

fn key(k: pb::Key) -> Option<Key> {
    use pb::Key as K;
    Some(match k {
        K::Unspecified => return None,
        K::Enter => Key::Enter,
        K::Backspace => Key::Backspace,
        K::Tab => Key::Tab,
        K::Escape => Key::Escape,
        K::Space => Key::Space,
        K::Delete => Key::Delete,
        K::ArrowLeft => Key::Left,
        K::ArrowRight => Key::Right,
        K::ArrowUp => Key::Up,
        K::ArrowDown => Key::Down,
        K::Home => Key::Home,
        K::End => Key::End,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::F1 => Key::F(1),
        K::F2 => Key::F(2),
        K::F3 => Key::F(3),
        K::F4 => Key::F(4),
        K::F5 => Key::F(5),
        K::F6 => Key::F(6),
        K::F7 => Key::F(7),
        K::F8 => Key::F(8),
        K::F9 => Key::F(9),
        K::F10 => Key::F(10),
        K::F11 => Key::F(11),
        K::F12 => Key::F(12),
    })
}
