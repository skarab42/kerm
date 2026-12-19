//! Multi-client MUC room broker with deterministic virtual peer seeding and live fanout.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex, PoisonError},
};

use tokio::sync::mpsc;

use crate::protocol::{
    ClientPresence, PresenceView, build_groupchat_message, build_presence,
    build_presence_unavailable,
};

const MAX_ROOM_HISTORY: usize = 50;

/// Identifies a connected client occupying a MUC room.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClientTarget<'a> {
    pub(crate) room_jid: &'a str,
    pub(crate) endpoint_id: &'a str,
    pub(crate) client_id: u64,
}

/// Thread-safe multi-room MUC broker shared across all connected WebSocket clients.
#[derive(Debug, Clone)]
pub(crate) struct RoomBroker {
    seed_peers: bool,
    inner: Arc<Mutex<HashMap<String, RoomState>>>,
}

#[derive(Debug)]
struct RoomState {
    occupants: BTreeMap<String, Occupant>,
    clients: HashMap<u64, mpsc::Sender<String>>,
    history: VecDeque<ChatRecord>,
}

#[derive(Debug, Clone)]
struct Occupant {
    endpoint_id: String,
    nick: String,
    audio_muted: bool,
    video_muted: bool,
    raised_hand: bool,
    role: String,
    client_id: Option<u64>,
}

#[derive(Debug, Clone)]
struct ChatRecord {
    sender_endpoint_id: String,
    body: String,
}

impl Occupant {
    fn as_view(&self) -> PresenceView<'_> {
        PresenceView {
            endpoint_id: &self.endpoint_id,
            nick: &self.nick,
            audio_muted: self.audio_muted,
            video_muted: self.video_muted,
            raised_hand: self.raised_hand,
            role: &self.role,
        }
    }
}

impl RoomState {
    fn new(seed_peers: bool) -> Self {
        let mut occupants = BTreeMap::new();
        let mut history = VecDeque::new();
        if seed_peers {
            occupants.insert(
                "demo-bob".to_owned(),
                Occupant {
                    endpoint_id: "demo-bob".to_owned(),
                    nick: "Bob".to_owned(),
                    audio_muted: false,
                    video_muted: false,
                    raised_hand: false,
                    role: "moderator".to_owned(),
                    client_id: None,
                },
            );
            occupants.insert(
                "demo-charlie".to_owned(),
                Occupant {
                    endpoint_id: "demo-charlie".to_owned(),
                    nick: "Charlie".to_owned(),
                    audio_muted: true,
                    video_muted: true,
                    raised_hand: false,
                    role: "participant".to_owned(),
                    client_id: None,
                },
            );
            history.push_back(ChatRecord {
                sender_endpoint_id: "demo-bob".to_owned(),
                body: "Welcome to the standup! Audio and chat are ready.".to_owned(),
            });
            history.push_back(ChatRecord {
                sender_endpoint_id: "demo-charlie".to_owned(),
                body: "Joining from kerm-meet — ready whenever you are.".to_owned(),
            });
        }
        Self {
            occupants,
            clients: HashMap::new(),
            history,
        }
    }

    fn send_to_others(&self, exclude_client_id: u64, stanza: &str) {
        for (&cid, tx) in &self.clients {
            if cid != exclude_client_id {
                deliver_stanza(cid, tx, stanza);
            }
        }
    }

    fn send_to_all(&self, stanza: &str) {
        for (&cid, tx) in &self.clients {
            deliver_stanza(cid, tx, stanza);
        }
    }
}

fn deliver_stanza(client_id: u64, tx: &mpsc::Sender<String>, stanza: &str) {
    if let Err(err) = tx.try_send(stanza.to_owned()) {
        tracing::debug!(client_id, error = %err, "failed to enqueue MUC stanza for client");
    }
}

impl RoomBroker {
    pub(crate) fn new(seed_peers: bool) -> Self {
        Self {
            seed_peers,
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Handles a client's MUC `<presence>` join or media-flag update, returning
    /// the stanzas that must be sent directly back to the originating client.
    pub(crate) fn upsert_presence(
        &self,
        target: &ClientTarget<'_>,
        client_tx: &mpsc::Sender<String>,
        presence: &ClientPresence,
    ) -> Vec<String> {
        let mut rooms = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let room = rooms
            .entry(target.room_jid.to_owned())
            .or_insert_with(|| RoomState::new(self.seed_peers));
        let is_new_join = !room.clients.contains_key(&target.client_id);

        let stanzas = if is_new_join {
            join_room(room, target, client_tx, presence)
        } else {
            update_room_presence(room, target, presence)
        };
        drop(rooms);
        stanzas
    }

    /// Removes an occupant from a room and notifies remaining connected clients.
    pub(crate) fn leave(&self, target: &ClientTarget<'_>) {
        let mut rooms = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(room) = rooms.get_mut(target.room_jid) else {
            return;
        };
        room.clients.remove(&target.client_id);
        let owns_occupant = room
            .occupants
            .get(target.endpoint_id)
            .is_some_and(|occ| occ.client_id == Some(target.client_id));
        if owns_occupant {
            room.occupants.remove(target.endpoint_id);
            let stanza = build_presence_unavailable(target.room_jid, target.endpoint_id);
            room.send_to_all(&stanza);
        }
        if room.clients.is_empty() {
            rooms.remove(target.room_jid);
        }
    }

    /// Broadcasts a groupchat message to all connected occupants (including sender).
    pub(crate) fn broadcast_chat(&self, room_jid: &str, sender_endpoint_id: &str, body: &str) {
        let mut rooms = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(room) = rooms.get_mut(room_jid) {
            if room.history.len() >= MAX_ROOM_HISTORY {
                room.history.pop_front();
            }
            room.history.push_back(ChatRecord {
                sender_endpoint_id: sender_endpoint_id.to_owned(),
                body: body.to_owned(),
            });
            let stanza = build_groupchat_message(room_jid, sender_endpoint_id, body);
            room.send_to_all(&stanza);
        }
        drop(rooms);
    }
}

fn join_room(
    room: &mut RoomState,
    target: &ClientTarget<'_>,
    client_tx: &mpsc::Sender<String>,
    presence: &ClientPresence,
) -> Vec<String> {
    let mut initial = Vec::with_capacity(room.occupants.len() + room.history.len() + 1);
    for existing in room.occupants.values() {
        initial.push(build_presence(target.room_jid, &existing.as_view(), false));
    }

    let occupant = Occupant {
        endpoint_id: target.endpoint_id.to_owned(),
        nick: presence
            .nick
            .clone()
            .unwrap_or_else(|| target.endpoint_id.to_owned()),
        audio_muted: presence.audio_muted.unwrap_or(true),
        video_muted: presence.video_muted.unwrap_or(true),
        raised_hand: presence.raised_hand,
        role: "participant".to_owned(),
        client_id: Some(target.client_id),
    };
    let peer_stanza = build_presence(target.room_jid, &occupant.as_view(), false);
    let self_stanza = build_presence(target.room_jid, &occupant.as_view(), true);

    room.occupants
        .insert(target.endpoint_id.to_owned(), occupant);
    room.clients.insert(target.client_id, client_tx.clone());
    room.send_to_others(target.client_id, &peer_stanza);

    initial.push(self_stanza);
    for msg in &room.history {
        initial.push(build_groupchat_message(
            target.room_jid,
            &msg.sender_endpoint_id,
            &msg.body,
        ));
    }
    initial
}

fn update_room_presence(
    room: &mut RoomState,
    target: &ClientTarget<'_>,
    presence: &ClientPresence,
) -> Vec<String> {
    let Some(occupant) = room.occupants.get_mut(target.endpoint_id) else {
        return Vec::new();
    };
    if let Some(nick) = &presence.nick {
        occupant.nick.clone_from(nick);
    }
    if let Some(audio) = presence.audio_muted {
        occupant.audio_muted = audio;
    }
    if let Some(video) = presence.video_muted {
        occupant.video_muted = video;
    }
    occupant.raised_hand = presence.raised_hand;

    let peer_stanza = build_presence(target.room_jid, &occupant.as_view(), false);
    let self_stanza = build_presence(target.room_jid, &occupant.as_view(), true);
    room.send_to_others(target.client_id, &peer_stanza);
    vec![self_stanza]
}
