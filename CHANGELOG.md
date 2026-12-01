# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **A card before an agent posts from its desktop.** Clicks and typing on an agent's desktop skipped the checks shell commands get, so an agent signed in somewhere could post without asking. The `desktop` tool now takes `public` (what goes out and where), required on the click, key or typing that posts, sends, publishes or pays; that step waits for a card with the agent's live screen and runs only with your OK, even in Auto mode, and never from Discord. Clicks are not classified, so this relies on the agent marking the step.

## [0.1.15] - 2026-12-01

### Added

- **Agents name the access a connector needs.** `add_connector` takes the OAuth `scopes` to ask for, after the agent asked you what access to give; the card shows them as **Access** (or "everything the server offers" without any), and the sign-in asks for exactly those. Before, the sign-in always asked for every scope the server lists, so a provider's consent page offered no read-only choice. Settings → Connectors shows a connector's scopes; the gear button (**Sign-in and scopes**) changes them without an own OAuth app, and doing so signs the connector out so the next sign-in asks for them.
- **Agents hand you the screen.** An agent with the Desktop tool that reaches a step only you should do, such as signing in to a website, asks with the new `hand_over` tool: a card in its chat says what to do and shows its live screen, with **Use it myself** to take it over, and **Done** or **Not now** to answer; the agent gets the answer as a message. These cards stay in the app (`screen` on the card), never Discord. The note while you use a desktop now says to sign in only to accounts that agent may use, instead of never typing a password there.
- **Old runner images are cleaned up.** Every update left the previous runner image behind (about 2 GB each), and replaced CLI images stayed too. Ten minutes after it starts, and then daily, the daemon removes older versions of its runner image, its own CLI images other than the current one, and untagged runner images. Images a container still uses stay until their agent wakes on the new one. Containers, agents' disks, snapshots, archives, the build cache and other images are never touched. Runner images now carry the `org.opencontainers.image.source` label in local builds too, which marks the untagged ones that may go.

### Changed

- The connector catalog has PostHog (product analytics, feature flags, experiments), signed in with OAuth.

### Fixed

- A card from an agent made by an agent showed in the chat of the agent at the top of the chain, even when you were talking to the agent that made it: an agent you write to now gets the cards of its own chain, and its own questions as cards instead of passing them up. Agents you never wrote to still pass their cards up as before.
- Question cards nobody answered counted as "questions for you" forever, also ones far up a chat. A card left unanswered for 3 days now closes with **No answer**; the agent is not told.

## [0.1.14] - 2026-11-29

### Added

- **Confirmations from connectors.** A connector's server that asks you to confirm a step (MCP elicitation, for example Gmail before it reads a mail) now gets a card in the agent's chat with its message: **Allow**, **Always allow** *tool* or **Decline**, and the agent's call waits for it. Before, ferrobot declared no support and such servers refused the call ("requires user confirmation, which this client does not support"). **Always allow** confirms that connector tool without a card from then on; Settings → Connectors lists these under **Confirmed without asking**, each with a button to ask again (`always_allowed` on the connector, editable with `PATCH /v1/connectors/{id}`). Auto mode never answers these cards; Discord can allow once or decline. Only yes/no confirmations become cards: a request to type something or open a link is declined.
- **Thinking level.** **Edit agent → Thinking** sets how hard an agent's model thinks (low, medium, high, extra high or max), and **Thinking in calls** the same for its model in calls. The daemon passes it on in each API's own field (`output_config.effort` for Claude on Anthropic, Bedrock and Vertex, `reasoning_effort` for OpenAI-compatible APIs, `reasoning.effort` for OpenRouter and Codex, `--effort` for Claude Code); unset leaves requests as they were, and Gemini CLI has no such setting. An agent that creates an agent can set its level (`thinking` on `create_agent`), shown on the card. `thinking` on agents (`POST`/`PATCH /v1/agents`), `call_thinking` in the voice settings. Database migration v24 (`agents.thinking`): an older daemon cannot open the database afterwards.
- **Agents manage their routines.** `list_routines`, `update_routine` and `delete_routine` join `create_routine` (Routines group). A change waits for your card like a new routine, unless Auto mode is on; deleting needs none. The routine card can now carry `replaces`, the routine it changes.
- **Agents send each other files.** `send_file` (Team group) copies a file of up to 32 MB from the agent's computer into a teammate's workspace folder `uploads/`, or into every other member's of a group chat it is in, never over a file there, and tells them where it is.
- **A shared file refreshed in place.** `share_file` with `replace: true` (for example a dashboard a routine rebuilds every morning) shows one card for the file: the new one stands for the one before (`replaces` on the `file` event).
- **Agents look at images.** On Claude Code (your own login), `read_file` returns a PNG, JPEG, GIF or WebP file as an image the model sees, up to 3.75 MB, instead of its raw bytes.
- **Agents see each other's tools.** `list_agents` lists every agent's tool groups and connectors, so an agent can tell who can do a task.
- **Agents change slash commands.** `list_commands`, `update_command` and `delete_command` join `add_command`. A change is always a card with the full new prompt, like a new command: Auto mode never skips it and Discord never answers it (`replaces` on the card). An agent deletes only commands it offered, without a card; yours stay.
- **Reactions in group chats.** Every line agents read in a group chat starts with its number (`[#12]`), and an agent can put one emoji on any line by someone else (`react` with `line_id`). They look like an agent's reaction in its chat: a badge on the line, with how many there are; a click shows who reacted with what (`reactions` on `GET /v1/rooms/{id}`, a `line_reaction` event for each new one). You react to an agent's line in a group with the smiley, as in its chat, and your emoji joins the line's badge (`POST /v1/groups/{id}/lines/{line_id}/reaction`, `agent` null in `reactions`); unlike in its chat, the agent is not told, so no turn starts outside the group's order. `read_group` (Team group) shows a group's lines with their numbers, so agents can react to older ones too, and a `react` call that passes a line's number as `message_id` is told to use `line_id`.
- **A re-added connector goes back to its agents.** A connector added under the name of one you deleted lists the agents that had it, with **Give it back** and **Dismiss** (`previous_agents` on the connector, `POST /v1/connectors/{id}/previous-agents`).

### Changed

- Agents with the Team group are told to answer a task they are stuck on with "Blocked:" and what would unblock it, and to send the outcome to whoever gave them the task when they carry on with it later.
- An agent calling a connector it was not given, or a tool you turned off, is told so and to ask you, instead of "unknown tool". An agent giving a created agent a connector it lacks is told to ask you too.
- A connector call that fails says why (for example "the server answered HTTP 502", or that it needs a new sign-in) instead of only "try again later"; a call whose connection could not even be opened is tried once more.
- The Gmail guide: personal Google accounts need an External app in Testing, the client secret is required, Gmail can send mail (untick those tools for a drafts-only agent), and Gmail asks you to confirm reads.

### Fixed

- A long word or line of JSON in an agent's message, or a file card with a long name, made the chat scroll sideways in a narrow window.
- A sign-in through Google with an own OAuth app but no client secret failed only after Google's consent page, with "The sign-in failed". It is now refused up front with a pointer to Vault, and a sign-in the provider refuses says why: a missing or refused client secret, an unknown redirect URI, or an expired code.
- A call or group chat that ended while an agent was still working on something it started there cut that work off. The agent now carries on in its own chat.
- Operator uploads and files from teammates are refused when the agent's `uploads/` folder (or its workspace) is a link, which could have put the file anywhere in its home.

## [0.1.13] - 2026-11-29

### Added

- **Download files from an agent's computer.** Opening a file in the Computer tab's Files tree now has **Download**, for a `.zip` or anything else up to 32 MB (`GET /v1/agents/{id}/download`, your token only).
- **Agents send zips.** Agents' computers have `zip` and `unzip`, and `share_file` takes files up to 32 MB (was 10 MB): an agent sends several files or a folder as one `.zip`, which you download from its card in the chat.

- **Keep agents off this computer** (Settings → Agents, on by default): agents' computers reach the internet and ferrobot but not services on this computer, your local network or each other. Turn it off to let agents use a server you run here; every agent is told which it is, so it can tell you. Docker only. The runner image now has `iptables`, which only a short-lived helper outside the agent's control runs.

### Changed

- On macOS, an update of the app asks for keychain access once instead of once for every stored key and token: all of them now share one keychain item. Each one moves there the first time it is used, which asks one last time for each.

### Fixed

- A task's plan card only pointed to a file with the plan: a card question holds 500 characters, which a longer plan does not fit. Cards have a body for longer Markdown (up to 4,000 characters, `body` on the card; Discord shows it too), and the task note asks for the numbered steps there, with the approve-or-change question below.
- Updating the app could leave the previous version's daemon running, and the new app used it: features of the new version failed (for example **Measure now** with "Load failed") and computers on an older image kept showing "Restart to get the desktop". At start, the app now stops a daemon of another version when it is the app's own `ferrobotd` and starts its own; a daemon of another version started some other way is left running, with a banner saying which versions differ.
- The context popover is tidier: the token count sits next to the title, Measure next to its note, and Compact now and New chat are menu rows with a one-line description each.

## [0.1.12] - 2026-11-28

### Added

- **What fills an agent's context.** The context ring's popover now splits the context into its parts, like Claude Code's own `/context`: system prompt, system tools, MCP tools (with the largest ones by name), messages and free space, as a stacked bar and a row per part. Claude Code agents get Claude Code's own numbers (memory files, skills, deferred tools and the autocompact buffer included): after each turn the daemon runs `claude`'s `/context` on the agent's session, a local command with no model call that leaves the session as it was. For agents behind the model proxy the parts are estimated from the size of the newest request, split by the input tokens the API reported; only sizes and tool names are kept, in memory. **Measure now** fills in a Claude Code agent whose newest turn has no breakdown yet (for example one that ran before this version), without its MCP tools, which only a turn can reach. `GET /v1/agents/{id}/context` has new `parts`, `tools`, `source` and `left_out` fields; `POST /v1/agents/{id}/context/measure` is new.
- **Tasks with a goal.** Type `/task <goal>` in an agent's message box and it keeps working until the goal is reached. First it asks you what it needs to know and sends a plan of numbered steps on a card for you to approve or change; then it works through the plan step by step: after each turn that ends without the new `finish_task` tool, the daemon sends it back to work. When it calls `finish_task` and has reported to you, a quick check of its last turn decides: Claude Code agents ask Haiku through your own `claude`, Anthropic agents (and agents without a provider) the Messages API, and OpenAI, Gemini, OpenRouter, Ollama and other OpenAI-compatible providers chat completions, with the agent's own model and key, from the daemon (no model known, no check). Codex, Gemini CLI, Bedrock and Vertex agents have no check: `finish_task` with a report ends the task. A turn that ends with a card for you waits for your answer. The chat header shows **Task · step N** with a button to clear it; Stop ends it too, and so do a failed turn and 20 continuations (`max_continuations`, 1-100). The chat shows how it went: sent back, achieved, stopped or gave up. `GET/PUT/DELETE /v1/agents/{id}/goal`, the `goal_changed` event.
- **Tasks with teammates.** An agent on a `/task` can hand teammates their parts with `assign_task`: the task waits while they work instead of sending it back, and each answer moves it on. The task note asks it to tell teammates with a shell to look for a skill when a part needs one. While the task runs, it decides its teammates' risky steps with the new `decide_approval` tool: each card still shows in the teammate's chat for you to answer first, and one it decided says **Answered by @agent** (`answered_by` on `question_answered`). Very risky steps, its own steps and every other kind of card stay with you; it can still hand a step to a teammate and approve it there. Before deciding, it rates the step low, medium or high with a one-sentence reason (`risk` and `reason`, kept as `assessment` on `question_answered`), shown on the answered card; a step it rates high it can only decline.
- **Slash commands.** Settings → Commands keeps reusable prompts: `/name more text` sends a command's prompt with your text in place of `$ARGUMENTS`, as your message or, with **Run as a task**, as a task with a goal. Type `/` at the start of a message for the menu. `GET/PUT /v1/commands`.
- **Agents offer commands.** Agents with the Operator tool group offer to turn a request you repeat into a command, and add one with `add_command` when you agree. It is always a card with the full prompt, Auto mode or not, since a command's text is later sent in your name; Settings → Commands shows who added it.
- **Skills from skills.sh.** Agents with the Shell tool know they can look for a ready-made skill for a specialised task (`npx -y skills@1.9.1 find <topic>`), install it into their home (`~/.agents/skills/<name>`) and follow its `SKILL.md`, with every harness, Claude Code on your Mac included. Every agent's computer starts with the **find-skills** skill (from vercel-labs/skills, MIT, shipped pinned with ferrobot), which explains the search. Installing or updating a skill asks first unless Auto mode is on; finding and listing don't. A skill is treated as third-party content, and its commands go through the same checks.

### Fixed

- Model calls of agents on Claude Code (your own login) showed 0.0 s in traces: they now last from the request to the answer.
- Computers created by an older version of the app kept its runner after an update, so they never got the desktop and "Restart to get the desktop" came back after every restart. They now move to the current runner on their next wake, files kept.
- The desktop never started on Windows ("The connection to the desktop ended"): a Windows checkout gave its start script CRLF line endings, which the daemon builds in. `.gitattributes` now keeps scripts LF.
- A stopped task left its teammates working: clearing it, Stop, a failed turn or giving up now also stops the teammates working on its parts, and their chats say the task stopped.
- A risky step passed to a task showed the whole command in the task's chat line; the line now gives the reason, and the full step stays on the card. Lines recorded before show only the reason too.
- Windows drew classic scrollbars with arrows in the app and in shared pages: both now get thin scrollbars in the theme's colors (a page that styles its own scrollbars keeps them).
- Expand on a shared page opened it in the system browser; it now fills the app window, with **Open in browser** next to Download.

## [0.1.11] - 2026-11-27

### Added

- **A desktop in every agent's computer** (Settings → Computers → Desktop, or **Set up a desktop** on an agent's Computer card): a dark desktop with a dock, Chromium, a terminal and a file manager, about 170 MB more image. The Computer tab shows it live; it is view only until you press **Use it myself**, and **Hand back** returns it. Agents with the new **Desktop** tool group (off by default, even for agents with every other group) take screenshots, click, type, press keys and scroll. While you use it, their tool tells them to wait. An agent cannot have both a CLI account and the Desktop tool. New dependency: `@novnc/novnc`. The desktop goes straight to the internet, never through a CLI account's token proxy.
- **Files and a console in the Computer tab.** Browse the agent's computer as a tree from its home folder (folders open and close in place, files open read-only), and run commands in it, one at a time and up to 60 s each, without asking the agent. Programs that need a full terminal, like vim, do not work there.
- **A quicker model in calls.** Each agent can have a model it uses only while it is in a call (the chat's sliders button → **Model in calls**), so spoken replies come sooner. Bedrock, Vertex and Gemini agents keep their model.
- **Calls among agents.** An agent can call one to three teammates without you (`call_agents`, Team tool group) to talk something through. Only while voice is on with a key, since you could not join otherwise. A pop-up lets you join; joining makes it your voice call in the same room. It ends once nobody has anything to add, after at most twelve agent lines in a row.
- **Add CLI.** Settings → Computers → **Add CLI** puts any command-line tool into the agents' computers: a Debian package (in every computer's image, as before), an npm package, a download link (with an optional SHA-256 check) or an install script, the last three only in the home folders of the agents you pick, without a rebuild or a restart for anyone else. A CLI can have an account: paste its API key in the same dialog, or **Sign in with the CLI** for CLIs with a device sign-in (GitHub's `gh` is ready-made): it runs in a throwaway computer, shows you the one-time code, and the token goes to the vault. Inside the agents' computers there is only a stand-in; the daemon swaps in the real token only for the CLI's API hosts, through a local, name-constrained CA per CLI. An account can ask before every command that uses it. Agents can propose a CLI (`propose_cli`): the card shows the exact install and where the token would go, and Auto mode never skips it. `PUT /v1/clis` with a package list keeps working. New dependency: `rcgen`.
- **Only some of a connector's tools.** Settings → Connectors → a connector's list button: agents get only the tools you tick, for example GitHub's read tools; the daemon refuses the rest. Database migration v23: this daemon's data cannot be opened by an older one.
- **Stop ends a chain of work.** **Stop**, now in the message box where Send is while an agent works (formerly Stop turn in the header), also stops every agent working on something the agent handed out, and drops the messages agents queued for each other there, so a loop between agents ends. `POST /v1/agents/{id}/interrupt?chain=true`.
- **Pause that ends your turn** in Settings → Voice → Calls: how long you can stop talking before agents answer, 0.5 to 3 seconds instead of a fixed 1.5.
- **Agents keep a knowledge base about you.** Agents with the Memory tool save what they learn about you in the global memory on their own (preferences, projects, people, tools, decisions), update what changed and remove what is out of date. Every such agent reads the newest 50 entries in its instructions. Agents can now change each other's global entries, never yours.
- The ideas list has Flows, taken off the roadmap for now, and a Twilio connector so an agent can call your phone.

### Fixed

- In Add a custom connector, the choice between a remote and a local server showed each radio button far from its text.
- The agent list showed mentions in a reply preview as an id instead of the agent's name.

### Security

From a security review of this release and of the whole repository, before it shipped:

- An agent's proposed CLI never carries sign-in commands: they run where the real token is made, so only you set them. The card shows the programs, the token variables and that every command asks first; the sign-in dialog shows the commands before it starts.
- Approving a CLI card after you set up a CLI of the same name is refused instead of replacing yours and its token.
- The stand-in is swapped for the real token only in credential headers (`Authorization`, `X-Api-Key`, `Private-Token`, `X-Auth-Token`), so a service that repeats another header cannot hand the token back.
- Codex agents get no CLI account: Codex runs commands itself, past the checks on risky steps.
- `~/.local/bin` comes last on `PATH`, and the daemon calls the desktop's programs by full path, so a program an agent leaves in its home cannot stand in for the runner or the screen.
- Knowledge base entries in agents' instructions show who wrote them and stay on one line; your own entries are always included.
- A late tools card cannot give an agent with a CLI account the Desktop tools; snapshots no longer keep the agent token inside the proxy address.
- **Risky steps are harder to slip past.** Connector tools in any spelling (`CREATE_REFUNDS`, `createRefund`) are judged by their words, plurals included; tools that run whatever their arguments say (SQL, HTTP, GraphQL) ask first. `git -C dir push -uf`, `gh -R o/r …`, `gh api --method=DELETE` and implicit POSTs are read correctly; deleting anything with `gh` and deleting remote branches always ask; `bash -c`, `eval` and `python -c` ask.
- **Cards show what they approve.** Shell cards show the whole command and every reason (a command over 4,000 characters is refused, never cut); connector cards show the call's arguments; routine cards show the whole message. Agent-creation cards show the whole instructions. An `add_connector` card refuses line breaks and invisible or bidi characters in its command, URL or reason, and URLs with a user name (`https://good.example@evil.example`); it names the host.
- **Every shell tool is checked.** Claude's `Monitor` and `PowerShell` go through the same checks as `Bash`. Agents cannot write their harnesses' settings folders (`.claude`, `.codex`, `.gemini`) in the workspace, which could start processes with Shell off. The Codex provider says it runs most commands without asking.
- **Claude Code (your own login):** its `read_file`/`write_file` only reach the agent's home; a prompt starting with an invisible character before `/` or `!` is refused, and `@` paths hidden behind U+0085 are defused; the host's own init and hook lines no longer reach the sandbox.
- **OAuth without an own app:** the authorize, token and registration endpoints must be on the issuer's address, and a remote connector's metadata cannot point at this computer.
- **Discord and Slack:** an agent's reaction is one emoji and stays one URL segment; Slack webhooks escape `<!channel>` and links in agents' text.
- **Privacy between agents:** `list_agents` shows only one's own instructions; aliases are no longer learned from tool results; a deleted agent's vault notes are archived, so an agent given its name later starts empty.
- **App window:** the operator token goes only into the app's own top window, and a frame's navigation never opens the browser by itself.
- **Release workflow:** actions pinned to commits, and the checkout does not keep the git token on disk.
- **Known limit, documented:** on Docker Desktop, agents can reach services on this computer's `localhost` (see Sandbox backends).

## [0.1.10] - 2026-11-26

### Added

- **Answer cards from Discord.** A card waiting for you also goes to the agent's
  bridged channel: react ✅ or ❌ to an approval, reply to a question with an
  option's number, its name or your own words. Only allowed users can answer;
  the card then shows who did. Cards with a secret field or several
  questions, connector requests and very risky steps stay in the app.
- An agent can answer a Discord message with just an emoji: it shows on the
  message there, with no text and no ✅.
- **More Appearance settings**, with a live preview: a pattern behind the chat
  (dots, grid, lines, aurora), font (system fonts only), corners, density,
  chat width and motion.
- Agents can post to their bridged Discord channel on their own with the new
  `send_to_discord` tool (Operator group): progress on long work, a routine's
  result. It reaches only the channels bridged to that agent, pings nobody,
  and is listed only for agents with a bridged channel.
- The roadmap has a plan for running ferrobot in the cloud
  (`docs/plans/cloud.md`) and describes CLI logins through a token-swapping
  proxy.

### Changed

- The first wake is faster: the daemon downloads the runner image in the
  background as soon as Docker runs, instead of when the first agent starts.
- Updates download less: the runner image keeps its unchanged layers from one
  release to the next, so an update usually fetches only the runner's code
  instead of about 700 MB.

### Fixed

- RUSTSEC-2026-0592: `url` 2.5.9. With 2.5.8, a remote MCP server could
  crash the daemon by redirecting to a deeply nested `blob:` URL.
- The colour choices in the New agent and Edit profile dialogs showed as empty
  circles.

## [0.1.9] - 2026-11-24

### Added

- Pins per chat: a chat with pins shows a pin with their number in its header;
  it lists that chat's pinned replies and files (the global pin list stays).
- An agent's details panel lists its webhooks: the incoming ones that message
  it and the outgoing ones that report on it.
- Long instructions in an agent's details fold to their first six lines, with
  **Show all**, so the cards below stay in view.
- The Discord bridge reacts to a message with 👀 once it reached the agent and
  swaps it for ✅ when the reply is posted (the bot needs **Add Reactions**).
  In the chat, a message from Discord shows a chip with who wrote it instead
  of the "via Discord" line.

### Changed

- Settings → Webhooks is redesigned: each webhook is a card with its status,
  destination, agents and events, and a new one is added in a dialog with a
  hint per destination, events and agents as chips, and its own Add button.
- Settings → Discord says why the bridge left a message out: a user not in the
  list, or an empty message because Message Content Intent is off.
- The roadmap has Flows: set-up series of steps that a trigger or an agent
  starts. Voice over Discord is on the ideas list.

### Fixed

- Settings' section list ran past the bottom of the window at the default
  size; it is more compact now and scrolls when it still does not fit.

## [0.1.8] - 2026-11-24

### Added

- Dashboards: **Use as dashboard** next to any shared `.html` file keeps it
  under **Dashboards** in the sidebar. It opens in the main area with a tab
  per dashboard, full screen or in your browser, and always shows the newest
  version the agent shared of that file (`/v1/dashboards`).
- Traces show the cards a turn waited on (from the card to your answer, with
  approved, declined, answered or timed out) and the messages it handed to
  other agents. Click a handoff to open the turn that took it, and Back to
  return; a turn started by another agent links to the turn that sent it, so
  a task's answer leads back to the task. The OpenTelemetry export sends
  waits as spans and handoffs as span links, without message text.
- Webhooks (Settings → Webhooks, guide: Webhooks). Incoming: a URL per
  webhook, shown once, whose POSTs (JSON or text, up to 64 KiB) become
  messages to an agent, marked as external data and not instructions. The
  secret lives only in the URL; New URL replaces it. Outgoing: replies, cards
  waiting for you, finished tasks and failed turns go to a Discord or Slack
  channel or any URL as JSON, optionally for some agents only, with the last
  delivery's result in the list. Their URLs are kept in the keychain.

- Discord bridge (Settings → Discord, guide: Discord bridge): in a bridged
  channel, messages from the Discord users you allow reach that channel's
  agent as yours ("via Discord"), and its reply comes back as a reply. The
  daemon reads the channel through Discord's API with your bot's token (kept
  in the keychain), so nothing needs to be reachable from the internet
  (`/v1/discord`, `/v1/discord/token`).

### Changed

- Auto mode keeps a card for the riskiest steps: connector tools that move
  money or delete or cancel something, force-pushing and publishing a package
  now ask even in Auto mode ("a very risky step"). Everything else risky still
  runs without a card, and dangerous steps stay refused.
- Roadmap: the ideas list moved onto the roadmap (the Computer tab's file
  browser and terminal, logins for CLIs and finer connector scopes, faster
  calls, a stable signature for development builds).

### Fixed

- A mention of a deleted agent showed `@unknown-agent`; it now shows its last
  name, `@calc-a (deleted)`, in the chat, in exchange lines and in what other
  agents read. The daemon keeps the name when an agent is deleted, and finds
  it in the history for agents deleted before (`/v1/agents/former`).

## [0.1.7] - 2026-11-24

### Added

- A download button next to every file an agent shares in the chat, HTML
  pages included (they open in the browser when clicked, so there was no way
  to save them). It saves through your browser, as the file viewer does.
- Pins: a pin button on every reply and shared file, and a pin button next to
  Settings that lists pinned agents, replies and files. Click a reply to jump
  to it in its chat (it flashes), or a file to open it; rename pins, drag to
  reorder, unpin. Pins live in the daemon (`/v1/pins`); agents keep their own
  pin (top of the sidebar). The sidebar header's buttons got a little
  narrower so the name still fits.

### Fixed

- Agents learn of a rename: the next turn of every agent that knew the old
  name starts with a note ("@scout is now @scout-x"), the renamed agent hears
  its new name, and its chat shows "Renamed from @scout to @scout-x".
- Old names from renames before 0.1.6, which were not recorded, are found at
  start in the history (the names agents sent messages under and were created
  with), so `@old-name` reaches the renamed agent again and agents are told
  its new name. Text already sent keeps the old name as plain text.

## [0.1.6] - 2026-11-24

### Added

- Traces: a reply's steps (in its footer, by the reaction button) open its
  turn on a timeline: model calls (from the proxy, now tagged with their turn,
  or for Claude Code from its own stream) and tool calls with how long each
  took, the slowest one, failures, counts and a search
  (`GET /v1/agents/{id}/turns/{turn_id}/trace`). Computer steps name their
  command or file. New migration: v20 (`usage.turn_id`, `usage.at_ms`).
- Settings → Traces: each finished turn's trace goes to Phoenix, Langfuse or
  any OpenTelemetry backend over OTLP/HTTP (protobuf, OpenInference and GenAI
  attributes), with presets, keys in the keychain and the last export's
  status. Off by default; tool inputs, tool output and replies only with
  **Include content** (`/v1/otel`, `/v1/otel/secret`). Guide: Traces.
- Settings → Claude Code: hooks and plugins for agents on Claude Code (your
  own login). Hooks are commands that run on this computer before or after a
  tool call, when a turn or session starts or ends; installed plugins can be
  switched on (their hooks run; their MCP servers go through Connectors), and
  a Subagents switch turns on Claude Code's own subagents (`Task`), which get
  only ferrobot's tools. ferrobot passes only these (`--settings`,
  `--plugin-dir`); your own Claude Code settings stay out, and agents cannot
  change them (`/v1/claude-code/settings`, `/v1/claude-code/plugins`).
- Memory in an Obsidian vault: in Settings → Global memory, pick your vault's
  folder and every memory (agents' own and global) becomes a Markdown note
  under `ferrobot/` that you can read and edit in Obsidian; stored memories
  are copied in (`/v1/memory-vault`).
- Local MCP servers: a connector can be a command (for example an `npx` server)
  that ferrobot starts on this computer when it starts, without a shell and
  with a cleared environment; its token goes in as the environment variable you
  name. Agents can propose one with `add_connector` (`command`); the card shows
  the exact command and Auto mode never skips it. New migration: v22
  (`connectors.command`, `connectors.token_env`).
- Compact now: in the context popover, Claude Code agents can compact their
  conversation (`POST /v1/agents/{id}/compact`). The daemon runs `claude`'s
  own `/compact` on the agent's session, with no tools and none of your
  settings; message text can still never run a slash command.
- Claude Code calls show on the Usage page: each model call `claude` reports is
  a usage row (provider kind `claude_code`) with its tokens and a cost
  estimated at Anthropic API prices; your subscription covers them.
- Call volume: a speaker button in the call bar opens a small slider for how
  loud the agents speak (0 mutes them); this computer remembers it.
- Update notice: the sidebar corner says when a new release is out (desktop
  app).

### Changed

- Calls with several agents: an agent without a voice of its own speaks with an
  `ElevenLabs` voice from your account that no one else in the call uses (by
  its place in the call); the host keeps the default.
- Settings → Voice is one flow in the new card look: pick the provider, paste
  its key right there, and your voices load at once. Every change saves by
  itself (no Save button); switching providers asks first when it would clear
  your voice picks. The chat's voice popover got the same look.
- Settings → Connectors: your connectors are cards with a tile, their status
  (connected, needs sign-in, needs a token, failed), the agents that use them
  and the next step (**Sign in**, **Add its token in Vault**, which opens
  Vault at that token, **Check again**). The catalog is grouped (Work & notes,
  Code & cloud, Data & payments, Docs & search, Mail & automation) with a
  search, and **Add a custom connector** opens a dialog.
- Usage: plan limits are labelled bars ("5-hour window", "Weekly") with the
  percentage used and the reset time, plus loading and error states with
  **Try again**. Claude Code costs are noted as estimates at API prices,
  covered by your subscription.
- `claude` (Claude Code agents) no longer gets the daemon's `FERROBOT_*` and
  `AWS_*` variables, so hooks and plugins never see the operator token or
  storage keys.

### Fixed

- A renamed agent can still be reached by its old name: agents that write
  `@old-name` (or send to it) reach it, until another agent takes that name.
  New migration: v21 (`agent_aliases`).
- The chat's voice popover stayed open on top of dialogs such as Edit agent;
  it now closes when a dialog opens, and dialogs always sit above popovers.

## [0.1.5] - 2026-11-23

### Fixed

- A message an agent was already working on still showed as "queued" with
  **Send now**, which would have stopped that very turn: the daemon now tells
  the app when a turn takes a message.

## [0.1.4] - 2026-11-23

### Added

- Call bar: the speaking speed (ElevenLabs; click steps 0.7×–1.2×, the same
  speed setting as in Settings) and push-to-talk, a toggle with a hold-to-talk
  button and Space, remembered on this computer.

- Agent tags, a model switch in the chat header and a context meter. Up to five
  tags per agent show next to its name (`tags` on agents, migration v18). The
  chat header's model chip switches the model (the agent's computer restarts).
  A ring by the message box shows how full the agent's context is
  (`GET /v1/agents/{id}/context`, from its newest model call; for Claude Code
  from the token counts `claude` reports in its stream) and offers New chat (`POST /v1/agents/{id}/new-session`): the
  agent's next turn starts a fresh model session (`new_session` on the runner's
  `turn` frame; older runners ignore it).

- Risky steps ask first: a rule-based classifier checks every shell command
  (all drivers) and connector tool call. Risky ones (deleting a folder,
  `git push`, sending data out, connector tools that send or change things)
  wait for an Approve/Decline card unless Auto mode is on; dangerous ones
  (deleting `/` or home, formatting a disk, piping a download into a shell)
  are always refused.
- Settings → Appearance: theme, accent color (8 swatches, readable in light
  and dark mode), your bubbles (solid, soft or plain), chat background
  (default, tinted or plain) and text size, saved on this computer.
- Keyboard shortcuts (⌘ on macOS, Ctrl elsewhere): ⌘K goes to an agent or a
  settings page, ⌘N, ⌘,, ⌘⇧U, ⌘I, ⌘B, ⌘1–9, Esc and ⌘/ for the list;
  Settings → Keyboard lists them all.
- Plan limits: with a Claude Code provider or a Codex provider signed in with
  ChatGPT, the Usage header shows rings for the 5-hour and weekly windows,
  with the reset time on hover (`GET /v1/limits`). Read from the host's own
  `claude` (`/usage`, no model call) and `codex app-server`; never the
  account.
- Richer chat: ```mermaid blocks draw as diagrams and ```html blocks as a
  sandboxed live preview with their styles and scripts, served by the daemon
  like shared pages (`POST /v1/previews`; Preview/Code, Copy, Expand); shared
  .html and .pdf files preview under their card; cleaner tables; a "New" line
  where unread turns start; mail with several agents folds into one
  "N messages with K agents" line.
- Group chats: a named room of two or more agents (`/v1/groups`). Write once
  and the members answer one at a time by the call-room rules; calling the
  group makes it the call's room. Rename, change members or delete it from
  the group's header. New migration: `rooms.name`.
- In a group chat, `@` opens a picker of its members; the mention becomes a
  chip and only that agent answers. A line shows who is writing, and agent
  names take their avatar's colour.
- You can react to an agent's message with the smiley button; the agent is
  told which reply got which emoji.
- Each chat keeps its unsent draft when you switch to another chat or to
  Settings.
- Settings groups its pages under categories, with Appearance first.
- Files, reactions and subagents in the chat: attach files with the
  paperclip, drag and drop or paste (`POST /v1/agents/{id}/uploads` puts them
  in the agent's `uploads/` folder, at most 25 MB each); agents react to your
  messages with one emoji (`react` tool, `reaction` event); OpenAI-compatible
  agents get a `subagent` tool that runs tasks in parallel with the same tools.
- Send now: ⌘↵ (Ctrl+Enter) sends what you typed ahead of a running turn,
  and queued messages get a **Send now** link. The daemon stops the turn only
  when the agent's runner cannot take messages mid-turn (`now` on
  `POST /v1/agents/{id}/messages`); listed under Settings → Keyboard.

### Changed

- An agent's `add_connector` card no longer asks for the token: approving it
  adds the connector and gives it to the agent, and you put its token in
  Settings → Vault. No card asks for a key.
- Calmer, clearer desktop UI. Avatars show trouble and an open question card;
  the agent list shows what an agent is doing or its last reply with the time
  (`waiting` and `last_reply` on agents); finished tool runs fold into one
  "N steps · 40 s" line that opens Activities, with a short live trail while
  the agent works; a failed turn with no undelivered message leaves one quiet
  line; Activities lead with plain words, grouped by turn; the Computer tab
  starts with a plain summary; notices get icons; new items rise in; the middle
  view is a raised panel with fewer lines and stronger dark-mode layers; Edit
  moves out of the chat header (it stays in the Profile tab).
- The README demo records in dark mode.
- A clearer Usage page: the range's total cost up front, providers with their
  share, daily cost stacked by provider, a token totals row, and a breakdown
  with Model, Agent and Day tabs.
- The voice call moves from the sidebar to a bar at the top of the window, so
  it stays in view on every page: every agent in the call, a microphone level
  meter, the call's length, and Open chat, Mute and Hang up.

### Fixed

- Calls whose agents were all deleted no longer show as empty "Call" rows.

## [0.1.3] - 2026-11-23

### Added

- Claude Code (your own login), opt-in: a provider kind that runs the daemon
  computer's own, unmodified `claude` CLI, signed in with your own Claude
  subscription through Anthropic's flow. ferrobot never reads, stores or
  relays that login. `claude` runs on the host with its built-in tools off and
  none of your settings; the agent's computer is reached through ferrobot's
  `bash`, `read_file` and `write_file` MCP tools. Settings shows whether
  `claude` is installed and logged in (`GET /v1/claude-code`); Usage marks
  these agents as not tracked. All agents share your seat's limits.

## [0.1.2] - 2026-11-23

### Fixed

- First run with a Codex provider shows the ChatGPT sign-in once, in Ferro's
  line, instead of twice; the not-installed message is shorter and no longer
  sends you to Vault next to the key field.

## [0.1.1] - 2026-11-23

### Added

- Every model provider kind links to where its key is created or how it is
  set up: under the kind when adding a provider, and next to a missing key in
  Vault.

### Fixed

- First run with a Codex provider: Ferro no longer wakes on Codex before it
  can think. Without a key it asks for an OpenAI API key or a ChatGPT sign-in,
  and links the Codex install when Codex is missing on the computer.
- The daemon finds Codex where its installers and npm put it, even when the
  app was started from the Dock or the Start menu with a short PATH; on
  Windows it also runs npm's `codex.cmd`.
- An agent held for a ChatGPT sign-in links **Sign in with ChatGPT** instead
  of Vault.
- Dictation says right away when the voice provider has no key, instead of
  after you stop talking.
- A message that was not delivered shows why under it: the model provider's
  answer in plain words, e.g. "The model provider answered 429 (rate limit or
  quota reached): …". Google's errors are read too (they came through as raw
  JSON), and the daemon log notes each error status for Diagnostics.

## [0.1.0] - 2026-11-22

First public release.

### Added

- First run (desktop): with no agents, Ferro walks you through Docker and a
  model provider with its key, then wakes up as your main agent (`ferro`,
  pinned): it takes tasks and builds a team of agents when a job needs one.
  **Skip** sets up alone.
- Guides under Settings: the wiki's user pages (`docs/wiki`), bundled into the
  app. New pages on connectors and OAuth (with a Gmail example), CLIs, tools
  and permissions, routines and memory, voice and calls, and troubleshooting.
- A model that can't use tools (OpenRouter's "No endpoints found that support
  tool use", Ollama's "does not support tools") no longer fails the agent's
  messages: they wait, the agent shows **Model can't use tools**, and one card
  offers to run it without tools (`tools_unsupported` on the agent view).
- The agent sidebar collapses into a narrow rail of avatars (pinned agents
  first, starred), with usage, settings and new agent at the bottom and a call
  indicator while a call runs.
- Diagnostics under Settings: versions, Docker status, the runner image,
  counts, the data folder and the daemon's latest log lines, with **Copy
  diagnostics** for bug reports (`GET /v1/diagnostics`, `/v1/diagnostics/log`;
  credentials in log lines are redacted).
- The agent dialog's tools list is collapsed behind a summary such as
  "7 of 9 tools".
- Gmail (Google's official MCP server) in the connector catalog. A server
  that needs your own OAuth app asks for its client ID and shows **needs your
  OAuth app** or **needs sign-in** until it is set up; the guide also shows
  Gmail through Zapier, without a Google app.
- Agents change the tools and connectors of agents they created
  (`set_agent_tools`): at most their own, and more tools need your approval
  unless Auto mode is on.
- Agents read the user guides (`list_guides`, `read_guide`), so Ferro can walk
  you through a setting.
- Daemon (`ferrobotd`) with a versioned HTTP/WebSocket API (`/v1`), operator
  token on every route, OpenAPI spec and JSON Schemas in `protocol/`.
- One sandboxed computer per agent: Docker (default), local processes, and a
  Firecracker backend that is written but has never booted (needs KVM).
- Sleep levels: warm (pause), cold (stop) and archived (encrypted archive in
  object storage, restored on wake); snapshots and restore for Docker.
- Agents talk through a mailbox with retries, `@name` mentions, question cards
  for the operator, and `create_agent` behind an Approve/Decline card.
- Auto mode (Settings, Agents): agents create teammates without an approval
  card and the chat notes it; the agent limit still applies.
- CLIs (Settings, CLIs; Docker): keyless Debian packages such as jq, pandoc or
  ffmpeg built into one shared sandbox image; agents get it on their next wake.
- Memory per agent and a global memory, routines (cron with time zones),
  shared files and HTML pages behind signed, expiring links.
- Model providers: Anthropic, OpenAI, Gemini, Amazon Bedrock, Google Vertex
  AI, OpenRouter, Ollama, any OpenAI-compatible endpoint, OpenAI Codex and
  Gemini CLI. Keys stay in the OS keychain; sandboxes reach models only
  through the daemon's proxy.
- Runner drivers: Claude Agent SDK, OpenAI-compatible loop, Codex
  app-server, ACP (Gemini CLI) and a mock driver for demos and tests.
- Connectors: remote MCP servers lent to assigned agents, with OAuth sign-in.
- Delegated tasks between agents: `assign_task` and `list_tasks`, an
  automatic report back when a delegate's turn ends and one reminder; mail
  from an agent wakes a sleeping one; new agents greet the operator first.
- Voice: a hands-free call with an agent (replies spoken, your speech
  transcribed live) and dictation in the message box, through ElevenLabs or
  OpenRouter with keys in the keychain; agents can bring teammates into a
  call (`invite_to_call`, at most four agents).
- Model picker: each provider's model list (or suggestions) in a dropdown,
  with a custom id when the list lacks one.
- Agent list: pin, reorder by drag and drop, delete by right-click.
- OpenRouter: prompt caching for Claude models and sticky routing per agent.
- Usage tab: model calls, tokens and estimated cost per provider, model and
  agent, from the model proxy; prices in `config/pricing.toml` with overrides
  in Settings; CSV export.
- Desktop app (Tauri) for macOS (universal .dmg) that starts the daemon itself
  and says so when Docker is missing, and a Windows installer (x64, first
  release, little testing).
- Runner image published as `ghcr.io/byquexo/ferrobot-runner`.

### Security

- Encrypted archives (AES-256-GCM), redacted secrets in `Debug`, model proxy
  allowlist per API family, no redirects, header allowlists both ways, agent
  tokens blanked in committed images.

[Unreleased]: https://github.com/byQuexo/ferrobot/compare/v0.1.14...HEAD
[0.1.14]: https://github.com/byQuexo/ferrobot/compare/v0.1.13...v0.1.14
[0.1.13]: https://github.com/byQuexo/ferrobot/compare/v0.1.12...v0.1.13
[0.1.12]: https://github.com/byQuexo/ferrobot/compare/v0.1.11...v0.1.12
[0.1.11]: https://github.com/byQuexo/ferrobot/compare/v0.1.10...v0.1.11
[0.1.10]: https://github.com/byQuexo/ferrobot/compare/v0.1.9...v0.1.10
[0.1.9]: https://github.com/byQuexo/ferrobot/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/byQuexo/ferrobot/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/byQuexo/ferrobot/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/byQuexo/ferrobot/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/byQuexo/ferrobot/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/byQuexo/ferrobot/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/byQuexo/ferrobot/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/byQuexo/ferrobot/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/byQuexo/ferrobot/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/byQuexo/ferrobot/releases/tag/v0.1.0
