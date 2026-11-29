//! The operator's voice call (in one agent's chat, or a room once a second agent joins) and group
//! chats, rooms where every line is due for every other member, who take the floor one at a time.

use std::collections::{HashMap, VecDeque};

use ferrobot_core::mention::{Segment, segments, token};
use ferrobot_core::protocol::TurnOutcome;
use ferrobot_core::{AgentId, MailMessage, Sender};
use ferrobot_store::Room;
use tokio::sync::MutexGuard;

use crate::api::MAX_TEXT_BYTES;
use crate::{AppState, UiEvent};

/// Each operator message starts a turn for every agent in the call.
pub const MAX_CALL_AGENTS: usize = 4;
/// Agent lines in a row that make the others due before the room waits for the operator.
const MAX_AGENT_LINES: usize = 4;
/// The same in a call among agents, which ends once nobody is due.
const MAX_AGENTS_ONLY_LINES: usize = 12;
/// Leads every turn in a call among agents.
const AGENTS_NOTE: &str = "(Call among agents: the operator is not in it but may join. Every \
    agent in it reads every line. Reply in a few short sentences when you are asked or add \
    something new, otherwise reply exactly (pass); never repeat what was said. Talk to the others \
    in your reply, not with send_message. The call ends when nobody adds anything.)\n\n";
/// Sent to an agent whose working turn the end of a call or group cut off.
const CARRY_ON: &str = "[ferrobot] The call ended while you were still working on something you \
started in it, and cut that turn off. Carry on with it here in your chat, then tell your \
operator the outcome.";
/// What an agent replies when it has nothing to add; never a line (nor spoken by the UI).
const PASS: &str = "(pass)";
/// Leads every call message, so agents talk like on the phone.
pub(crate) const CALL_NOTE: &str = "(Voice call: your reply is read aloud. Talk like a person on \
    the phone: one to three short spoken sentences, the solution first, no lists, links or \
    markdown. Speak the operator's language. Everyone in the call hears every line. Speak when \
    you are asked or add something new, otherwise reply exactly (pass); never repeat what was \
    said. Talk to the others in your reply, not with send_message; ask the operator out loud, \
    never with ask_user. Longer work: say so in one sentence, do it after the call in your chat. \
    Call hang_up when the conversation is done.)\n\n";
const LANGUAGE: &str = "the operator's language";
/// What naming the voice settings' language adds to the note at most: ` (fil)`.
const MAX_LANGUAGE_BYTES: usize = 6;
/// Only the agent the operator called gets this.
const HOST_NOTE: &str = "(You host the call. When a task needs a specialist or deeper work, \
    propose it in one sentence and wait for the operator's yes. Then say an approval may show in \
    your chat, create_agent it (tell it to speak this call's language) and invite_to_call it for \
    feedback, or give it a task to research in the background; its answer comes back to you.)\n\n";
/// What an invited agent hears first, after the host's name.
const INVITED: &str = " invited you into this call. Listen first: say at most a short hello or \
    (pass), then answer what you are asked; use what you know when someone asks, not as an opening.";
/// Model-facing call messages waiting for their turn; more than this forgets the oldest.
const MAX_PROMPTS: usize = 256;
/// What one agent said, as the others hear it (characters).
const MAX_LINE_CHARS: usize = 1500;
/// Room for what others said before the operator's words.
const MAX_HEARD_BYTES: usize = 12 * 1024;
const MAX_NOTE_BYTES: usize = CALL_NOTE.len() + MAX_LANGUAGE_BYTES + HOST_NOTE.len();
/// Longest operator message in a call, so the lines said before it still fit.
pub const MAX_CALL_TEXT_BYTES: usize = MAX_TEXT_BYTES - MAX_HEARD_BYTES - MAX_NOTE_BYTES - 256;
const HEARD_INTRO: &str = "In the call since your last turn:\n";
/// Leads every group chat turn outside a call.
const GROUP_NOTE: &str = "(Group chat: the operator and every agent in the group read every \
    line. Reply when you are asked or add something new, otherwise reply exactly (pass); never \
    repeat what was said. Talk to the others in your reply, not with send_message. Each line \
    starts with its number, like [#12]: to acknowledge one without words, call react with \
    {\"line_id\": 12, \"emoji\": \"👍\"} (no message_id) and reply (pass). read_group shows \
    earlier lines with their numbers.)\n\n";
const GROUP_INTRO: &str = "In the group since your last turn:\n";
const _: () = assert!(GROUP_NOTE.len() <= MAX_NOTE_BYTES && HEARD_INTRO.len() <= GROUP_INTRO.len());
/// Room lines waiting for one agent; the oldest go first. The newest always fits.
const MAX_ROOM_HEARD_BYTES: usize = MAX_TEXT_BYTES - MAX_NOTE_BYTES - GROUP_INTRO.len();
const OPERATOR: &str = "The operator: ";

/// Room conversations under one lock: the operator's voice call and group chats outside it.
#[derive(Debug, Default)]
pub struct Rooms {
    call: Call,
    /// Group chats talking outside the call, by room id.
    // shortcut: in memory like the call, so a restart forgets who is due and skips their queued
    // turns; the operator posts again. Persist the floor if groups need to survive restarts.
    groups: HashMap<i64, Call>,
}

/// The voice call, or a group chat's conversation outside it.
#[derive(Debug, Default)]
pub struct Call {
    agents: Vec<AgentId>,
    /// Set once a second agent joins; the call keeps it until it ends.
    room: Option<i64>,
    /// A group chat outside a call: the group note instead of the call's.
    group: bool,
    /// A call agents started without the operator (`call_agents`), until the operator joins.
    among_agents: bool,
    /// The voice settings' language code when the call started, named in the note.
    language: Option<String>,
    /// Room lines each member has not heard yet.
    heard: HashMap<AgentId, VecDeque<String>>,
    /// Members due a room turn, next first.
    order: VecDeque<AgentId>,
    /// Whose turn it is in the room; nobody else gets one meanwhile.
    floor: Option<Floor>,
    /// The latest line (who, words), carried by the message that hands the floor on.
    last: Option<(Sender, String)>,
    /// Agent lines since the operator last spoke.
    agent_lines: usize,
    /// The operator's latest line named members: a reply makes only the members it names due.
    directed: bool,
    /// Agents that hung up; they go when their turn ends, so their goodbye is heard.
    leaving: Vec<AgentId>,
    /// Calls without a room: (recipient, words in the chat, message for its model), oldest first.
    prompts: VecDeque<(AgentId, String, String)>,
}

/// The member whose turn it is in the room.
#[derive(Debug)]
struct Floor {
    agent: AgentId,
    /// Its turn once started; until then its message waits.
    turn: Option<String>,
    /// What it said so far, its line once the turn completes. `None`: the host's turn outside the
    /// room that invited someone, which speaks first but makes no line.
    said: Option<Vec<String>>,
}

/// `(pass)`, also as `pass` or with a full stop: models drop the brackets.
fn is_pass(text: &str) -> bool {
    text.trim()
        .trim_end_matches(['.', '!'])
        .trim_start_matches('(')
        .trim_end_matches(')')
        .eq_ignore_ascii_case(PASS.trim_matches(['(', ')']))
}

/// The members `text` mentions, in order, each once.
fn named(text: &str, members: &[AgentId]) -> Vec<AgentId> {
    let mut out = Vec::new();
    for segment in segments(text) {
        if let Segment::Mention(id) = segment
            && members.contains(&id)
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    out
}

fn line_of(agent: AgentId, text: &str) -> String {
    let text: String = text.chars().take(MAX_LINE_CHARS).collect();
    format!("{}: {text}", token(agent))
}

fn unique(agents: impl IntoIterator<Item = AgentId>) -> Vec<AgentId> {
    let mut out = Vec::new();
    for agent in agents {
        if !out.contains(&agent) {
            out.push(agent);
        }
    }
    out
}

impl Call {
    fn note(&self, agent: AgentId) -> String {
        if self.group {
            return GROUP_NOTE.to_owned();
        }
        if self.among_agents {
            return AGENTS_NOTE.to_owned();
        }
        let note = match &self.language {
            Some(code) => CALL_NOTE.replacen(LANGUAGE, &format!("{LANGUAGE} ({code})"), 1),
            None => CALL_NOTE.to_owned(),
        };
        if self.agents.first() == Some(&agent) {
            note + HOST_NOTE
        } else {
            note
        }
    }

    /// Keeps `line` for every member but `from`; in a group chat led by its number `id`, which
    /// `react` takes.
    fn hear(&mut self, from: Option<AgentId>, line: &str, id: Option<i64>) {
        let line = match id {
            Some(id) if self.group => format!("[#{id}] {line}"),
            _ => line.to_owned(),
        };
        for other in &self.agents {
            if from == Some(*other) {
                continue;
            }
            let queue = self.heard.entry(*other).or_default();
            queue.push_back(line.clone());
            // Counted as `start_turn` joins them.
            while queue.iter().map(|l| l.len() + 1).sum::<usize>() > MAX_ROOM_HEARD_BYTES {
                queue.pop_front();
            }
        }
    }

    /// The operator spoke in the room: everyone is due it, host first, or only the members it
    /// names; the agents' count restarts.
    fn operator_said(&mut self, text: &str, id: Option<i64>) {
        self.agent_lines = 0;
        self.hear(None, &format!("{OPERATOR}{text}"), id);
        let named = named(text, &self.agents);
        self.directed = !named.is_empty();
        self.order = if self.directed {
            named.into()
        } else {
            self.agents.iter().copied().collect()
        };
        self.last = Some((Sender::User, text.to_owned()));
    }

    /// `agent` said `text` in the room: the others are due it (after a line that named members,
    /// only those `text` names), unless past [`MAX_AGENT_LINES`].
    fn agent_said(&mut self, agent: AgentId, text: &str, id: Option<i64>) {
        self.hear(Some(agent), &line_of(agent, text), id);
        self.last = Some((Sender::Agent(agent), text.to_owned()));
        self.agent_lines += 1;
        let most = if self.among_agents {
            MAX_AGENTS_ONLY_LINES
        } else {
            MAX_AGENT_LINES
        };
        if self.agent_lines > most {
            return;
        }
        let candidates = if self.directed {
            named(text, &self.agents)
        } else {
            self.agents.clone()
        };
        let due: Vec<AgentId> = candidates
            .into_iter()
            .filter(|a| *a != agent && !self.order.contains(a))
            .collect();
        self.order.extend(due);
    }

    /// Gives a free floor to the next member due.
    fn next_speaker(&mut self) -> Option<AgentId> {
        if self.floor.is_some() {
            return None;
        }
        let agent = self.order.pop_front()?;
        self.floor = Some(Floor {
            agent,
            turn: None,
            said: Some(Vec::new()),
        });
        Some(agent)
    }

    /// Starts `agent`'s room turn `turn` if the floor is its: its model gets all it has not
    /// heard yet. `None`: not its turn, or nothing new (then the floor is free again).
    fn start_turn(&mut self, agent: AgentId, turn: &str) -> Option<String> {
        let floor = self
            .floor
            .as_mut()
            .filter(|f| f.agent == agent && f.turn.is_none())?;
        let Some(heard) = self.heard.remove(&agent).filter(|h| !h.is_empty()) else {
            self.floor = None;
            return None;
        };
        floor.turn = Some(turn.to_owned());
        let heard = Vec::from(heard).join("\n");
        let intro = if self.group { GROUP_INTRO } else { HEARD_INTRO };
        Some(format!("{}{intro}{heard}", self.note(agent)))
    }

    fn holds(&self, turn: &str) -> bool {
        self.floor
            .as_ref()
            .is_some_and(|f| f.turn.as_deref() == Some(turn))
    }

    /// `host` opened with `topic`: the others hear it, and `host`'s running turn `turn` speaks
    /// first while the floor is free.
    fn announce(&mut self, host: AgentId, topic: &str, turn: Option<String>) {
        self.hear(Some(host), &line_of(host, topic), None);
        self.last = Some((Sender::Agent(host), topic.to_owned()));
        if self.floor.is_none()
            && let Some(turn) = turn
        {
            self.floor = Some(Floor {
                agent: host,
                turn: Some(turn),
                said: None,
            });
        }
    }

    /// Who stays when `agent` hangs up: nobody if it is the host, else everyone else.
    fn without(&self, agent: AgentId) -> Vec<AgentId> {
        if self.agents.first() == Some(&agent) {
            Vec::new()
        } else {
            self.agents
                .iter()
                .copied()
                .filter(|a| *a != agent)
                .collect()
        }
    }

    /// Keeps who is due and what is unheard for `agents` only.
    fn set_agents(&mut self, agents: Vec<AgentId>) {
        self.heard.retain(|a, _| agents.contains(a));
        self.order.retain(|a| agents.contains(a));
        self.leaving.retain(|a| agents.contains(a));
        self.agents = agents;
    }

    /// Keeps a text block of `turn` if it holds the floor.
    fn text(&mut self, turn: &str, text: &str) {
        if let Some(said) = self
            .floor
            .as_mut()
            .filter(|f| f.turn.as_deref() == Some(turn))
            .and_then(|f| f.said.as_mut())
        {
            said.push(text.to_owned());
        }
    }

    /// Ends `turn` if it holds the floor and frees it: a completed turn's words come back as its
    /// line. An interrupted one means the operator cut in, so nobody is due until they speak.
    fn end_turn(&mut self, turn: &str, outcome: TurnOutcome) -> Option<(AgentId, String)> {
        if !self.holds(turn) {
            return None;
        }
        let floor = self.floor.take()?;
        match outcome {
            TurnOutcome::Completed => {
                let words = floor.said?.join("\n\n");
                (!words.is_empty()).then_some((floor.agent, words))
            }
            TurnOutcome::Interrupted => {
                self.order.clear();
                None
            }
            TurnOutcome::Failed => None,
        }
    }

    fn remember(&mut self, agent: AgentId, words: &str, prompt: String) {
        if self.prompts.len() >= MAX_PROMPTS {
            self.prompts.pop_front();
        }
        self.prompts.push_back((agent, words.to_owned(), prompt));
    }

    fn take_prompt(&mut self, agent: AgentId, words: &str) -> Option<String> {
        let at = self
            .prompts
            .iter()
            .position(|(a, w, _)| *a == agent && w == words)?;
        self.prompts.remove(at).map(|(_, _, p)| p)
    }
}

impl AppState {
    async fn rooms(&self) -> MutexGuard<'_, Rooms> {
        self.rooms.lock().await
    }

    /// Who is in the call (empty: no call) and its room, once it has one.
    pub async fn call_view(&self) -> (Vec<AgentId>, Option<i64>) {
        let call = &self.rooms().await.call;
        (call.agents.clone(), call.room)
    }

    /// Whether `agent` is in the operator's voice call.
    pub async fn in_call(&self, agent: AgentId) -> bool {
        self.rooms().await.call.agents.contains(&agent)
    }

    /// The model the operator picked for `agent`'s turns in a call, while it is in one.
    /// How hard `agent`'s model thinks now: in a call with a call model, that model's level;
    /// otherwise its own.
    pub async fn thinking(
        &self,
        agent: &ferrobot_core::Agent,
    ) -> Option<ferrobot_core::ThinkingLevel> {
        if self.in_call(agent.id).await
            && let Ok(voice) = crate::api::voice::load(self).await
            && voice.call_models.contains_key(&agent.id)
        {
            return voice.call_thinking.get(&agent.id).copied();
        }
        agent.thinking
    }

    pub async fn call_model(&self, agent: AgentId) -> Option<String> {
        if !self.in_call(agent).await {
            return None;
        }
        crate::api::voice::load(self)
            .await
            .ok()?
            .call_models
            .remove(&agent)
    }

    /// Replaces who is in the call; empty ends it.
    pub async fn set_call(&self, wanted: Vec<AgentId>) -> Result<(), String> {
        let agents = unique(wanted);
        if agents.len() > MAX_CALL_AGENTS {
            return Err(format!("a call has at most {MAX_CALL_AGENTS} agents"));
        }
        self.apply(&mut self.rooms().await.call, agents, None).await
    }

    /// Calls group `group`: its conversation becomes the call, so every member joins and the
    /// lines land in the group. Err: a call is running.
    pub async fn call_group(&self, group: &Room) -> Result<(), String> {
        let mut rooms = self.rooms().await;
        if !rooms.call.agents.is_empty() {
            return Err("end the current call first".into());
        }
        let mut call = rooms.groups.remove(&group.id).unwrap_or_default();
        call.group = false;
        call.room = Some(group.id);
        // A new call to `apply`, which loads its language.
        call.agents.clear();
        rooms.call = call;
        self.apply(&mut rooms.call, group.members.clone(), None)
            .await
    }

    /// `host` calls `guests` without the operator: a new room where they talk by the room rules,
    /// the topic its first line, the guests due after `host`'s running turn. It ends once nobody
    /// is due; the operator may join it meanwhile.
    pub async fn call_agents(
        &self,
        host: AgentId,
        guests: Vec<AgentId>,
        topic: &str,
    ) -> Result<Room, String> {
        let mut rooms = self.rooms().await;
        let agents = unique(std::iter::once(host).chain(guests));
        if agents.len() < 2 {
            return Err("call at least one other agent".into());
        }
        if agents.len() > MAX_CALL_AGENTS {
            return Err(format!("a call has at most {MAX_CALL_AGENTS} agents"));
        }
        let busy = |a: &AgentId| {
            rooms.call.agents.contains(a)
                || rooms
                    .groups
                    .values()
                    .any(|t| t.among_agents && t.agents.contains(a))
        };
        if busy(&host) {
            return Err("you are already in a call".into());
        }
        if agents.iter().any(busy) {
            return Err("an agent you called is already in a call".into());
        }
        let room = self
            .store
            .create_room(agents.clone())
            .await
            .map_err(|e| format!("the call room could not be saved: {e}"))?;
        self.publish(UiEvent::Room { room: room.clone() });
        self.add_line(room.id, Sender::Agent(host), topic, None)
            .await;
        let mut talk = Call {
            order: agents[1..].iter().copied().collect(),
            agents,
            room: Some(room.id),
            among_agents: true,
            agent_lines: 1,
            ..Call::default()
        };
        talk.announce(host, topic, self.hub.current_turn(host));
        self.hand_on(&mut talk).await;
        rooms.groups.insert(room.id, talk);
        self.publish(UiEvent::AgentCall {
            room_id: room.id,
            host,
            topic: topic.to_owned(),
        });
        Ok(room)
    }

    /// Whether room `room` is a call among agents the operator can join.
    pub async fn among_agents(&self, room: i64) -> bool {
        self.rooms()
            .await
            .groups
            .get(&room)
            .is_some_and(|t| t.among_agents)
    }

    /// The operator joins the call among agents in room `room`: it becomes the voice call and goes
    /// on in the same room. Err: a call is running, or that call is over.
    pub async fn join_agent_call(&self, room: i64) -> Result<(), String> {
        let mut rooms = self.rooms().await;
        if !rooms.call.agents.is_empty() {
            return Err("end the current call first".into());
        }
        if !rooms.groups.get(&room).is_some_and(|t| t.among_agents) {
            return Err("that call among agents is over".into());
        }
        let mut call = rooms.groups.remove(&room).unwrap_or_default();
        call.among_agents = false;
        // A new call to `apply`, which loads its language.
        let agents = std::mem::take(&mut call.agents);
        rooms.call = call;
        self.apply(&mut rooms.call, agents, None).await
    }

    /// Ends call among agents `talk` in room `id`: its running turn is cut off and the room ends.
    async fn end_agent_call(&self, talk: &Call, id: i64) {
        self.silence(talk, id).await;
        match self.store.end_room(id).await {
            Ok(room) => self.publish(UiEvent::Room { room }),
            Err(e) => tracing::warn!(error = %e, "call room not ended"),
        }
    }

    /// `agent`'s hang-ups in calls among agents take effect (the host's ends the call, a guest
    /// leaves), a free floor goes to the next agent due, and calls with one agent or nobody due
    /// end.
    async fn settle_agent_calls(&self, groups: &mut HashMap<i64, Call>, agent: Option<AgentId>) {
        let mut ended = Vec::new();
        for (&id, talk) in groups.iter_mut().filter(|(_, t)| t.among_agents) {
            if let Some(agent) = agent.filter(|a| talk.leaving.contains(a)) {
                talk.set_agents(talk.without(agent));
            }
            if talk.agents.len() >= 2 && talk.floor.is_none() {
                self.hand_on(talk).await;
            }
            if talk.agents.len() < 2 || talk.floor.is_none() {
                self.end_agent_call(talk, id).await;
                ended.push(id);
            }
        }
        for id in ended {
            groups.remove(&id);
        }
    }

    /// The operator's words to group `group`: a line there, and the next member due gets the
    /// floor. While the group is in the call, they are said in the call.
    pub async fn say_in_group(&self, group: &Room, text: &str) -> Vec<MailMessage> {
        let mut rooms = self.rooms().await;
        let Rooms { call, groups } = &mut *rooms;
        let talk = if call.room == Some(group.id) {
            call
        } else {
            groups.entry(group.id).or_insert_with(|| Call {
                agents: group.members.clone(),
                room: Some(group.id),
                group: true,
                ..Call::default()
            })
        };
        self.operator_line(talk, group.id, text).await
    }

    /// Group `id`'s conversation outside the call goes on with `members`; `None`: the group is
    /// gone, so its running turn is cut off and queued ones never run.
    pub async fn regroup(&self, id: i64, members: Option<Vec<AgentId>>) {
        let mut rooms = self.rooms().await;
        match members {
            Some(members) => {
                if let Some(group) = rooms.groups.get_mut(&id) {
                    group.set_agents(members);
                }
            }
            None => {
                if let Some(group) = rooms.groups.remove(&id) {
                    self.silence(&group, id).await;
                }
            }
        }
    }

    /// Puts `agents` in the call (empty ends it) and keeps its room in step: it opens with the
    /// second agent, newcomers become members, and it ends with the call. `hung_up`: the agent
    /// whose hang-up this is.
    async fn apply(
        &self,
        call: &mut Call,
        agents: Vec<AgentId>,
        hung_up: Option<AgentId>,
    ) -> Result<(), String> {
        let room = match call.room {
            Some(id) if agents.is_empty() => {
                self.silence(call, id).await;
                Some(self.store.end_room(id).await)
            }
            Some(id) => {
                let mut room = None;
                for agent in agents.iter().filter(|a| !call.agents.contains(a)) {
                    room = Some(self.store.add_room_member(id, *agent).await);
                }
                room
            }
            None if agents.len() > 1 => {
                let room = self
                    .store
                    .create_room(agents.clone())
                    .await
                    .map_err(|e| format!("the call room could not be saved: {e}"))?;
                call.room = Some(room.id);
                Some(Ok(room))
            }
            None => None,
        };
        match room {
            Some(Ok(room)) => self.publish(UiEvent::Room { room }),
            Some(Err(e)) => tracing::warn!(error = %e, "call room not updated"),
            None => {}
        }
        if agents.is_empty() {
            *call = Call::default();
        } else {
            if call.agents.is_empty() {
                call.language = crate::api::voice::load(self)
                    .await
                    .ok()
                    .and_then(|v| v.language);
            }
            call.set_agents(agents);
        }
        self.publish(UiEvent::Call {
            agents: call.agents.clone(),
            room_id: call.room,
            hung_up,
        });
        Ok(())
    }

    /// The call or group ends: the room turn holding the floor is cut off and queued ones never
    /// run; one that was already using tools goes on in the agent's chat.
    async fn silence(&self, call: &Call, room: i64) {
        if let Some(Floor {
            agent,
            turn: Some(turn),
            said: Some(_),
        }) = &call.floor
        {
            self.hub.interrupt_turn(*agent, turn);
            self.carry_on(*agent, turn).await;
        }
        match self.store.cancel_room_messages(room).await {
            Ok(ids) => {
                for id in ids {
                    self.publish_message(id).await;
                }
            }
            Err(e) => tracing::warn!(error = %e, "queued call turns not cancelled"),
        }
        self.publish(UiEvent::RoomFloor {
            room_id: room,
            agent: None,
        });
    }

    async fn carry_on(&self, agent: AgentId, turn: &str) {
        let working = self
            .store
            .turn_events(agent, turn.to_owned())
            .await
            .is_ok_and(|events| events.iter().any(|e| e.kind == "tool_use"));
        if !working {
            return;
        }
        match self
            .store
            .enqueue_message(Sender::User, agent, CARRY_ON.to_owned(), None)
            .await
        {
            Ok(m) => {
                // Before the note is published, so the chat shows a line instead from the start.
                let line = serde_json::json!({ "note_id": m.id });
                self.record(agent, None, "carried_on", line).await;
                self.message_arrived(agent);
                self.publish(UiEvent::Message { message: m });
            }
            Err(e) => tracing::warn!(error = %e, "work cut off by the call's end not resumed"),
        }
    }

    /// Hands a free floor to the next member due, with the message that starts its turn, and
    /// tells the UI whose turn it is.
    async fn hand_on(&self, call: &mut Call) -> Option<MailMessage> {
        let room = call.room?;
        let mut sent = None;
        if let Some((sender, words)) = call.last.clone() {
            while let Some(next) = call.next_speaker() {
                sent = self.queue(sender, next, &words, Some(room)).await;
                if sent.is_some() {
                    break;
                }
                call.floor = None;
            }
        }
        self.publish(UiEvent::RoomFloor {
            room_id: room,
            agent: call.floor.as_ref().map(|f| f.agent),
        });
        sent
    }

    /// The member whose turn it is in room `room`, if any.
    pub async fn floor_of(&self, room: i64) -> Option<AgentId> {
        let rooms = self.rooms().await;
        let talk = if rooms.call.room == Some(room) {
            Some(&rooms.call)
        } else {
            rooms.groups.get(&room)
        };
        talk?.floor.as_ref().map(|f| f.agent)
    }

    /// The operator's words to the call; `None`: there is no call. Without a room each agent
    /// gets them as a turn; in a room they are a line, and the next agent due gets the floor.
    pub async fn say_in_call(&self, text: &str) -> Option<Vec<MailMessage>> {
        let call = &mut self.rooms().await.call;
        if call.agents.is_empty() {
            return None;
        }
        let Some(room) = call.room else {
            let mut sent = Vec::new();
            for agent in call.agents.clone() {
                let prompt = format!("{}{OPERATOR}{text}", call.note(agent));
                call.remember(agent, text, prompt);
                sent.extend(self.queue(Sender::User, agent, text, None).await);
            }
            return Some(sent);
        };
        Some(self.operator_line(call, room, text).await)
    }

    /// The operator said `text` in `talk`'s room `room`: a line, and the next member due gets
    /// the floor.
    async fn operator_line(&self, talk: &mut Call, room: i64, text: &str) -> Vec<MailMessage> {
        let id = self.add_line(room, Sender::User, text, None).await;
        talk.operator_said(text, id);
        self.hand_on(talk).await.into_iter().collect()
    }

    /// `agent` hangs up when its turn ends: the host (the agent the operator called) ends the
    /// call, an invited agent leaves. `Ok(true)` for the host.
    pub async fn hang_up(&self, agent: AgentId) -> Result<bool, String> {
        let mut rooms = self.rooms().await;
        let Rooms { call, groups } = &mut *rooms;
        let talk = if call.agents.contains(&agent) {
            call
        } else {
            groups
                .values_mut()
                .find(|t| t.among_agents && t.agents.contains(&agent))
                .ok_or_else(|| "you are not in a call".to_owned())?
        };
        if !talk.leaving.contains(&agent) {
            talk.leaving.push(agent);
        }
        Ok(talk.agents.first() == Some(&agent))
    }

    /// What `agent`'s model gets for `msg` in turn `turn`: a call or group message with its note
    /// and what it has not heard yet, anything else as it is. `None`: skip the message (a room
    /// message whose agent does not hold the floor, has nothing new, or whose room ended).
    pub async fn turn_body(&self, agent: AgentId, msg: &MailMessage, turn: &str) -> Option<String> {
        let mut rooms = self.rooms().await;
        let Rooms { call, groups } = &mut *rooms;
        let Some(room) = msg.room_id else {
            return Some(
                call.take_prompt(agent, &msg.body)
                    .unwrap_or_else(|| msg.body.clone()),
            );
        };
        let talk = if call.room == Some(room) {
            call
        } else {
            groups.get_mut(&room)?
        };
        let prompt = talk.start_turn(agent, turn);
        if prompt.is_none() {
            self.hand_on(talk).await;
            self.settle_agent_calls(groups, None).await;
        }
        prompt
    }

    /// Keeps a text block of room turn `turn` for the line it becomes.
    pub async fn call_text(&self, turn: &str, text: &str) {
        if !is_pass(text) && !text.trim().is_empty() {
            let mut rooms = self.rooms().await;
            let Rooms { call, groups } = &mut *rooms;
            for talk in std::iter::once(call).chain(groups.values_mut()) {
                talk.text(turn, text);
            }
        }
    }

    /// At the end of `agent`'s turn `turn`: a completed room turn's words become a line, a
    /// hang-up takes effect, and the floor goes to the next member due.
    pub async fn call_turn_done(&self, agent: AgentId, turn: &str, outcome: TurnOutcome) {
        let mut rooms = self.rooms().await;
        let Rooms { call, groups } = &mut *rooms;
        if let Some(group) = groups.values_mut().find(|g| g.holds(turn)) {
            self.turn_said(group, turn, outcome).await;
            if !group.among_agents {
                self.hand_on(group).await;
            }
        }
        self.settle_agent_calls(groups, Some(agent)).await;
        self.turn_said(call, turn, outcome).await;
        if call.leaving.contains(&agent) {
            let rest = call.without(agent);
            // Fewer agents than before always fit.
            let _ = self.apply(call, rest, Some(agent)).await;
        }
        self.hand_on(call).await;
    }

    /// Ends `turn` if it holds `talk`'s floor; a completed one's words become a line.
    async fn turn_said(&self, talk: &mut Call, turn: &str, outcome: TurnOutcome) {
        if let (Some(room), Some((speaker, words))) = (talk.room, talk.end_turn(turn, outcome)) {
            let id = self
                .add_line(room, Sender::Agent(speaker), &words, None)
                .await;
            talk.agent_said(speaker, &words, id);
        }
    }

    /// Brings `guest` into the call `host` is in. The call moves into its room (it opens with
    /// the second agent), the topic is a line there, and the guest speaks next, after the host's
    /// running turn.
    pub async fn invite_to_call(
        &self,
        host: AgentId,
        guest: AgentId,
        topic: &str,
    ) -> Result<(), String> {
        let call = &mut self.rooms().await.call;
        if !call.agents.contains(&host) {
            return Err("you are not in a voice call with the operator".into());
        }
        if call.agents.contains(&guest) {
            return Err("that agent is already in the call".into());
        }
        if call.agents.len() >= MAX_CALL_AGENTS {
            return Err(format!("a call has at most {MAX_CALL_AGENTS} agents"));
        }
        let mut agents = call.agents.clone();
        agents.push(guest);
        self.apply(call, agents, None).await?;
        let Some(room) = call.room else {
            return Err("the call has no room".into());
        };
        self.add_line(room, Sender::Agent(host), topic, Some(guest))
            .await;
        call.heard
            .entry(guest)
            .or_default()
            .push_back(format!("{}{INVITED}", token(host)));
        call.order.retain(|a| *a != guest);
        call.order.push_front(guest);
        call.announce(host, topic, self.hub.current_turn(host));
        self.hand_on(call).await;
        Ok(())
    }

    /// Saves a room line and shows it; its id, or `None` when it could not be saved.
    async fn add_line(
        &self,
        room: i64,
        speaker: Sender,
        body: &str,
        invited: Option<AgentId>,
    ) -> Option<i64> {
        match self
            .store
            .add_room_line(room, speaker, body.to_owned(), invited)
            .await
        {
            Ok(line) => {
                let id = line.id;
                self.publish(UiEvent::RoomLine { line });
                Some(id)
            }
            Err(e) => {
                tracing::warn!(error = %e, "call room line not saved");
                None
            }
        }
    }

    /// Queues a call message and wakes its recipient; a failure (e.g. deleted mid-call) is logged.
    async fn queue(
        &self,
        sender: Sender,
        to: AgentId,
        body: &str,
        room: Option<i64>,
    ) -> Option<MailMessage> {
        let body = body.to_owned();
        let queued = match room {
            Some(room) => {
                self.store
                    .enqueue_room_message(sender, to, body, room)
                    .await
            }
            None => self.store.enqueue_message(sender, to, body, None).await,
        };
        match queued {
            Ok(message) => {
                self.message_arrived(to);
                self.publish(UiEvent::Message {
                    message: message.clone(),
                });
                Some(message)
            }
            Err(e) => {
                tracing::warn!(agent = %to, error = %e, "call message not queued");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> AgentId {
        format!("00000000-0000-4000-8000-0000000000{n:02}")
            .parse()
            .unwrap()
    }

    fn room_of(agents: Vec<AgentId>) -> Call {
        Call {
            agents,
            room: Some(1),
            ..Call::default()
        }
    }

    /// Plays the next turn in the room: `text` (empty: a pass) as its reply. Returns who spoke
    /// and what its model got.
    fn take_turn(call: &mut Call, text: &str) -> (AgentId, String) {
        let agent = call.next_speaker().expect("someone is due");
        let prompt = call.start_turn(agent, "t").expect("something to hear");
        if !text.is_empty() {
            call.text("t", text);
        }
        if let Some((speaker, words)) = call.end_turn("t", TurnOutcome::Completed) {
            call.agent_said(speaker, &words, None);
        }
        (agent, prompt)
    }

    #[test]
    fn group_lines_carry_their_number_for_react_and_call_lines_do_not() {
        let (a, b) = (id(1), id(2));
        let mut group = Call {
            group: true,
            ..room_of(vec![a, b])
        };
        group.operator_said("hi all", Some(7));
        group.agent_said(b, "hello", Some(8));
        assert_eq!(
            Vec::from(group.heard[&a].clone()),
            [
                format!("[#7] {OPERATOR}hi all"),
                format!("[#8] {}", line_of(b, "hello"))
            ]
        );
        assert!(
            group.note(a).contains(r#"react with {"line_id": 12"#)
                && group.note(a).contains("read_group")
        );
        let mut call = room_of(vec![a, b]);
        call.operator_said("hi all", Some(7));
        assert_eq!(
            Vec::from(call.heard[&a].clone()),
            [format!("{OPERATOR}hi all")]
        );
    }

    #[test]
    fn lines_are_cut_and_the_oldest_dropped() {
        let (a, b) = (id(1), id(2));
        let mut call = room_of(vec![a, b]);
        for i in 0..40 {
            call.agent_said(b, &format!("{i} {}", "x".repeat(3000)), None);
        }
        let queue = &call.heard[&a];
        assert!(queue.iter().all(|l| l.len() <= MAX_LINE_CHARS + 41));
        assert!(queue.iter().map(|l| l.len() + 1).sum::<usize>() <= MAX_ROOM_HEARD_BYTES);
        assert!(queue.back().unwrap().contains(": 39 "), "the newest stays");
        assert!(!call.heard.contains_key(&b), "nobody hears themselves");
        let (agent, prompt) = take_turn(&mut call, "");
        assert_eq!(agent, a);
        assert!(prompt.starts_with(&format!("{}{HEARD_INTRO}", call.note(a))));
        assert!(prompt.len() <= MAX_TEXT_BYTES, "{}", prompt.len());
        call.floor = Some(Floor {
            agent: a,
            turn: None,
            said: Some(Vec::new()),
        });
        assert_eq!(call.start_turn(a, "t2"), None, "heard once");
        assert!(call.floor.is_none(), "nothing new frees the floor");
    }

    #[test]
    fn a_line_that_names_members_is_theirs_to_answer() {
        let (a, b, c) = (id(1), id(2), id(3));
        let mut call = room_of(vec![a, b, c]);
        call.operator_said(&format!("<@{c}> and <@{b}>, status? <@{c}>"), None);
        assert_eq!(
            Vec::from(call.order.clone()),
            [c, b],
            "named order, each once"
        );
        assert_eq!(take_turn(&mut call, "Green.").0, c);
        assert_eq!(take_turn(&mut call, &format!("Ask <@{a}>.")).0, b);
        let (agent, prompt) = take_turn(&mut call, "Done.");
        assert_eq!(agent, a, "a reply brings in only whom it names");
        assert!(prompt.contains("status?"), "the others heard everything");
        assert!(
            call.next_speaker().is_none(),
            "unnamed replies make nobody due"
        );

        call.operator_said("everyone?", None);
        assert_eq!(
            Vec::from(call.order.clone()),
            [a, b, c],
            "no names: everyone, host first"
        );
    }

    #[test]
    fn agents_take_the_floor_one_at_a_time_up_to_the_cap() {
        let (a, b, c) = (id(1), id(2), id(3));
        let mut call = room_of(vec![a, b, c]);
        call.operator_said("ok", None);
        assert_eq!(call.next_speaker(), Some(a), "the host first");
        assert_eq!(call.next_speaker(), None, "one at a time");
        assert_eq!(call.start_turn(b, "x"), None, "not b's turn");
        assert!(call.start_turn(a, "t").unwrap().contains(HOST_NOTE));
        call.text("t", "early");
        let (speaker, words) = call.end_turn("t", TurnOutcome::Completed).unwrap();
        call.agent_said(speaker, &words, None);
        let (who, prompt) = take_turn(&mut call, "");
        assert_eq!(who, b, "then in join order");
        assert!(!prompt.contains(HOST_NOTE));
        assert!(
            prompt.ends_with(&format!("{OPERATOR}ok\n<@{a}>: early")),
            "{prompt}"
        );
        assert_eq!(take_turn(&mut call, "line 2").0, c, "a pass is no line");
        let mut spoke = vec![];
        for n in 3..=6 {
            spoke.push(take_turn(&mut call, &format!("line {n}")).0);
        }
        assert_eq!(spoke, [a, b, c, a], "past the cap nobody new is due");
        assert_eq!(call.next_speaker(), None, "the room waits for the operator");
        call.operator_said("go on", None);
        assert_eq!(take_turn(&mut call, "").0, a);
        let (who, prompt) = take_turn(&mut call, "");
        assert_eq!(who, b);
        assert!(
            prompt.ends_with(&format!("<@{a}>: line 6\n{OPERATOR}go on")),
            "kept for the operator's next words: {prompt}"
        );
    }

    #[test]
    fn an_interrupted_turn_makes_no_line_and_waits_for_the_operator() {
        let (a, b) = (id(1), id(2));
        let mut call = room_of(vec![a, b]);
        call.operator_said("ok", None);
        call.next_speaker();
        call.start_turn(a, "t");
        call.text("t", "cut");
        assert_eq!(call.end_turn("other", TurnOutcome::Completed), None);
        assert_eq!(call.end_turn("t", TurnOutcome::Interrupted), None);
        assert_eq!(call.next_speaker(), None);
    }

    #[test]
    fn the_note_names_the_language_and_only_the_host_gets_the_host_note() {
        let (a, b) = (id(1), id(2));
        let mut call = room_of(vec![a, b]);
        assert!(call.note(b).contains("Speak the operator's language. "));
        call.language = Some("de".into());
        let host = call.note(a);
        assert!(host.contains("Speak the operator's language (de). ") && host.contains(HOST_NOTE));
        assert!(!call.note(b).contains(HOST_NOTE));
        call.language = Some("fil".into());
        assert_eq!(call.note(a).len(), MAX_NOTE_BYTES, "the longest note");
    }

    #[test]
    fn passes_say_nothing() {
        for pass in ["(pass)", "pass", "Pass.", " (PASS)! "] {
            assert!(is_pass(pass), "{pass}");
        }
        assert!(!is_pass("passing on that"));
    }

    #[test]
    fn prompts_wait_for_their_message_once() {
        let (a, b) = (id(1), id(2));
        let mut call = Call::default();
        call.remember(a, "hi", "note + hi".into());
        call.remember(a, "hi", "note + hi again".into());
        assert_eq!(call.take_prompt(b, "hi"), None);
        assert_eq!(call.take_prompt(a, "hi").as_deref(), Some("note + hi"));
        assert_eq!(
            call.take_prompt(a, "hi").as_deref(),
            Some("note + hi again")
        );
        assert_eq!(call.take_prompt(a, "hi"), None);
    }

    #[test]
    fn many_tiny_lines_keep_the_room_prompt_within_the_limit() {
        let (a, b) = (id(1), id(2));
        let mut call = room_of(vec![a, b]);
        call.language = Some("fil".into());
        for _ in 0..3000 {
            call.agent_said(b, "x", None);
        }
        call.operator_said(&"y".repeat(MAX_CALL_TEXT_BYTES), None);
        let (_, prompt) = take_turn(&mut call, "");
        assert!(prompt.len() <= MAX_TEXT_BYTES, "{}", prompt.len());
        assert!(prompt.ends_with('y'), "the operator's words stay whole");
    }
}
