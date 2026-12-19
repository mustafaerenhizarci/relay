//! TLS control server: handshake, pairing, auth, and input dispatch.

use crate::app_state::{self, Shared};
use crate::screen::ScreenStream;
use crate::stats;
use crate::udp::{UdpSession, UdpSlot};
use anyhow::{Context, Result, bail};
use rand::RngExt;
use relay_core::frame::{read_frame, write_frame};
use relay_core::proto::v1::{
    self as pb, AgentState, AppList, AuthResult, ClientMessage, Clipboard, HelloAck, PairResult,
    Pong, ServerMessage, VolumeState, client_message::Payload as C, server_message::Payload as S,
};
use relay_core::udp_crypto::Opener;
use relay_platform::{
    AppActionKind, AppInfo, Button, ButtonAction, DisplayInfo, Key, KeyTarget, MediaAction,
    MixerState, Modifiers, NowPlaying, Platform, PowerAction,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::collections::HashSet;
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
const APPS_POLL: Duration = Duration::from_secs(1);
const STATS_POLL: Duration = Duration::from_secs(3);
const MEDIA_POLL: Duration = Duration::from_millis(1500);
/// Installed-app icons per message (~10 KB each).
const INSTALLED_ICON_BATCH: usize = 16;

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
        let (device_name, token_id) = loop {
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
                    break (name, req.token_id);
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
            st.connected_token = Some(token_id);
        }
        app_state::notify_ui();
        tracing::info!("{device_name:?} connected from {peer}");

        let result = self
            .control_loop(incoming, tx, session_id, &mut active_rx)
            .await;

        if *self.active.borrow() == session_id {
            let mut st = self.state.lock();
            st.connected = None;
            st.connected_token = None;
            drop(st);
            *self.udp.lock() = None;
            // Don't leave a button held if the phone went away mid-drag.
            self.platform.release_buttons();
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
        let mut apps_tick = tokio::time::interval(APPS_POLL);
        let mut apps = AppWatch::default();
        let mut stats: Option<Box<stats::Sampler>> = None;
        let mut screen: Option<ScreenStream> = None;
        let mut screens: Vec<DisplayInfo> = Vec::new();
        let mut stats_tick = tokio::time::interval(STATS_POLL);
        let mut media = MediaWatch::default();
        let mut media_tick = tokio::time::interval(MEDIA_POLL);
        let mut deadline = Box::pin(tokio::time::sleep(IDLE_TIMEOUT));

        loop {
            tokio::select! {
                msg = incoming.recv() => {
                    let msg = msg.context("connection closed")??;
                    deadline.as_mut().reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
                    match &msg.payload {
                        Some(C::WatchApps(w)) => {
                            apps.enabled = w.enabled;
                            apps.last.clear();
                            apps.displays.clear();
                            if w.enabled {
                                self.push_apps(tx, &mut apps).await;
                            }
                            continue;
                        }
                        Some(C::WatchScreen(w)) => {
                            screen = None; // stops the previous stream
                            if w.enabled {
                                let reply = self.start_screen(w, tx, &mut screen, &mut screens).await;
                                send(tx, msg.id, S::ScreenState(reply)).await;
                            }
                            continue;
                        }
                        Some(C::ScreenAck(a)) => {
                            if let Some(s) = &screen {
                                s.ack(a.seq);
                            }
                            continue;
                        }
                        Some(C::PointerTo(p)) => {
                            if screens.is_empty() {
                                screens = self.platform.screens();
                            }
                            let target = screens
                                .iter()
                                .find(|d| d.id == p.display_id)
                                .or_else(|| screens.iter().find(|d| d.primary));
                            if let Some(d) = target {
                                let x = f64::from(d.x) + f64::from(p.x.clamp(0.0, 1.0)) * f64::from(d.width);
                                let y = f64::from(d.y) + f64::from(p.y.clamp(0.0, 1.0)) * f64::from(d.height);
                                self.platform.pointer_to(x, y);
                            }
                            continue;
                        }
                        Some(C::WatchMedia(w)) => {
                            media = MediaWatch { enabled: w.enabled, ..MediaWatch::default() };
                            if w.enabled {
                                self.push_media(tx, &mut media, None).await;
                                media_tick.reset();
                            }
                            continue;
                        }
                        Some(C::AppVolumeSet(v)) => {
                            let platform = self.platform.clone();
                            let (id, level, muted) = (v.app_id.clone(), v.level.clamp(0.0, 1.0), v.muted);
                            let result = tokio::task::spawn_blocking(move || platform.set_app_volume(&id, level, muted))
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()));
                            if media.enabled {
                                self.push_media(tx, &mut media, result.err()).await;
                            } else if let Err(message) = result {
                                send(tx, msg.id, S::Error(pb::Error { message })).await;
                            }
                            continue;
                        }
                        Some(C::WatchStats(w)) => {
                            stats = if w.enabled {
                                tokio::task::spawn_blocking(stats::Sampler::new).await.ok().flatten().map(Box::new)
                            } else {
                                None
                            };
                            // First figures after a second, so CPU usage has a baseline.
                            stats_tick.reset_after(Duration::from_secs(1));
                            continue;
                        }
                        Some(C::Power(p)) => {
                            let action = power_action(p.action());
                            tracing::info!("power: {action:?}");
                            let platform = self.platform.clone();
                            let result = tokio::task::spawn_blocking(move || platform.power(action))
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()));
                            if let Err(message) = result {
                                send(tx, msg.id, S::Error(pb::Error { message })).await;
                            }
                            continue;
                        }
                        Some(C::ListInstalled(l)) => {
                            let have: HashSet<String> = l.have_icons.iter().cloned().collect();
                            self.push_installed(tx, msg.id, l.icons, have).await;
                            continue;
                        }
                        Some(C::LaunchApp(l)) => {
                            let platform = self.platform.clone();
                            let id = l.id.clone();
                            let result = tokio::task::spawn_blocking(move || platform.launch(&id))
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()));
                            if let Err(message) = result {
                                send(tx, msg.id, S::Error(pb::Error { message })).await;
                            }
                            continue;
                        }
                        Some(C::AppAction(a)) => {
                            let platform = self.platform.clone();
                            let (id, kind) = (a.app_id.clone(), app_action(a.kind(), &a.display_id));
                            let result = tokio::task::spawn_blocking(move || platform.app_action(&id, kind))
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()));
                            if let Err(message) = result {
                                send(tx, msg.id, S::Error(pb::Error { message })).await;
                            }
                            if apps.enabled {
                                // Reflect the change quickly (quit apps take a moment).
                                tokio::time::sleep(Duration::from_millis(250)).await;
                                self.push_apps(tx, &mut apps).await;
                                apps_tick.reset();
                            }
                            continue;
                        }
                        _ => {}
                    }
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
                _ = stats_tick.tick(), if stats.is_some() => {
                    if let Some(mut sampler) = stats.take()
                        && let Ok((sampler, sample)) = tokio::task::spawn_blocking(move || {
                            let sample = sampler.sample();
                            (sampler, sample)
                        })
                        .await
                    {
                        stats = Some(sampler);
                        send(tx, 0, S::Stats(sample)).await;
                    }
                }
                _ = media_tick.tick(), if media.enabled => {
                    self.push_media(tx, &mut media, None).await;
                }
                _ = apps_tick.tick(), if apps.enabled => {
                    self.push_apps(tx, &mut apps).await;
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
            C::Media(m) => p.media(match m.action() {
                pb::MediaAction::MediaPlayPause => MediaAction::PlayPause,
                pb::MediaAction::MediaNext => MediaAction::Next,
                pb::MediaAction::MediaPrevious => MediaAction::Previous,
            }),
            C::ClipboardGet(_) => {
                let text = tokio::task::spawn_blocking(|| {
                    arboard::Clipboard::new()
                        .and_then(|mut c| c.get_text())
                        .unwrap_or_default()
                })
                .await
                .unwrap_or_default();
                send(tx, msg.id, S::Clipboard(Clipboard { text })).await;
            }
            C::ClipboardSet(c) => {
                let (text, paste) = (c.text, c.paste);
                let ok = tokio::task::spawn_blocking(move || {
                    arboard::Clipboard::new()
                        .and_then(|mut cb| cb.set_text(text))
                        .is_ok()
                })
                .await
                .unwrap_or(false);
                if !ok {
                    send(
                        tx,
                        msg.id,
                        S::Error(pb::Error {
                            message: "Couldn't use the computer's clipboard.".into(),
                        }),
                    )
                    .await;
                } else if paste {
                    // Let the pasteboard settle before the app reads it.
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    let cmd = if cfg!(target_os = "macos") { 8 } else { 2 }; // META : CTRL
                    p.key(KeyTarget::Char('v'), Modifiers(cmd));
                }
            }
            C::Hello(_)
            | C::Pair(_)
            | C::Auth(_)
            | C::WatchApps(_)
            | C::AppAction(_)
            | C::WatchStats(_)
            | C::Power(_)
            | C::ListInstalled(_)
            | C::LaunchApp(_)
            | C::WatchScreen(_)
            | C::ScreenAck(_)
            | C::PointerTo(_)
            | C::WatchMedia(_)
            | C::AppVolumeSet(_) => {}
        }
        None
    }

    /// Starts streaming a screen (if allowed) and describes the result.
    async fn start_screen(
        &self,
        w: &pb::WatchScreen,
        tx: &mpsc::Sender<ServerMessage>,
        screen: &mut Option<ScreenStream>,
        screens: &mut Vec<DisplayInfo>,
    ) -> pb::ScreenState {
        let platform = self.platform.clone();
        *screens = tokio::task::spawn_blocking(move || platform.screens())
            .await
            .unwrap_or_default();
        let display_id = screens
            .iter()
            .find(|d| d.id == w.display_id)
            .or_else(|| screens.iter().find(|d| d.primary))
            .or(screens.first())
            .map(|d| d.id.clone())
            .unwrap_or_default();
        let mut state = pb::ScreenState {
            permission: self.platform.has_screen_permission(),
            display_id: display_id.clone(),
            displays: screens.iter().map(display_pb).collect(),
            ..Default::default()
        };
        if !state.permission {
            self.platform.request_screen_permission();
            return state;
        }
        let platform = self.platform.clone();
        let (max_width, fps) = (w.max_width.clamp(320, 2560), w.max_fps.clamp(1, 30));
        let tx = tx.clone();
        let started = tokio::task::spawn_blocking(move || {
            ScreenStream::start(platform, display_id, max_width, fps, tx)
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        match started {
            Ok(s) => *screen = Some(s),
            Err(e) => {
                tracing::warn!("screen capture: {e}");
                state.error = e;
            }
        }
        state
    }

    /// Sends the installed apps, then (if asked) their icons in batches.
    async fn push_installed(
        &self,
        tx: &mpsc::Sender<ServerMessage>,
        reply_to: u32,
        icons: bool,
        have: HashSet<String>,
    ) {
        let platform = self.platform.clone();
        let Ok(list) = tokio::task::spawn_blocking(move || platform.installed_apps()).await else {
            return;
        };
        let ids: Vec<String> = list
            .iter()
            .map(|a| a.id.clone())
            .filter(|id| !have.contains(id))
            .collect();
        let apps = list
            .into_iter()
            .map(|a| pb::InstalledApp {
                id: a.id,
                name: a.name,
            })
            .collect();
        send(tx, reply_to, S::Installed(pb::InstalledApps { apps })).await;
        if !icons {
            return;
        }
        for batch in ids.chunks(INSTALLED_ICON_BATCH) {
            let platform = self.platform.clone();
            let batch = batch.to_vec();
            let Ok(icons) = tokio::task::spawn_blocking(move || {
                batch
                    .into_iter()
                    .filter_map(|id| platform.installed_icon(&id).map(|png| (id, png)))
                    .collect()
            })
            .await
            else {
                return;
            };
            send(
                tx,
                reply_to,
                S::InstalledIcons(pb::InstalledIcons { icons }),
            )
            .await;
        }
    }

    /// Sends the app list if it changed; icons go out once per app.
    async fn push_apps(&self, tx: &mpsc::Sender<ServerMessage>, watch: &mut AppWatch) {
        let platform = self.platform.clone();
        let sent = watch.icons_sent.clone();
        let Ok((list, icons, displays)) = tokio::task::spawn_blocking(move || {
            let displays = platform.displays();
            let list = platform.list_apps();
            let icons: Vec<Option<Vec<u8>>> = list
                .iter()
                .map(|a| {
                    (!sent.contains(&a.id))
                        .then(|| platform.app_icon(&a.id))
                        .flatten()
                })
                .collect();
            (list, icons, displays)
        })
        .await
        else {
            return;
        };
        if list == watch.last && displays == watch.displays && icons.iter().all(Option::is_none) {
            return;
        }
        let apps = list
            .iter()
            .zip(icons)
            .map(|(a, icon)| {
                if icon.is_some() {
                    watch.icons_sent.insert(a.id.clone());
                }
                pb::App {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    title: a.title.clone(),
                    active: a.active,
                    icon_png: icon.unwrap_or_default(),
                    display_id: a.display_id.clone(),
                }
            })
            .collect();
        let display_msgs = displays.iter().map(display_pb).collect();
        watch.last = list;
        watch.displays = displays;
        send(
            tx,
            0,
            S::Apps(AppList {
                apps,
                displays: display_msgs,
            }),
        )
        .await;
    }

    /// Sends NowPlaying and Mixer when they changed. `error` (from setting
    /// an app's volume) replaces the mixer's message once.
    async fn push_media(
        &self,
        tx: &mpsc::Sender<ServerMessage>,
        watch: &mut MediaWatch,
        error: Option<String>,
    ) {
        let platform = self.platform.clone();
        let sent = watch.icons_sent.clone();
        let Ok((np, mixer, icons)) = tokio::task::spawn_blocking(move || {
            let np = platform.now_playing();
            let mixer = platform.mixer();
            let icons: Vec<Option<Vec<u8>>> = mixer
                .apps
                .iter()
                .map(|a| {
                    (!sent.contains(&a.id))
                        .then(|| platform.mixer_icon(&a.id))
                        .flatten()
                })
                .collect();
            (np, mixer, icons)
        })
        .await
        else {
            return;
        };

        if watch.now_playing_changed(&np) {
            let msg = match &np {
                None => pb::NowPlaying::default(),
                Some(n) => {
                    let art = if n.artwork_id != watch.art_sent {
                        n.artwork.as_ref().map(|a| a.to_vec()).unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    watch.art_sent = n.artwork_id.clone();
                    pb::NowPlaying {
                        active: true,
                        title: n.title.clone(),
                        artist: n.artist.clone(),
                        album: n.album.clone(),
                        app_name: n.app_name.clone(),
                        playing: n.playing,
                        duration_secs: n.duration_secs,
                        elapsed_secs: n.elapsed_secs,
                        artwork_id: n.artwork_id.clone(),
                        artwork: art,
                    }
                }
            };
            if np.is_none() {
                watch.art_sent.clear();
            }
            watch.now_playing = Some(np);
            watch.now_playing_at = Some(tokio::time::Instant::now());
            send(tx, 0, S::NowPlaying(msg)).await;
        }

        let new_icons = icons.iter().any(Option::is_some);
        if error.is_some() || new_icons || watch.mixer.as_ref() != Some(&mixer) {
            let apps = mixer
                .apps
                .iter()
                .zip(icons)
                .map(|(a, icon)| {
                    if icon.is_some() {
                        watch.icons_sent.insert(a.id.clone());
                    }
                    pb::AppVolume {
                        id: a.id.clone(),
                        name: a.name.clone(),
                        level: a.level,
                        muted: a.muted,
                        playing: a.playing,
                        icon_png: icon.unwrap_or_default(),
                    }
                })
                .collect();
            let message = error.clone().unwrap_or_else(|| mixer.message.clone());
            // Remembering the error-free state makes the next poll resend it.
            watch.mixer = if error.is_some() {
                None
            } else {
                Some(mixer.clone())
            };
            send(
                tx,
                0,
                S::Mixer(pb::Mixer {
                    supported: mixer.supported,
                    message,
                    apps,
                }),
            )
            .await;
        }
    }

    async fn push_volume(&self, tx: &mpsc::Sender<ServerMessage>, reply_to: u32) -> (f32, bool) {
        let v = self.platform.volume();
        send_volume(tx, reply_to, v).await;
        v
    }
}

#[derive(Default)]
struct MediaWatch {
    enabled: bool,
    /// What the phone was last told (None: nothing sent yet).
    now_playing: Option<Option<NowPlaying>>,
    now_playing_at: Option<tokio::time::Instant>,
    art_sent: String,
    mixer: Option<MixerState>,
    icons_sent: HashSet<String>,
}

impl MediaWatch {
    /// True when the track, state or artwork changed, or playback jumped.
    fn now_playing_changed(&self, np: &Option<NowPlaying>) -> bool {
        let Some(last) = &self.now_playing else {
            return true;
        };
        match (last, np) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                let same = a.title == b.title
                    && a.artist == b.artist
                    && a.album == b.album
                    && a.app_name == b.app_name
                    && a.playing == b.playing
                    && (a.duration_secs - b.duration_secs).abs() < 0.5
                    && a.artwork_id == b.artwork_id;
                let expected = a.elapsed_secs
                    + if a.playing {
                        self.now_playing_at
                            .map_or(0.0, |t| t.elapsed().as_secs_f32())
                    } else {
                        0.0
                    };
                !same || (expected - b.elapsed_secs).abs() > 2.0
            }
            _ => true,
        }
    }
}

#[derive(Default)]
struct AppWatch {
    enabled: bool,
    last: Vec<AppInfo>,
    displays: Vec<DisplayInfo>,
    icons_sent: HashSet<String>,
}

fn display_pb(d: &DisplayInfo) -> pb::Display {
    pb::Display {
        id: d.id.clone(),
        name: d.name.clone(),
        primary: d.primary,
        x: d.x,
        y: d.y,
        width: d.width,
        height: d.height,
    }
}

fn power_action(action: pb::PowerAction) -> PowerAction {
    match action {
        pb::PowerAction::PowerSleep => PowerAction::Sleep,
        pb::PowerAction::PowerLock => PowerAction::Lock,
        pb::PowerAction::PowerDisplayOff => PowerAction::DisplayOff,
        pb::PowerAction::PowerRestart => PowerAction::Restart,
        pb::PowerAction::PowerShutDown => PowerAction::ShutDown,
        pb::PowerAction::PowerSignOut => PowerAction::SignOut,
    }
}

fn app_action(kind: pb::AppActionKind, display_id: &str) -> AppActionKind {
    match kind {
        pb::AppActionKind::AppActionMoveToDisplay => {
            AppActionKind::MoveToDisplay(display_id.to_string())
        }
        pb::AppActionKind::AppActionActivate => AppActionKind::Activate,
        pb::AppActionKind::AppActionFullscreen => AppActionKind::Fullscreen,
        pb::AppActionKind::AppActionClose => AppActionKind::Close,
        pb::AppActionKind::AppActionForceQuit => AppActionKind::ForceQuit,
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
        pb::ButtonAction::DragDown => ButtonAction::DragDown,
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
