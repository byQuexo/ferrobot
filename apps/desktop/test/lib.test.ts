import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DaemonClient,
  type MailMessage,
  type Provider,
  type ProviderKind,
  type StoredEvent,
} from "../src/api.ts";
import { ACCENTS, DEFAULT_APPEARANCE, readAppearance } from "../src/lib/appearance.ts";
import { hash } from "../src/lib/avatar.ts";
import {
  consoleCommand,
  joinPath,
  parentOf,
  parseConsole,
  parseListing,
  shortPath,
  treeRows,
} from "../src/lib/computer.ts";
import { characterOf, deriveCharacter, moodOf, rerollCharacter } from "../src/lib/character.ts";
import { accountLabel, installLabel, knownCli, specOf, splitList } from "../src/lib/clis.ts";
import {
  computerSummary,
  linkLabel,
  relativeTime,
  rowLine,
  statusOf,
  stopSummary,
  stepLabel,
  stepsLabel,
  toolLabel,
  toolsSummary,
} from "../src/lib/format.ts";
import { GUIDES, splitWikiLinks } from "../src/lib/guides.ts";
import { providerReady, welcomeStep } from "../src/lib/welcome.ts";
import {
  buildTimeline,
  foldSteps,
  sharedFiles,
  splitAttachments,
  splitDiscord,
  withoutRoomTurns,
} from "../src/lib/timeline.ts";
import {
  CallScript,
  byLine,
  clampVolume,
  firstClause,
  callChanged,
  callClock,
  callTurn,
  groupChange,
  isPass,
  loadPushToTalk,
  loadVolume,
  meterDots,
  micOpen,
  nextSpeed,
  operatorSaid,
  roomTitle,
  speedLabel,
  splitSentences,
  talkKey,
  volumeLabel,
  type CallState,
  type Line,
} from "../src/lib/call.ts";
import { CATALOG, CATALOG_GROUPS, groupCatalog, isAdded } from "../src/lib/catalog.ts";
import {
  checkDot,
  checkLabel,
  entryOf,
  monogram,
  needOf,
  ownAppEntry,
  tileHue,
  usedByLabel,
  usersOf,
} from "../src/lib/connectors.ts";
import { claudeCodeState } from "../src/lib/claude-code.ts";
import { commandQuery, expandCommand, fillPrompt, matchCommands } from "../src/lib/commands.ts";
import { diagnosticsReport } from "../src/lib/diagnostics.ts";
import { parseBlocks, parseInline } from "../src/lib/markdown.ts";
import { modelLabel, modelOptions, withSaved } from "../src/lib/models.ts";
import { addTag, contextBreakdown, contextMeter } from "../src/lib/agent-meta.ts";
import { moveId, orderAgents, pickSelection } from "../src/lib/order.ts";
import { authValue, backendOf, OTEL_ENDPOINTS } from "../src/lib/otel.ts";
import { isPinned, movePin, pinKey, pinLabel, togglePin } from "../src/lib/pins.ts";
import { boardLabel, isBoard, toggleBoard } from "../src/lib/dashboards.ts";
import { keyLabel, matchShortcut, SHORTCUTS, type KeyPress } from "../src/lib/shortcuts.ts";
import { pollOutcome } from "../src/lib/update.ts";
import {
  Speaker,
  hasVoiceKey,
  liveEvent,
  pcm16Base64,
  pickProvider,
  speakable,
  switchProvider,
} from "../src/lib/voice.ts";
import {
  chartMetric,
  costLabel,
  freshTokens,
  limitCards,
  niceTicks,
  rangeOf,
  resetLabel,
  shareLabel,
  slotOf,
  sortGroups,
  stackDays,
  tickLabel,
  toCsv,
  zoneDays,
} from "../src/lib/usage.ts";
import type {
  Connector,
  Diagnostics,
  ProviderLimits,
  UpdateInfo,
  UsageGroup,
  VoiceProvider,
  VoiceView,
} from "../src/api.ts";

const ME = "11111111-1111-4111-8111-111111111111";
const BOB = "22222222-2222-4222-8222-222222222222";

function msg(
  id: number,
  sender: MailMessage["sender"],
  recipient: string,
  body: string,
  at: string,
): MailMessage {
  return { id, sender, recipient, body, status: "delivered", attempts: 1, created_at: at };
}

function ev(
  id: number,
  kind: string,
  payload: Record<string, unknown>,
  at: string,
  turn = "t1",
): StoredEvent {
  return {
    id,
    agent_id: ME,
    turn_id: turn,
    kind,
    payload: payload as StoredEvent["payload"],
    created_at: at,
  };
}

const names = {
  agents: new Map([
    [ME, "ada"],
    [BOB, "bob"],
  ]),
  routines: new Map([[4, "digest"]]),
};

describe("avatar", () => {
  it("derives a stable character look from the id", () => {
    assert.equal(hash("ada"), hash("ada"));
    assert.notEqual(hash("ada"), hash("bob"));
    assert.deepEqual(deriveCharacter(ME), deriveCharacter(ME));
    const looks = new Set(
      Array.from({ length: 40 }, (_, i) => JSON.stringify(deriveCharacter(`agent-${String(i)}`))),
    );
    assert.ok(looks.size > 20, "looks should vary");
  });
  it("prefers the stored look and re-rolls to a different one", () => {
    const stored = { body: "bean", eyes: "visor", hue: 200 } as const;
    assert.deepEqual(characterOf({ id: ME, name: "ada", character: stored }), stored);
    assert.deepEqual(characterOf({ id: ME, name: "ada", character: null }), deriveCharacter(ME));
    assert.notDeepEqual(rerollCharacter(stored), stored);
  });
  it("maps presence to a mood", () => {
    assert.equal(moodOf("working"), "working");
    assert.equal(moodOf("starting"), "thinking");
    assert.equal(moodOf("sleeping"), "sleeping");
    assert.equal(moodOf("awake"), "idle");
    // Trouble, then an open card, outrank what the agent does.
    assert.equal(moodOf("error"), "trouble");
    assert.equal(moodOf("working", { trouble: true, waiting: true }), "trouble");
    assert.equal(moodOf("awake", { waiting: true }), "waiting");
    assert.equal(moodOf(undefined), "idle");
  });
});

describe("format", () => {
  it("puts a credential problem over presence", () => {
    const problem = (kind: "missing" | "rejected") => ({
      kind,
      reason: "provider oai has no API key: add it in Settings, Vault",
      since: "2026-01-01T12:00:00Z",
    });
    assert.deepEqual(statusOf({ presence: "awake", credential_error: null }), {
      presence: "awake",
      label: "Awake",
    });
    assert.deepEqual(statusOf({ presence: "sleeping", credential_error: problem("missing") }), {
      presence: "error",
      label: "Key missing",
    });
    assert.equal(
      statusOf({ presence: "awake", credential_error: problem("rejected") }).label,
      "Key rejected",
    );
    const noTools = {
      model: "m",
      reason: "or can't run m with tools",
      since: "2026-01-01T12:00:00Z",
    };
    assert.deepEqual(
      statusOf({ presence: "awake", credential_error: null, tools_unsupported: noTools }),
      { presence: "error", label: "Model can't use tools" },
    );
    assert.equal(
      statusOf({
        presence: "awake",
        credential_error: problem("missing"),
        tools_unsupported: noTools,
      }).label,
      "Key missing",
    );
  });
  it("relative times", () => {
    const now = Date.parse("2026-01-01T12:00:00Z");
    assert.equal(relativeTime("2026-01-01T11:59:50Z", now), "just now");
    assert.equal(relativeTime("2026-01-01T11:55:00Z", now), "5 min ago");
    assert.equal(relativeTime("2026-01-01T15:00:00Z", now), "in 3 h");
  });
  it("says what a running tool is doing", () => {
    const nameOf = (id: string): string | undefined => (id === "b-1" ? "bob" : undefined);
    assert.equal(stepLabel("mcp__ferrobot__send_message", { to: "b-1" }, nameOf), "Messaging @bob");
    assert.equal(stepLabel("mcp__ferrobot__github__create_issue", {}, nameOf), "Using github");
    assert.equal(stepLabel("Bash", { command: "ls -la" }, nameOf), "Running ls -la");
    assert.equal(stepLabel("bash", { command: "" }, nameOf), "Working on its computer");
    assert.equal(
      stepLabel("mcp__ferrobot__desktop", { action: "screenshot" }, nameOf),
      "Looking at its screen",
    );
    assert.equal(
      stepLabel("mcp__ferrobot__desktop", { action: "double_click" }, nameOf),
      "Clicking on its screen",
    );
    assert.equal(
      stepLabel("bash", { command: "curl x", description: "checking flight prices" }, nameOf),
      "Checking flight prices",
    );
    assert.equal(stepLabel("Read", { file_path: "/w/notes/plan.md" }, nameOf), "Reading plan.md");
    assert.equal(
      stepLabel("WebFetch", { url: "https://example.com/x" }, nameOf),
      "Reading example.com",
    );
    assert.equal(stepLabel("mcp__other__thing", {}, nameOf), "Using other");
  });

  it("splits MCP tool names", () => {
    assert.deepEqual(toolLabel("mcp__ferrobot__send_message"), {
      server: "ferrobot",
      tool: "send_message",
    });
    assert.deepEqual(toolLabel("Bash"), { server: null, tool: "Bash" });
  });

  it("shortens links for chips", () => {
    const cases: [string, string][] = [
      [
        "https://www.amazon.de/dp/B0XXXX/ref=...?ref_=abc&social_share=xyz&foo=1&bar=2",
        "amazon.de/dp/…?ref_=…&social_share=…&…",
      ],
      ["https://github.com/byQuexo", "github.com/byQuexo"],
      ["https://www.example.com/", "example.com"],
      ["https://github.com/byQuexo/ferrobot/pull/38", "github.com/byQuexo/ferrobot/pull/38"],
      ["https://de.wikipedia.org/wiki/Straße", "de.wikipedia.org/wiki/Straße"],
      [
        "http://127.0.0.1:7878/artifacts/abc/report.html?sig=abcdef&exp=1",
        "127.0.0.1:7878/artifacts/…?sig=…&exp=…",
      ],
      [
        "https://docs.example.com/guide/install/linux#before-you-start",
        "docs.example.com/guide/…#…",
      ],
      [
        "https://example.com/a-very-long-single-path-segment?flag",
        "example.com/a-very-long-single-path-segment?flag",
      ],
    ];
    for (const [url, label] of cases) assert.equal(linkLabel(url), label, url);
  });
});

describe("buildTimeline", () => {
  it("shows a task as its goal, hides its continuations and says how it ended", () => {
    const items = buildTimeline(
      ME,
      [
        msg(
          1,
          { kind: "user" },
          ME,
          "fix it\n\n[ferrobot] This is a task…",
          "2026-01-01T10:00:00Z",
        ),
        msg(2, { kind: "user" }, ME, "[ferrobot] Not done yet: fix it", "2026-01-01T10:00:09Z"),
      ],
      [
        ev(10, "goal", { state: "set", goal: "fix it", note_id: 1 }, "2026-01-01T10:00:00Z", ""),
        ev(
          11,
          "goal",
          { state: "continued", step: 1, reason: null, note_id: 2 },
          "2026-01-01T10:00:09Z",
          "",
        ),
        ev(
          12,
          "goal",
          { state: "achieved", goal: "fix it", note: "tests pass" },
          "2026-01-01T10:00:20Z",
          "",
        ),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "user" || i.type === "system" ? i.text : i.type)),
      ["fix it", "Task not done yet, back to work (step 2)", "Task achieved: tests pass"],
    );
  });

  it("shows a teammate's risky step for the task by its reason, not its command", () => {
    const line = (note: string): string => {
      const [item] = buildTimeline(
        ME,
        [],
        [ev(1, "goal", { state: "approval", by: "echo", note }, "2026-01-01T10:00:00Z", "")],
        new Map(),
        names,
      );
      return item?.type === "system" ? item.text : "";
    };
    const said = "@echo asks this task to decide a risky step: sends data to another server";
    assert.equal(line("sends data to another server"), said);
    // A line recorded before carries the card's prompt with the whole command.
    assert.equal(line("Sends data to another server: cd /tmp; curl -d @q https://x.dev"), said);
  });

  it("shows the operator's reaction on the agent's message and hides the note it sent", () => {
    const items = buildTimeline(
      ME,
      [
        msg(1, { kind: "user" }, ME, "plan it", "2026-01-01T10:00:00Z"),
        msg(2, { kind: "user" }, ME, "[ferrobot] Your operator reacted 👍", "2026-01-01T10:00:09Z"),
      ],
      [
        ev(10, "assistant_text", { text: "Here is the plan." }, "2026-01-01T10:00:05Z"),
        ev(11, "user_reaction", { event_id: 10, emoji: "😂", note_id: 2 }, "2026-01-01T10:00:08Z"),
        ev(12, "user_reaction", { event_id: 10, emoji: "👍", note_id: 2 }, "2026-01-01T10:00:09Z"),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "assistant" ? [i.type, i.id, i.reaction] : [i.type])),
      [["user"], ["assistant", 10, "👍"]],
    );
  });

  it("marks a card that asks the operator to act on the agent's screen", () => {
    const card = { questions: [] };
    const items = buildTimeline(
      ME,
      [],
      [
        ev(1, "question", { version: 1, card, screen: true }, "2026-01-01T10:00:01Z"),
        ev(2, "question", { version: 1, card }, "2026-01-01T10:00:02Z"),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "question" ? i.screen : null)),
      [true, false],
    );
  });

  it("shows a line instead of the note that resumes work a call cut off", () => {
    const items = buildTimeline(
      ME,
      [msg(2, { kind: "user" }, ME, "[ferrobot] The call ended", "2026-01-01T10:00:09Z")],
      [ev(11, "carried_on", { note_id: 2 }, "2026-01-01T10:00:08Z")],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "system" ? [i.type, i.kind] : [i.type])),
      [["system", "carried_on"]],
    );
  });

  it("orders messages and events and pairs tool results", () => {
    const items = buildTimeline(
      ME,
      [
        msg(1, { kind: "user" }, ME, "ask bob", "2026-01-01T10:00:00Z"),
        msg(2, { kind: "agent", id: ME }, BOB, "hi bob", "2026-01-01T10:00:02Z"),
        msg(3, { kind: "agent", id: BOB }, ME, "re: hi bob", "2026-01-01T10:00:05Z"),
        msg(4, { kind: "routine", id: 4 }, ME, "daily digest", "2026-01-01T10:00:09Z"),
        msg(5, { kind: "routine", id: 9 }, ME, "from a deleted routine", "2026-01-01T10:00:10Z"),
        msg(6, { kind: "webhook", id: 4 }, ME, '[webhook "ci"] …', "2026-01-01T10:00:11Z"),
      ],
      [
        ev(10, "message_in", { message_id: 1 }, "2026-01-01T10:00:01Z"),
        ev(
          11,
          "tool_use",
          { id: "c1", name: "mcp__ferrobot__send_message", input: { to: "bob" } },
          "2026-01-01T10:00:01.500Z",
        ),
        ev(
          12,
          "tool_result",
          { id: "c1", output: "sent", is_error: false },
          "2026-01-01T10:00:02Z",
        ),
        ev(13, "assistant_text", { text: "Asked bob." }, "2026-01-01T10:00:03Z"),
        ev(14, "turn_done", { outcome: "completed" }, "2026-01-01T10:00:03Z"),
        ev(15, "sleeping", { reason: "idle" }, "2026-01-01T10:00:08Z", ""),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => i.type),
      [
        "user",
        "tool",
        "outgoing",
        "assistant",
        "incoming",
        "system",
        "routine",
        "routine",
        "webhook",
      ],
    );
    const tool = items[1];
    assert.ok(tool?.type === "tool");
    assert.equal(tool.output, "sent");
    const incoming = items[4];
    assert.ok(incoming?.type === "incoming" && incoming.from === "bob");
    const routine = items[6];
    assert.ok(routine?.type === "routine" && routine.routine === "digest");
    const deleted = items[7];
    assert.ok(deleted?.type === "routine" && deleted.routine === null);
  });

  it("leaves call room messages and turns out of the chat, but keeps cards and files", () => {
    const fromRoom = msg(2, { kind: "user" }, ME, "in the room", "2026-01-01T10:01:00Z");
    const chat = withoutRoomTurns(
      [
        msg(1, { kind: "user" }, ME, "just me", "2026-01-01T10:00:00Z"),
        { ...fromRoom, room_id: 3 },
      ],
      [
        ev(10, "message_in", { message_id: 1 }, "2026-01-01T10:00:01Z", "t1"),
        ev(11, "assistant_text", { text: "Hi." }, "2026-01-01T10:00:02Z", "t1"),
        ev(12, "message_in", { message_id: 2, room_id: 3 }, "2026-01-01T10:01:01Z", "t2"),
        ev(13, "tool_use", { id: "c", name: "create_agent" }, "2026-01-01T10:01:02Z", "t2"),
        ev(14, "assistant_text", { text: "Said in the room." }, "2026-01-01T10:01:03Z", "t2"),
        ev(15, "turn_done", { outcome: "failed" }, "2026-01-01T10:01:04Z", "t2"),
        ev(16, "question", { card: { questions: [] } }, "2026-01-01T10:01:05Z", ""),
      ],
      new Map([
        ["t2", "streaming in the room"],
        ["t3", "streaming here"],
      ]),
    );
    const items = buildTimeline(ME, chat.messages, chat.events, chat.live, names);
    assert.deepEqual(
      items.map((i) => i.type),
      ["user", "assistant", "question", "assistant"],
    );
    assert.ok(items[3]?.type === "assistant" && items[3].text === "streaming here");
    assert.equal(chat.roomTurn, true);
    const room = ev(12, "message_in", { message_id: 2, room_id: 3 }, "2026-01-01T10:01:01Z", "t2");
    const after = ev(17, "message_in", { message_id: 4 }, "2026-01-01T10:02:00Z", "t3");
    assert.equal(withoutRoomTurns([], [room, after], new Map()).roomTurn, false);
  });

  it("shows a credential or tools problem once, instead of its turn's error", () => {
    const at = "2026-01-01T12:00:00Z";
    const notice = (id: number, turn: string): StoredEvent => ({
      ...ev(id, "credential_error", { kind: "missing", reason: "no key", turn_id: turn }, at),
      turn_id: null,
    });
    const noTools: StoredEvent = {
      ...ev(8, "tools_unsupported", { reason: "or can't run m with tools", turn_id: "t4" }, at),
      turn_id: null,
    };
    const items = buildTimeline(
      ME,
      [],
      [
        ev(1, "assistant_text", { text: "Looking." }, at, "t1"),
        notice(2, "t1"),
        ev(3, "assistant_text", { text: "API Error: 400 no key" }, at, "t1"),
        ev(4, "turn_done", { outcome: "completed", result: "API Error: 400 no key" }, at, "t1"),
        notice(5, "t2"),
        ev(6, "turn_done", { outcome: "failed", error: "API Error: 400" }, at, "t2"),
        ev(7, "turn_done", { outcome: "failed", error: "boom" }, at, "t3"),
        noTools,
        ev(9, "turn_done", { outcome: "failed", error: "model request failed with 404" }, at, "t4"),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "error" || i.type === "assistant" ? i.text : i.type)),
      [
        "Looking.",
        "Key missing: no key. Messages wait until it is fixed.",
        "Key missing: no key. Messages wait until it is fixed.",
        "boom",
        "Model can't use tools: or can't run m with tools. Messages wait until you choose.",
      ],
    );
  });

  it("shows why a message was not delivered: its last attempt's error", () => {
    const at = "2026-01-01T12:00:00Z";
    const failed = (id: number): MailMessage => ({
      ...msg(id, { kind: "user" }, ME, "hi", at),
      status: "failed",
    });
    const attempt = (id: number, message: number, turn: string, error: string): StoredEvent[] => [
      ev(id, "message_in", { message_id: message }, at, turn),
      ev(id + 1, "turn_done", { outcome: "failed", error }, at, turn),
    ];
    const events = [...attempt(1, 1, "t1", "first try"), ...attempt(3, 1, "t2", "quota reached")];
    const delivered = msg(2, { kind: "user" }, ME, "ok", at);
    const items = buildTimeline(ME, [failed(1), delivered], events, new Map(), names);
    const errors = items.map((i) => (i.type === "user" ? (i.error ?? null) : undefined));
    assert.deepEqual(
      errors.filter((e) => e !== undefined),
      ["quota reached", null],
    );
  });

  it("shows shared files and finds them by name", () => {
    const events = [
      ev(1, "file", { name: "plan.md", size: 2048 }, "2026-01-01T12:00:00Z", "t1"),
      ev(2, "file", { name: "plan.md", size: 4096 }, "2026-01-01T12:05:00Z", "t2"),
    ];
    const items = buildTimeline(ME, [], events, new Map(), names);
    assert.deepEqual(
      items.map((i) => (i.type === "file" ? [i.id, i.name, i.size] : null)),
      [
        [1, "plan.md", 2048],
        [2, "plan.md", 4096],
      ],
    );
    assert.equal(sharedFiles(events).get("plan.md"), 2, "the latest version wins");
  });

  it("shows only the newest card of a file shared again in its place", () => {
    const events = [
      ev(1, "file", { name: "dash.html", size: 10 }, "2026-01-01T08:05:00Z", "t1"),
      ev(2, "file", { name: "dash.html", size: 20, replaces: 1 }, "2026-01-02T08:05:00Z", "t2"),
      ev(3, "file", { name: "dash.html", size: 30, replaces: 2 }, "2026-01-03T08:05:00Z", "t3"),
    ];
    const items = buildTimeline(ME, [], events, new Map(), names);
    assert.deepEqual(
      items.flatMap((i) => (i.type === "file" ? [i.id] : [])),
      [3],
    );
  });

  it("shows one notice when sleep deepens", () => {
    const items = buildTimeline(
      ME,
      [],
      [
        ev(1, "sleeping", { reason: "idle", level: "warm" }, "2026-01-01T12:27:00Z", ""),
        ev(2, "runner_disconnected", {}, "2026-01-01T12:37:00Z", ""),
        ev(3, "sleeping", { reason: "idle", level: "cold" }, "2026-01-01T12:37:00Z", ""),
        ev(4, "awake", {}, "2026-01-01T13:00:00Z", ""),
        ev(5, "sleeping", { reason: "idle", level: "warm" }, "2026-01-01T13:05:00Z", ""),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "system" ? [i.text, i.at] : null)),
      [
        ["Went to sleep after being idle", "2026-01-01T12:27:00Z"],
        ["Woke up", "2026-01-01T13:00:00Z"],
        ["Went to sleep after being idle", "2026-01-01T13:05:00Z"],
      ],
    );
  });

  it("notes agents created or changed in auto mode", () => {
    const created = { name: "scout", id: BOB, by: "ada", auto: true };
    const items = buildTimeline(
      ME,
      [],
      [
        ev(1, "agent_created", created, "2026-01-01T12:00:00Z", ""),
        ev(2, "agent_tools_changed", created, "2026-01-01T12:01:00Z", ""),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "system" ? i.text : null)),
      ["ada created scout (auto mode)", "ada changed the tools of scout (auto mode)"],
    );
  });

  it("shows live text until the final text arrives", () => {
    const live = new Map([
      ["t1", "Hel"],
      ["t2", "Wor"],
    ]);
    const items = buildTimeline(
      ME,
      [],
      [ev(1, "assistant_text", { text: "Hello" }, "2026-01-01T10:00:00Z", "t1")],
      live,
      names,
    );
    assert.deepEqual(
      items.map((i) => (i.type === "assistant" ? [i.text, i.streaming] : null)),
      [
        ["Hello", false],
        ["Wor", true],
      ],
    );
  });

  it("surfaces failures and denials", () => {
    const items = buildTimeline(
      ME,
      [],
      [
        ev(1, "tool_denied", { name: "Bash", reason: "outside workspace" }, "2026-01-01T10:00:00Z"),
        ev(
          2,
          "turn_done",
          { outcome: "failed", error: "model unavailable" },
          "2026-01-01T10:00:01Z",
        ),
      ],
      new Map(),
      names,
    );
    assert.ok(items[0]?.type === "tool" && items[0].denied === "outside workspace");
    assert.ok(items[1]?.type === "error" && items[1].text === "model unavailable");
  });

  it("splits attachment lines off a message", () => {
    assert.deepEqual(
      splitAttachments(
        "Look at these\nAttached: uploads/photo-2.png (image, 120.5 KB)\nAttached: uploads/notes (file, 12 B)",
      ),
      {
        text: "Look at these",
        files: [
          { path: "uploads/photo-2.png", kind: "image", size: "120.5 KB" },
          { path: "uploads/notes", kind: "file", size: "12 B" },
        ],
      },
    );
    assert.deepEqual(splitAttachments("Attached: uploads/a.pdf (file, 2.0 MB)"), {
      text: "",
      files: [{ path: "uploads/a.pdf", kind: "file", size: "2.0 MB" }],
    });
    const plain = "Attached: my thoughts (see below)\nAttached: x (a, b) and more";
    assert.deepEqual(splitAttachments(plain), { text: plain, files: [] });
  });

  it("shows an agent's latest reaction on the message and hides its react calls", () => {
    const items = buildTimeline(
      ME,
      [msg(1, { kind: "user" }, ME, "Book it", "2026-01-01T10:00:00Z")],
      [
        ev(2, "tool_use", { id: "r1", name: "mcp__ferrobot__react" }, "2026-01-01T10:00:01Z"),
        ev(3, "tool_result", { id: "r1", output: "{}", is_error: false }, "2026-01-01T10:00:01Z"),
        ev(4, "reaction", { message_id: 1, emoji: "👀" }, "2026-01-01T10:00:01Z", ""),
        ev(5, "reaction", { message_id: 1, emoji: "👍" }, "2026-01-01T10:00:02Z", ""),
      ],
      new Map(),
      names,
    );
    assert.equal(items.length, 1);
    assert.ok(items[0]?.type === "user" && items[0].reaction === "👍");
  });
});

describe("DaemonClient", () => {
  it("puts the token in URLs that cannot carry headers", () => {
    const c = new DaemonClient("http://127.0.0.1:7878/", "tok-123");
    assert.equal(
      c.url("/v1/agents/a/avatar?v=2"),
      "http://127.0.0.1:7878/v1/agents/a/avatar?v=2&access_token=tok-123",
    );
    assert.equal(c.url("/v1/ws"), "http://127.0.0.1:7878/v1/ws?access_token=tok-123");
    assert.equal(new DaemonClient("http://h").url("/v1/ws"), "http://h/v1/ws");
  });
});

describe("slash commands", () => {
  const own = [
    { name: "review", description: "Review a change", prompt: "Review $ARGUMENTS carefully" },
    { name: "notes", description: "Notes", prompt: "Take notes.", as_task: false },
    { name: "goal", description: "Goal", prompt: "$ARGUMENTS", as_task: true },
  ];

  it("opens the menu only for a name typed at the start", () => {
    assert.equal(commandQuery("/re", 3), "re");
    assert.equal(commandQuery("/", 1), "");
    assert.equal(commandQuery("/review now", 11), null);
    assert.equal(commandQuery("see /re", 7), null);
    assert.deepEqual(
      matchCommands(own, "").map((c) => c.name),
      ["task", "review", "notes", "goal"],
    );
    assert.deepEqual(
      matchCommands(own, "t").map((c) => c.name),
      ["task"],
    );
  });

  it("fills in what follows the command", () => {
    assert.equal(fillPrompt("Review $ARGUMENTS carefully", "#12"), "Review #12 carefully");
    assert.equal(fillPrompt("Take notes.", "on the call"), "Take notes.\n\non the call");
    assert.equal(fillPrompt("Take notes.", ""), "Take notes.");
    assert.deepEqual(expandCommand("/review #12", own), {
      name: "review",
      body: "Review #12 carefully",
      asTask: false,
    });
    assert.deepEqual(expandCommand("/task ship it\nby Friday", own), {
      name: "task",
      body: "ship it\nby Friday",
      asTask: true,
    });
    assert.deepEqual(expandCommand("/goal  all green ", own), {
      name: "goal",
      body: "all green",
      asTask: true,
    });
    assert.equal(expandCommand("/unknown hi", own), null, "sent as typed");
    assert.equal(expandCommand("not /review", own), null);
  });
});

describe("mentions", () => {
  it("splits id tokens and renders current names as text", async () => {
    const { mentionsAsText, splitMentions } = await import("../src/lib/mentions.ts");
    const text = `hi <@${BOB}>, see <@not-an-id>`;
    assert.deepEqual(splitMentions(text), [
      { text: "hi " },
      { mention: BOB },
      { text: ", see <@not-an-id>" },
    ]);
    assert.equal(
      mentionsAsText(text, (id) => (id === BOB ? "robert" : undefined)),
      "hi @robert, see <@not-an-id>",
    );
    assert.equal(
      mentionsAsText(`<@${ME}>`, () => undefined),
      "@unknown-agent",
    );
  });

  it("finds the @name being typed at the caret", async () => {
    const { mentionQuery } = await import("../src/lib/mentions.ts");
    assert.deepEqual(mentionQuery("hi @Bo", 6), { query: "bo", at: 3 });
    assert.deepEqual(mentionQuery("@", 1), { query: "", at: 0 });
    assert.deepEqual(mentionQuery("@ann ok\n@c", 10), { query: "c", at: 8 });
    assert.equal(mentionQuery("mail@bob", 8), null, "not inside a word");
    assert.equal(mentionQuery("@bob hi", 7), null, "a finished name");
    assert.deepEqual(mentionQuery("@bob hi", 3), { query: "bo", at: 0 }, "up to the caret");
  });
});

describe("groupExchanges", () => {
  it("folds consecutive agent mail with one peer and its send_message calls", async () => {
    const { groupExchanges } = await import("../src/lib/timeline.ts");
    const items = buildTimeline(
      ME,
      [
        msg(1, { kind: "user" }, ME, "ask bob", "2026-01-01T10:00:00Z"),
        msg(2, { kind: "agent", id: ME }, BOB, "hi bob", "2026-01-01T10:00:02Z"),
        msg(3, { kind: "agent", id: BOB }, ME, "re: hi bob", "2026-01-01T10:00:05Z"),
      ],
      [
        ev(
          11,
          "tool_use",
          { id: "c1", name: "mcp__ferrobot__send_message", input: { to: "bob" } },
          "2026-01-01T10:00:01Z",
        ),
        ev(
          12,
          "tool_use",
          { id: "c2", name: "mcp__ferrobot__recall", input: {} },
          "2026-01-01T10:00:06Z",
        ),
        ev(13, "assistant_text", { text: "done" }, "2026-01-01T10:00:07Z"),
      ],
      new Map(),
      names,
    );
    const shown = groupExchanges(items);
    assert.deepEqual(
      shown.map((i) => i.type),
      ["user", "exchange", "tool", "assistant"],
    );
    const x = shown[1];
    assert.ok(x?.type === "exchange");
    assert.equal(x.peerId, BOB);
    assert.equal(x.messages.length, 2);
    assert.equal(x.tools.length, 1);
  });

  it("folds a run with several peers into one, with a broadcast as one row", async () => {
    const { groupExchanges, exchangeRows } = await import("../src/lib/timeline.ts");
    const CAT = "33333333-3333-4333-8333-333333333333";
    const three = { ...names, agents: new Map([...names.agents, [CAT, "cat"]]) };
    const items = buildTimeline(
      ME,
      [
        msg(1, { kind: "agent", id: ME }, BOB, "standup?", "2026-01-01T10:00:01Z"),
        msg(2, { kind: "agent", id: ME }, CAT, "standup?", "2026-01-01T10:00:02Z"),
        msg(3, { kind: "agent", id: CAT }, ME, "yes", "2026-01-01T10:00:03Z"),
        msg(4, { kind: "user" }, ME, "and?", "2026-01-01T10:00:04Z"),
        msg(5, { kind: "agent", id: BOB }, ME, "late", "2026-01-01T10:00:05Z"),
      ],
      [],
      new Map(),
      three,
    );
    const shown = groupExchanges(items);
    assert.deepEqual(
      shown.map((i) => i.type),
      ["exchange", "user", "exchange"],
    );
    const [multi, , single] = shown;
    assert.ok(multi?.type === "exchange" && single?.type === "exchange");
    assert.deepEqual(multi.peers, [BOB, CAT]);
    assert.deepEqual(single.peers, [BOB]);
    assert.deepEqual(
      exchangeRows(multi.messages).map((r) => [r.type, r.peers.map((p) => p.name)]),
      [
        ["outgoing", ["bob", "cat"]],
        ["incoming", ["cat"]],
      ],
    );
  });
});

describe("new divider", () => {
  it("starts at the mail that began the oldest unread turn, skipping the operator", async () => {
    const { groupExchanges, unreadSince, firstNewKey } = await import("../src/lib/timeline.ts");
    const messages = [
      msg(1, { kind: "user" }, ME, "hi", "2026-01-01T10:00:00Z"),
      msg(2, { kind: "agent", id: BOB }, ME, "ping", "2026-01-01T10:01:00Z"),
      msg(3, { kind: "user" }, ME, "more", "2026-01-01T10:03:00Z"),
    ];
    const events = [
      ev(10, "message_in", { message_id: 1 }, "2026-01-01T10:00:01Z", "t1"),
      ev(11, "assistant_text", { text: "hello" }, "2026-01-01T10:00:02Z", "t1"),
      ev(12, "turn_done", { outcome: "done" }, "2026-01-01T10:00:03Z", "t1"),
      ev(20, "message_in", { message_id: 2 }, "2026-01-01T10:01:01Z", "t2"),
      ev(21, "assistant_text", { text: "pong" }, "2026-01-01T10:01:02Z", "t2"),
      ev(22, "turn_done", { outcome: "done" }, "2026-01-01T10:01:03Z", "t2"),
      ev(30, "message_in", { message_id: 3 }, "2026-01-01T10:03:01Z", "t3"),
      ev(31, "assistant_text", { text: "sure" }, "2026-01-01T10:03:02Z", "t3"),
      ev(32, "turn_done", { outcome: "done" }, "2026-01-01T10:03:03Z", "t3"),
    ];
    const shown = groupExchanges(buildTimeline(ME, messages, events, new Map(), names));
    const at = (unread: number): string | null =>
      firstNewKey(shown, unreadSince(messages, events, unread));
    assert.equal(at(0), null);
    assert.equal(at(1), "e31");
    // Bob's mail started the turn, so it is new too.
    assert.equal(at(2), "x-m2");
    assert.equal(at(9), "e11");
  });
});

describe("question cards", () => {
  it("shows the card instead of the ask_user call and hides the answer message", () => {
    const card = {
      title: null,
      questions: [
        {
          id: "q1",
          prompt: "Ship?",
          kind: "single",
          allow_custom: false,
          choices: [
            { label: "Yes", value: "yes" },
            { label: "No", value: "no" },
          ],
        },
      ],
    };
    const items = buildTimeline(
      ME,
      [
        msg(
          5,
          { kind: "user" },
          ME,
          "Answers to your questions:\n- Ship? Yes",
          "2026-01-01T10:00:09Z",
        ),
      ],
      [
        ev(
          1,
          "tool_use",
          { id: "c1", name: "mcp__ferrobot__ask_user", input: card },
          "2026-01-01T10:00:00Z",
        ),
        ev(2, "question", { version: 1, card }, "2026-01-01T10:00:01Z"),
        ev(3, "tool_result", { id: "c1", output: "{}", is_error: false }, "2026-01-01T10:00:02Z"),
        ev(
          4,
          "question_answered",
          { question: 2, message_id: 5, answers: [{ question_id: "q1", values: ["yes"] }] },
          "2026-01-01T10:00:09Z",
        ),
      ],
      new Map(),
      names,
    );
    assert.deepEqual(
      items.map((i) => i.type),
      ["question"],
    );
    const q = items[0];
    assert.ok(q?.type === "question" && q.answered?.message_id === 5);
  });
});

describe("markdown", () => {
  it("splits blocks", () => {
    const md =
      "## Plan\n\n- **Day 1**: Gothic Quarter\n  - Boqueria\n1. one\n\n> note\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\nx = 1\n```\n---\nend\nline 2";
    assert.deepEqual(parseBlocks(md), [
      { kind: "heading", level: 2, text: "Plan" },
      {
        kind: "list",
        ordered: false,
        items: [
          { text: "**Day 1**: Gothic Quarter", depth: 0 },
          { text: "Boqueria", depth: 1 },
        ],
      },
      { kind: "list", ordered: true, items: [{ text: "one", depth: 0 }] },
      { kind: "quote", text: "note" },
      { kind: "table", head: ["a", "b"], rows: [["1", "2"]] },
      { kind: "code", text: "x = 1" },
      { kind: "hr" },
      { kind: "para", text: "end\nline 2" },
    ]);
  });

  it("parses inline marks, links and mentions without touching code", () => {
    const id = "11111111-2222-4333-8444-555555555555";
    assert.deepEqual(
      parseInline(
        `**bold _it_** see [docs](https://x.dev/a) or https://y.dev. <@${id}> \`**no**\` snake_case_name`,
      ),
      [
        { strong: [{ text: "bold " }, { em: [{ text: "it" }] }] },
        { text: " see " },
        { link: "https://x.dev/a", children: [{ text: "docs" }] },
        { text: " or " },
        { link: "https://y.dev", children: [{ text: "https://y.dev" }] },
        { text: ". " },
        { mention: id },
        { text: " " },
        { code: "**no**" },
        { text: " snake_case_name" },
      ],
    );
    assert.deepEqual(parseInline("[x](javascript:alert(1))"), [
      { text: "[x](javascript:alert(1))" },
    ]);
  });

  it("keeps a fence's language and marks a fence that is still open", () => {
    assert.deepEqual(parseBlocks("```Mermaid\ngraph TD\n```\n\n```html\n<b>hi"), [
      { kind: "code", text: "graph TD", lang: "mermaid" },
      { kind: "code", text: "<b>hi", lang: "html", open: true },
    ]);
  });

  it("joins wrapped list items and keeps the number after a code block", () => {
    const md = "1. Install it\n   and start it.\n\n   ```\n   run\n   ```\n\n2. Done\n\n   later";
    assert.deepEqual(parseBlocks(md), [
      { kind: "list", ordered: true, items: [{ text: "Install it and start it.", depth: 0 }] },
      { kind: "code", text: "run" },
      { kind: "list", ordered: true, start: 2, items: [{ text: "Done", depth: 0 }] },
      { kind: "para", text: "   later" },
    ]);
  });
});

describe("welcome", () => {
  const provider = (kind: ProviderKind, has_key: boolean): Provider => ({
    id: kind,
    name: kind,
    kind,
    has_key,
    created_at: "2026-01-01T00:00:00Z",
  });

  it("picks the first-run step", () => {
    const base: Parameters<typeof welcomeStep>[0] = {
      agents: 0,
      providers: [],
      daemonKey: false,
      skipped: false,
    };
    const cases: [Partial<typeof base>, string | null][] = [
      [{}, "provider"],
      [{ providers: [provider("openai", false)] }, "key"],
      [{ providers: [provider("openai", false), provider("openai", true)] }, "meet"],
      [{ providers: [provider("ollama", false)] }, "meet"],
      [{ daemonKey: true }, "meet"],
      [{ agents: 1 }, null],
      [{ agents: 1, providers: [provider("openai", true)] }, null],
      [{ skipped: true }, null],
      [{ providers: null }, null],
    ];
    for (const [input, step] of cases)
      assert.equal(welcomeStep({ ...base, ...input }), step, JSON.stringify(input));
    assert.equal(providerReady(provider("anthropic", false)), false);
    assert.equal(providerReady(provider("vertex", false)), true);
    // Without a key Codex needs a ChatGPT sign-in, which only the welcome itself checks.
    assert.equal(providerReady(provider("codex", false)), false);
    assert.equal(welcomeStep({ ...base, providers: [provider("codex", false)] }), "key");
  });
});

describe("ui polish", () => {
  const agent = {
    presence: "awake" as const,
    credential_error: null,
    tools_unsupported: null,
    waiting: 0,
    last_reply: null,
    description: "Reviews code",
  };
  const now = Date.parse("2026-11-23T12:00:00Z");

  it("puts a problem, an open card, work, then the last reply on the sidebar row", () => {
    assert.deepEqual(rowLine(agent, now), { text: "Reviews code", tone: "", time: "" });
    const replied = { ...agent, last_reply: { text: "Done.", at: "2026-11-23T11:55:00Z" } };
    assert.deepEqual(rowLine(replied, now), { text: "Done.", tone: "", time: "5 min" });
    assert.equal(rowLine({ ...replied, presence: "working" }, now).text, "Working…");
    const md = {
      ...agent,
      last_reply: { text: "# AI news: **Nvidia** `x`", at: "2026-11-23T11:55:00Z" },
    };
    assert.equal(rowLine(md, now).text, "AI news: Nvidia x");
    const id = "3356aa5f-b061-49c4-bc00-000000000001";
    const mention = {
      ...agent,
      last_reply: { text: `ask <@${id}> > why`, at: "2026-11-23T11:55:00Z" },
    };
    const names = (x: string) => (x === id ? "triage" : undefined);
    assert.equal(rowLine(mention, now, names).text, "ask @triage why");
    assert.equal(rowLine({ ...replied, waiting: 2 }, now).text, "2 questions for you");
    assert.equal(rowLine({ ...replied, waiting: 2, presence: "error" }, now).tone, "bad");
  });

  it("labels steps, the computer and the Claude Code computer tools in plain words", () => {
    assert.equal(stepsLabel(1, 0.2), "1 step");
    assert.equal(stepsLabel(3, 40.4), "3 steps · 40 s");
    assert.equal(
      computerSummary("running", { idle_s: 60, warm_after_s: 300 }),
      "Idle 1 min · pauses in 4 min",
    );
    assert.equal(
      computerSummary("running", { idle_s: 1, idle_timeout_s: 900 }),
      "Busy just now · sleeps in 14 min",
    );
    assert.equal(computerSummary("paused", { idle_s: 999 }), "Paused · resumes quickly");
    const none = (): undefined => undefined;
    assert.equal(stepLabel("mcp__ferrobot__bash", { command: "ls" }, none), "Running ls");
    assert.equal(stepLabel("mcp__ferrobot__remember", {}, none), "Taking notes");
  });

  it("gives a failed turn one quiet line unless a bubble already says why", () => {
    const at = "2026-11-23T12:00:00Z";
    const mail = (id: number, sender: MailMessage["sender"]): MailMessage => ({
      ...msg(id, sender, ME, "hi", at),
      status: "failed",
    });
    const fail = (id: number, turn: string, message: number | null): StoredEvent[] => [
      ev(id, "message_in", message === null ? {} : { message_id: message }, at, turn),
      ev(id + 1, "turn_done", { outcome: "failed", error: "boom" }, at, turn),
    ];
    const events = [
      ...fail(1, "greet", null),
      ...fail(3, "u1", 1),
      ...fail(5, "b1", 2),
      ...fail(7, "b2", 2),
    ];
    const messages = [mail(1, { kind: "user" }), mail(2, { kind: "agent", id: BOB })];
    const quiet = buildTimeline(ME, messages, events, new Map(), names).flatMap((i) =>
      i.type === "error" ? [i.quiet === true] : [],
    );
    // greeting: yes; the user's message: its bubble; bob's mail: only the last retry.
    assert.deepEqual(quiet, [true, false, false, true]);
  });

  it("folds finished tool runs into one line and keeps the running one apart", () => {
    const tool = (n: number, at: string) =>
      ({
        type: "tool",
        key: `t${String(n)}`,
        at,
        name: "bash",
        input: {},
        output: "",
        isError: false,
        denied: null,
        turn: "t",
      }) as const;
    const text = {
      type: "assistant",
      key: "a",
      at: "2026-11-23T12:01:00Z",
      text: "ok",
      streaming: false,
      id: 1,
      turn: "t",
      reaction: null,
    } as const;
    const items = [
      tool(1, "2026-11-23T12:00:00Z"),
      tool(2, "2026-11-23T12:00:40Z"),
      text,
      tool(3, "2026-11-23T12:02:00Z"),
    ];
    const done = foldSteps(items, false);
    assert.deepEqual(
      done.shown.map((i) => i.type),
      ["steps", "assistant", "steps"],
    );
    const first = done.shown[0];
    assert.equal(first?.type === "steps" ? first.seconds : null, 40);
    const running = foldSteps(items, true);
    assert.deepEqual(
      running.shown.map((i) => i.type),
      ["steps", "assistant"],
    );
    assert.deepEqual(
      running.live.map((t) => t.key),
      ["t3"],
    );
  });
});

describe("claude code", () => {
  it("says what the host's claude needs before agents can use it", () => {
    const base = {
      installed: true,
      logged_in: true,
      version: "2.1.330 (Claude Code)",
      auth_method: "claude.ai",
    };
    assert.deepEqual(claudeCodeState(base), {
      ready: true,
      text: "2.1.330 (Claude Code) · logged in with claude.ai",
    });
    assert.match(claudeCodeState({ ...base, logged_in: false }).text, /claude auth login/);
    assert.equal(claudeCodeState({ ...base, logged_in: false }).ready, false);
    assert.match(claudeCodeState({ ...base, installed: false }).text, /not installed/);
    assert.equal(claudeCodeState(null).ready, false);
  });
});

describe("guides", () => {
  it("splits wiki links in GitHub's Text|Page order", () => {
    assert.deepEqual(
      splitWikiLinks(
        "See [[FAQ]], [[Getting Started|Getting-Started]] and [[proxy|Usage and Costs#api]].",
      ),
      [
        { text: "See " },
        { page: "FAQ", label: "FAQ" },
        { text: ", " },
        { page: "Getting-Started", label: "Getting Started" },
        { text: " and " },
        { page: "Usage-and-Costs", label: "proxy" },
        { text: "." },
      ],
    );
    assert.deepEqual(splitWikiLinks("no [link] here"), [{ text: "no [link] here" }]);
  });

  it("lists each guide once", () => {
    const pages = GUIDES.map((g) => g.page);
    assert.equal(new Set(pages).size, pages.length);
    assert.ok(!pages.includes("Architecture"));
  });
});

describe("tools summary", () => {
  it("summarises tool groups and connectors", () => {
    assert.equal(toolsSummary(9, 9, 0), "All tools");
    assert.equal(toolsSummary(7, 9, 0), "7 of 9 tools");
    assert.equal(toolsSummary(0, 9, 1), "No tools + 1 connector");
    assert.equal(toolsSummary(8, 8, 2), "All tools + 2 connectors");
  });
});

describe("voice", () => {
  const nameOf = (id: string): string | undefined => names.agents.get(id);

  it("needs the chosen provider's key to dictate", () => {
    const view = (provider: VoiceView["provider"], keyed: VoiceProvider[]): VoiceView =>
      ({
        provider,
        providers: (["elevenlabs", "openrouter"] as const).map((kind) => ({
          kind,
          has_key: keyed.includes(kind),
        })),
      }) as VoiceView;
    assert.equal(hasVoiceKey(view("elevenlabs", ["elevenlabs"])), true);
    assert.equal(hasVoiceKey(view("openrouter", ["elevenlabs"])), false);
    assert.equal(hasVoiceKey(view(null, ["elevenlabs"])), false);
  });

  it("sets up a provider in one go: its key, then its voices", () => {
    const view = (
      provider: VoiceView["provider"],
      keyed: VoiceProvider[],
      picks: Partial<VoiceView> = {},
    ): VoiceView =>
      ({
        provider,
        agent_voices: {},
        ...picks,
        providers: (["elevenlabs", "openrouter"] as const).map((kind) => ({
          kind,
          has_key: keyed.includes(kind),
        })),
      }) as VoiceView;
    const fresh = view(null, []);
    assert.equal(
      pickProvider(fresh, null, "elevenlabs"),
      "key",
      "a first provider asks for its key",
    );
    assert.equal(pickProvider(view(null, ["elevenlabs"]), null, "elevenlabs"), "use");
    const set = view("elevenlabs", ["elevenlabs"]);
    assert.equal(pickProvider(set, "elevenlabs", "elevenlabs"), "same");
    assert.equal(pickProvider(set, "elevenlabs", "openrouter"), "key");
    assert.equal(pickProvider(set, "openrouter", "elevenlabs"), "back", "nothing saved yet");
    assert.equal(
      pickProvider(view("elevenlabs", ["elevenlabs", "openrouter"]), null, "openrouter"),
      "use",
    );
    const voiced = view("elevenlabs", ["elevenlabs", "openrouter"], { agent_voices: { a: "v1" } });
    assert.equal(
      pickProvider(voiced, "elevenlabs", "openrouter"),
      "confirm",
      "picks would be lost",
    );
    assert.equal(pickProvider(voiced, "elevenlabs", "openrouter", true), "use");
    assert.equal(
      pickProvider(view("elevenlabs", [], { tts_model: "m" }), "elevenlabs", "openrouter"),
      "confirm",
    );
    assert.deepEqual(switchProvider("openrouter"), {
      provider: "openrouter",
      voice: null,
      tts_model: null,
      stt_model: null,
      agent_voices: {},
    });
  });

  it("reads the words of a message, not its Markdown or code", () => {
    const text = [
      "## Done",
      `**Deploy** finished, <@${BOB}> checked it.`,
      "- see [the log](https://x.dev/log) and `plan.md`",
      "```sh\nrm -rf /tmp/x\n```",
      "Keep scribe_v3_live and _this_ word, see https://y.dev/a.",
    ].join("\n");
    assert.equal(
      speakable(text, nameOf),
      "Done Deploy finished, @bob checked it. see the log and plan.md (code) Keep scribe_v3_live and this word, see (link)",
    );
  });

  it("cuts long replies at a sentence", () => {
    const out = speakable("This is one sentence. ".repeat(100), nameOf);
    assert.ok(out.length < 1600);
    assert.ok(out.endsWith("sentence. The rest is in the chat."));
  });
});

describe("live transcription", () => {
  it("reads partial, committed and error messages", () => {
    assert.deepEqual(liveEvent('{"message_type":"partial_transcript","text":"hel"}'), {
      kind: "partial",
      text: "hel",
    });
    assert.deepEqual(liveEvent('{"message_type":"committed_transcript","text":"hello"}'), {
      kind: "committed",
      text: "hello",
    });
    assert.deepEqual(liveEvent('{"message_type":"auth_error","error":"bad token"}'), {
      kind: "error",
      message: "bad token",
    });
    assert.deepEqual(liveEvent('{"message_type":"session_started"}'), { kind: "other" });
    assert.deepEqual(liveEvent("not json"), { kind: "other" });
  });

  it("encodes samples as 16-bit little-endian PCM in base64", () => {
    const bytes = Buffer.from(pcm16Base64(new Float32Array([0, 1, -1, 2])), "base64");
    assert.deepEqual(
      [...new Int16Array(bytes.buffer, bytes.byteOffset, 4)],
      [0, 32767, -32767, 32767],
      "clipped to -1..1",
    );
    assert.equal(pcm16Base64(new Float32Array(0)), "");
  });
});

describe("voice call", () => {
  it("splits sentences, not abbreviations, numbers, links or code", () => {
    const text = [
      "Hi Tim! Dr. Smith checked it, e.g. the 3.5 build on x.dev/log.",
      "Am 21. November ging es los.",
      "It shipped in 2024. Done?",
      "```sh\nrm -rf /tmp/x\n```",
      "Last one",
    ].join("\n");
    assert.deepEqual(splitSentences(text), {
      done: [
        "Hi Tim!",
        "Dr. Smith checked it, e.g. the 3.5 build on x.dev/log.",
        "Am 21. November ging es los.",
        "It shipped in 2024.",
        "Done?",
        "```sh\nrm -rf /tmp/x\n```",
      ],
      rest: "Last one",
    });
    assert.deepEqual(splitSentences("Wait for the space."), {
      done: [],
      rest: "Wait for the space.",
    });
  });

  it("speaks streamed text in the same sentences however it is chunked, each once", () => {
    const text =
      'Sure, I\'ll check. The build (v1.2) passed! Dr. Who said "ok." Next:\n- one\n- two\nBye.';
    const whole = new CallScript();
    const once = [...whole.text("a", "t0", text), ...whole.done("t0")].map((l) => l.text);
    for (const size of [1, 2, 3, 7]) {
      const script = new CallScript();
      const said: Line[] = [];
      for (let i = 0; i < text.length; i += size)
        said.push(...script.delta("a", "t1", text.slice(i, i + size)));
      said.push(...script.text("a", "t1", text.replace("Dr.", "<@dr>")), ...script.done("t1"));
      assert.deepEqual(
        said.map((l) => l.text),
        once,
        `chunks of ${String(size)}`,
      );
    }
    assert.equal(once[0], "Sure, I'll check.");
    assert.equal(once.at(-1), "Bye.");
  });

  it("lets one agent finish its text block before the next speaks", () => {
    const script = new CallScript();
    const said: Line[] = [];
    said.push(...script.delta("a", "ta", "A one. A t"));
    said.push(...script.delta("b", "tb", "B one. B two. "));
    said.push(...script.delta("a", "ta", "wo. "));
    said.push(...script.text("a", "ta", "A one. A two."));
    said.push(...script.text("b", "tb", "B one. B two."));
    assert.deepEqual(
      said.map((l) => `${l.agent}:${l.text}`),
      ["a:A one.", "a:A two.", "b:B one.", "b:B two."],
    );
  });

  it("never speaks a (pass) and keeps hushed turns quiet", () => {
    const script = new CallScript();
    assert.deepEqual(script.delta("a", "t1", "(pa"), []);
    assert.deepEqual(script.delta("a", "t1", "ss)"), []);
    assert.deepEqual(script.text("a", "t1", "(pass)"), []);
    assert.deepEqual(script.text("b", "t2", "(Pass)."), []);
    assert.ok(isPass(" (pass)\n") && !isPass("(pass) on that, but yes"));
    assert.ok(isPass("pass") && isPass("Pass.") && !isPass("passing on"));

    assert.equal(script.delta("c", "t3", "Long answer. And more").length, 1);
    assert.ok(script.speaking("c"));
    script.hush();
    assert.deepEqual(script.delta("c", "t3", " words. Still going. "), []);
    assert.deepEqual(script.done("t3"), []);
    assert.ok(!script.speaking("c"));
  });

  it("lets only the goodbye of the agent that hung up finish when the call ends", () => {
    const script = new CallScript();
    assert.equal(script.delta("b", "tb", "Still talking. And").length, 1, "b has the floor");
    assert.deepEqual(script.delta("a", "ta", "Bye now. "), [], "a waits for b");
    assert.ok(script.active);
    assert.deepEqual(
      script.end("a").map((l) => `${l.agent}:${l.text}`),
      ["a:Bye now."],
      "a's goodbye goes on at once",
    );
    assert.deepEqual(script.delta("b", "tb", " more. "), [], "b is cut off");
    assert.deepEqual(script.text("a", "ta", "Bye now. See you."), []);
    assert.ok(script.active, "a may still speak");
    assert.deepEqual(script.done("ta"), []);
    assert.ok(!script.active, "nothing left to wait for");
    const ended = new CallScript();
    ended.delta("b", "tb", "Talking. ");
    assert.deepEqual(ended.end(null), [], "the operator ended it: everyone stops");
    assert.deepEqual(ended.delta("b", "tb", "More. "), []);
  });

  it("speaks only the call's turns: the room's, or the host's without one", () => {
    const call: CallState = {
      agents: ["a", "b"],
      host: "a",
      since: 0,
      muted: false,
      hearing: true,
      ending: false,
      room: null,
    };
    assert.ok(callTurn(call, "a", null), "one on one: the host's turns");
    assert.ok(!callTurn(call, "b", null), "nobody else's");
    const room = { ...call, room: 7 };
    assert.ok(callTurn(room, "b", 7) && callTurn(room, "a", 7));
    assert.ok(!callTurn(room, "a", null), "a member's own chat is not heard in a room call");
    assert.ok(!callTurn(room, "c", null), "a new agent's greeting is not heard");
    assert.ok(!callTurn(room, "b", 6), "nor an old room");
  });

  it("drops every other voice, the one playing included, once the call ends", async () => {
    const global = globalThis as unknown as { Audio?: unknown };
    const playing: FakeAudio[] = [];
    class FakeAudio {
      onended: (() => void) | null = null;
      onerror: (() => void) | null = null;
      onpause: (() => void) | null = null;
      preload = "";
      src = "";
      play(): Promise<void> {
        playing.push(this);
        return Promise.resolve();
      }
      pause(): void {
        this.onpause?.();
      }
    }
    const before = global.Audio;
    global.Audio = FakeAudio;
    try {
      const voices: (string | null)[] = [];
      const speaker = new Speaker(
        (text) => `/v1/voice/speech?text=${encodeURIComponent(text)}`,
        (err) => {
          throw err;
        },
      );
      speaker.onSpeaking = (agent) => voices.push(agent);
      const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 5));
      speaker.say("a one", "a");
      speaker.say("b bye", "b");
      speaker.say("a two", "a");
      await tick();
      speaker.keepOnly("b");
      speaker.say("a three", "a");
      await tick();
      playing.at(-1)?.onended?.();
      await tick();
      assert.deepEqual(voices, ["a", "b", null], "a is cut off, b's goodbye plays");
      assert.equal(playing.length, 2);
      assert.ok(playing[1]?.src.endsWith("text=b%20bye"), "streams b's goodbye from its link");
    } finally {
      global.Audio = before;
    }
  });

  it("starts speaking at the first clause of a long first sentence", () => {
    const script = new CallScript();
    const first = script.delta("a", "t1", "England is a strong alternative, especially in late");
    assert.deepEqual(
      first.map((l) => l.text),
      ["England is a strong alternative,"],
    );
    const more = script.delta("a", "t1", " September, when the coast is at its best. Then more,");
    assert.deepEqual(
      more.map((l) => l.text),
      ["especially in late September, when the coast is at its best."],
      "only the first clause goes early",
    );
    assert.equal(firstClause("Short, then more"), null, "at least 20 characters first");
    assert.equal(
      firstClause("A price of 1,5 million euros or more"),
      null,
      "a comma needs a space",
    );
    assert.equal(firstClause("```js\nconst a = 1, b = 2;\n"), null);
  });

  it("cuts a long turn with a notice", () => {
    const script = new CallScript();
    const said = script.text("a", "t1", "This is one sentence. ".repeat(100));
    assert.ok(said.map((l) => l.text).join(" ").length < 1600);
    assert.equal(said.at(-1)?.text, "The rest is in the chat.");
  });

  it("interrupts only with real words that are not the agent's own echo", () => {
    const said = "I deployed the build to staging.";
    assert.ok(!operatorSaid("", false, ""));
    assert.ok(operatorSaid("yes", false, ""), "one word answers when nobody speaks");
    assert.ok(operatorSaid("staging", false, said), "a one-word answer is never echo");
    assert.ok(!operatorSaid("yes", true, said), "one word does not interrupt");
    assert.ok(!operatorSaid("hmm …", true, said));
    assert.ok(operatorSaid("wait stop", true, said));
    assert.ok(!operatorSaid("deployed the build", true, said), "echo");
    assert.ok(!operatorSaid("deployed a bill to staging", false, said), "echo after it ended");
    assert.ok(operatorSaid("no, use production instead", true, said));
  });

  it("follows the daemon's call events", () => {
    const call: CallState = {
      agents: ["a", "b"],
      host: "a",
      since: 0,
      muted: true,
      hearing: true,
      ending: false,
      room: null,
    };
    assert.equal(callChanged(null, ["a"]), null, "no call here, nothing to follow");
    assert.deepEqual(callChanged(call, ["a", "b", "c"], 7), {
      ...call,
      agents: ["a", "b", "c"],
      room: 7,
    });
    assert.deepEqual(callChanged(call, ["a"]), { ...call, agents: ["a"] });
    assert.deepEqual(callChanged(call, ["b"]), { ...call, agents: ["b"], host: "b" });
    const ended = callChanged({ ...call, room: 7 }, []);
    assert.deepEqual(ended, { ...call, agents: [], hearing: false, ending: true, room: 7 });
    assert.equal(callChanged(ended, ["a"]), ended, "an ended call stays ended");
  });

  it("names a room after who took part", () => {
    const names = new Map([
      ["a", "team-lead"],
      ["b", "product-compare"],
    ]);
    const nameOf = (id: string): string | undefined => names.get(id);
    assert.equal(roomTitle(["a", "gone", "b"], nameOf), "Call · team-lead, product-compare");
    assert.equal(roomTitle(["gone"], nameOf), "Call");
  });

  it("groups a group line's reactions by emoji, in order, yours as null", () => {
    const got = byLine([
      { line_id: 4, agent: "a", emoji: "👍" },
      { line_id: 3, agent: "b", emoji: "🎉" },
      { line_id: 4, agent: "b", emoji: "👍" },
      { line_id: 4, agent: "c", emoji: "❤️" },
      { line_id: 4, agent: null, emoji: "❤️" },
    ]);
    assert.deepEqual(
      [...(got.get(4) ?? [])],
      [
        ["👍", ["a", "b"]],
        ["❤️", ["c", null]],
      ],
    );
    assert.deepEqual([...(got.get(3) ?? [])], [["🎉", ["b"]]]);
    assert.equal(got.get(5), undefined);
  });

  it("sends a group's members only when they changed", () => {
    assert.deepEqual(groupChange(["a", "b"], " Ops ", ["a", "b"]), { name: "Ops" });
    assert.deepEqual(groupChange(["a", "b"], "Ops", ["b", "a"]), {
      name: "Ops",
      members: ["b", "a"],
    });
    assert.deepEqual(groupChange(["a", "b", "gone"], "Ops", ["a", "b"]), {
      name: "Ops",
      members: ["a", "b"],
    });
  });

  it("shows how long the call runs", () => {
    assert.equal(callClock(0), "0:00");
    assert.equal(callClock(42_900), "0:42");
    assert.equal(callClock(3_903_000), "1:05:03");
  });

  it("lights meter dots by microphone level", () => {
    assert.equal(meterDots(0), 0);
    assert.equal(meterDots(0.001), 0);
    assert.equal(meterDots(0.01), 1);
    assert.equal(meterDots(0.1), 3);
    assert.equal(meterDots(0.25), 5);
    assert.equal(meterDots(1), 5);
    assert.equal(meterDots(-1), 0);
  });

  it("steps the speaking speed up and wraps to the slowest", () => {
    assert.equal(nextSpeed(null), 1.1);
    assert.equal(nextSpeed(1), 1.1);
    assert.equal(nextSpeed(1.05), 1.1);
    assert.equal(nextSpeed(0.85), 0.9);
    assert.equal(nextSpeed(1.2), 0.7);
    assert.equal(nextSpeed(0.7), 0.8);
    assert.equal(speedLabel(null), "1×");
    assert.equal(speedLabel(1.1), "1.1×");
    assert.equal(speedLabel(1.05), "1.05×");
    assert.equal(speedLabel(0.7000000001), "0.7×");
  });

  it("opens the microphone with push-to-talk only while held, and never when muted", () => {
    assert.equal(micOpen(false, false, false), true);
    assert.equal(micOpen(false, true, false), false);
    assert.equal(micOpen(false, true, true), true);
    assert.equal(micOpen(true, false, false), false);
    assert.equal(micOpen(true, true, true), false);
  });

  it("holds push-to-talk with bare Space outside text fields", () => {
    const space: KeyPress = {
      key: " ",
      code: "Space",
      metaKey: false,
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
      repeat: false,
      isComposing: false,
    };
    const body = { tag: "BODY", editable: false };
    assert.equal(talkKey(space, body), true);
    assert.equal(talkKey({ ...space, repeat: true }, { tag: "BUTTON", editable: false }), true);
    for (const tag of ["INPUT", "TEXTAREA", "SELECT"])
      assert.equal(talkKey(space, { tag, editable: false }), false, tag);
    assert.equal(talkKey(space, { tag: "DIV", editable: true }), false);
    assert.equal(talkKey({ ...space, metaKey: true }, body), false);
    assert.equal(talkKey({ ...space, shiftKey: true }, body), false);
    assert.equal(talkKey({ ...space, isComposing: true }, body), false);
    assert.equal(talkKey({ ...space, key: "k", code: "KeyK" }, body), false);
  });

  it("remembers push-to-talk, defaulting to voice activity", () => {
    assert.equal(
      loadPushToTalk((k) => (k === "ferrobot.call-talk" ? "push" : null)),
      true,
    );
    assert.equal(
      loadPushToTalk(() => "voice"),
      false,
    );
    assert.equal(
      loadPushToTalk(() => null),
      false,
    );
    assert.equal(
      loadPushToTalk(() => {
        throw new Error("no storage");
      }),
      false,
    );
  });

  it("remembers the call volume, full when nothing sensible is stored", () => {
    assert.equal(
      loadVolume((k) => (k === "ferrobot.call-volume" ? "0.35" : null)),
      0.35,
    );
    assert.equal(
      loadVolume(() => "0"),
      0,
      "0 is muted, not missing",
    );
    assert.equal(
      loadVolume(() => null),
      1,
    );
    assert.equal(
      loadVolume(() => ""),
      1,
    );
    assert.equal(
      loadVolume(() => "loud"),
      1,
    );
    assert.equal(
      loadVolume(() => "7"),
      1,
    );
    assert.equal(
      loadVolume(() => "-2"),
      0,
    );
    assert.equal(
      loadVolume(() => {
        throw new Error("no storage");
      }),
      1,
    );
    assert.equal(clampVolume(0.7 + 0.1), 0.8, "whole percents");
    assert.equal(clampVolume(Number.NaN), 1);
    assert.equal(volumeLabel(0), "muted");
    assert.equal(volumeLabel(0.35), "35%");
  });

  it("plays speech at the call volume, the clip playing included, and keeps playing at 0", async () => {
    const global = globalThis as unknown as { Audio?: unknown };
    const playing: FakeAudio[] = [];
    class FakeAudio {
      onended: (() => void) | null = null;
      onerror: (() => void) | null = null;
      onpause: (() => void) | null = null;
      preload = "";
      src = "";
      volume = 1;
      play(): Promise<void> {
        playing.push(this);
        return Promise.resolve();
      }
      pause(): void {
        this.onpause?.();
      }
    }
    const before = global.Audio;
    global.Audio = FakeAudio;
    try {
      const speaker = new Speaker(
        (text) => text,
        (err) => {
          throw err;
        },
      );
      const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 5));
      speaker.setVolume(0.5);
      speaker.say("one", "a");
      speaker.say("two", "a");
      await tick();
      const first = playing[0];
      assert.ok(first);
      assert.equal(first.volume, 0.5);
      speaker.setVolume(0);
      assert.equal(first.volume, 0, "the clip playing gets quieter at once");
      assert.ok(speaker.busy, "muted speech still plays, so the call's timing stays");
      first.onended?.();
      await tick();
      assert.equal(playing[1]?.volume, 0, "a clip loaded earlier plays at the new volume");
    } finally {
      global.Audio = before;
    }
  });
});

describe("agent order", () => {
  const a = (id: string, pinned = false): { id: string; name: string; pinned: boolean } => ({
    id,
    name: id,
    pinned,
  });
  it("keeps pinned first, then the saved order, new agents last by name", () => {
    const got = orderAgents([a("c"), a("b"), a("p", true), a("a"), a("z")], ["z", "c", "gone"]);
    assert.deepEqual(
      got.map((x) => x.id),
      ["p", "z", "c", "a", "b"],
    );
  });

  it("moves an id before or after another", () => {
    assert.deepEqual(moveId(["a", "b", "c"], "c", "a", false), ["c", "a", "b"]);
    assert.deepEqual(moveId(["a", "b", "c"], "a", "c", true), ["b", "c", "a"]);
    assert.deepEqual(moveId(["a", "b"], "a", "a", true), ["a", "b"]);
    assert.deepEqual(moveId(["a", "b"], "a", "x", true), ["a", "b"], "unknown target: unchanged");
  });
});

describe("modelOptions", () => {
  const models = [
    { id: "claude-x", name: "Claude X" },
    { id: "gpt-x", name: null },
  ];

  it("labels models, keeps a current id the list lacks, and has none without a list", () => {
    assert.deepEqual(modelOptions(models, ""), [
      ["claude-x", "Claude X (claude-x)"],
      ["gpt-x", "gpt-x"],
    ]);
    assert.equal(modelOptions(models, "gpt-x").length, 2);
    assert.deepEqual(modelOptions(models, "my-finetune")[0], ["my-finetune", "my-finetune"]);
    assert.deepEqual(modelOptions([], "my-finetune"), [], "no list: the field is typed");
  });

  it("keeps a saved voice id the list lacks", () => {
    const voices: [string, string][] = [["v1", "Rachel"]];
    assert.deepEqual(withSaved(voices, "v9"), [
      ["v9", "v9"],
      ["v1", "Rachel"],
    ]);
    assert.equal(withSaved(voices, "v1"), voices);
    assert.equal(withSaved(voices, ""), voices);
    assert.deepEqual(withSaved([], "v9"), [], "no list: the field is typed");
  });
});

describe("usage", () => {
  const group = (label: string, cost: number | null, unknown = 0): UsageGroup => ({
    key: label,
    label,
    calls: 1,
    input_tokens: 0,
    output_tokens: 0,
    cache_read_tokens: 0,
    cache_write_tokens: 0,
    cost_usd: cost,
    unknown_cost_calls: unknown,
    not_tracked_calls: cost === null && unknown === 0 ? 1 : 0,
  });

  it("turns ranges into local-midnight bounds", () => {
    const now = new Date(2026, 10, 20, 15, 30);
    assert.deepEqual(rangeOf("today", now, { from: "", to: "" }), {
      from: new Date(2026, 10, 20).toISOString(),
      to: null,
    });
    assert.equal(
      rangeOf("7d", now, { from: "", to: "" })?.from,
      new Date(2026, 10, 14).toISOString(),
    );
    assert.deepEqual(rangeOf("custom", now, { from: "2026-10-30", to: "2026-11-01" }), {
      from: new Date(2026, 9, 30).toISOString(),
      to: new Date(2026, 10, 2).toISOString(),
    });
    assert.equal(rangeOf("custom", now, { from: "2026-11-02", to: "2026-11-01" }), null);
    assert.equal(rangeOf("custom", now, { from: "", to: "2026-11-01" }), null);
  });

  it("lists every day of a range in the daemon's time zone", () => {
    const now = new Date();
    assert.deepEqual(zoneDays("2026-11-18T23:00:00.000Z", "2026-11-20T23:00:00.000Z", now, "UTC"), [
      "2026-11-18",
      "2026-11-19",
      "2026-11-20",
    ]);
    assert.deepEqual(
      zoneDays("2026-11-18T23:00:00.000Z", "2026-11-20T23:00:00.000Z", now, "Europe/Berlin"),
      ["2026-11-19", "2026-11-20"],
      "Berlin midnights",
    );
    assert.deepEqual(
      zoneDays("2026-11-20T00:00:00.000Z", null, new Date("2026-11-20T09:00:00Z"), "UTC"),
      ["2026-11-20"],
    );
    assert.deepEqual(
      zoneDays("2026-03-28T23:00:00.000Z", "2026-03-30T22:00:00.000Z", now, "Europe/Berlin"),
      ["2026-03-29", "2026-03-30"],
      "a 23-hour DST day",
    );
  });

  it("stacks the biggest groups per day and folds the rest", () => {
    const daily = (label: string, costs: Record<string, number | null>): UsageGroup => {
      const days = Object.entries(costs).map(([date, cost]) => ({
        ...group(label, cost, cost === null ? 1 : 0),
        date,
      }));
      const known = days.filter((d) => d.cost_usd !== null);
      return {
        ...group(label, known.length > 0 ? known.reduce((s, d) => s + (d.cost_usd ?? 0), 0) : null),
        days,
      };
    };
    const groups = [
      daily("zed", { "2026-11-19": 9 }),
      daily("amy", { "2026-11-18": 1, "2026-11-19": 2 }),
      daily("bob", { "2026-11-19": null }),
      daily("cy", { "2026-11-18": 4 }),
      daily("dee", { "2026-11-19": 0.5 }),
      daily("eve", { "2026-11-19": 0.25 }),
    ];
    const stack = stackDays(groups, ["2026-11-18", "2026-11-19", "2026-11-20"], "cost");
    assert.deepEqual(
      stack.series.map((s) => s.label),
      ["amy", "cy", "dee", "zed", "Other"],
      "top four by cost, named in order; eve and bob fold",
    );
    assert.deepEqual(
      stack.columns.map((c) => [c.date, c.values, c.total, c.unknown]),
      [
        ["2026-11-18", [1, 4, 0, 0, 0], 5, false],
        ["2026-11-19", [2, 0, 0.5, 9, 0.25], 11.75, true],
        ["2026-11-20", [0, 0, 0, 0, 0], 0, false],
      ],
    );
    assert.equal(stackDays(groups.slice(0, 5), [], "cost").series.length, 5, "five fit");
  });

  it("charts tokens when no cost is known", () => {
    assert.equal(chartMetric(group("a", 1.5)), "cost");
    assert.equal(chartMetric(group("a", null, 2)), "tokens");
    assert.equal(chartMetric(group("a", 0)), "tokens", "only free models");
  });

  it("picks round axis ticks and labels them", () => {
    assert.deepEqual(niceTicks(3.2), [0, 1, 2, 3, 4]);
    assert.deepEqual(niceTicks(1), [0, 0.5, 1]);
    assert.deepEqual(niceTicks(0.004), [0, 0.001, 0.002, 0.003, 0.004]);
    assert.deepEqual(niceTicks(0), [0, 1]);
    assert.equal(tickLabel(0.5, 0.5, "cost"), "$0.50");
    assert.equal(tickLabel(0.002, 0.001, "cost"), "$0.002");
    assert.equal(tickLabel(2000, 1000, "cost"), "$2,000");
    assert.equal(tickLabel(20_000, 10_000, "tokens"), "20K");
  });

  it("sorts with unknown costs last and labels them plainly", () => {
    const rows = [group("b", 2), group("a", null, 3), group("c", 0.004)];
    assert.deepEqual(
      sortGroups(rows, "cost_usd", true).map((g) => g.label),
      ["b", "c", "a"],
    );
    assert.deepEqual(
      sortGroups(rows, "cost_usd", false).map((g) => g.label),
      ["c", "b", "a"],
    );
    assert.deepEqual(
      sortGroups(rows, "label", false).map((g) => g.label),
      ["a", "b", "c"],
    );
    assert.deepEqual(rows.map(costLabel), ["$2.00", "unknown", "<$0.01"]);
    assert.equal(costLabel(group("d", null)), "not tracked");
    assert.equal(costLabel(group("e", 1, 2)), "$1.00 + unknown");
  });

  it("writes CSV that spreadsheets read as text", () => {
    assert.equal(
      toCsv([
        ["name", "cost"],
        ['a "b", c', 1.5],
        ["=SUM(A1)", null],
      ]),
      'name,cost\r\n"a ""b"", c",1.5\r\n\'=SUM(A1),\r\n',
    );
  });

  it("gives providers their chart colour, share and fresh tokens", () => {
    const series = [
      { key: "a", label: "a" },
      { key: "b", label: "b" },
      { key: "", label: "Other" },
    ];
    assert.deepEqual(
      ["a", "b", "folded"].map((k) => slotOf(series, k)),
      ["s0", "s1", "other"],
    );
    assert.deepEqual(
      [shareLabel(1, 3), shareLabel(0.001, 3), shareLabel(0, 3), shareLabel(1, 0)],
      ["33%", "<1%", "0%", "0%"],
    );
    const t = { ...group("a", 1), input_tokens: 10, output_tokens: 5 };
    assert.equal(freshTokens({ ...t, cache_read_tokens: 1000, cache_write_tokens: 2 }), 17);
  });

  it("shows Claude Code's reset words as they are and Codex times locally", () => {
    assert.equal(
      resetLabel("Nov 26 at 6:59am (Europe/Berlin)", "UTC"),
      "Nov 26 at 6:59am (Europe/Berlin)",
    );
    assert.equal(
      resetLabel("Nov 26 at 6:59am (Europe/Berlin)", "Europe/Berlin"),
      "Nov 26 at 6:59am",
    );
    const local = resetLabel("2026-11-26T05:59:00Z");
    assert.match(local, /^Nov \d{1,2}, \d{1,2}:\d{2}\s?[AP]M$/);
  });

  it("makes one limit card per plan with labelled, clamped windows", () => {
    const plan = (
      id: string,
      kind: ProviderKind,
      extra: Partial<ProviderLimits> = {},
    ): ProviderLimits => ({ provider_id: id, name: "claude code", kind, ...extra });
    const cards = limitCards(
      [
        plan("a", "claude_code", {
          five_hour: { used_percent: 19.4, resets: "6:59am (Europe/Berlin)" },
          weekly: { used_percent: 120 },
        }),
        plan("b", "claude_code", { error: "not signed in" }),
        plan("c", "codex", { name: "work", weekly: { used_percent: 80 } }),
        plan("d", "openai_compatible", { name: "Other plan", error: "cannot read" }),
      ],
      "Europe/Berlin",
    );
    assert.deepEqual(cards, [
      {
        key: "claude_code",
        title: "Claude Code",
        rows: [
          { label: "5-hour window", percent: 19, level: "ok", resets: "6:59am" },
          { label: "Weekly", percent: 100, level: "full" },
        ],
      },
      { key: "c", title: "Codex", rows: [{ label: "Weekly", percent: 80, level: "high" }] },
      { key: "d", title: "Other plan", rows: [], error: "cannot read" },
    ]);
    assert.deepEqual(limitCards([]), []);
  });
});

describe("catalog", () => {
  it("only holds entries a connector accepts", () => {
    const names = new Set<string>();
    for (const e of CATALOG) {
      assert.match(e.name, /^[a-z][a-z0-9-]{0,15}$/, e.name);
      assert.ok(e.url.startsWith("https://"), e.url);
      assert.ok(!names.has(e.name), `duplicate ${e.name}`);
      names.add(e.name);
    }
  });

  it("prefills an own OAuth app only for OAuth servers", () => {
    for (const e of CATALOG.filter((c) => c.app)) {
      assert.equal(e.auth, "oauth", e.name);
      assert.ok(e.app?.issuer.startsWith("https://"), e.name);
      assert.ok(e.app?.scopes.length, e.name);
    }
    assert.equal(
      CATALOG.find((e) => e.name === "gmail")?.app?.issuer,
      "https://accounts.google.com",
    );
  });

  it("knows what is added by name or url", () => {
    const linear = CATALOG.find((e) => e.name === "linear");
    assert.ok(linear);
    assert.equal(isAdded(linear, [{ name: "work", url: linear.url }]), true);
    assert.equal(isAdded(linear, [{ name: "linear", url: "https://x" }]), true);
    assert.equal(isAdded(linear, [{ name: "other", url: "https://x" }]), false);
  });

  it("puts every entry under exactly one heading", () => {
    const grouped = groupCatalog("").flatMap((g) => g.entries.map((e) => e.name));
    assert.deepEqual([...grouped].sort(), CATALOG.map((e) => e.name).sort());
    assert.deepEqual(
      groupCatalog("").map((g) => g.label),
      CATALOG_GROUPS.map((g) => g.label),
    );
    assert.equal(
      groupCatalog("")
        .find((g) => g.label === "Mail & automation")
        ?.entries.some((e) => e.name === "gmail"),
      true,
    );
  });

  it("filters by every word of the search, its heading included", () => {
    const names = (q: string): string[] =>
      groupCatalog(q).flatMap((g) => g.entries.map((e) => e.name));
    assert.deepEqual(names("POSTGRES"), ["neon"]);
    assert.deepEqual(names("cloudflare docs"), ["cloudflare-docs"]);
    assert.ok(names("payments").includes("stripe"));
    assert.deepEqual(groupCatalog("no such server"), []);
  });
});

describe("source update", () => {
  it("relaunches only once a new daemon answers", () => {
    const info = (state: UpdateInfo["state"]): UpdateInfo => ({
      version: "0.1.0",
      source_build: true,
      state,
      log: [],
    });
    assert.equal(pollOutcome(null), "wait");
    assert.equal(pollOutcome(info("running")), "wait");
    assert.equal(pollOutcome(info("restarting")), "wait");
    assert.equal(pollOutcome(info("idle")), "restarted");
    assert.equal(pollOutcome(info("failed")), "done");
    assert.equal(pollOutcome(info("up_to_date")), "done");
  });
});

describe("diagnostics", () => {
  const info: Diagnostics = {
    version: "0.2.0",
    build: "release",
    os: "macos",
    arch: "aarch64",
    backend: "docker",
    driver: "claude",
    data_dir: "/Users/me/Library/Application Support/dev.ferrobot.desktop",
    storage: "local",
    sandbox_ready: false,
    sandbox_error: "Docker is not running",
    runner_image: "ghcr.io/byquexo/ferrobot-runner:0.2.0",
    runner_image_id: "sha256:8785127776e1aaaabbbbcccc",
    anthropic_key: false,
    agents: 1,
    providers: 2,
    connectors: 0,
    uptime_s: 3720,
  };

  it("reports versions, status, counts, the data folder and the log", () => {
    assert.equal(
      diagnosticsReport("0.1.0", info, ["line one", "line two"]),
      [
        "ferrobot diagnostics",
        "App: 0.1.0",
        "Daemon: 0.2.0 (release)",
        "System: macos aarch64",
        "Sandbox: docker, Docker is not running",
        "Runner image: ghcr.io/byquexo/ferrobot-runner:0.2.0 (8785127776e1)",
        "Driver: claude",
        "Anthropic key: not set",
        "Setup: 1 agent, 2 providers, 0 connectors",
        "Storage: local",
        "Uptime: 1 h 2 min",
        "Data folder: /Users/me/Library/Application Support/dev.ferrobot.desktop",
        "",
        "Daemon log (last 2 lines):",
        "line one",
        "line two",
      ].join("\n"),
    );
  });

  it("names a backend without images and a ready sandbox", () => {
    const report = diagnosticsReport(
      "0.1.0",
      {
        ...info,
        sandbox_ready: true,
        sandbox_error: null,
        runner_image: null,
        runner_image_id: null,
      },
      [],
    );
    assert.match(report, /^Sandbox: docker, ready$/m);
    assert.match(report, /^Runner image: none$/m);
    assert.match(report, /^Daemon log \(last 0 lines\):$/m);
  });
});

describe("connector status", () => {
  const base: Connector = {
    id: ME,
    name: "context7",
    url: "https://mcp.context7.com/mcp",
    created_at: "2026-11-21T10:00:00Z",
    has_token: false,
    signed_in: false,
    sign_in: "signed_out",
    has_client_secret: false,
    scopes: [],
    redirect_uri: "http://127.0.0.1:7878/v1/oauth/callback",
    always_allowed: [],
    previous_agents: [],
  };
  const at = "2026-11-21T10:00:01Z";

  it("comes from the last check, never from the sign-in alone", () => {
    const cases: [Connector, string, string][] = [
      [base, "not checked yet", "p-sleeping"],
      [{ ...base, check: { status: "ok", tools: 2, at } }, "connected · 2 tools", "p-awake"],
      [{ ...base, check: { status: "ok", tools: 1, at } }, "connected · 1 tool", "p-awake"],
      [{ ...base, check: { status: "needs_sign_in", at } }, "needs sign-in", "p-starting"],
      [
        { ...base, sign_in: "expired", check: { status: "needs_sign_in", at } },
        "sign-in expired, sign in again",
        "p-starting",
      ],
      [
        { ...base, check: { status: "failed", error: "cannot reach the server", at } },
        "failed: cannot reach the server",
        "p-error",
      ],
    ];
    for (const [c, label, dot] of cases) {
      assert.equal(checkLabel(c, false), label);
      assert.equal(checkDot(c, false), dot);
      assert.ok(!checkLabel(c, false).includes("not signed in"));
    }
    assert.equal(checkLabel(base, true), "checking…");
  });

  it("does not call a server that needs an own OAuth app connected without one", () => {
    const gmail = {
      ...base,
      url: "https://gmailmcp.googleapis.com/mcp/v1",
      check: { status: "ok" as const, tools: 23, at },
    };
    assert.equal(checkLabel(gmail, false), "needs your OAuth app");
    assert.equal(checkDot(gmail, false), "p-starting");
    const withApp = { ...gmail, client_id: "app.example" };
    assert.equal(checkLabel(withApp, false), "connected · 23 tools");
    assert.equal(ownAppEntry(" https://gmailmcp.googleapis.com/mcp/v1 ")?.name, "gmail");
    assert.equal(ownAppEntry("https://mcp.deepwiki.com/mcp"), undefined);
  });

  it("leads each card with the step it needs", () => {
    const needs = { status: "needs_sign_in" as const, at };
    const github = { ...base, name: "gh", url: "https://api.githubcopilot.com/mcp/" };
    assert.equal(needOf(base), undefined);
    assert.equal(needOf({ ...base, check: needs }), "sign_in");
    assert.equal(needOf({ ...github, check: needs }), "token");
    assert.equal(checkLabel({ ...github, check: needs }, false), "needs a token");
    assert.equal(needOf({ ...base, check: { status: "failed", at } }), undefined);
    const gmail = { ...base, url: "https://gmailmcp.googleapis.com/mcp/v1", check: needs };
    assert.equal(needOf(gmail), "app");
    assert.equal(needOf({ ...gmail, client_id: "app.example" }), "sign_in");
    assert.equal(entryOf(github)?.title, "GitHub");
    assert.equal(entryOf({ ...base, name: "mine", url: "https://x/mcp" }), undefined);
  });

  it("gives every tile stable initials and a hue", () => {
    assert.deepEqual(["cloudflare-docs", "linear", "my_own server", "---"].map(monogram), [
      "CD",
      "L",
      "MO",
      "?",
    ]);
    assert.equal(tileHue("linear"), tileHue("linear"));
    assert.ok(tileHue("linear") >= 0 && tileHue("linear") < 360);
    assert.notEqual(tileHue("linear"), tileHue("notion"));
  });

  it("names the agents that use a connector", () => {
    const users = usersOf([
      ["ada", ["c1", "c2"]],
      ["bob", ["c1"]],
    ]);
    assert.deepEqual(users.get("c1"), ["ada", "bob"]);
    assert.deepEqual(users.get("c2"), ["ada"]);
    assert.equal(users.get("c3"), undefined);
    assert.equal(usedByLabel([]), "Not given to an agent yet");
    assert.equal(usedByLabel(["ada"]), "Used by ada");
    assert.equal(usedByLabel(["ada", "bob", "cy"]), "Used by ada, bob and cy");
    assert.equal(usedByLabel(["a", "b", "c", "d", "e", "f"]), "Used by a, b, c and 3 more");
  });
});

describe("pickSelection", () => {
  const map = (...xs: { id: string; name: string; pinned?: boolean }[]) =>
    new Map(xs.map((x) => [x.id, x]));
  it("keeps the remembered agent until the list has loaded", () => {
    assert.equal(pickSelection(map(), "bob", false), undefined);
    assert.equal(pickSelection(map({ id: "bob", name: "bob" }), "bob", true), undefined);
  });
  it("falls back to the first pinned agent, then by name, once loaded", () => {
    const agents = map({ id: "c", name: "carol" }, { id: "f", name: "ferro", pinned: true });
    assert.equal(pickSelection(agents, "gone", true), "f");
    assert.equal(pickSelection(map(), "gone", true), null);
  });
});

describe("appearance", () => {
  it("reads stored choices and falls back to defaults for missing or unknown ones", () => {
    assert.deepEqual(
      readAppearance(() => null),
      DEFAULT_APPEARANCE,
    );
    const stored = new Map([
      ["ferrobot.theme", "dark"],
      ["ferrobot.accent", "teal"],
      ["ferrobot.bubbles", "huge"],
      ["ferrobot.text-size", "large"],
    ]);
    assert.deepEqual(
      readAppearance((k) => stored.get(k) ?? null),
      { ...DEFAULT_APPEARANCE, theme: "dark", accent: "teal", textSize: "large" },
    );
  });

  it("reads the pattern, font, corners, density, width and motion choices", () => {
    const stored = new Map([
      ["ferrobot.pattern", "aurora"],
      ["ferrobot.font", "serif"],
      ["ferrobot.corners", "sharp"],
      ["ferrobot.density", "tight"],
      ["ferrobot.width", "wide"],
      ["ferrobot.motion", "reduced"],
    ]);
    assert.deepEqual(
      readAppearance((k) => stored.get(k) ?? null),
      {
        ...DEFAULT_APPEARANCE,
        pattern: "aurora",
        font: "serif",
        corners: "sharp",
        width: "wide",
        motion: "reduced",
      },
    );
  });

  it("keeps every accent readable with the theme's accent text and as text on surfaces", () => {
    const lum = (hex: string): number => {
      const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => {
        const v = parseInt(hex.slice(i, i + 2), 16) / 255;
        return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const ratio = (a: string, b: string): number => {
      const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
      return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
    };
    // Accent text and surface from styles.css: light, then dark.
    const modes = [
      { colors: "light", text: "#ffffff", surface: "#ffffff" },
      { colors: "dark", text: "#10131f", surface: "#1d1f24" },
    ] as const;
    for (const [id, accent] of Object.entries(ACCENTS)) {
      for (const m of modes) {
        for (const c of accent[m.colors]) {
          assert.ok(ratio(c, m.text) >= 4.5, `${id} ${m.colors} ${c} on accent text`);
          assert.ok(ratio(c, m.surface) >= 4.5, `${id} ${m.colors} ${c} on surface`);
        }
      }
    }
  });

  it("keeps the default accent equal to the theme's own tokens", async () => {
    const { readFile } = await import("node:fs/promises");
    const css = await readFile(new URL("../src/styles.css", import.meta.url), "utf8");
    for (const c of [...ACCENTS.blue.light, ...ACCENTS.blue.dark]) {
      assert.ok(css.includes(`--accent: ${c};`) || css.includes(`--accent-strong: ${c};`), c);
    }
  });
});

describe("shortcuts", () => {
  const press = (key: string, mods: Partial<KeyPress> = {}): KeyPress => ({
    key,
    code: /^[0-9]$/.test(key) ? `Digit${key}` : `Key${key.toUpperCase()}`,
    metaKey: false,
    ctrlKey: false,
    shiftKey: false,
    altKey: false,
    repeat: false,
    isComposing: false,
    ...mods,
  });
  const cmd = { metaKey: true };
  const ctrl = { ctrlKey: true };

  it("matches ⌘ on macOS and Ctrl elsewhere", () => {
    assert.deepEqual(matchShortcut(press("k", cmd), true), { id: "switcher" });
    assert.deepEqual(matchShortcut(press("k", ctrl), false), { id: "switcher" });
    assert.equal(matchShortcut(press("k", ctrl), true), null);
    assert.equal(matchShortcut(press("k", cmd), false), null);
    assert.equal(matchShortcut(press("k", { ...cmd, ctrlKey: true }), true), null);
    assert.deepEqual(matchShortcut(press("Enter", cmd), true), { id: "send-now" });
    assert.equal(matchShortcut(press("Enter"), true), null, "plain Enter sends a message");
    const sendNow = SHORTCUTS.find((s) => s.id === "send-now");
    assert.ok(sendNow);
    assert.equal(keyLabel(sendNow, true), "⌘↵");
    assert.equal(keyLabel(sendNow, false), "Ctrl+Enter");
  });

  it("leaves plain typing alone; only Esc works without a modifier", () => {
    for (const key of ["k", "n", ",", "/", "1", "i"])
      assert.equal(matchShortcut(press(key), true), null);
    assert.deepEqual(matchShortcut(press("Escape"), true), { id: "close" });
    assert.equal(matchShortcut(press("k", { ...cmd, altKey: true }), true), null);
    assert.equal(matchShortcut(press("k", { ...cmd, isComposing: true }), true), null);
    assert.equal(matchShortcut(press("k", { ...cmd, repeat: true }), true), null);
  });

  it("checks Shift on letters, ignores it on punctuation, and maps digits by position", () => {
    assert.deepEqual(matchShortcut(press("U", { ...cmd, shiftKey: true }), true), { id: "usage" });
    assert.equal(matchShortcut(press("u", cmd), true), null);
    assert.equal(matchShortcut(press("K", { ...cmd, shiftKey: true }), true), null);
    assert.deepEqual(matchShortcut(press(",", cmd), true), { id: "settings" });
    // German layout: "/" is Shift+7.
    assert.deepEqual(matchShortcut({ ...press("/", cmd), code: "Digit7", shiftKey: true }, true), {
      id: "help",
    });
    assert.deepEqual(matchShortcut(press("3", cmd), true), { id: "agent", n: 3 });
    assert.deepEqual(matchShortcut({ ...press("&", ctrl), code: "Digit1" }, false), {
      id: "agent",
      n: 1,
    });
    assert.equal(matchShortcut(press("0", cmd), true), null);
  });

  it("writes keys the platform's way", () => {
    const usage = SHORTCUTS.find((s) => s.id === "usage");
    const agent = SHORTCUTS.find((s) => s.id === "agent");
    assert.ok(usage && agent);
    assert.equal(keyLabel(usage, true), "⌘⇧U");
    assert.equal(keyLabel(usage, false), "Ctrl+Shift+U");
    assert.equal(keyLabel(agent, true), "⌘1–9");
  });
});

describe("agent meta", () => {
  it("adds tags under the daemon's rules", () => {
    assert.deepEqual(addTag(["ops"], "  nightly "), { tags: ["ops", "nightly"] });
    assert.deepEqual(addTag([], "é".repeat(20)), { tags: ["é".repeat(20)] });
    for (const [tags, raw] of [
      [[], "   "],
      [[], "x".repeat(21)],
      [["ops"], "ops "],
      [["a", "b", "c", "d", "e"], "f"],
    ] as const) {
      assert.ok("error" in addTag(tags, raw), raw);
    }
  });

  it("labels the model an agent runs", () => {
    const provider = { default_model: "gpt-x" };
    assert.equal(modelLabel({ model: "m1", provider_id: "p" }, provider), "m1");
    assert.equal(modelLabel({ model: null, provider_id: "p" }, provider), "gpt-x");
    assert.equal(modelLabel({ model: null, provider_id: "p" }, undefined), "provider default");
    assert.equal(modelLabel({ model: null, provider_id: null }, undefined), "default");
  });

  it("fills the context meter and clamps it", () => {
    const ctx = {
      tracked: true,
      tokens: 50_000,
      window: 200_000,
      model: "m",
      compact: false,
      parts: [],
      tools: [],
      left_out: [],
    };
    assert.deepEqual(contextMeter(ctx), {
      percent: 25,
      title: "Context 25% full",
      detail: "50K of 200K tokens",
    });
    assert.equal(contextMeter({ ...ctx, tokens: 250_000 }).percent, 100);
    assert.equal(contextMeter({ ...ctx, tokens: null }).percent, 0);
    assert.equal(contextMeter({ ...ctx, window: null }).percent, null);
    assert.equal(
      contextMeter({ tracked: false, compact: false, parts: [], tools: [], left_out: [] }).title,
      "Context not tracked",
    );
  });

  it("splits the context into parts and free space", () => {
    const part = (kind: "system_prompt" | "mcp_tools" | "messages", tokens: number) => ({
      kind,
      label: kind,
      tokens,
      deferred: false,
    });
    const ctx = {
      tracked: true,
      tokens: 100_000,
      window: 1_000_000,
      compact: false,
      parts: [part("system_prompt", 20_000), part("mcp_tools", 5_000), part("messages", 75_000)],
      tools: [{ name: "send_message", tokens: 5_000 }],
      left_out: [],
      source: "request_size" as const,
    };
    const b = contextBreakdown(ctx);
    assert.ok(b);
    assert.deepEqual(
      b.rows.map((r) => [r.slot, r.tokens, r.percent]),
      [
        ["c-system", 20_000, 2],
        ["c-mcp", 5_000, 0.5],
        ["c-messages", 75_000, 7.5],
        ["c-free", 900_000, 90],
      ],
    );
    assert.equal(b.tools[0]?.name, "send_message");
    assert.match(b.note, /estimated/);

    // Claude Code names its own free space and buffer; deferred tools take no room.
    const claude = contextBreakdown({
      ...ctx,
      compact: true,
      source: "claude_code",
      parts: [
        { kind: "free_space", label: "Free space", tokens: 960_000, deferred: false },
        {
          kind: "autocompact_buffer",
          label: "Autocompact buffer",
          tokens: 33_000,
          deferred: false,
        },
        { kind: "mcp_tools", label: "MCP tools (deferred)", tokens: 1_100, deferred: true },
      ],
    });
    assert.ok(claude);
    assert.deepEqual(
      claude.rows.map((r) => [r.slot, r.percent]),
      [
        ["c-free", 96],
        ["c-buffer", 3.3],
        ["c-mcp", null],
      ],
    );
    assert.match(claude.note, /Claude Code/);
    assert.equal(claude.measurable, false);

    // Measured on request: say what it left out.
    const partial = contextBreakdown({ ...ctx, source: "claude_code", left_out: ["mcp_tools"] });
    assert.match(partial?.note ?? "", /without MCP tools; the next turn counts them/);

    // No parts yet: say where they come from; Claude Code can measure now.
    const none = contextBreakdown({ ...ctx, compact: true, parts: [], source: null });
    assert.match(none?.note ?? "", /after each turn/);
    assert.equal(none?.measurable, true);
    const proxied = contextBreakdown({ ...ctx, parts: [], source: null });
    assert.deepEqual([proxied?.rows, proxied?.measurable], [[], false]);
    assert.equal(contextBreakdown({ ...ctx, tokens: null }), null);
    assert.equal(contextBreakdown(null), null);
  });

  it("shows a new chat in the timeline", () => {
    const items = buildTimeline(
      ME,
      [],
      [ev(1, "new_session", {}, "2026-11-23T10:00:00Z", "")],
      new Map(),
      names,
    );
    assert.equal(items[0]?.type === "system" && items[0].text.startsWith("New chat"), true);
  });
});

describe("trace layout", () => {
  const span = (
    kind: "model" | "tool" | "wait" | "handoff",
    name: string,
    from: number,
    to: number | null,
  ) => ({
    kind,
    name,
    started_at: new Date(1_000_000 + from).toISOString(),
    ended_at: to === null ? null : new Date(1_000_000 + to).toISOString(),
    error: name === "bash" ? "no such dir" : null,
    input: null,
    input_tokens: null,
    output_tokens: null,
    cache_read_tokens: null,
    cache_write_tokens: null,
    cost_usd: null,
  });

  it("places bars by time, marks the slowest and counts", async () => {
    const { layoutTrace, traceDuration } = await import("../src/lib/trace.ts");
    const t = layoutTrace({
      turn_id: "t",
      started_at: new Date(1_000_000).toISOString(),
      ended_at: new Date(1_010_000).toISOString(),
      outcome: "completed",
      error: null,
      models_tracked: true,
      spans: [
        span("model", "m", 0, 6000),
        span("tool", "bash", 6000, 6010),
        span("tool", "x", 9000, 10_000),
      ],
    });
    assert.deepEqual(
      t.rows.map((r) => [r.left, Math.round(r.width * 10) / 10, r.slowest]),
      [
        [0, 60, true],
        [60, 0.6, false],
        [90, 10, false],
      ],
    );
    assert.deepEqual([t.ms, t.models, t.tools, t.errors, t.running], [10_000, 1, 2, 1, false]);
    assert.deepEqual(
      t.rows.map((r) => r.labelAt),
      ["after", "after", "before"],
      "a bar at the end gets its label before it",
    );
    assert.deepEqual([400, 9900, 12_400, 65_000].map(traceDuration), [
      "0.4s",
      "9.9s",
      "12s",
      "1m 5s",
    ]);
  });

  it("marks no step slowest when every step was quick", async () => {
    const { layoutTrace } = await import("../src/lib/trace.ts");
    const t = layoutTrace({
      turn_id: "t",
      started_at: new Date(1_000_000).toISOString(),
      ended_at: new Date(1_005_300).toISOString(),
      outcome: "completed",
      error: null,
      models_tracked: false,
      spans: [span("tool", "a", 2600, 2640), span("tool", "b", 3500, 3510)],
    });
    assert.deepEqual(
      t.rows.map((r) => r.slowest),
      [false, false],
    );
  });

  it("labels computer steps by their command or file", async () => {
    const { traceLabel } = await import("../src/lib/trace.ts");
    const none = (): undefined => undefined;
    assert.equal(
      traceLabel("tool", "mcp__ferrobot__bash", { command: "ls -la\npwd" }, none),
      "$ ls -la",
    );
    assert.equal(
      traceLabel("tool", "mcp__ferrobot__read_file", { path: "brief.md" }, none),
      "Reading brief.md",
    );
    assert.equal(traceLabel("tool", "write_file", { path: "out.txt" }, none), "Writing out.txt");
    assert.equal(traceLabel("model", "claude-opus", null, none), "claude-opus");
  });

  it("runs a still running turn up to now", async () => {
    const { layoutTrace } = await import("../src/lib/trace.ts");
    const t = layoutTrace(
      {
        turn_id: "t",
        started_at: new Date(1_000_000).toISOString(),
        ended_at: null,
        outcome: null,
        error: null,
        models_tracked: false,
        spans: [span("tool", "y", 1000, null)],
      },
      1_004_000,
    );
    assert.deepEqual(
      [t.ms, t.running, t.rows[0]?.running, t.rows[0]?.width],
      [4000, true, true, 75],
    );
  });

  it("keeps waits out of the slowest and the counts, and names handoffs", async () => {
    const { layoutTrace, traceLabel, waitStatus } = await import("../src/lib/trace.ts");
    const bob = { agent_id: "b", agent_name: "bob", turn_id: "t2", message_id: 7 };
    const t = layoutTrace({
      turn_id: "t",
      started_at: new Date(1_000_000).toISOString(),
      ended_at: new Date(1_010_000).toISOString(),
      outcome: "completed",
      error: null,
      models_tracked: true,
      spans: [
        span("model", "m", 0, 2000),
        span("tool", "x", 2000, 3000),
        { ...span("wait", "create_agent", 3000, 60_000), outcome: "approved" },
        { ...span("handoff", "task", 9000, 9000), link: bob },
        { ...span("handoff", "answer", 10_050, 10_050), link: bob },
      ],
    });
    assert.deepEqual(
      t.rows.map((r) => [r.kind, r.slowest, Math.round(r.width)]),
      [
        ["model", true, 20],
        ["tool", false, 10],
        ["wait", false, 70],
        ["handoff", false, 1],
        ["handoff", false, 1],
      ],
      "an answer after the turn's end stops at its edge",
    );
    assert.equal(t.rows[4]?.left, 99.4, "a handoff after the end stays in view");
    assert.deepEqual([t.models, t.tools, t.errors], [1, 1, 0]);
    assert.equal(t.rows[2]?.ms, 57_000);
    assert.deepEqual(t.rows[3]?.link, bob);
    const names = (id: string): string | undefined => (id === "b" ? "bob (deleted)" : undefined);
    assert.equal(traceLabel("handoff", "task", null, names, bob), "Task for @bob (deleted)");
    assert.equal(
      traceLabel("handoff", "answer", null, () => undefined, bob),
      "Answer to @bob",
    );
    assert.equal(
      traceLabel("handoff", "message", null, () => undefined),
      "Message to a teammate",
    );
    assert.equal(
      traceLabel("wait", "tool_call", { title: "ada wants to run a risky step" }, names),
      "ada wants to run a risky step",
    );
    assert.equal(traceLabel("wait", "ask_user", null, names), "Question");
    assert.deepEqual(
      [waitStatus("timed_out", false), waitStatus(null, true), waitStatus(null, false)],
      ["timed out", "waiting", "no answer"],
    );
  });
});

describe("local server commands", () => {
  it("splits like a shell and shows quoted arguments", async () => {
    const { commandLine, splitCommand } = await import("../src/lib/connectors.ts");
    assert.deepEqual(splitCommand(" npx -y  @scope/server '/Users/me/My Vault' "), [
      "npx",
      "-y",
      "@scope/server",
      "/Users/me/My Vault",
    ]);
    assert.deepEqual(splitCommand('node "a \\"b\\"" c\\ d'), ["node", 'a "b"', "c d"]);
    assert.deepEqual(splitCommand("   "), []);
    assert.equal(
      commandLine(["npx", "-y", "@scope/server", "/Users/me/My Vault"]),
      "npx -y @scope/server '/Users/me/My Vault'",
    );
  });
});

describe("trace export settings", () => {
  it("knows the presets and builds their auth values", () => {
    assert.equal(backendOf(OTEL_ENDPOINTS.langfuse), "langfuse");
    assert.equal(backendOf("https://us.cloud.langfuse.com/api/public/otel/v1/traces"), "langfuse");
    assert.equal(backendOf(OTEL_ENDPOINTS.phoenix), "phoenix");
    assert.equal(backendOf("https://app.phoenix.arize.com/s/me/v1/traces"), "phoenix");
    assert.equal(backendOf("http://localhost:4318/v1/traces"), "other");
    assert.equal(authValue("phoenix", " k1 "), "Bearer k1");
    assert.equal(authValue("phoenix", ""), null);
    assert.equal(authValue("langfuse", "pk-lf-1", "sk-lf-2"), `Basic ${btoa("pk-lf-1:sk-lf-2")}`);
    assert.equal(authValue("langfuse", "pk-lf-1", ""), null);
    assert.equal(authValue("other", " Api-Key x "), "Api-Key x");
  });
});

describe("pins", () => {
  const pin = (event: number, kind: "message" | "file" = "message") => ({
    kind,
    agent_id: "a",
    event,
    label: `p${String(event)}`,
  });

  it("labels a reply with its first words as plain text", () => {
    const id = "11111111-2222-3333-4444-555555555555";
    assert.equal(
      pinLabel(`## Summary\n**Done**: ask <@${id}> and [docs](https://x.dev)`, () => "bob"),
      "Summary Done: ask @bob and docs",
    );
    assert.equal(
      pinLabel("```\ncode\n```", () => undefined),
      "Reply",
    );
    assert.equal(pinLabel("x".repeat(100), () => undefined).length, 80);
  });

  it("toggles, finds and reorders pins", () => {
    let pins = togglePin([], pin(1));
    pins = togglePin(pins, pin(2, "file"));
    assert.ok(isPinned(pins, "file", "a", 2));
    assert.ok(!isPinned(pins, "message", "a", 2));
    pins = movePin(pins, pinKey(pin(2, "file")), pinKey(pin(1)), false);
    assert.deepEqual(
      pins.map((p) => p.event),
      [2, 1],
    );
    pins = togglePin(pins, pin(1));
    assert.deepEqual(
      pins.map((p) => p.event),
      [2],
    );
  });
});

describe("dashboards", () => {
  it("names a dashboard after its file and toggles it by agent and path", () => {
    assert.equal(boardLabel("finance.HTML"), "finance");
    assert.equal(boardLabel(".html"), "Dashboard");
    const board = { agent_id: "a", path: "/home/agent/f.html", label: "f" };
    let list = toggleBoard([], board);
    assert.ok(isBoard(list, "a", "/home/agent/f.html"));
    assert.ok(!isBoard(list, "b", "/home/agent/f.html"));
    list = toggleBoard(list, { ...board, label: "other" });
    assert.equal(list.length, 0);
  });
});

describe("splitDiscord", () => {
  it("takes the bridge's sender line off a message from Discord", () => {
    assert.deepEqual(splitDiscord("jojojo\n\n(via Discord, from quexoo)"), {
      text: "jojojo",
      discord: "quexoo",
    });
    assert.deepEqual(splitDiscord("see (via Discord, from x) above"), {
      text: "see (via Discord, from x) above",
      discord: null,
    });
  });
});

describe("clis", () => {
  it("reads lists, describes installs and turns a CLI back into what PUT takes", () => {
    assert.deepEqual(splitList(" api.example.com,\nb.example.com  api.example.com "), [
      "api.example.com",
      "b.example.com",
    ]);
    assert.deepEqual(splitList(""), []);
    assert.equal(knownCli("gh")?.spec.account?.sign_in?.token.join(" "), "gh auth token");
    const download = { install: { kind: "download" as const, url: "https://example.com/x" } };
    assert.equal(installLabel(download), "Download from example.com, no checksum");
    const cli = {
      id: "example",
      install: { kind: "npm" as const, package: "example-cli" },
      account: { hosts: ["api.example.com"], env: ["EXAMPLE_API_KEY"] },
      has_token: false,
    };
    assert.equal(accountLabel(cli), "Needs a token");
    assert.equal(accountLabel({ ...cli, account: null }), "");
    assert.deepEqual(specOf(cli), {
      install: { kind: "npm", package: "example-cli" },
      programs: [],
      account: { hosts: ["api.example.com"], env: ["EXAMPLE_API_KEY"] },
      agents: [],
    });
  });
});

describe("computer tools", () => {
  it("lists folders first, then files by name", () => {
    const out = "f\t12\tb.txt\0d\t4096\tsrc\0f\t3\ta\ttab.txt\0d\t4096\t.cache\0";
    assert.deepEqual(parseListing(out), [
      { name: ".cache", dir: true, size: 4096 },
      { name: "src", dir: true, size: 4096 },
      { name: "a\ttab.txt", dir: false, size: 3 },
      { name: "b.txt", dir: false, size: 12 },
    ]);
    assert.deepEqual(parseListing(""), []);
  });

  it("walks paths and shortens the home folder", () => {
    assert.equal(joinPath("/", "etc"), "/etc");
    assert.equal(joinPath("/home/node", "src"), "/home/node/src");
    assert.equal(parentOf("/home/node/src"), "/home/node");
    assert.equal(parentOf("/etc"), "/");
    assert.equal(shortPath("/home/node"), "~");
    assert.equal(shortPath("/home/node/src"), "~/src");
    assert.equal(shortPath("/home/nodejs"), "/home/nodejs");
  });

  it("shows an expanded folder's entries right below it, indented", () => {
    const dir = (name: string) => ({ name, dir: true, size: 4096 });
    const file = (name: string) => ({ name, dir: false, size: 1 });
    const listings = new Map([
      ["/r", [dir("a"), dir("b"), file("c")]],
      ["/r/a", [file("x")]],
      ["/r/b", { error: "Permission denied" }],
    ]);
    const shown = (expanded: string[]) =>
      treeRows("/r", listings, new Set(expanded), 2).map((r) =>
        "note" in r ? `${r.depth}:${r.note}` : `${r.depth}:${r.entry.name}${r.open ? "/" : ""}`,
      );
    assert.deepEqual(shown([]), ["0:a", "0:b", "0:1 more not shown"]);
    assert.deepEqual(shown(["/r/a", "/r/b"]), [
      "0:a/",
      "1:x",
      "0:b/",
      "1:Permission denied",
      "0:1 more not shown",
    ]);
    assert.deepEqual(
      shown(["/r/a/x"]),
      ["0:a", "0:b", "0:1 more not shown"],
      "only expanded parents show",
    );
    assert.deepEqual(
      treeRows("/gone", listings, new Set(), 2).map((r) => "note" in r && r.note),
      ["Loading…"],
    );
  });

  it("keeps the directory a command ends in", () => {
    const cmd = consoleCommand("cd src && ls");
    assert.deepEqual(cmd.slice(0, 4), ["timeout", "60", "bash", "-c"]);
    assert.ok(cmd[4]?.startsWith("cd src && ls\n"));
    const out = {
      exit_code: 0,
      stdout: "a\nb\n\u001e/home/node/src",
      stderr: "",
      truncated: false,
    };
    assert.deepEqual(parseConsole(out), { stdout: "a\nb\n", cwd: "/home/node/src" });
    const cut = { exit_code: 0, stdout: "lots", stderr: "", truncated: true };
    assert.deepEqual(parseConsole(cut), { stdout: "lots", cwd: null });
  });
});

describe("stop", () => {
  it("says what else a Stop ended", () => {
    assert.equal(stopSummary(1, 0), "");
    assert.equal(stopSummary(3, 1), "3 agents stopped, 1 queued message dropped");
    assert.equal(stopSummary(1, 2), "2 queued messages dropped");
  });
});
