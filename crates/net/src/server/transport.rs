//! UDP admission and routing. The address challenge checks return traffic.
//! It provides neither identity authentication nor encryption.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use super::{client::Client, Server};
use crate::{link::UdpEdge, ConnectionId, InputFrame, NetId, PROTOCOL_VERSION};

const MAX_DATAGRAMS: usize = 512;
const IDLE_US: u64 = 10_000_000;
const RETRY_US: u64 = 250_000;
const JOIN: &[u8] = b"GNJ";
const CHALLENGE: &[u8] = b"GNC";
const ACCEPT: &[u8] = b"GNA";
const REFUSE: &[u8] = b"GNR";
const END: &[u8] = b"GNE";

const DATA: &[u8] = b"GND";
pub const DATAGRAM_BYTES: usize = 512;
const PER_PEER: usize = 4;
const REMOTE_BACKLOG: usize = 64;

fn send_data(socket: &UdpEdge, to: SocketAddr, proof: [u8; 8], data: &[u8]) -> Result<(), String> {
    if !(1..=DATAGRAM_BYTES).contains(&data.len()) {
        return Err("invalid datagram size".into());
    }
    socket.send(to, &[DATA, &proof, data].concat())
}

fn payload(bytes: &[u8], proof: [u8; 8]) -> Option<&[u8]> {
    let data = bytes.strip_prefix(&proof)?;
    (1..=DATAGRAM_BYTES).contains(&data.len()).then_some(data)
}

struct Peer {
    inbox: Vec<Vec<u8>>,
    challenge: [u8; 8],
    key: Option<[u8; 32]>,
    owner: NetId,
    connection: ConnectionId,
    last_seen: u64,
}

pub struct Host<W: Write> {
    pub server: Server<W>,
    pub local: Option<Client>,
    local_peer: Option<(ConnectionId, NetId)>,
    socket: UdpEdge,
    manifest: [u8; 32],
    challenges: RandomState,
    peers: BTreeMap<SocketAddr, Peer>,
    addresses: BTreeMap<ConnectionId, SocketAddr>,
    disconnected: Vec<NetId>,
    rejected: u64,
}

impl<W: Write> Host<W> {
    /// An existing local owner starts a listen server.
    ///
    /// # Errors
    /// The socket cannot bind or the local owner cannot connect.
    pub fn bind(
        addr: SocketAddr,
        mut server: Server<W>,
        manifest: [u8; 32],
        local_owner: Option<NetId>,
    ) -> Result<Self, String> {
        let socket = UdpEdge::bind(addr)?;
        let local_id = local_owner.map(|owner| server.connect(owner)).transpose()?;
        Ok(Self {
            server,
            local: local_id.map(Client::new),
            local_peer: local_id.zip(local_owner),
            socket,
            manifest,
            challenges: RandomState::new(),
            peers: BTreeMap::new(),
            addresses: BTreeMap::new(),
            disconnected: Vec::new(),
            rejected: 0,
        })
    }

    /// Open a private local simulation to guests without replacing its world.
    ///
    /// # Errors
    /// An existing remote peer or a bind failure leaves the original socket active.
    pub fn rebind(&mut self, address: SocketAddr) -> Result<SocketAddr, String> {
        if !self.peers.is_empty() {
            return Err("cannot move a host with connected guests".into());
        }
        let socket = UdpEdge::bind(address)?;
        let bound = socket.local_addr()?;
        self.socket = socket;
        self.challenges = RandomState::new();
        Ok(bound)
    }

    /// # Errors
    /// The socket has no bound address.
    pub fn addr(&self) -> Result<SocketAddr, String> {
        self.socket.local_addr()
    }

    #[must_use]
    pub fn rejected(&self) -> u64 {
        self.rejected
    }

    /// Send immediately to one admitted guest without replay or retry.
    ///
    /// # Errors
    /// The guest is missing, the payload size is invalid or UDP send failed.
    pub fn send_datagram(&mut self, owner: NetId, data: &[u8]) -> Result<(), String> {
        let (&to, peer) = self
            .peers
            .iter()
            .find(|(_, p)| p.owner == owner && self.server.owner(p.connection) == Some(owner))
            .ok_or("unknown datagram recipient")?;
        send_data(&self.socket, to, peer.challenge, data)
    }

    /// Drain admitted guests' messages before the next poll.
    pub fn take_datagrams(&mut self) -> Vec<(NetId, Vec<u8>)> {
        let mut messages = Vec::new();
        for peer in self.peers.values_mut() {
            let owner = peer.owner;
            messages.extend(peer.inbox.drain(..).map(|data| (owner, data)));
        }
        messages
    }

    pub fn take_disconnected(&mut self) -> Vec<NetId> {
        std::mem::take(&mut self.disconnected)
    }

    #[must_use]
    pub fn connected(&self) -> usize {
        self.server.peers.len()
    }

    /// Best-effort notice before dropping a listening host. Lost notices
    /// fall back to the normal idle timeout. No simulation tick is needed.
    pub fn notify_shutdown(&mut self) {
        for (&addr, peer) in &self.peers {
            let message = [END, &peer.challenge].concat();
            if self.socket.send(addr, &message).is_err() {
                self.rejected += 1;
            }
        }
    }

    /// Release a guest immediately. The caller owns cleanup of its body.
    pub fn disconnect(&mut self, id: ConnectionId) -> Option<NetId> {
        let addr = self.addresses.remove(&id)?;
        self.peers.remove(&addr);
        self.server.disconnect(id)
    }

    /// Admit only after a round trip from the claimed address. Call once per tick.
    ///
    /// # Errors
    /// A socket read fails or the server rejects local input.
    pub fn poll(
        &mut self,
        local_input: Option<InputFrame>,
        mut admit: impl FnMut(&mut Server<W>, SocketAddr) -> Result<NetId, String>,
    ) -> Result<(), String> {
        self.poll_with_key(local_input, |server, addr, key| {
            if key.is_some() {
                return Err("unsupported admission key".into());
            }
            admit(server, addr)
        })
    }

    /// Pass an optional plaintext key to the game after the address challenge.
    /// Use only on trusted networks. A key is never part of a replay.
    ///
    /// # Errors
    /// A socket read fails or the server rejects local input.
    pub fn poll_with_key(
        &mut self,
        local_input: Option<InputFrame>,
        mut admit: impl FnMut(&mut Server<W>, SocketAddr, Option<[u8; 32]>) -> Result<NetId, String>,
    ) -> Result<(), String> {
        let now = self.server.now_us();
        self.peers.retain(|_, peer| {
            if self.server.owner(peer.connection) == Some(peer.owner) {
                if now.saturating_sub(peer.last_seen) < IDLE_US {
                    return true;
                }
                let _ = self.server.disconnect(peer.connection);
            }
            self.addresses.remove(&peer.connection);
            self.disconnected.push(peer.owner);
            false
        });
        for (from, bytes) in self.socket.receive_limit(MAX_DATAGRAMS)? {
            if let Some(join) = bytes.strip_prefix(JOIN) {
                if !matches!(join.len(), 34 | 42 | 74) {
                    self.rejected += 1;
                    continue;
                }
                match self.join(from, join, &mut admit) {
                    Ok(reply) => self.send(from, &reply),
                    Err(reason) => {
                        self.rejected += 1;
                        self.send(from, &[REFUSE, reason.as_bytes()].concat());
                    }
                }
                continue;
            }
            if let Some(peer) = self.peers.get_mut(&from) {
                if let Some(packet) = bytes.strip_prefix(DATA) {
                    if let Some(data) =
                        payload(packet, peer.challenge).filter(|_| peer.inbox.len() < PER_PEER)
                    {
                        peer.inbox.push(data.to_vec());
                    } else {
                        self.rejected += 1;
                    }
                    continue;
                }
                if self.server.receive(peer.connection, &bytes).is_ok() {
                    peer.last_seen = now;
                    continue;
                }
            }
            self.rejected += 1;
        }
        if let Some((id, owner)) = self.local_peer {
            if self.server.owner(id).is_none() {
                self.disconnected.push(owner);
                self.local_peer = None;
                self.local = None;
            } else if let Some(client) = &mut self.local {
                self.server.receive(id, &client.send(now, local_input))?;
            }
        }
        Ok(())
    }

    fn send(&mut self, to: SocketAddr, bytes: &[u8]) {
        if self.socket.send(to, bytes).is_err() {
            self.rejected += 1;
        }
    }

    fn join(
        &mut self,
        from: SocketAddr,
        join: &[u8],
        admit: &mut impl FnMut(&mut Server<W>, SocketAddr, Option<[u8; 32]>) -> Result<NetId, String>,
    ) -> Result<Vec<u8>, &'static str> {
        let Some((version, rest)) = join.split_first_chunk::<2>() else {
            return Err("invalid join");
        };
        let Some((manifest, proof)) = rest.split_first_chunk::<32>() else {
            return Err("invalid join");
        };
        if u16::from_le_bytes(*version) != PROTOCOL_VERSION {
            return Err("protocol mismatch");
        }
        if manifest != &self.manifest {
            return Err("manifest mismatch");
        }
        let now = self.server.now_us();
        let epoch = now / (IDLE_US / 2);
        let challenge = |bucket| self.challenges.hash_one((from, bucket)).to_le_bytes();
        if proof.is_empty() {
            return Ok([CHALLENGE, &challenge(epoch)].concat());
        }
        let (proof, extra) = proof.split_first_chunk::<8>().ok_or("invalid challenge")?;
        let key = extra.try_into().ok();
        if *proof != challenge(epoch) && *proof != challenge(epoch.saturating_sub(1)) {
            return Err("expired challenge");
        }
        let (id, owner) = if let Some(peer) = self.peers.get_mut(&from) {
            if peer.key != key {
                return Err("address in use");
            }
            peer.challenge = *proof;
            (peer.connection, peer.owner)
        } else {
            if !self.server.has_capacity() {
                return Err("server full");
            }
            let owner = admit(&mut self.server, from, key).map_err(|_| "admission denied")?;
            let id = self
                .server
                .connect(owner)
                .map_err(|_| "connection refused")?;
            self.addresses.insert(id, from);
            self.peers.insert(
                from,
                Peer {
                    inbox: Vec::new(),
                    challenge: *proof,
                    key,
                    owner,
                    connection: id,
                    last_seen: now,
                },
            );
            (id, owner)
        };
        Ok([
            ACCEPT,
            proof,
            &id.0.to_le_bytes(),
            &owner.index.to_le_bytes(),
            &owner.generation.to_le_bytes(),
        ]
        .concat())
    }

    /// # Errors
    /// The server tick or local delivery failed.
    pub fn step(&mut self) -> Result<(), String> {
        for (id, packets) in self.server.step()? {
            if self.local_peer.is_some_and(|(local, _)| local == id) {
                if let Some(local) = &mut self.local {
                    for bytes in packets {
                        local.receive(self.server.now_us(), &bytes)?;
                    }
                }
            } else if let Some(&addr) = self.addresses.get(&id) {
                for bytes in packets {
                    self.send(addr, &bytes);
                }
            }
        }
        Ok(())
    }
}

pub struct Remote {
    inbox: Vec<Vec<u8>>,
    pub client: Option<Client>,
    pub owner: Option<NetId>,
    socket: UdpEdge,
    host: SocketAddr,
    hello: Vec<u8>,
    key: Option<[u8; 32]>,
    challenge: Option<[u8; 8]>,
    retry_at: u64,
    last_heard: Option<u64>,
}

impl Remote {
    /// Call poll to complete the handshake and exchange traffic.
    ///
    /// # Errors
    /// The local socket cannot bind.
    pub fn connect(addr: SocketAddr, manifest: [u8; 32]) -> Result<Self, String> {
        let ip = if addr.is_ipv4() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V6(Ipv6Addr::UNSPECIFIED)
        };
        Ok(Self {
            inbox: Vec::new(),
            client: None,
            owner: None,
            socket: UdpEdge::bind(SocketAddr::new(ip, 0))?,
            host: addr,
            key: None,
            hello: [JOIN, &PROTOCOL_VERSION.to_le_bytes(), &manifest].concat(),
            challenge: None,
            retry_at: 0,
            last_heard: None,
        })
    }

    /// Send a plaintext admission key with the challenge response.
    ///
    /// # Errors
    /// The local socket cannot bind.
    pub fn connect_with_key(
        addr: SocketAddr,
        manifest: [u8; 32],
        key: [u8; 32],
    ) -> Result<Self, String> {
        let mut remote = Self::connect(addr, manifest)?;
        remote.key = Some(key);
        Ok(remote)
    }

    /// Send to the host without replay or retry.
    ///
    /// # Errors
    /// Admission is incomplete, the payload size is invalid or UDP send failed.
    pub fn send_datagram(&mut self, data: &[u8]) -> Result<(), String> {
        let proof = self
            .challenge
            .as_ref()
            .filter(|_| self.client.is_some())
            .ok_or("guest has not joined")?;
        send_data(&self.socket, self.host, *proof, data)
    }

    pub fn take_datagrams(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.inbox)
    }

    /// Use a monotonic clock. Queue reliable actions on the connected client.
    ///
    /// # Errors
    /// The socket failed, the host refused admission or ended the session,
    /// or the connection timed out.
    pub fn poll(&mut self, now_us: u64, input: Option<InputFrame>) -> Result<(), String> {
        for (from, bytes) in self.socket.receive_limit(MAX_DATAGRAMS)? {
            if from != self.host {
                continue;
            }
            if let Some(client) = &mut self.client {
                if let Some(packet) = bytes.strip_prefix(DATA) {
                    if let Some(data) = self
                        .challenge
                        .as_ref()
                        .and_then(|proof| payload(packet, *proof))
                        .filter(|_| self.inbox.len() < REMOTE_BACKLOG)
                    {
                        self.inbox.push(data.to_vec());
                    }
                    continue;
                }
                if let Some(proof) = bytes.strip_prefix(END) {
                    if self.challenge.as_ref().is_some_and(|c| c == proof) {
                        return Err("The host ended the session.".into());
                    }
                    continue;
                }
                if client.receive(now_us, &bytes).is_ok() {
                    self.last_heard = Some(now_us);
                }
            } else if let Some(reason) = bytes.strip_prefix(REFUSE) {
                return Err(format!("join refused: {}", String::from_utf8_lossy(reason)));
            } else if let Some(challenge) = bytes
                .strip_prefix(CHALLENGE)
                .and_then(|b| b.try_into().ok())
            {
                self.challenge = Some(challenge);
                let mut response = [self.hello.as_slice(), &challenge].concat();
                if let Some(key) = self.key {
                    response.extend(key);
                }
                self.socket.send(self.host, &response)?;
            } else if let Some((proof, rest)) = bytes
                .strip_prefix(ACCEPT)
                .and_then(<[u8]>::split_first_chunk::<8>)
            {
                if self.challenge.as_ref() != Some(proof) {
                    continue;
                }
                let Some((id, owner)) = rest.split_first_chunk::<2>() else {
                    continue;
                };
                let Some((index, generation)) = owner.split_first_chunk::<4>() else {
                    continue;
                };
                let Ok(generation) = <[u8; 4]>::try_from(generation) else {
                    continue;
                };
                self.client = Some(Client::new(ConnectionId(u16::from_le_bytes(*id))));
                self.owner = Some(NetId {
                    index: u32::from_le_bytes(*index),
                    generation: u32::from_le_bytes(generation),
                });
                self.last_heard = Some(now_us);
            }
        }
        if now_us.saturating_sub(*self.last_heard.get_or_insert(now_us)) >= IDLE_US {
            return Err("connection timed out".into());
        }
        if let Some(client) = &mut self.client {
            self.socket.send(self.host, &client.send(now_us, input))?;
        } else if now_us >= self.retry_at {
            self.socket.send(self.host, &self.hello)?;
            self.retry_at = now_us.saturating_add(RETRY_US);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NetBody, NetSettings, SIM_HZ};

    const OWNER: NetId = NetId {
        index: 9,
        generation: 3,
    };
    const LOCAL: NetId = NetId {
        index: 1,
        generation: 1,
    };
    const CONTENT: [u8; 32] = [7; 32];

    fn host(local: Option<NetId>) -> Host<std::io::Sink> {
        let mut server = Server::new(NetSettings::default(), std::io::sink()).unwrap();
        if let Some(id) = local {
            server.insert(id, NetBody::default()).unwrap();
        }
        Host::bind(
            SocketAddr::from(([127, 0, 0, 1], 0)),
            server,
            CONTENT,
            local,
        )
        .unwrap()
    }

    fn admit(server: &mut Server<std::io::Sink>, _: SocketAddr) -> Result<NetId, String> {
        server.insert(
            OWNER,
            NetBody {
                state: 42,
                ..NetBody::default()
            },
        )?;
        Ok(OWNER)
    }

    #[test]
    fn promotion_preserves_the_local_player_and_recovers_from_a_busy_port() {
        let mut host = host(Some(OWNER));
        let old = host.addr().unwrap();
        assert!(host.rebind(old).is_err());
        assert_eq!(host.addr().unwrap(), old);
        let new = host.rebind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
        assert_ne!(old, new);
        for _ in 0..2 {
            host.poll(None, admit).unwrap();
            host.step().unwrap();
        }
        assert!(host.local.unwrap().view().unwrap().1.contains_key(&OWNER));
    }

    #[test]
    fn a_manifest_mismatch_refuses_the_connection() {
        let mut host = host(None);
        let mut remote = Remote::connect(host.addr().unwrap(), [1; 32]).unwrap();
        remote.poll(0, None).unwrap();
        host.poll(None, admit).unwrap();
        assert!(remote
            .poll(1, None)
            .unwrap_err()
            .contains("manifest mismatch"));
        assert!(host.server.bodies().is_empty());
    }

    #[test]
    fn an_unsupported_protocol_is_refused_before_admission() {
        let mut host = host(None);
        let mut remote = Remote::connect(host.addr().unwrap(), CONTENT).unwrap();
        remote.hello[JOIN.len()] ^= 1;
        remote.poll(0, None).unwrap();
        host.poll(None, admit).unwrap();
        assert!(remote
            .poll(1, None)
            .unwrap_err()
            .contains("protocol mismatch"));
        assert!(host.server.bodies().is_empty());
    }

    #[test]
    fn a_retry_after_a_lost_accept_keeps_one_owner_and_routes_requests() {
        let mut host = host(Some(LOCAL));
        let addr = host.addr().unwrap();
        let mut remote = Remote::connect(addr, CONTENT).unwrap();
        remote.poll(0, None).unwrap();
        host.poll(None, admit).unwrap();
        assert!(!host.server.bodies().contains_key(&OWNER));
        remote.poll(1, None).unwrap();
        host.poll(None, admit).unwrap();
        assert_eq!(remote.socket.receive().unwrap().len(), 1);
        remote.poll(RETRY_US, None).unwrap();
        host.poll(None, admit).unwrap();
        remote.poll(RETRY_US + 1, None).unwrap();
        host.poll(None, admit).unwrap();
        remote.poll(RETRY_US + 2, None).unwrap();
        assert_eq!(remote.owner, Some(OWNER));
        let client = remote.client.as_mut().unwrap();
        client.queue_action(RETRY_US + 3, 5, vec![23]).unwrap();
        let input = InputFrame {
            sequence: 12,
            move_x: 7,
            ..InputFrame::default()
        };
        let spoof = UdpEdge::bind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
        spoof
            .send(addr, &client.send(RETRY_US + 3, Some(input)))
            .unwrap();
        host.poll(None, admit).unwrap();
        assert_eq!(host.server.take_inputs(), []);
        assert_eq!(host.server.take_requests(), []);
        remote.poll(2 * RETRY_US, Some(input)).unwrap();
        host.poll(None, admit).unwrap();
        let inputs = host.server.take_inputs();
        assert_eq!(inputs.len(), 1);
        assert_eq!((inputs[0].1, inputs[0].2), (OWNER, input));
        let requests = host.server.take_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            (
                requests[0].owner,
                requests[0].kind,
                requests[0].data.as_slice()
            ),
            (OWNER, 5, &[23][..])
        );
        host.step().unwrap();
        host.step().unwrap();
        remote.poll(2 * RETRY_US + 1, None).unwrap();
        for client in [
            host.local.as_ref().unwrap(),
            remote.client.as_ref().unwrap(),
        ] {
            assert_eq!(client.view().unwrap().1[&OWNER].body.state, 42);
        }
    }

    #[test]
    fn a_reused_address_cannot_claim_a_keyed_owner() {
        let mut host = host(None);
        let key = [9; 32];
        let mut remote = Remote::connect_with_key(host.addr().unwrap(), CONTENT, key).unwrap();
        for now in 0..3 {
            remote.poll(now, None).unwrap();
            host.poll_with_key(None, |server, addr, supplied| {
                assert_eq!(supplied, Some(key));
                admit(server, addr)
            })
            .unwrap();
        }
        assert_eq!(remote.owner, Some(OWNER));
        remote.client = None;
        remote.owner = None;
        remote.key = None;
        remote.poll(RETRY_US, None).unwrap();
        host.poll(None, admit).unwrap();
        remote.poll(RETRY_US + 1, None).unwrap();
        host.poll(None, admit).unwrap();
        assert!(remote
            .poll(RETRY_US + 2, None)
            .unwrap_err()
            .contains("address in use"));
        assert_eq!(host.connected(), 1);
    }

    fn connected() -> (Host<std::io::Sink>, Remote) {
        let mut host = host(None);
        let mut remote = Remote::connect(host.addr().unwrap(), CONTENT).unwrap();
        for now in 0..3 {
            remote.poll(now, None).unwrap();
            host.poll(None, admit).unwrap();
        }
        assert_eq!(remote.owner, Some(OWNER));
        (host, remote)
    }

    #[test]
    fn datagrams_require_admission_and_have_a_separate_bounded_inbox() {
        let (mut host, mut remote) = connected();
        let addr = host.addr().unwrap();
        let mut outsider = Remote::connect(addr, CONTENT).unwrap();
        assert!(outsider.send_datagram(b"early").is_err());
        assert!(host.send_datagram(LOCAL, b"unknown").is_err());
        assert!(remote.send_datagram(&[0; 513]).is_err());
        let packet = [DATA, &remote.challenge.unwrap(), b"wrong address"].concat();
        outsider.socket.send(addr, &packet).unwrap();
        let mut stale = remote.challenge.unwrap();
        stale[0] ^= 1;
        remote
            .socket
            .send(addr, &[DATA, &stale, b"stale"].concat())
            .unwrap();
        for seq in 1..=5 {
            remote.send_datagram(&[seq; 512]).unwrap();
        }
        host.poll(None, admit).unwrap();
        assert_eq!(
            host.take_datagrams(),
            (1..=4)
                .map(|seq| (OWNER, vec![seq; 512]))
                .collect::<Vec<_>>()
        );
        host.send_datagram(OWNER, b"reply").unwrap();
        remote.poll(3, None).unwrap();
        assert_eq!(remote.take_datagrams(), [b"reply"]);
        remote.poll(4, None).unwrap();
        host.poll(None, admit).unwrap();
        assert_eq!(host.take_datagrams(), []);
        assert_eq!(remote.take_datagrams().len(), 0);
    }

    #[test]
    fn a_host_can_end_the_session_without_waiting_for_an_idle_timeout() {
        let (mut host, mut remote) = connected();
        let addr = *host.peers.keys().next().unwrap();
        let mut stale = remote.challenge.unwrap();
        stale[0] ^= 1;
        host.socket.send(addr, &[END, &stale].concat()).unwrap();
        remote.poll(3, None).unwrap();
        host.notify_shutdown();
        drop(host);
        assert_eq!(
            remote.poll(4, None).unwrap_err(),
            "The host ended the session."
        );
    }

    #[test]
    fn a_bad_udp_checksum_requests_a_fresh_snapshot_without_disconnect() {
        let (mut host, mut remote) = connected();
        host.step().unwrap();
        host.step().unwrap();
        remote.poll(3, None).unwrap();
        host.poll(None, admit).unwrap();
        host.server.body_mut(OWNER).unwrap().state = 99;
        host.step().unwrap();
        let mut packets = host.server.step().unwrap();
        let packet = &mut packets[0].1[0];
        let checksum_offset = crate::channel::HEADER_BYTES + 1 + 9;
        packet[checksum_offset] ^= 1;
        let addr = *host.peers.keys().next().unwrap();
        host.socket.send(addr, packet).unwrap();
        remote.poll(4, None).unwrap();
        let client = remote.client.as_ref().unwrap();
        assert_eq!(client.resyncs(), 1);
        assert_eq!(client.view().unwrap().1[&OWNER].body.state, 42);
        host.poll(None, admit).unwrap();
        host.step().unwrap();
        host.step().unwrap();
        remote.poll(5, None).unwrap();
        assert_eq!(
            remote.client.as_ref().unwrap().view().unwrap().1[&OWNER]
                .body
                .state,
            99
        );
    }

    #[test]
    fn the_game_learns_once_when_an_idle_peer_expires() {
        let (mut host, _remote) = connected();
        for _ in 0..10 * SIM_HZ {
            host.step().unwrap();
            host.poll(None, admit).unwrap();
        }
        assert_eq!(host.take_disconnected(), vec![OWNER]);
        host.poll(None, admit).unwrap();
        assert_eq!(host.take_disconnected(), []);
        assert!(host.server.connect(OWNER).is_ok());
    }
}
