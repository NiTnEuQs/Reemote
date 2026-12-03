//! Tunnel de connexion à distance (iroh) : seul module qui touche à tokio.
//!
//! L'hôte relaie chaque flux iroh vers son port local ; le client ouvre un écouteur local relié
//! à l'hôte. Le protocole Reemote passe tel quel par-dessus : le relais ne voit que du chiffré.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener as StdListener};
use std::str::FromStr;
use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, Result};
use iroh::endpoint::{presets, Connection, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::{Builder, Runtime};

const ALPN: &[u8] = b"reemote/tunnel/1";

fn runtime() -> Result<Runtime> {
    Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|e| anyhow!("runtime : {e}"))
}

/// Clé secrète aléatoire pour un nouvel hôte.
pub fn new_secret() -> [u8; 32] {
    let mut k = [0u8; 32];
    getrandom::getrandom(&mut k).expect("générateur aléatoire indisponible");
    k
}

/// Identifiant public (affichable) correspondant à une clé secrète d'hôte.
pub fn id_from_secret(secret: [u8; 32]) -> String {
    SecretKey::from_bytes(&secret).public().to_string()
}

/// Recopie les octets dans les deux sens entre un flux iroh et une connexion TCP,
/// en propageant les fermetures.
async fn pipe(mut recv: RecvStream, mut send: SendStream, tcp: TcpStream) {
    let (mut r, mut w) = tcp.into_split();
    let up = async {
        let _ = tokio::io::copy(&mut recv, &mut w).await;
        let _ = w.shutdown().await;
    };
    let down = async {
        let _ = tokio::io::copy(&mut r, &mut send).await;
        let _ = send.finish();
    };
    tokio::join!(up, down);
}

// ---------------------------------------------------------------- hôte

#[derive(Debug, Clone)]
struct HostHandler {
    port: u16,
}

impl ProtocolHandler for HostHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        while let Ok((send, recv)) = connection.accept_bi().await {
            let port = self.port;
            tokio::spawn(async move {
                if let Ok(tcp) = TcpStream::connect(("127.0.0.1", port)).await {
                    pipe(recv, send, tcp).await;
                }
            });
        }
        Ok(())
    }
}

/// Tunnel actif côté hôte ; s'arrête quand il est abandonné.
pub struct HostTunnel {
    id: String,
    addr: EndpointAddr,
    _router: Router,
    rt: Option<Runtime>,
}

impl HostTunnel {
    /// Identifiant public à communiquer aux clients.
    pub fn id(&self) -> String {
        self.id.clone()
    }

    /// Adresse complète (identifiant + chemins connus), utile aux tests.
    pub fn addr(&self) -> EndpointAddr {
        self.addr.clone()
    }
}

impl Drop for HostTunnel {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

/// Démarre le point d'entrée distant de l'hôte : chaque flux entrant est relayé vers `127.0.0.1:port`.
pub fn start_host_tunnel(secret: [u8; 32], port: u16) -> Result<HostTunnel> {
    let rt = runtime()?;
    let key = SecretKey::from_bytes(&secret);
    let (router, addr) = rt.block_on(async {
        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(key)
            .bind()
            .await
            .map_err(|e| anyhow!("point de terminaison : {e}"))?;
        let addr = endpoint.addr();
        let router = Router::builder(endpoint).accept(ALPN, HostHandler { port }).spawn();
        Ok::<_, anyhow::Error>((router, addr))
    })?;
    Ok(HostTunnel { id: id_from_secret(secret), addr, _router: router, rt: Some(rt) })
}

// -------------------------------------------------------------- client

struct ClientState {
    rt: Runtime,
    endpoint: Endpoint,
    tunnels: Mutex<HashMap<EndpointId, SocketAddr>>,
}

fn client_state() -> Result<&'static ClientState> {
    static STATE: OnceLock<ClientState> = OnceLock::new();
    if let Some(s) = STATE.get() {
        return Ok(s);
    }
    let rt = runtime()?;
    let endpoint = rt
        .block_on(Endpoint::bind(presets::N0))
        .map_err(|e| anyhow!("point de terminaison : {e}"))?;
    Ok(STATE.get_or_init(|| ClientState { rt, endpoint, tunnels: Mutex::new(HashMap::new()) }))
}

/// Ouvre (ou réutilise) un écouteur local relié à l'hôte `host_id` et renvoie son adresse.
pub fn open_client_tunnel(host_id: &str) -> Result<SocketAddr> {
    let id = EndpointId::from_str(host_id.trim()).map_err(|_| anyhow!("identifiant d'ordinateur invalide"))?;
    open_client_tunnel_addr(EndpointAddr::new(id))
}

/// Comme `open_client_tunnel`, avec une adresse complète (chemins directs connus).
pub fn open_client_tunnel_addr(target: EndpointAddr) -> Result<SocketAddr> {
    let state = client_state()?;
    let mut tunnels = state.tunnels.lock().map_err(|_| anyhow!("état du tunnel indisponible"))?;
    if let Some(addr) = tunnels.get(&target.id) {
        return Ok(*addr);
    }
    let std_listener = StdListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let local = std_listener.local_addr()?;
    let endpoint = state.endpoint.clone();
    let id = target.id;
    let _guard = state.rt.enter();
    let listener = TcpListener::from_std(std_listener)?;
    state.rt.spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (endpoint, target) = (endpoint.clone(), target.clone());
            tokio::spawn(async move {
                let Ok(conn) = endpoint.connect(target, ALPN).await else { return };
                let Ok((send, recv)) = conn.open_bi().await else { return };
                pipe(recv, send, tcp).await;
                conn.close(0u32.into(), b"fin");
            });
        }
    });
    tunnels.insert(id, local);
    Ok(local)
}
