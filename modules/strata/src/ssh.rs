//! A pinned, fixed-destination SSH tunnel owned by one database connection.
use crate::model::ConnectionConfig;
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use russh::{
    client,
    keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinSet};

struct PinnedHost(String);
impl client::Handler for PinnedHost {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(key.public_key().fingerprint(HashAlg::Sha256).to_string() == self.0)
    }
}

/// No TOFU or ambient known-hosts file: the exact expected key is part of the connection.
fn validate_pin(pin: &str) -> Result<(), String> {
    let encoded = pin.strip_prefix("SHA256:").ok_or("ssh_host_key_required")?;
    let bytes = STANDARD_NO_PAD
        .decode(encoded)
        .map_err(|_| "invalid_ssh_host_key")?;
    if bytes.len() != 32 || STANDARD_NO_PAD.encode(&bytes) != encoded {
        return Err("invalid_ssh_host_key".into());
    }
    Ok(())
}

pub struct Tunnel {
    port: u16,
    stop: Option<oneshot::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Tunnel {
    pub fn open(config: &ConnectionConfig, cancel: &AtomicBool) -> Result<Self, String> {
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        let ssh = config.ssh.clone().ok_or("ssh_configuration_required")?;
        validate_pin(&ssh.host_key)?;
        if ssh.host.is_empty()
            || ssh.host.len() > 255
            || ssh.host.contains(char::is_control)
            || ssh.port == 0
            || ssh.username.is_empty()
            || ssh.username.len() > 256
            || ssh.username.contains(char::is_control)
            || ssh.password.len() > 8192
            || ssh.private_key.len() > 128 * 1024
            || config.host.is_empty()
            || config.port == 0
        {
            return Err("invalid_ssh_configuration".into());
        }
        if ssh.private_key.is_empty() && ssh.password.is_empty() {
            return Err("ssh_password_or_private_key_required".into());
        }
        let target = config.host.clone();
        let target_port = config.port;
        let duration = Duration::from_secs(config.timeout_seconds.clamp(1, 300));
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (stop_tx, mut stop_rx) = oneshot::channel();
        let worker = thread::Builder::new().name("strata-ssh".into()).spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(_) => { let _ = ready_tx.send(Err("ssh_runtime_failed".to_string())); return; }
            };
            runtime.block_on(async move {
                let setup = async {
                    let options = client::Config::default();
                    let mut session = client::connect(Arc::new(options), (ssh.host.as_str(), ssh.port), PinnedHost(ssh.host_key)).await.map_err(|_| "ssh_connection_or_host_key_failed".to_string())?;
                    let authenticated = if ssh.private_key.is_empty() {
                        session.authenticate_password(ssh.username, ssh.password).await
                    } else {
                        let passphrase = (!ssh.password.is_empty()).then_some(ssh.password.as_str());
                        let key = russh::keys::decode_secret_key(&ssh.private_key, passphrase).map_err(|_| "invalid_ssh_private_key".to_string())?;
                        // Never fall back to an SHA-1 RSA signature.
                        let hash = Some(session.best_supported_rsa_hash().await.map_err(|_| "ssh_authentication_failed".to_string())?.flatten().unwrap_or(HashAlg::Sha512));
                        session.authenticate_publickey(ssh.username, PrivateKeyWithHashAlg::new(Arc::new(key), hash)).await
                    }.map_err(|_| "ssh_authentication_failed".to_string())?;
                    if !authenticated.success() { return Err("ssh_authentication_failed".into()); }
                    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.map_err(|_| "ssh_loopback_listener_failed".to_string())?;
                    let port = listener.local_addr().map_err(|_| "ssh_loopback_listener_failed".to_string())?.port();
                    Ok::<_, String>((session, listener, port))
                };
                let (session, listener, port) = tokio::select! {
                    _ = &mut stop_rx => return,
                    result = tokio::time::timeout(duration, setup) => match result {
                        Ok(Ok(value)) => value,
                        Ok(Err(error)) => { let _ = ready_tx.send(Err(error)); return; }
                        Err(_) => { let _ = ready_tx.send(Err("ssh_connection_timeout".into())); return; }
                    }
                };
                if ready_tx.send(Ok(port)).is_err() { return; }
                let mut transfers = JoinSet::new();
                loop {
                    tokio::select! {
                        _ = &mut stop_rx => break,
                        _ = transfers.join_next(), if !transfers.is_empty() => {},
                        accepted = listener.accept(), if transfers.len() < 8 => {
                            let Ok((mut stream, source)) = accepted else { break; };
                            let opened = tokio::select! {
                                _ = &mut stop_rx => break,
                                channel = tokio::time::timeout(duration, session.channel_open_direct_tcpip(target.clone(), u32::from(target_port), "127.0.0.1", u32::from(source.port()))) => channel,
                            };
                            if let Ok(Ok(channel)) = opened {
                                transfers.spawn(async move {
                                    let mut remote = channel.into_stream();
                                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut remote).await;
                                });
                            }
                        }
                    }
                }
                transfers.abort_all();
                while transfers.join_next().await.is_some() {}
                let _ = tokio::time::timeout(Duration::from_secs(1), session.disconnect(russh::Disconnect::ByApplication, "Strata connection closed", "en")).await;
            });
        }).map_err(|_| "ssh_worker_failed")?;
        let mut tunnel = Self {
            port: 0,
            stop: Some(stop_tx),
            worker: Some(worker),
        };
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            match ready_rx.recv_timeout(Duration::from_millis(20)) {
                Ok(Ok(port)) => {
                    tunnel.port = port;
                    return Ok(tunnel);
                }
                Ok(Err(error)) => return Err(error),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("ssh_worker_failed".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    pub fn endpoint(&self) -> (String, u16) {
        ("127.0.0.1".into(), self.port)
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::server::{self, Server as _};
    use std::{
        io::{Read, Write},
        net::TcpStream,
        sync::{Mutex, atomic::AtomicUsize},
    };

    #[derive(Clone)]
    struct EchoServer {
        authenticated: Arc<AtomicUsize>,
        targets: Arc<Mutex<Vec<(String, u32)>>>,
    }
    impl server::Server for EchoServer {
        type Handler = Self;
        fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
            self.clone()
        }
    }
    impl server::Handler for EchoServer {
        type Error = russh::Error;
        async fn auth_password(
            &mut self,
            user: &str,
            password: &str,
        ) -> Result<server::Auth, Self::Error> {
            if user == "fixture" && password == "fixture-password" {
                self.authenticated.fetch_add(1, Ordering::Relaxed);
                Ok(server::Auth::Accept)
            } else {
                Ok(server::Auth::Reject {
                    proceed_with_methods: None,
                    partial_success: false,
                })
            }
        }
        async fn auth_publickey(
            &mut self,
            user: &str,
            key: server::VerifiedPublicKey<'_>,
        ) -> Result<server::Auth, Self::Error> {
            let expected = russh::keys::PrivateKey::from(
                russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[23; 32]),
            );
            if user == "fixture" && key.public_key == expected.public_key() {
                self.authenticated.fetch_add(1, Ordering::Relaxed);
                Ok(server::Auth::Accept)
            } else {
                Ok(server::Auth::reject())
            }
        }
        #[allow(clippy::too_many_arguments)]
        async fn channel_open_direct_tcpip(
            &mut self,
            _: russh::Channel<server::Msg>,
            host: &str,
            port: u32,
            _: &str,
            _: u32,
            reply: server::ChannelOpenHandle,
            _: &mut server::Session,
        ) -> Result<(), Self::Error> {
            self.targets.lock().unwrap().push((host.into(), port));
            reply.accept().await;
            Ok(())
        }
        async fn data(
            &mut self,
            channel: russh::ChannelId,
            data: &[u8],
            session: &mut server::Session,
        ) -> Result<(), Self::Error> {
            session.data(channel, data.to_vec())?;
            Ok(())
        }
    }
    #[test]
    fn pins_require_exact_canonical_sha256() {
        let valid = format!("SHA256:{}", STANDARD_NO_PAD.encode([7u8; 32]));
        assert!(validate_pin(&valid).is_ok());
        for invalid in [
            "",
            "MD5:abc",
            "SHA256:abc",
            &(valid.clone() + "="),
            &(valid + "\n"),
        ] {
            assert!(validate_pin(invalid).is_err());
        }
    }
    #[test]
    fn cancellation_precedes_network_access() {
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({"id":"a","name":"A","engine":"postgres","host":"invalid.invalid","database":"test","username":"test"})).unwrap();
        assert!(
            matches!(Tunnel::open(&config, &AtomicBool::new(true)), Err(error) if error == "cancelled")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ssh_pin_forwarding_and_cleanup_use_the_actual_protocol() {
        // A deterministic, test-only host key never leaves this loopback fixture.
        let key = russh::keys::PrivateKey::from(
            russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[19; 32]),
        );
        let pin = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let authenticated = Arc::new(AtomicUsize::new(0));
        let targets = Arc::new(Mutex::new(Vec::new()));
        let mut server = EchoServer {
            authenticated: authenticated.clone(),
            targets: targets.clone(),
        };
        let mut options = server::Config::default();
        options.keys = vec![key];
        options.auth_rejection_time = Duration::ZERO;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let ssh_port = listener.local_addr().unwrap().port();
        let fixture =
            tokio::spawn(async move { server.run_on_socket(Arc::new(options), &listener).await });
        let mut config: ConnectionConfig = serde_json::from_value(serde_json::json!({"id":"fixture","name":"Fixture","engine":"postgres","host":"database.example","port":5432,"database":"fixture","username":"fixture","timeoutSeconds":2,"ssh":{"host":"127.0.0.1","port":ssh_port,"username":"fixture","password":"fixture-password","hostKey":format!("SHA256:{}",STANDARD_NO_PAD.encode([0;32]))}})).unwrap();
        assert!(Tunnel::open(&config, &AtomicBool::new(false)).is_err());
        assert_eq!(authenticated.load(Ordering::Relaxed), 0);
        config.ssh.as_mut().unwrap().host_key = pin;
        let tunnel = Tunnel::open(&config, &AtomicBool::new(false)).unwrap();
        let endpoint = tunnel.endpoint();
        let mut connection = TcpStream::connect((endpoint.0.as_str(), endpoint.1)).unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        connection.write_all(b"database bytes").unwrap();
        let mut echo = [0; 14];
        connection.read_exact(&mut echo).unwrap();
        assert_eq!(&echo, b"database bytes");
        assert_eq!(
            targets.lock().unwrap().as_slice(),
            &[("database.example".into(), 5432)]
        );
        assert_eq!(authenticated.load(Ordering::Relaxed), 1);
        drop(connection);
        drop(tunnel);
        assert!(TcpStream::connect((endpoint.0.as_str(), endpoint.1)).is_err());

        let client_key = russh::keys::PrivateKey::from(
            russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[23; 32]),
        );
        let ssh = config.ssh.as_mut().unwrap();
        ssh.password.clear();
        ssh.private_key = client_key
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .unwrap()
            .to_string();
        let key_tunnel = Tunnel::open(&config, &AtomicBool::new(false)).unwrap();
        assert_eq!(authenticated.load(Ordering::Relaxed), 2);
        drop(key_tunnel);
        fixture.abort();
        let _ = fixture.await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancellation_interrupts_an_incomplete_ssh_handshake() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let fixture = tokio::spawn(async move {
            let (_connection, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        });
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({"id":"fixture","name":"Fixture","engine":"postgres","host":"database.example","port":5432,"database":"fixture","username":"fixture","timeoutSeconds":2,"ssh":{"host":"127.0.0.1","port":port,"username":"fixture","password":"fixture-password","hostKey":format!("SHA256:{}",STANDARD_NO_PAD.encode([0;32]))}})).unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancellation = Arc::clone(&cancelled);
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            cancellation.store(true, Ordering::Release);
        });
        let started = std::time::Instant::now();
        assert!(matches!(Tunnel::open(&config, &cancelled), Err(error) if error == "cancelled"));
        assert!(started.elapsed() < Duration::from_secs(1));
        trigger.join().unwrap();
        fixture.abort();
        let _ = fixture.await;
    }
}
