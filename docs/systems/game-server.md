# Authoritative game sessions

A game embeds `genos_net::server::Server` and supplies its world and rules.
The [networking system](networking.md) owns the wire format and the fixed tick.
The [server binary](../../crates/net/src/bin/genos-server.rs) runs a minimal
host for transport and replay checks. It creates an empty body for each player
and discards requests. It has no game scripts, renderer, audio or mission.

## Run a host

Run these commands from the engine root. Choose a new output directory
for each recording. The binary refuses to overwrite `session.gnr`.

```sh
cargo build --locked --release -p genos-net --bin genos-server
target/release/genos-server --bind 127.0.0.1:7777 --ticks 600 --out genos-debug/headless
target/release/genos-server --replay genos-debug/headless/session.gnr
target/release/genos-server --listen --bind 127.0.0.1:7778 --ticks 600 --out genos-debug/listen
```

| Argument | Effect |
|---|---|
| `--bind IP:PORT` | Select a UDP interface. Default is 127.0.0.1:7777. Port 0 requests a free port. |
| `--listen` | Add one local client over an in-memory link. It consumes a player slot. |
| `--ticks N` | Run N positive ticks and flush the replay. Omit to run until stopped. |
| `--out DIR` | Create a recording in DIR. Default is `./genos-debug/server`. |
| `--replay FILE` | Verify the stream offline and print frame, body and event counts. Use alone. |
| `--help` or `-h` | Print usage. |

Use a trusted network for this build. The challenge checks return traffic at
the UDP address. It does not authenticate a player or encrypt traffic.
A matching manifest checks compatibility. It does not prove what code a client
runs. The binary uses a zero manifest. Games supply their own 32-byte digest
covering the game, rules, event schema and required content. Internet hosting
still needs authenticated transport and admission policy.

## Connect a game

1. Create a `Server::new(settings, writer)`. Use `NetSettings::default()`
   for dedicated hosting or `NetSettings::listen()` for local hosting.
   Use a buffered writer. The simulation records a frame on every tick.
2. Register game entities with `insert(NetId, NetBody)`. Use one live
   generation per slot. Increment the generation when reusing an index.
3. Insert colliders through `server.physics.world_mut().insert(body)`.
   Call `server.physics.bind(id, index)` for each replicated rigid body.
   Static scenery can stay unbound. Use `remove(id)` to retire the entity,
   its bound collider and its retained configuration.
4. Call `Host::bind(address, server, manifest, local_owner)`. Use `None`
   for dedicated hosting or an existing owner ID for a local player.
5. Create each guest with `Remote::connect(address, manifest)`. Call
   `Remote::poll(now_us, input)` on a monotonic clock, including when idle.
   It retries the join every 250 ms. Use the assigned owner after admission.
   Call `Host::notify_shutdown()` before closing a listening session. The
   next guest poll reports that the host ended the session. This UDP notice
   is best effort. If it is lost, an idle peer expires after 10 seconds.
6. Drive the server with `TickClock` at 60 Hz. The following order applies
   once per tick, including catch-up ticks.

| Stage | Caller and contract |
|---|---|
| Receive | `Host::poll(local_input, admit)` drains up to 512 UDP datagrams. The admission callback creates or selects an owner after the protocol, manifest, address and capacity checks. Handle `take_disconnected()` in the game. |
| Decide | Drain `server.take_inputs()` and `server.take_requests()`. The engine supplies the sender and owner. Validate permissions, costs, timing and targets in game code. Apply forces before the physics step. |
| Publish | Use `server.publish(actor, scope, kind, data)` for accepted results. The server assigns sequence and tick. Write unbound transforms and game state through `body_mut`. |
| Simulate | `Host::step()` advances the Genos physics world once. It publishes snapped absolute positions, orientation and velocity while preserving state bits. It records the resulting world and sends due updates. Stop the session on a step error. |
| Display | Read the verified `Client::view()` on `host.local` or `remote.client`. Drain `take_actions()`. Match actor and generation before applying events. Keep render interpolation and local prediction separate from this baseline. |
| Finish | Call `server.flush()` before dropping the host. The server also flushes once per simulation second. |

For a returning guest, use `Remote::connect_with_key` and `Host::poll_with_key`.
The challenge response carries a 32-byte key in plaintext on a trusted network.
The game maps the key to an owner. The server refuses simultaneous control
and rejects retries from an occupied address if the key differs.
Plain `Remote::connect` sends no key. Plain `Host::poll` refuses keyed joins.
The key stays out of snapshots and replays. `Host::rejected()` counts refusals.
`Host::connected()` counts live players, including a local owner.
For an explicit departure, call `Host::disconnect(request.sender)`.
The caller handles cleanup immediately. Only unexpected departures appear in
`take_disconnected()`.

The game owns player movement and action validation. Send continuous
controls in `InputFrame` with increasing sequence numbers and a tick near
server time. The server keeps the newest frame per peer within one second
of its tick. It never accepts a client transform. Inputs can be lost.
Use the ordered channel for decisions that must survive a missed datagram.

## Exchange short-lived data

Use `Remote::send_datagram(data)` and `Host::send_datagram(owner, data)`
for messages of 1 to 512 bytes that expire too quickly for a snapshot.
Each call sends one UDP packet immediately. The host identifies the sender
by admitted address and challenge. The same trusted-network limits apply.
Route a listen host's own data inside the game.

Call `take_datagrams()` after each poll. The host returns owner and bytes
for each message. Guests receive bytes alone. The host holds four messages
per guest and counts overflow in `rejected()`. A guest holds 64 messages
from the host and drops further arrivals until drained. Messages can be
lost, duplicated or reordered. They bypass replay, simulation, retries
and idle timers. Continue polling and stepping the simulation.

Run `cargo run --locked -p genos-net-view -- --datagrams` alone to check
60 loopback ticks with full payloads in both directions. The probe prints
delivery and rejection counts and fails on the first mismatch.

## Deliver events and configuration

Call `Client::queue_action(now_us, kind, bytes)` on either client. The
next poll carries the request with movement. The game defines each
16-bit kind and up to 512 opaque bytes. A request cannot select its sender,
change replicated state or grant itself a broadcast. A game can discard it,
change the data or publish several effects.

| Server scope | Recipients and lifetime |
|---|---|
| `Global` | One event for every connected peer at the next snapshot. |
| `Owner` | One event only for the peer controlling this actor. The server replay retains it. |
| `Regional { center, radius_m }` | One event for each view body inside the world-space sphere at the next snapshot. |
| `Object` | One event for peers with the actor in their interest set. |
| `Configuration` | Replace the value for this actor and kind. Send to subscribers, including on entry, re-entry and periodic refresh. |

Use configuration for an object's current fit and a reliable event for a
single interaction. Define an explicit empty or default value for resets.
Read `client.configuration(actor, kind)` for the latest value in the verified
view. A reliable event can arrive before its pose. Its tick identifies when
it occurred. Do not recreate an absent object from an old event.

A crowded join can need more configuration values than the notice queue
can hold. The server queues up to 64 configuration values per snapshot.
It stops adding configuration when 128 notices await acknowledgement.
Small live updates keep their publication order. In larger bursts the
server queues reliable events first, then retained values starting with
the owned body. Each snapshot can send up to four extra datagrams for
notices. Changes to a waiting key replace the unsent value. Use events
if each transition matters. The replay records every reliable publication.
The server skips periodic configuration refresh while keys await their
first delivery to the queue.

For cosmetic effects only, call `Server::publish_transient(owner, kind, data)`.
Use `owners()` to enumerate connected recipients and `snapshot_due()` to
batch before a snapshot. Each owner has room for 16 messages sharing 512
application bytes per snapshot. Excess messages expire. A missing owner
or a single message over 512 bytes returns an error. Clients receive an
owner action via `take_actions()`. The action tick is the publication tick.

Transient messages bypass retries, configuration and replay. Their prefix
uses six bytes plus 21 bytes per message and its data. It fits after
reliable notices in a snapshot datagram when possible. Otherwise a
separate datagram carries the prefix once. Loss of that datagram does
not delay a snapshot. Clients skip duplicates and visual messages from
older snapshots. Use matching builds and keep authoritative changes on
the reliable path. Run `cargo test --locked -p genos-net --test server transient`
to check recipient isolation, overflow, loss, retries and fallback.

Notices retry until acknowledged. They arrive in channel order. The
client permits 256 pending requests. The server permits 1,024 queued
requests per peer and 1,024 publications per tick. A peer with more
than 1,024 outstanding server notices loses its connection. Drain queues
each tick. Check send and publish errors. Large content belongs in the
asset system.

## Select and repair a view

The server indexes positions once in 256 m cells. Each encoder reads
the same immutable world. It owns a disjoint group of peer histories.
The owner and the game's `set_required(connection, ids)` list reserve
slots, including outside the normal radius. Replacing the list with an
empty slice releases those reservations. The radius and hold time come
from `NetSettings`. The nearest remaining bodies fill `max_relevant`
slots. The live server accepts up to 4,096 slots per view.

Changed bodies compete for `snapshot_bytes` in descending order of
`age_in_ticks / (50 + distance_in_meters)`. Age comes from the body's
clock in the last acknowledged view. Deferred updates keep their older
clock. The budget can defer a change. It cannot defer a required update,
spawn or despawn. Full views can exceed the budget. The cap on relevant
objects still applies. An object outside the selected set does not compete
for bandwidth.

Every snapshot starts with a checksum of the exact view the recipient
can reconstruct. It splits into datagrams of at most 1,200 bytes. The
client keeps the last verified view while it assembles parts. It acknowledges
only complete, verified snapshots. A missing baseline or checksum mismatch
requests a full replacement. Stale snapshots cannot replace a newer view.
The server staggers full refreshes across connections about every five
seconds. It drops obsolete acknowledged histories and retains at most 32
views per connection. The checksum detects divergence in replicated bodies.
It does not check private game state or authenticate packets.

## Replay and diagnosis

`ReplayReader::next_frame()` yields the tick, the full replicated world
and the ordered server publications. The file starts with a versioned
header. Each frame stores a delta against the previous frame, actions
and a checksum. Playback reconstructs world-space state without repeating
physics. It excludes rejected requests, packet retries, unbound scenery
and private game data. A recording represents the authoritative world,
not each client's packet arrival times. Rebuild configuration by applying
its events in order. A partial frame fails verification. A cut exactly at
a frame boundary looks like normal end of file. Recording size grows with
session duration. The embedding host owns disk space and retention.

Read `Server::stats` for full snapshots, deferred records, bytes, encoder
threads and backlog disconnects. Read `Host::rejected()` for invalid traffic
and send failures. Read `Client::resyncs()` for failed snapshot recovery
episodes. The CLI reports dropped ticks, player count and discarded inputs.

```sh
cargo test --locked -p genos-net -p genos-net-view
cargo run --locked --release -p genos-net-view --example town -- --ticks 600
```

The town example accepts `--ticks 2..3600` (default 120) and `--help`.
It drives 256 clients and 512 scripted movers through the live server API.
It checks every decoded position, one global event per client and every replay
frame. Its timing covers `Server::step`, including in-memory recording.
It excludes input handling, UDP, game AI, client decoding and rendering.
The [integration tests](../../crates/net/tests/server.rs) cover collisions,
scope, late join, packet loss and convergence. The `a_crowded_join` test
checks initial delivery and late entry with two retained values on each
of 768 actors. The UDP tests in
[transport.rs](../../crates/net/src/server/transport.rs) corrupt a checksum
and check that a verified replacement arrives.
