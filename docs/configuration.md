# Configuration

Most settings are editable in **Settings** and saved as soon as they change. Settings has two parts: **Workspace** (the workspace of the window: its name, folders, bots, granted tools and MCP servers with their defaults, Delete) and **Launchpad** (shared by every workspace). On a laptop, opening Settings keeps the sidebar and shows the list of Settings pages in a second column next to it, like the agent and chat lists. The search field at the top of that list finds a page by its name or a keyword. Settings that apply to the whole daemon are written to `config.toml`. Settings that apply to one device (zoom, theme, layout) stay in that browser.

## Files and folders

| | Home | Runner | Development Home / runner (`LAUNCHPAD_ENV=dev`) |
| --- | --- | --- | --- |
| Port | `127.0.0.1:7317` | `127.0.0.1:7320` | `7318` / `7321` |
| Configuration | `~/.config/launchpad/config.toml` | `~/.config/launchpad-runner/config.toml` | `~/.config/launchpad-dev/`, `~/.config/launchpad-runner-dev/` |
| Data | `~/.local/share/launchpad/` | `~/.local/share/launchpad-runner/` | `~/.local/share/launchpad-dev/`, `~/.local/share/launchpad-runner-dev/` |

Home's data folder contains:

- `state.db`: your data (sessions, events, drafts, Local PRs, suggestions, devices, the vault). Home backs it up when `[home] backup` is set. Launchpad stores no GitHub responses: it reads GitHub when a feature needs the answer.
- `uploads/`: files attached to prompts, drafts, scheduled launches and routines.
- `git/`: the Home Git mirrors. `blobs/`: plain-folder, knowledge base and handoff files, by hash.

A runner's data folder holds copies and work in progress: task worktrees in `worktrees/<id>/`, cloned from `repos/<folder id>/`; plain and temporary folders; each session's harness home in `sessions/<id>/`; and `attachments/<session id>/`.

## Environment variables

| Variable | Effect |
| --- | --- |
| `LAUNCHPAD_ENV=dev` | Use the development port, configuration and data folders |
| `LAUNCHPAD_PORT` | Use another port (for an isolated second daemon, together with another `HOME`) |
| `LAUNCHPAD_TOKEN` | Credential for the CLI (defaults to the daemon's token file) |
| `LAUNCHPAD_ROLE=runner` | Point CLI commands at the runner's folders and port |
| `LAUNCHPAD_HOME_BACKUP` | Home: the backup to restore on a first boot, before `config.toml` exists |
| `LAUNCHPAD_FOLIO_SHARE_DIR` | Home: write each [shared folio snapshot](folios.md#share-a-snapshot) to this folder (`<dir>/<owner>/folio-<slug>/`) instead of a Hugging Face Space. For checks; nothing reaches the Hub |

## config.toml

The file is created on first start. Missing keys use these defaults:

```toml
presets = []                        # your own prompt instructions, managed in Settings → Presets

[server]
bind = "127.0.0.1"                  # local listener (browsers, CLI)
auto_tailnet = true                 # also listen on a discovered Tailscale IP
# public_origin = "https://launchpad.example.com"  # see remote-access.md; restart after changes

[worktrees]
keep = 15                           # clean task worktrees of idle agents kept on each runner (0: keep all); Home sends it to runners

[home]
backup = ""                         # Home only: hf://buckets/<you>/launchpad or a folder; empty: no backup
git_name = ""                       # Home only: the author of agents' commits on every runner
git_email = ""
time_zone = ""                      # IANA zone (Europe/Paris) of routines saved without a browser and of the 08:00 channel digests; empty: the server's (UTC on a Space)

[home.recall]
include_archived = false            # also index archived sessions (off: archiving hides a session from recall)
hidden = []                         # session IDs never returned, and left out by the next rebuild

[runner]
boundary = "jail"                   # runner only: jail (bubblewrap), or vm inside a dedicated Local VM, where agents may use Docker
```

Exit routes are `[[egress]]` entries of Home's `config.toml` (`name`, `github_org` or `urls`, `via`), edited in Settings → Home and runners → Exit routes; see [Exit routes](exit-routes.md). Agents cannot change them.

Logins, tokens and tools live in Home's database, never in `config.toml`: edit them in Settings → Profiles → Logins, Settings → Tools and Settings → GitHub (Git identity). A profile's `login` names a harness login of Home's vault (default: the harness's default login, the first one by name, then by ID; agents and quota readings use the same one).

Each `[[presets]]` entry has `id`, `label`, `text` and two independent availability flags: `bots` (defaults to `false`) and `agent` (defaults to `true`). Enable either or both in Settings → Presets. Agent availability covers the composer, steering and Send later. Presets are Home's: a runner reads them from Home when it starts an agent, so a launch that names presets fails visibly while Home cannot answer.

A bot with admin access to the Launchpad CLI can change a few shared settings when you ask it in chat: presets, the number of worktrees kept, and a profile's default model and effort (`launchpad profile set <profile-id> --model <id> --effort <level>`; an empty value goes back to the harness's default). Profiles are shared by every workspace, so the change applies to new sessions everywhere, and bot threads that use the profile's defaults continue in a new thread at their next message. The model must be one the harness lists and the effort one the model offers. Each change shows in the chat as a receipt on the turn's steps line; open the steps line to see the value before and after. Every other setting stays yours, including a profile's environment, login, billing, cost and spending limits and model list.

The daemon watches the file and applies most changes live. Changes to `[server]` need a daemon restart. Unknown keys are ignored, so a file with keys Launchpad no longer uses (such as `[github] poll_interval_seconds`) still loads.

### Profiles

Profiles are `[[profiles]]` entries. Settings → Profiles edits them; templates fill in the usual values.

```toml
[[profiles]]
id = "claude-max"
name = "Claude · Max"
harness = "claude"                  # claude, codex or opencode
billing = "subscription"            # or pay_as_you_go
model = "opus"

[[profiles]]
id = "claude-work"
name = "Claude · Work account"
harness = "claude"
billing = "subscription"
login = "<vault login id>"          # a second subscription login in Home's vault

[[profiles]]
id = "claude-hf"
name = "Claude · Hugging Face"
harness = "claude"
billing = "pay_as_you_go"
models_url = "https://router.huggingface.co/v1/models"
spend_limits = [{ usd = 20, hours = 24 }]
env = { ANTHROPIC_BASE_URL = "https://router.huggingface.co", ANTHROPIC_AUTH_TOKEN = "${HF_TOKEN}" }
```

Values can use `~/`, `${NAME}` (from your login shell) and `${LAUNCHPAD_MODEL}` (the session's model). On Unix, the file is saved with mode 0600.

`models_url` gives the profile its own model list (an OpenAI-style `/v1/models` endpoint). The composer and a session's model menu then show only that list, with no effort choices, and Home refuses the harness's own models for the profile's sessions, except the profile's `model`.

## CLI

The `launchpad` binary is the daemon and the CLI. Select the daemon with `LAUNCHPAD_ENV`.

| Command | Purpose |
| --- | --- |
| `launchpad daemon [--role runner]` | Run Home (the default: records, no agents; it relays terminals to runners), or a runner, which runs agents in its own folders (`~/.local/share/launchpad-runner`, `~/.config/launchpad-runner`). Runners run only on Linux. `--role home` is accepted; there is no role that does both |
| `launchpad connect <Home address> [--name <name>]` | Pair this machine as a runner of a Home (Linux only): prints a code to approve in Home's Settings → Home and runners |
| `launchpad status` | Print the daemon status as JSON |
| `launchpad url` | Print a link that signs a browser in (not on Burst or Local VM runners, which keep no token on disk) |
| `launchpad pair` | Print a five-minute pairing link and QR code |
| `launchpad pr create\|update\|show\|list` | Manage Local PRs (used by agents; an agent updates only its own) |
| `launchpad suggest comment\|review\|action` | Save an agent-written comment, review or action-only suggestion; posts it at once only with `--post`, when the owner asked in the session or another bot carried on the owner's request for that operation on that item (not with `--merge` or `--run-ci`; `--close` and `--duplicate-of` only when an owner's message names the item, in the session or upstream; [Direct writes](github.md#direct-writes-on-your-request)). Actions the owner's Post also runs: `--close [completed\|not-planned]`, `--duplicate-of <n>`, `--reopen`, `--request-reviewers <logins>`, `--ready-for-review`, `--convert-to-draft`, `--update-branch`; `--merge`, `--run-ci` on a review ([GitHub](github.md)) |
| `launchpad pr publish --head <commit> [--ready]`, `launchpad pr push-to --repo <owner/repo> --number <n> --head <commit>` | An agent publishes its own Local PR, or pushes its own `lp/` branch to an existing pull request (fast-forward only), when the owner asked in the session (a bot also publishes drafts when its BOT.md says so) ([Direct writes](github.md#direct-writes-on-your-request)) |
| `launchpad bot instructions [--file BOT.md]` | A bot replaces its own BOT.md, at any access level; recorded in the activity list with Undo ([Bots](bots.md#bot-file-cards)) |
| `launchpad ci approve --repo <owner/repo> --number <n> --head <commit>` | An agent approves a pull request's GitHub Actions runs that wait for a maintainer, at that head, without the owner's click; Home refuses a moved head and CI configuration changes, and records a private note ([CI approval by agents](github.md#ci-approval-by-agents)) |
| `launchpad note` | Add a private note to an issue's or pull request's timeline (each run adds one; `--suggest-file` attaches a suggested comment, the action flags of `suggest` add what the owner's Post also does, or an action-only suggestion without `--suggest-file`, `--reply-to-note` answers a note); never posted, shown inside GitHub's timeline by the Chrome extension; prints the note with its `url` |
| `launchpad notes --repo <owner/repo> --number <n>` | List an item's private notes in the session's workspace, each with its `url`: a note links to another note with it |
| `launchpad conversation read [--since <id>] [--limit 50]` | In a bot's thread: list the messages of the conversation it shares with other bots, oldest first, as JSON ([Conversations of several bots](bots.md#conversations-of-several-bots)) |
| `launchpad work finish\|add-project` | Request a worktree merge (when the launch chose Merge, or the folder's own When done for a folder the agent added) or open a Local PR, or add another Git folder of the workspace to a task (used by agents) |
| `launchpad trace <session> [--through <seq>]` | Print the stored trace of a session |
| `launchpad folders\|sessions\|profiles\|presets\|schedules\|proposals list` | Read Launchpad state as JSON (an agent reads only its own workspace) |
| `launchpad egress list` | List the [exit routes](exit-routes.md) as JSON, with whether each exit runner is online (shared by every workspace) |
| `launchpad channel list\|read\|post`, `launchpad dm <bot>` | Bot channels for bots: list the workspace's channels and the bot's DMs, read messages, post in a channel or a DM ([Commands for bots](channels.md#cli-commands-for-bots)). `launchpad channel join <name>` files a card that asks you to add the bot. `launchpad channel create\|edit\|add-member\|set-mode\|remove-member` need admin access |
| `launchpad folio …` | [Folios](folios.md#for-agents-the-cli): list, outline, read, check and the feedback of the workspace's folios at every access level; create, write, patch, reply, resolve, set data and name versions at propose access, as the session's own writes. `folio check --dir <folder>` checks local files offline |
| `launchpad folder create-git --name <name>` | Create a new, empty Git folder in the session's own workspace (admin access only): a Git repository on Home without a remote, whose `main` starts with one empty commit. It takes a name only: no path, URL, setup command or clone (Clone from GitHub stays yours) |
| `launchpad today` | Print what waits for the owner (the [Today](today.md) list) as JSON |
| `launchpad activity list` | List what sessions with admin access changed directly, with the values before |
| `launchpad propose launch\|message\|schedule\|cron\|status\|preset\|tool\|bot\|routine\|bot-files\|bot-instructions\|channel\|ready\|report` | Store a proposal (sessions with propose or admin access to the Launchpad CLI tool); the owner starts it, except one-time starts of a bot in auto mode. `bot-files` proposes a bot's `BOT.md` and routine files in one card (`routine` and `bot-instructions` become such cards). `channel` proposes a new bot channel ([Cards from bots](channels.md#cards-from-bots)). `ready` prepares an owner click (merge, publish, post, send, run CI, push to a pull request) |
| `launchpad api <GET\|POST\|PUT\|PATCH\|DELETE> <path> [--body-file <file.json>]` | Call Launchpad's API directly: sessions with admin access only, limited to Launchpad's own records of the session's workspace and the shared settings |

Agents receive the exact binary path and environment in their prompt. The [launchpad skill](../skills/launchpad/SKILL.md) documents these commands for them; the daemon links it into `~/.agents/skills/launchpad` at startup.
