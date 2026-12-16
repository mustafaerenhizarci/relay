//! Developer probe: connects like the phone does (TLS with a pinned
//! fingerprint), sends Hello, then either pairs (`--code`) or tries to auth
//! with the given token. Usage:
//!   cargo run --example probe -- <host:port> <fingerprint> [--code <code>] [--apps] [--stats] [--installed] [--screen]

use relay_core::frame::{read_frame, write_frame};
use relay_core::proto::v1::{
    AuthRequest, ClientMessage, Hello, PairRequest, ServerMessage, client_message::Payload as C,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

#[derive(Debug)]
struct Pinned(String, Arc<rustls::crypto::CryptoProvider>);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if hex::encode(Sha256::digest(end_entity.as_ref())) == self.0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("fingerprint mismatch".into()))
        }
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 not supported".into()))
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.1.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1.signature_verification_algorithms.supported_schemes()
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (addr, fp) = (&args[1], args[2].clone());
    let code = args
        .iter()
        .position(|a| a == "--code")
        .map(|i| args[i + 1].clone());

    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned(fp, provider)))
        .with_no_client_auth();
    let tcp = TcpStream::connect(addr).await?;
    let mut tls = TlsConnector::from(Arc::new(config))
        .connect(ServerName::try_from("relay.local")?, tcp)
        .await?;
    println!("TLS ok (pinned)");

    let send = |id, p| ClientMessage {
        id,
        payload: Some(p),
    };
    write_frame(
        &mut tls,
        &send(
            1,
            C::Hello(Hello {
                protocol_version: 1,
                app_version: "probe".into(),
                device_name: "probe".into(),
            }),
        ),
    )
    .await?;
    let ack: ServerMessage = read_frame(&mut tls).await?;
    println!("<- {ack:?}");

    let (token_id, token) = if let Some(code) = code {
        write_frame(
            &mut tls,
            &send(
                2,
                C::Pair(PairRequest {
                    code,
                    device_name: "probe".into(),
                }),
            ),
        )
        .await?;
        let r: ServerMessage = read_frame(&mut tls).await?;
        println!("<- {r:?}");
        match r.payload {
            Some(relay_core::proto::v1::server_message::Payload::Pair(p)) if p.ok => {
                (p.token_id, p.token)
            }
            _ => return Ok(()),
        }
    } else {
        (5, b"bogus".to_vec())
    };
    write_frame(&mut tls, &send(3, C::Auth(AuthRequest { token_id, token }))).await?;
    if args.iter().any(|a| a == "--apps") {
        write_frame(
            &mut tls,
            &send(
                4,
                C::WatchApps(relay_core::proto::v1::WatchApps { enabled: true }),
            ),
        )
        .await?;
    }
    if args.iter().any(|a| a == "--screen") {
        use relay_core::proto::v1::{ScreenAck, WatchScreen, server_message::Payload as S};
        write_frame(
            &mut tls,
            &send(
                7,
                C::WatchScreen(WatchScreen {
                    enabled: true,
                    display_id: String::new(),
                    max_width: 1280,
                    max_fps: 10,
                }),
            ),
        )
        .await?;
        let start = std::time::Instant::now();
        let (mut frames, mut bytes) = (0usize, 0usize);
        while start.elapsed() < std::time::Duration::from_secs(5) {
            let m: ServerMessage = read_frame(&mut tls).await?;
            match m.payload {
                Some(S::ScreenState(st)) => println!(
                    "<- screen state permission={} error={:?} display={} displays={}",
                    st.permission,
                    st.error,
                    st.display_id,
                    st.displays.len()
                ),
                Some(S::ScreenFrame(f)) => {
                    frames += 1;
                    bytes += f.jpeg.len();
                    if frames <= 3 {
                        println!(
                            "<- frame #{} {}x{} {} KB at {:?}",
                            f.seq,
                            f.width,
                            f.height,
                            f.jpeg.len() / 1024,
                            start.elapsed()
                        );
                    }
                    write_frame(
                        &mut tls,
                        &send(100 + f.seq, C::ScreenAck(ScreenAck { seq: f.seq })),
                    )
                    .await?;
                }
                _ => {}
            }
        }
        println!(
            "screen: {frames} frames, avg {} KB, {} KB/s",
            bytes / frames.max(1) / 1024,
            bytes / 5 / 1024
        );
        return Ok(());
    }
    let extra = args.iter().any(|a| a == "--stats" || a == "--installed");
    if args.iter().any(|a| a == "--stats") {
        write_frame(
            &mut tls,
            &send(
                5,
                C::WatchStats(relay_core::proto::v1::WatchStats { enabled: true }),
            ),
        )
        .await?;
    }
    if args.iter().any(|a| a == "--installed") {
        write_frame(
            &mut tls,
            &send(
                6,
                C::ListInstalled(relay_core::proto::v1::ListInstalled {
                    icons: true,
                    have_icons: vec![],
                }),
            ),
        )
        .await?;
    }
    for _ in 0..(if extra { 14 } else { 4 }) {
        match read_frame::<_, ServerMessage>(&mut tls).await {
            Ok(ServerMessage {
                payload: Some(relay_core::proto::v1::server_message::Payload::Installed(l)),
                ..
            }) => {
                println!(
                    "<- installed {} apps, first: {:?}",
                    l.apps.len(),
                    l.apps.iter().take(5).map(|a| &a.name).collect::<Vec<_>>()
                );
            }
            Ok(ServerMessage {
                payload: Some(relay_core::proto::v1::server_message::Payload::InstalledIcons(i)),
                ..
            }) => {
                let bytes: usize = i.icons.values().map(|v| v.len()).sum();
                println!(
                    "<- icons batch: {} icons, {} KB",
                    i.icons.len(),
                    bytes / 1024
                );
            }
            Ok(ServerMessage {
                payload: Some(relay_core::proto::v1::server_message::Payload::Stats(st)),
                ..
            }) => {
                use prost::Message;
                println!("<- stats ({} bytes) {st:?}", st.encoded_len());
            }
            Ok(ServerMessage {
                payload: Some(relay_core::proto::v1::server_message::Payload::Apps(list)),
                ..
            }) => {
                for d in &list.displays {
                    println!(
                        "<- display {} {:?} primary={} {}x{}",
                        d.id, d.name, d.primary, d.width, d.height
                    );
                }
                for a in list.apps {
                    println!(
                        "<- app {} {:?} active={} icon={}B display={}",
                        a.id,
                        a.name,
                        a.active,
                        a.icon_png.len(),
                        a.display_id
                    );
                }
            }
            Ok(m) => println!("<- {m:?}"),
            Err(e) => {
                println!("closed: {e}");
                break;
            }
        }
    }
    Ok(())
}
