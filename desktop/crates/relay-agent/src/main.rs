// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_state;
mod autostart;
mod demo;
mod discovery;
#[cfg(target_os = "macos")]
mod macos;
mod screen;
mod server;
mod stats;
mod tray;
mod udp;
mod ui;
mod update;

use anyhow::{Context, Result};
use app_state::{AppState, Shared};
use parking_lot::Mutex;
use relay_core::identity::Identity;
use relay_core::pairing::PairingStore;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, UdpSocket};

thread_local! {
    static TRAY: RefCell<Option<tray::Tray>> = const { RefCell::new(None) };
    static LAST_URI: RefCell<String> = const { RefCell::new(String::new()) };
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,mdns_sd=warn".into()),
        )
        .init();

    let demo = demo::enabled();
    let dir = if demo {
        relay_core::config_dir().join("demo")
    } else {
        relay_core::config_dir()
    };
    let identity = Identity::load_or_create(&dir)?;
    let pairing = PairingStore::load(&dir)?;
    let mut platform = relay_platform::platform();
    if demo {
        tracing::info!("demo mode: made-up data, phone input is ignored");
        platform = Arc::new(demo::DemoPlatform::new(platform));
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;

    let (listener, udp_socket) = runtime.block_on(bind())?;
    let port = listener.local_addr()?.port();
    let udp_port = udp_socket.local_addr()?.port();
    let host = local_ip_address::local_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|_| "0.0.0.0".into());
    let host_name = if demo {
        demo::HOST_NAME.to_string()
    } else {
        app_state::host_name()
    };
    tracing::info!("listening on {host}:{port} (udp {udp_port})");

    let has_permission = platform.has_input_permission();
    if !has_permission {
        platform.request_input_permission();
    }

    let state: Shared = Arc::new(Mutex::new(AppState {
        pairing,
        connected: None,
        connected_token: None,
        has_permission,
        fingerprint: identity.fingerprint_hex(),
        host,
        port,
        host_name: host_name.clone(),
        update_status: None,
    }));

    let udp_slot: udp::UdpSlot = Arc::new(Mutex::new(None));
    let server = server::Server::new(
        state.clone(),
        platform.clone(),
        udp_slot.clone(),
        udp_port,
        identity.cert_der.clone(),
        identity.key_der.clone(),
    )?;
    runtime.spawn(server.run(listener));
    runtime.spawn(udp::run(udp_socket, udp_slot, platform.clone()));

    let _mdns = discovery::advertise(port, &host_name, &identity.fingerprint_hex())
        .map_err(|e| tracing::warn!("mDNS advertisement failed: {e:#}"))
        .ok();
    if !demo {
        runtime.spawn(update::run(state.clone()));
        autostart::init();
    }
    run_ui(state, platform)?;
    runtime.shutdown_timeout(Duration::from_millis(200));
    Ok(())
}

async fn bind() -> Result<(TcpListener, UdpSocket)> {
    let preferred = SocketAddr::from((Ipv4Addr::UNSPECIFIED, relay_core::DEFAULT_PORT));
    let listener = match TcpListener::bind(preferred).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))
            .await
            .context("binding TCP")?,
    };
    let port = listener.local_addr()?.port();
    let udp = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).await {
        Ok(s) => s,
        Err(_) => UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .await
            .context("binding UDP")?,
    };
    Ok((listener, udp))
}

fn run_ui(state: Shared, platform: Arc<dyn relay_platform::Platform>) -> Result<()> {
    let window = ui::MainWindow::new()?;
    window.set_version(env!("CARGO_PKG_VERSION").into());

    {
        let platform = platform.clone();
        window.on_open_permission_settings(move || platform.request_input_permission());
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_refresh_code(move || {
            state.lock().pairing.begin_pairing();
            if let Some(w) = weak.upgrade() {
                refresh(&w, &state);
            }
        });
    }
    window.set_autostart(autostart::enabled().map_or(-1, i32::from));
    {
        let weak = window.as_weak();
        window.on_set_autostart(move |on| {
            autostart::set(on);
            if let Some(w) = weak.upgrade() {
                w.set_autostart(autostart::enabled().map_or(-1, i32::from));
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_remove_device(move |id| {
            state.lock().pairing.revoke(id as u32);
            if let Some(w) = weak.upgrade() {
                refresh(&w, &state);
            }
        });
    }

    // Network tasks ask for a refresh through the event loop.
    {
        let state = state.clone();
        let weak = window.as_weak();
        app_state::set_ui_notifier(move || {
            let state = state.clone();
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(w) = weak.upgrade() {
                    refresh(&w, &state);
                }
            });
        });
    }

    // Keep the permission status and pairing code fresh (cheap, every 2 s).
    let ticker = slint::Timer::default();
    {
        let state = state.clone();
        let weak = window.as_weak();
        let platform = platform.clone();
        ticker.start(
            slint::TimerMode::Repeated,
            Duration::from_secs(2),
            move || {
                let p = platform.has_input_permission();
                let changed = {
                    let mut st = state.lock();
                    let changed = st.has_permission != p || st.pairing.pending_code().is_none();
                    st.has_permission = p;
                    changed
                };
                if changed && let Some(w) = weak.upgrade() {
                    refresh(&w, &state);
                }
            },
        );
    }

    // Tray must be created once the event loop runs (macOS requirement).
    {
        let weak = window.as_weak();
        let state = state.clone();
        slint::Timer::single_shot(Duration::ZERO, move || {
            #[cfg(target_os = "macos")]
            macos::set_accessory();
            let tray_weak = weak.clone();
            let result = tray::Tray::new(move |action| {
                let weak = tray_weak.clone();
                let _ = slint::invoke_from_event_loop(move || match action {
                    tray::TrayAction::ShowWindow => {
                        if let Some(w) = weak.upgrade() {
                            show(&w);
                        }
                    }
                    tray::TrayAction::Quit => {
                        let _ = slint::quit_event_loop();
                    }
                });
            });
            match result {
                Ok(t) => TRAY.with(|cell| *cell.borrow_mut() = Some(t)),
                Err(e) => tracing::error!("tray icon: {e:#}"),
            }
            if let Some(w) = weak.upgrade() {
                refresh(&w, &state);
                // At login Relay starts quietly in the tray.
                let background = std::env::args().any(|a| a == autostart::BACKGROUND_ARG);
                if !background && state.lock().pairing.devices().is_empty() {
                    show(&w);
                }
            }
        });
    }

    refresh(&window, &state);
    slint::run_event_loop_until_quit()?;
    Ok(())
}

fn show(window: &ui::MainWindow) {
    let _ = window.show();
    #[cfg(target_os = "macos")]
    macos::activate();
}

fn refresh(window: &ui::MainWindow, state: &Shared) {
    LAST_URI.with(|last| ui::refresh(window, state, &mut last.borrow_mut()));
    // The tray menu has room for the phone's name; the window shows it in a card.
    let status = match &state.lock().connected {
        Some(name) => format!("Connected · {name}"),
        None => ui::status_text(&None),
    };
    TRAY.with(|cell| {
        if let Some(t) = cell.borrow().as_ref() {
            t.set_status(&status);
        }
    });
}
