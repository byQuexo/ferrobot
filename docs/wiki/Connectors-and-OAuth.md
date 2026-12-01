A connector is a remote MCP server whose tools you lend to agents: an issue
tracker, a docs search, your mail. The daemon is the MCP client: it signs in,
keeps the tokens in the keychain and passes each tool call on. Tokens never
enter a sandbox, and an agent only sees the connectors you give it.

## Add a connector

Open **Settings → Connectors**.

- **Your connectors**: one card each, with its status, the agents that use it
  and its next step, such as **Sign in** or **Add its token in Vault**.
- **Catalog**: popular MCP servers run by their vendors, grouped by kind and
  searchable. Click **Add** on a card. Each card says how it signs in:
  **Sign in** (OAuth), **Token** or **No sign-in**.
- **Add a custom connector**: any other server. Give it a name (lowercase
  letters, digits and dashes, at most 16 characters) and its URL. Agents see
  its tools as `name__tool`.

## Token or OAuth

- **Token connectors**: adding one from the catalog opens **Vault** at its
  token; for any other, click its key button (**Add the token of name in
  Vault**). Paste the token there; it goes to the daemon's keychain and is
  sent as a Bearer token.
- **OAuth connectors**: adding one from the catalog opens the provider's
  sign-in page in your browser; otherwise click the sign-in button on its row
  (**Sign in to name**). Sign in and allow access. The page then says "Signed in. You can
  close this tab and go back to ferrobot." The row in Settings turns to
  **connected** by itself. A sign-in waits up to 10 minutes for you.
- Nothing opened? The row shows **Open the sign-in page**. A connector that
  needs it later shows a sign-in button again (for example "sign-in expired,
  sign in again"). The sign-out button signs it out and revokes the token
  where the server allows it.

## The connection check

When you add a connector, and after a sign-in, the daemon connects to it as
an MCP client and lists its tools. The row shows the result:

- **connected · 12 tools**: it works.
- **needs sign-in**: the server wants credentials. Sign in, or add its token
  in Vault.
- **failed: ...**: unreachable, not an MCP server, or it refused the token.
  The reason is ferrobot's own text, never the server's, because a server's
  error could echo the token.
- **needs a token**: a token-only server (GitHub) without a working token.
- **not checked yet**: after a daemon restart; opening Settings checks it
  again. The refresh button (**Check name again**) checks it any time.

## Give it to an agent

Open the agent's **Edit agent** dialog. Its **Tools** list has a switch per
connector. Changes apply from the agent's next turn.

- **Local servers** (for example an `npx` server, or one that reads a folder on
  this computer such as an Obsidian vault): **Add a custom connector** → *A local
  server on this computer*, then its command. ferrobot starts it when it starts,
  without a shell and with a cleared environment; if it reads a token from the
  environment, name the variable and put the token in **Vault**. It runs with
  your rights outside the agents' sandboxes, so only add servers you trust.
- An agent can ask for a connector with its `add_connector` tool. You see a
  card with the name and URL; approve it and the connector is added and given
  to the agent. No card asks for a key: put a token in **Vault** yourself. The
  agent never sees it.
- For an OAuth connector the agent first asks you what access to give, and
  names the scopes it needs. The card shows them as **Access**, or "everything
  the server offers" when it named none, and the sign-in asks for exactly
  those. Change them later with the gear button (**Sign-in and scopes**);
  that signs the connector out, so the next sign-in asks for the new ones.
- An agent that creates another agent can give it at most its own
  connectors. See [[Tools and permissions|Tools-and-Permissions]].
- **Only some of its tools:** the list button on a connector in
  **Settings → Connectors** lists the server's tools once a check reached it.
  Agents with the connector get only the ticked ones, for example only the
  read tools of GitHub; the daemon leaves the others out of their tool list
  and refuses calls to them. For a different set per agent, add the server a
  second time under another name.
- **Deleted and added again:** a connector added under the name of one you
  deleted shows which agents had the old one, with **Give it back** (and
  **Dismiss**).
- An agent calling a connector it was not given, or a tool you turned off,
  gets an error that tells it to ask you, so it can say what to switch on.

## Confirmations

Some servers ask you to confirm a step before they do it, for example Gmail
before it reads a mail. ferrobot shows each request as a card in the agent's
chat, with the server's message: **Allow**, **Always allow** *tool* and
**Decline**. The agent's call waits for your answer, at most 5 minutes.

- **Always allow** confirms that tool of that connector from now on, for every
  agent, without a card. The connector's row lists these under **Confirmed
  without asking**; the × on one asks again. Deleting the connector, or
  changing its URL or OAuth app, forgets them.
- Auto mode never answers these cards: the server asks for you. From Discord
  you can allow once or decline, not always allow.
- Only yes/no confirmations become cards. A server that wants you to type
  something or open a link is declined.

## Own OAuth app

Most catalog servers register ferrobot as an OAuth client by themselves
(dynamic client registration). Some providers do not, for example Google,
GitHub and Slack. For those you create an OAuth app at the provider and give
ferrobot its details:

- **OAuth client ID**: from the provider.
- **Issuer**: the provider's sign-in server. Sign-ins through any other server
  are refused.
- **Scopes**: optional, space separated: what the sign-in asks for. Empty asks
  for everything the server offers. This works without an own app too.
- **Redirect URI**: add `http://127.0.0.1:7878/v1/oauth/callback` at the
  provider. The form shows the exact value for your daemon.
- **Client secret**: goes in **Vault**, never in the form.

For a new connector, tick **Use my own OAuth app** in the **Add a custom
connector** dialog. For one you already added, click its gear button (**OAuth app of
name**), fill in the fields and click **Save OAuth app**. Changing the client
ID or issuer signs the connector out and removes its client secret from Vault,
so add the secret after saving.

## Example: Gmail

Gmail's official MCP server is `https://gmailmcp.googleapis.com/mcp/v1`. It is
in Developer Preview: your Google Workspace account must be in the Google
Workspace Developer Preview Program. Its tools search and read mail, manage
labels and write drafts, and some send, reply or forward mail. For an agent
that should only draft, untick the sending tools with the connector's list
button. Gmail asks you to confirm reads: see **Confirmations** above, and use
**Always allow** for the read tools a routine needs.

No Google Cloud project, or not in the preview program? See **Example: Gmail
through Zapier** below.

Do the Google steps first: ferrobot asks for the client ID when you add Gmail,
and until you sign in its row shows **needs sign-in**, even though Google lists
Gmail's tools to anyone.

In the Google Cloud console:

1. Pick or create a Google Cloud project.
2. Enable the **Gmail API** (`gmail.googleapis.com`) and the **Gmail MCP
   API** (`gmailmcp.googleapis.com`).
3. Set up the consent screen under **Google Auth Platform → Branding** and
   **Audience**. **Internal** is only offered for projects in a Google
   Workspace organization. With a personal Google account choose
   **External**, keep it in **Testing** and add yourself as a test user,
   or Google answers "Access blocked". The `127.0.0.1` redirect needs no
   domain verification.
4. Under **Data Access**, add these scopes:
   - `https://www.googleapis.com/auth/gmail.readonly`
   - `https://www.googleapis.com/auth/gmail.compose`
   - `https://www.googleapis.com/auth/gmail.modify`
5. Create an OAuth client of type **Web application**. Add the redirect URI
   `http://127.0.0.1:7878/v1/oauth/callback` and tick **Use this client for an
   AI-powered agent**.
6. Copy the client ID and the client secret.

In ferrobot:

1. In **Settings → Connectors**, click **Add** on the **Gmail** card. The form
   opens with **Use my own OAuth app**, the issuer
   `https://accounts.google.com` and the three scopes filled in. Enter your
   client ID and click **Add connector**. Without a catalog card, use **Add
   a custom connector** with the name `gmail`, the URL above and those values.
2. On the gmail card, click **Add it in Vault** (or open **Vault**) and add
   the **OAuth client secret** of gmail. Google needs it: without it ferrobot
   does not start the sign-in.
3. Back in **Settings → Connectors**, click **Sign in to gmail** (the sign-in
   button on its row), sign in with Google and allow access. The row turns
   **connected**.
4. Give `gmail` to an agent in its **Edit agent** dialog.

Added Gmail before creating the app? Delete its row and add it again with
the client ID, then add the client secret in Vault again (deleting a connector
removes it) and click **Give it back** for the agents that had it.

A sign-in that Google refuses says why in ferrobot's words: a missing or
refused client secret, a redirect URI the app does not know, or a code that
expired.

## Example: Gmail through Zapier

Zapier's MCP server reaches Gmail with Zapier's own Google sign-in, so you need
no Google Cloud project, no OAuth app and no preview program. It can also send
mail, if you allow that action. The trade-offs: your mail passes through
Zapier, and every tool call uses Zapier tasks from your Zapier plan.

1. In **Settings → Connectors**, click **Add** on the **Zapier** card and sign
   in with your Zapier account in the browser.
2. On Zapier's MCP page (`mcp.zapier.com`), add the Gmail actions you want,
   for example finding, reading, drafting or sending email, and connect your
   Gmail account there. Zapier asks Google for access; you only allow it.
3. Back in ferrobot, check the **zapier** row again: its tool count now
   includes the Gmail actions. Their tools are named `zapier__<action>`.
4. Give `zapier` to an agent in its **Edit agent** dialog.

To change what agents may do in Gmail, add or remove actions on Zapier's MCP
page. Sending is only possible when you added a send action.

## What has been tested

Connector tokens, OAuth, the approval card and confirmations run in the daemon
and are covered by its tests against fake servers; Gmail's own confirmation
requests have not been tried with a real account yet. Not every catalog server has been
tried with a real account, and the Gmail steps follow Google's Developer
Preview, which may change. Gmail through Zapier has not been tried with a
real account yet.
