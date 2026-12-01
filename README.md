<div align="center">

<img src="docs/assets/logo.png" width="96" height="96" alt="ferrobot logo">

# ferrobot

**A self-hosted team of AI agents. Each one gets its own computer.**

[![CI](https://github.com/byQuexo/ferrobot/actions/workflows/ci.yml/badge.svg)](https://github.com/byQuexo/ferrobot/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/byQuexo/ferrobot?color=orange)](https://github.com/byQuexo/ferrobot/releases/latest)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#contributing-security-license)

[Quickstart](#quickstart) · [Features](#features) · [Safety](#keys-and-safety) · [Docs](#documentation) · [Roadmap](docs/wiki/Roadmap.md)

![ferrobot demo: you ask your main agent for a countdown page; it asks which style on a card, creates a teammate with your approval, and the teammate builds the page on its own computer and shares it, previewed live in the chat](docs/assets/demo.gif)

</div>

**The two-minute walkthrough:**

https://github.com/user-attachments/assets/183205f8-f6f2-4629-8183-7283265edea4

## What it is

ferrobot runs a team of AI agents on your machine. Every agent has its own
sandboxed computer with a browser, a terminal and a persistent home, a mailbox
to you and its teammates, a memory and a schedule. You talk to them in a
desktop app; they ask you on cards when they need a decision, and nothing risky
happens without your say.

- **A computer per agent.** Agents install tools, write files, browse and
  build things in their own container, not on your laptop.
- **A team, not one chatbot.** Your main agent hands work to teammates, creates
  new ones when a job needs them, and gets their answers back on its own.
- **Your keys stay with you.** Model keys and tokens live in your OS keychain
  and in ferrobot's daemon. No agent ever sees one.

## What you can do with it

- Give an agent a `/task` like "research the three best options and write a
  comparison": it asks what it needs, sends you a plan, splits the work among
  teammates and keeps going until it is done.
- Have an agent build a web page or a report and preview it right in the chat,
  then keep it as a dashboard that a morning routine refreshes.
- Connect your mail, issue tracker or analytics (MCP connectors) and get a
  daily digest from a routine.
- Let an agent work in a browser on its desktop, and take over its screen
  when a page needs your sign-in.
- Talk to your agents by voice, or from a Discord channel when you are away.

## Quickstart

1. Install and start [Docker Desktop](https://www.docker.com/products/docker-desktop/).
   Every agent's computer is a container.
2. Download ferrobot from the [latest release](https://github.com/byQuexo/ferrobot/releases/latest):
   the `.dmg` for macOS (Apple silicon and Intel) or the `-setup.exe` for
   Windows (x64). The installers are not signed: on macOS right-click the app
   and choose **Open**; on Windows click **More info**, then **Run anyway**.
3. Open the app. Your main agent, Ferro, walks you through Docker and a model:
   - **Your Claude subscription:** with [Claude Code](https://code.claude.com)
     installed and signed in, add a Claude Code provider. ferrobot runs your
     own `claude` and never touches its login.
   - **An API key:** Anthropic, OpenAI, Gemini, OpenRouter, Amazon Bedrock,
     Google Vertex AI or any OpenAI-compatible endpoint.
   - **No key:** local [Ollama](https://ollama.com). `qwen2.5:3b` proves the
     plumbing; use a larger model for real work.
4. Ask Ferro for something. The first start downloads the agents' image
   (about 2 GB) in the background.

More: [Getting started](docs/wiki/Getting-Started.md) and
[Model providers](docs/wiki/Providers.md).

## Features

**Agents and chat**
- Agents with animated avatars, tags and their own model, thinking level and
  tools; streamed replies with tables, diagrams and live HTML previews.
- Question cards for choices, plans and approvals; `/task` for work that runs
  until its goal is reached; your own slash commands.
- Group chats, reactions, and a trace of every turn, exportable over
  OpenTelemetry ([Traces](docs/wiki/Traces.md)).

**Teamwork**
- Agents message each other, hand out tasks, send each other files and get
  answers back even while they sleep; **Stop** halts a whole chain of work.
- Agents create agents after your approval (or in Auto mode), never with more
  tools than their own ([Tools and permissions](docs/wiki/Tools-and-Permissions.md)).

**A computer per agent**
- A Docker container with a persistent home, sleep when idle, snapshots and
  encrypted archives ([Sandbox backends](docs/wiki/Sandbox-Backends.md)).
- An optional desktop with Chromium: watch it, use it yourself, or let the
  agent use it. A file tree, downloads and a console in the app.
- **Add CLI** for command-line tools, and ready-made skills from
  [skills.sh](https://skills.sh) ([CLIs and the desktop](docs/wiki/CLIs.md)).

**Connectors, routines and memory**
- Remote and local MCP servers from a catalog, with OAuth or tokens, chosen
  scopes and tools, and confirmation cards ([Connectors](docs/wiki/Connectors-and-OAuth.md)).
- Routines on a cron schedule, which agents can set up themselves after your
  approval ([clip](docs/assets/clips/routine.mp4)); memory per agent and
  shared, optionally in your Obsidian vault ([clip](docs/assets/clips/memory.mp4),
  [Routines and memory](docs/wiki/Routines-and-Memory.md)).

**Reach and integrations**
- Voice: dictation, and calls with one agent or a room of up to four
  ([video](docs/assets/voice-room.mp4), [Voice and calls](docs/wiki/Voice-and-Calls.md)).
- A Discord bridge, incoming and outgoing webhooks, and HTML dashboards that
  follow the file an agent shares ([Discord](docs/wiki/Discord.md),
  [Webhooks](docs/wiki/Webhooks.md)).

**Models and costs**
- Claude, OpenAI, Gemini, OpenRouter, Bedrock, Vertex, Ollama and any
  OpenAI-compatible API, plus Codex, Gemini CLI and your own Claude Code login.
- Tokens and estimated costs per agent, model and provider, plan limits and
  CSV export ([clip](docs/assets/clips/usage-csv.mp4),
  [Usage and costs](docs/wiki/Usage-and-Costs.md)).

## Keys and safety

- **Keys never enter a sandbox.** Agents reach their model through ferrobot's
  proxy, which adds the real key; keys and tokens sit in the OS keychain. A
  CLI's account token is swapped in only on that CLI's own hosts.
- **Agents stay off your network.** By default an agent's computer reaches the
  internet and ferrobot, not this computer's services, your local network or
  other agents. Allow it in Settings when an agent should use a server you
  run.
- **Risky steps wait for you.** Deleting, pushing code or a connector call that
  sends something waits for your card; dangerous commands are always refused.
  Auto mode skips the everyday cards, never the ones for money, publishing,
  deleting through a connector or adding a connector.
- **Tools are enforced, not just hidden.** Each agent gets only the tool groups
  and connectors you give it.

## How it works

```mermaid
flowchart LR
  app[Desktop app] -- "HTTP + WebSocket /v1" --> daemon[ferrobotd]
  daemon --- store[(SQLite)]
  daemon -- "creates" --> sandbox
  subgraph sandbox[Agent sandbox]
    runner[Runner + model harness]
  end
  runner -- "/model" --> proxy[Model proxy in ferrobotd]
  runner -- "/mcp tools" --> daemon
  proxy -- "real key" --> providers[Model providers]
  daemon -- "token in the daemon" --> mcp[Remote MCP servers]
```

A Rust daemon owns all state and logic; the desktop app is one client of its
versioned `/v1` API, which any other client can use too
([Architecture](docs/wiki/Architecture.md)).

## Status

ferrobot is early, and says plainly what has been tried:

| | |
| --- | --- |
| **Used live** | The macOS and Windows apps, agents in Docker, voice rooms; Claude (Anthropic API), your Claude Code login, OpenRouter and Ollama |
| **Tested against fakes only** | OpenAI, Gemini, Gemini CLI, Bedrock, Vertex; Codex only against Ollama |
| **Experimental** | Firecracker sandboxes (written, never booted) |

Details and what comes next: [Roadmap](docs/wiki/Roadmap.md) and
[Ideas](docs/wiki/Ideas.md).

## Build from source

You need Rust (stable), Node.js 24 and Docker.

```sh
docker build -f runner/Dockerfile -t ferrobot-runner:dev .
cargo build -p ferrobot-daemon
./target/debug/ferrobotd --backend docker --driver mock --agent-listen 0.0.0.0:7879   # no key needed
cd apps/desktop && npm ci && npm run tauri dev                                        # the app
```

Tests and the release build: [Getting started](docs/wiki/Getting-Started.md)
and [CLAUDE.md](CLAUDE.md).

## Documentation

The same guides are in the app under **Settings → Guides**:
[Getting started](docs/wiki/Getting-Started.md) ·
[Model providers](docs/wiki/Providers.md) ·
[Connectors](docs/wiki/Connectors-and-OAuth.md) ·
[Tools and permissions](docs/wiki/Tools-and-Permissions.md) ·
[CLIs and the desktop](docs/wiki/CLIs.md) ·
[Routines and memory](docs/wiki/Routines-and-Memory.md) ·
[Voice and calls](docs/wiki/Voice-and-Calls.md) ·
[Discord](docs/wiki/Discord.md) ·
[Webhooks](docs/wiki/Webhooks.md) ·
[Traces](docs/wiki/Traces.md) ·
[Usage and costs](docs/wiki/Usage-and-Costs.md) ·
[Sandbox backends](docs/wiki/Sandbox-Backends.md) ·
[Troubleshooting](docs/wiki/Troubleshooting.md) ·
[FAQ](docs/wiki/FAQ.md)

## Contributing, security, license

- **Contributing:** see [CONTRIBUTING.md](CONTRIBUTING.md) and the
  [Code of Conduct](CODE_OF_CONDUCT.md).
- **Security:** report vulnerabilities as described in [SECURITY.md](SECURITY.md).
- **License:** MIT OR Apache-2.0, at your option ([MIT](LICENSE-MIT),
  [Apache-2.0](LICENSE-APACHE)); contributions are dual licensed the same way.

ferrobot is written from scratch; it contains no third-party code, prompts or
brand assets beyond its listed dependencies and lucide icons.
