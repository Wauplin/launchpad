// The runtime-message protocol between the service worker (the only part that talks to Home) and its clients: the side
// panel and the content scripts. Clients never see a token or the device secret: they ask the worker, which adds the
// credentials. Add a request by adding an entry to `Requests` and a case to the worker's router (background/router.ts).

import type { BotThread } from "@/gen/BotThread";
import type { DiffSelection } from "@/gen/DiffSelection";
import type { ExtContext } from "@/gen/ExtContext";
import type { ExtNote } from "@/gen/ExtNote";
import type { ExtSuggestion } from "@/gen/ExtSuggestion";
import type { ItemAction } from "@/gen/ItemAction";
import type { ExtReviewChoice } from "@/gen/ExtReviewChoice";
import type { ExtRows } from "@/gen/ExtRows";
import type { ExtUnreadNotes } from "@/gen/ExtUnreadNotes";
import type { Predraft } from "@/gen/Predraft";
import type { Project } from "@/gen/Project";
import type { FileAttachment } from "@/gen/FileAttachment";
import type { GitHubRef } from "@/gen/GitHubRef";
import type { ItemNote } from "@/gen/ItemNote";
import type { NoteRecipient } from "@/gen/NoteRecipient";
import type { Session } from "@/gen/Session";
import type { SessionEventPage } from "@/gen/SessionEventPage";
import type { TodayItem } from "@/gen/TodayItem";
import type { Workspace } from "@/gen/Workspace";

/** A suggestion edit as Home's `suggestion.edit` takes it (`PATCH /api/suggestions/{id}`). */
export type SuggestionEdit = {
  body: string;
  event: "COMMENT" | "APPROVE" | "REQUEST_CHANGES";
  merge: "merge" | "squash" | "rebase" | null;
  run_ci: boolean;
  comments?: { path: string; line: number; side: "RIGHT" | "LEFT"; start_line: number | null; body: string }[];
};

/** Where the extension is connected. Never holds a credential. */
export type HomeInfo = {
  kind: "space" | "address";
  /** `https://<subdomain>.hf.space` or the manual address. */
  origin: string;
  /** `owner/name` of the Space. */
  space?: string;
  /** The name of this browser in Home's Settings → Devices. */
  device_name: string;
};

export type Phase =
  | "signed-out" // nothing stored
  | "signed-in" // Hugging Face sign-in done, no Home chosen yet
  | "connecting"
  | "starting" // the Space wakes up: /_home/status does not answer yet
  | "online" // the event stream is open
  | "offline" // Home did not answer: retrying
  | "revoked"; // Home refused this browser's device (disconnected in Settings → Devices)

export type ConnectionState = {
  phase: Phase;
  home: HomeInfo | null;
  /** The Hugging Face account, after Sign in with Hugging Face. */
  user: { name: string; avatar?: string } | null;
  /** The OAuth client ID in use, and where it comes from (null: sign-in is not configured). */
  client_id: { value: string; source: "build" | "settings" } | null;
  workspaces: Workspace[];
  /** The extension's current workspace. */
  workspace: string | null;
  /** Today's count of the current workspace (null before the first answer). */
  today: number | null;
  /** Settings → GitHub: fill GitHub's comment box with an agent's suggested comment when an item page opens (off by
   * default: suggested comments show in the item's timeline with Post this comment). Posting stays GitHub's own button. */
  prefill: boolean;
  error: string | null;
  /** The team bucket of this browser, independent of Home: its own authorization, errors and freshness. */
  team: TeamState | null;
  /** The GitHub login github.com last showed signed in (`<meta name="user-login">`), to prefill the team setup. */
  github_login: string | null;
};

/** The team bucket this browser writes notes to, pinned in local settings with its repositories: never read from the
 * bucket itself. One bucket; every note and reply there is visible to everyone who can read it. */
export type TeamInfo = {
  /** `namespace/name` of the private Hugging Face bucket. */
  bucket: string;
  /** Lowercase `owner/repo` of github.com: the only items whose team notes the extension reads, shows and writes. */
  repos: string[];
  /** The Hugging Face account of the sign-in that connected it (`by.hf` of this browser's records). */
  hf: string;
  /** The GitHub login checked at setup (`by.github`): writes refuse a github.com page signed in as someone else. */
  github: string;
  connected_at: number;
};
export type TeamState = TeamInfo & {
  /** ok: read and write checked for this bucket; reconnect: a permission is missing or was revoked (see `missing`). */
  status: "ok" | "checking" | "reconnect";
  missing: ("read" | "write")[];
  error: string | null;
  checked_at: number | null;
  /** Records this browser could not upload yet (kept with their exact bytes until sent again or discarded). */
  unsent: number;
};

/** A record of the team timeline as the GitHub layer and the panel draw it (team/protocol.ts reduced it). */
export type TeamEntry = {
  source: "team";
  id: string;
  type: "note" | "suggest";
  /** Milliseconds of `at` (the writer's claim). */
  at: number;
  by: { hf: string; github: string; agent?: string };
  /** A note's Markdown, or a suggestion's team context. */
  text: string | null;
  reply_to: string | null;
  note_id: string | null;
  supersedes: string | null;
  head: string | null;
  /** A suggestion's proposed GitHub text and its action (protocol v1). */
  public: TeamPublic | null;
  actions: TeamAction[];
  /** Newer suggestions that revise this one. */
  revised_by: string[];
  /** Confirmed GitHub actions of a suggestion. */
  results: { step: string; url: string; by: string; at: number }[];
  /** A referenced record is not in the bucket yet. */
  pending: boolean;
  /** Written by this person themselves (not by an agent on their behalf). */
  mine: boolean;
  /** Not written by this person and not acknowledged by them yet. */
  unread: boolean;
};
export type TeamPublic = { kind: "comment"; body: string; replyTo?: string } | { kind: "review"; event: "COMMENT" | "APPROVE" | "REQUEST_CHANGES"; body: string; lines: { path: string; line: number; side: "LEFT" | "RIGHT"; body: string; startLine?: number }[] };
export type TeamAction = { op: "close"; reason?: "completed" | "not-planned" } | { op: "reopen" | "ready" | "draft" | "update" | "ci" } | { op: "reviewers"; users: string[]; teams: string[] } | { op: "merge"; method: "squash" | "merge" | "rebase" };
/** A Home record of the item's private timeline (a legacy note, or a suggested comment without a note). */
export type HomeEntry = { source: "home"; key: string; at: number; note: ExtNote | null; suggestion: ExtSuggestion | null };
/** One entry of an item's timeline: each source keeps its own records, errors and freshness. */
export type TimelineEntry = HomeEntry | TeamEntry;

/** A record this browser could not upload: the same bytes go again on Retry. */
export type TeamUnsent = { path: string; type: string; repo: string; number: number; excerpt: string; error: string; at: number };

/** The team notes of one item (`team.item`). */
export type TeamItemView = {
  bucket: string;
  repo: string;
  number: number;
  me: { hf: string; github: string };
  entries: TeamEntry[];
  warnings: { code: string; message: string; id?: string; path?: string }[];
  unsent: TeamUnsent[];
  /** When the bucket was listed (the worker keeps an item 60 s). */
  fetched_at: number;
};

/** The newest team notes and suggestions across the allowed repositories (the panel's Team tab). */
export type TeamRecentEntry = { repo: string; number: number; id: string; type: "note" | "suggest"; at: number; by: { hf: string; github: string; agent?: string }; excerpt: string; unread: boolean; url: string };
export type TeamRecent = { entries: TeamRecentEntry[]; unread: number; /** Every page of the listing was read. */ complete: boolean; fetched_at: number };

/** Home's team bucket of a workspace (`GET /api/team`), when it has one. */
export type HomeTeam = { bucket: string; repos: string[]; hf_account: string; github_login: string; error?: string | null; /** Setup started on Home but its check failed: Home refuses the workspace's team writes. */ pending?: boolean };

/** A Launchpad Space found by discovery. */
export type FoundHome = {
  space: string;
  origin: string;
  /** The Hub's runtime stage (RUNNING, SLEEPING, BUILDING…), when known. */
  stage: string | null;
  /** /_home/status answered as Launchpad (only checked for running Spaces of the account itself). */
  answers: boolean;
  /** A Space of the signed-in account (not of an organization): only these are asked before the owner chooses one,
   * since every request to a Space carries the owner's Hugging Face token. */
  own: boolean;
};

/** One anchor of the GitHub layer (content/github/anchors.ts) as last checked on a page where it is expected. */
export type AnchorCheck = {
  /** Its name in Settings ("Repository name"). */
  label: string;
  ok: boolean;
  /** The strategy that matched (`data`, `aria`, `text`…), null when none did. */
  strategy: string | null;
  /** The page kind it was checked on. */
  kind: string;
  at: number;
};
export type AnchorHealth = { anchors: Record<string, AnchorCheck> };

/** The worker pushes this synthetic bus topic when page contexts it cached went stale: `payload.urls` lists the pages
 * (or `"*"` for all). The GitHub layer subscribes to it and asks for its page's context again. */
export const CONTEXT_TOPIC = "ext.context";

/** The worker pushes this synthetic topic when the context menu's "Ask Launchpad about selection" ran: `payload` is a
 * `Quote`. The panel adds it to its message box (never sends it by itself). */
export const QUOTE_TOPIC = "ext.quote";
export type Quote = { text: string; url: string; title: string };

/** A bot of the extension's workspace, for the pickers. */
export type BotBrief = { id: string; name: string; slug: string; workspace_id: string; paused: boolean };
export type BotList = { bots: BotBrief[]; /** The workspace's Ask target (`askTarget`: the oldest admin bot, else the oldest). */ ask: string | null };

/** The feedback-ledger actions the GitHub layer records (`suggestion.<action>` of Home's action list). */
export type LedgerAction = "shown" | "inserted" | "posted-by-hand" | "dismiss-comment";

/** Commands the panel sends to the GitHub layer of a tab (`chrome.tabs.sendMessage`): the same buttons as the page. */
/** The panel asks this tab's GitHub layer: insert a suggestion, or show a note of the page (a note link). */
export type TabCommand = { type: "insert"; suggestion: string } | { type: "note"; id: string };

/** `GET /api/predrafts/{id}`: what the Publish dialog needs (the commit shown is the one published). */
export type LocalPrDetail = { predraft: Predraft; status: string | null; head?: string; default_remote_branch?: string; base_ahead: number; project_missing?: boolean; change_set?: { id: string; title: string; published_url: string | null; merged: boolean }[]; /** `<short sha> <subject>`, newest first. */ commits?: string[]; files?: { filename: string; status: string; patch?: string }[] };

/** A profile of Home (an agent CLI with its login), for the launch popovers; never its environment. */
export type ProfileBrief = { id: string; name: string; harness: string; subscription: boolean };
/** What a launch of the GitHub layer does when its agent is done (`WhenDone`). */
export type LaunchWhenDone = "read_only" | "local_pr";
/** `note.write`'s answer: the note, and each agent it was sent to (with the error when the message failed). */
export type NoteWriteResult = { note: ItemNote; sent: { recipient: NoteRecipient; error: string | null }[] };
/** What the note box says after `note.write`: who got the note and who did not; `none` when no agent was told. */
export function sentSummary(r: NoteWriteResult, none: string): { text: string; error: boolean } {
  if (!r.sent.length) return { text: none, error: false };
  const ok = r.sent.filter((x) => !x.error).map((x) => x.recipient.name);
  const bad = r.sent.filter((x) => x.error).map((x) => `${x.recipient.name} (${x.error})`);
  return { text: [ok.length ? `Sent to ${ok.join(", ")}.` : "", bad.length ? `Not sent to ${bad.join(", ")}.` : ""].filter(Boolean).join(" "), error: !ok.length };
}
/** Push to this PR's answer; `card_error`: the push went, but its ready card could not be started (it stays in Today). */
export type PushResult = { ok: boolean; url: string; branch: string; head: string; card_error?: string | null };

type Req<A, R> = { args: A; result: R };

/** Every request a client may send. `home.get` and `home.post` take Home paths under `/api/`. */
export type Requests = {
  state: Req<void, ConnectionState>;
  // Extension pages only (refused from content scripts):
  "signin": Req<void, ConnectionState>;
  "discover": Req<void, FoundHome[]>;
  /** A Space of `discover` (origin `https://<subdomain>.hf.space`); answers with phase `starting` while it wakes up:
   * ask again a few seconds later. */
  "connect.space": Req<{ space: string; origin: string }, ConnectionState>;
  "connect.address.start": Req<{ origin: string }, { code: string; expires_at: number }>;
  "connect.address.poll": Req<void, { approved: boolean; state: ConnectionState }>;
  "disconnect": Req<void, ConnectionState>;
  "settings.client-id": Req<{ client_id: string | null }, ConnectionState>;
  "settings.prefill": Req<{ on: boolean }, ConnectionState>;
  "workspace.set": Req<{ id: string }, ConnectionState>;
  /** The GitHub layer follows the repository's workspace (the worker also does it itself on `context`). */
  "workspace.follow": Req<{ id: string }, ConnectionState>;
  /** The GitHub layer's anchor health, for Settings ("11 of 12 work"). */
  "anchors.health": Req<void, AnchorHealth>;
  // Every client:
  /** Home's bundle about a github.com page (`GET /api/ext/context`), cached 30 s per page and workspace, dropped on
   * relevant bus events. `fresh` skips the cache. From the active tab, a page whose repository has a folder makes the
   * extension follow that folder's workspace. */
  "context": Req<{ url: string; fresh?: boolean }, ExtContext>;
  /** The newest context the worker holds for any page of the same repository (null: none), without calling Home: what
   * the GitHub layer shows at once while `context` loads. */
  "context.peek": Req<{ url: string }, ExtContext | null>;
  /** Row states of a list page (`GET /api/ext/rows`): numbers on Pull requests and Issues (`owner/repo#number` on
   * lists that span repositories). */
  "rows": Req<{ url: string; items: string[] }, ExtRows>;
  /** Opens a page of Home (a path such as `/projects/<id>`) in a new tab. */
  "open": Req<{ path: string }, void>;
  /** The GitHub layer's anchor checks of one page. */
  "anchors.report": Req<{ checks: Record<string, Omit<AnchorCheck, "at">> }, void>;
  /** The bots of the extension's workspace and its Ask target. */
  "bots": Req<void, BotList>;
  /** A message to a bot's thread (`bot.message`); returns its session. `key` is the idempotency key (one per Send).
   * `github_refs` names the GitHub item or comment by reference; the bot reads the content itself. */
  "bot.message": Req<{ bot: string; text: string; github_refs?: GitHubRef[]; attachments?: FileAttachment[]; key: string; /** Lines of a pull request's diff (Ask about these lines): a reference, Home reads the lines. */ selection?: DiffSelection; /** The bot's thread (the panel's picker); none: the thread of the one GitHub item named (several: a new one). */ thread?: string; /** A new thread (New conversation). */ new_thread?: boolean }, Session>;
  /** A bot's threads (the newest first). */
  "bot.threads": Req<{ bot: string }, BotThread[]>;
  /** Home's profiles (id, name, CLI), for a launch's picker. */
  "profiles": Req<void, ProfileBrief[]>;
  /** A one-time agent in a folder of the workspace (`session.launch`): read only (Investigate, Check with an agent) or
   * ending in a Local PR (Fix in a Local PR). `key` is the idempotency key (one per Launch click). */
  "launch": Req<{ folder: string; text: string; github_refs?: GitHubRef[]; when_done: LaunchWhenDone; profile: string; key: string }, Session>;
  /** Push to this PR (`branch.push-to-pr`, a GitHub write): only from the confirm button of the extension's own
   * dialog, with the branch commit the dialog showed; Home reads the pull request again and pushes only a
   * fast-forward. `card`: the agent's ready card this push runs (`ExtReadyPush`), started after the push like Today's
   * button does. */
  "branch.push-to-pr": Req<{ repo: string; number: number; branch: string; head: string; card?: string }, PushResult>;
  /** The sessions of the extension's workspace that are not archived (light records), newest first; `bot` narrows to a
   * bot's thread (oldest first). */
  "sessions": Req<{ bot?: string }, Session[]>;
  /** The newest events of a session (`events/page?tail=`). */
  "session.events": Req<{ id: string; tail?: number }, SessionEventPage>;
  /** Deletes a private note of a GitHub item's timeline (`note.delete`). */
  "note.delete": Req<{ id: string }, void>;
  /** The owner's private note on a GitHub item (`note.write`, only from a trusted click of its Add button): stored in
   * Launchpad only, then sent to the agents that wrote about the item (else its default bot). `workspace`: the page
   * context's (default: the extension's). */
  "note.write": Req<{ repo: string; number: number; body: string; workspace?: string | null; reply_to?: string | null }, NoteWriteResult>;
  /** `note.read`: the agents' notes of an item were shown (its page, 1.5 s in a focused tab), or Mark read in the
   * panel; without repo and number, every note of the workspace. `workspace`: the page context's (default: the
   * extension's). */
  "note.read": Req<{ repo?: string | null; number?: number | null; workspace?: string | null }, { marked: number }>;
  /** The items with unread private notes of the extension's workspace's agents, newest first. */
  "notes.unread": Req<void, ExtUnreadNotes[]>;
  /** Today's items of the extension's workspace (`GET /api/today`), in the order to decide them. */
  "today": Req<void, TodayItem[]>;
  /** Post this comment or review (`suggestion.post`, a GitHub write): only from the timeline entry's button under the full
   * comment, on a trusted click; `actions` are the ones the owner left ticked (Home runs them once after posting,
   * or alone for an action-only suggestion). */
  "suggestion.post": Req<{ id: string; actions: ItemAction[] }, unknown>;
  /** Saves the owner's edit of a waiting suggested comment or review (`suggestion.edit`) before Post: the text, a
   * review's event and follow-up as they were, and its line comments with their new text (left-out ones removed). */
  "suggestion.edit": Req<{ id: string } & SuggestionEdit, unknown>;
  /** Discards a suggestion (`suggestion.discard`). */
  "suggestion.discard": Req<{ id: string }, void>;
  /** Home: send a posted Suggestion's result records to the team bucket again (`suggestion.team-sync`). */
  "suggestion.team-sync": Req<{ id: string }, void>;
  /** Stops a session's turn (`session.stop`). */
  "session.stop": Req<{ id: string }, void>;
  /** A feedback-ledger record of a suggestion (`suggestion.shown`, `.inserted`, `.posted-by-hand`, `.dismiss-comment`). */
  "suggestion.ledger": Req<{ action: LedgerAction; id: string; part?: string; text?: string }, unknown>;
  /** Remembers the bot and preset of Review with agent on a repository (`github.review-choice`). */
  "review-choice": Req<{ repo: string; bot?: string | null; preset?: string | null }, ExtReviewChoice>;
  /** Add to Launchpad: Clone from GitHub into a workspace (`folder.clone`). */
  "folder.clone": Req<{ repo: string; workspace_id: string }, Project>;
  /** A Local PR as its Launchpad page shows it (head, default remote branch, change set). */
  "localpr.detail": Req<{ id: string }, LocalPrDetail>;
  /** Publish (`local-pr.publish`, a GitHub write): only from the confirm button of the Publish dialog, with the commit
   * the dialog showed. */
  "localpr.publish": Req<{ id: string; remote_branch: string; draft: boolean; head: string; fork: boolean }, unknown>;
  /** The selection the context menu sent, once (the panel takes it when it opens). */
  "quote.take": Req<void, Quote | null>;
  // Team notes (background/team.ts): Hugging Face only, with or without Home.
  /** Connects an existing private bucket, or creates a new private one (`create`): asks Hugging Face for read and
   * write together, then checks both for that bucket before keeping it. */
  "team.connect": Req<{ bucket: string; repos: string[]; github: string; create: boolean }, ConnectionState>;
  /** Asks Hugging Face again for the missing permission and checks the bucket again. */
  "team.reconnect": Req<void, ConnectionState>;
  "team.disconnect": Req<void, ConnectionState>;
  "team.repos": Req<{ repos: string[] }, ConnectionState>;
  /** Home's team bucket of a workspace (null: none). */
  "team.home.get": Req<{ workspace: string }, HomeTeam | null>;
  /** Registers this browser's team bucket with Home for a workspace: Home's agents then write their notes there, with
   * Home's own Hugging Face login, also while Chrome is closed. */
  "team.home.set": Req<{ workspace: string }, HomeTeam>;
  /** The newest team notes of the allowed repositories. */
  "team.recent": Req<{ fresh?: boolean }, TeamRecent>;
  // Every client (the GitHub layer checks a trusted click before the writes):
  /** The team notes of an item page (null: no team bucket, or a repository outside its list). */
  "team.item": Req<{ url: string; fresh?: boolean }, TeamItemView | null>;
  /** A team note or reply on the sender's item page, written as this person (`login`: the page's GitHub login). */
  "team.publish": Req<{ url: string; kind: "pr" | "issue"; text: string; reply_to?: string | null; login: string | null }, TeamItemView>;
  /** Mark seen: an acknowledgment of the displayed records. */
  "team.ack": Req<{ url: string; kind: "pr" | "issue"; ids: string[]; login: string | null }, TeamItemView>;
  /** A confirmed GitHub action of a suggestion (its permalink, checked against the item). */
  "team.result": Req<{ url: string; kind: "pr" | "issue"; suggestion: string; step: "public" | "action:0"; link: string; login: string | null }, TeamItemView>;
  /** Sends an unsent record again, with the same bytes. */
  "team.retry": Req<{ path: string }, void>;
  /** The pull request's head commit now, read from GitHub's public API without any token (null: GitHub did not say,
   * such as for a private repository): a suggestion for another head is stale. */
  "team.head": Req<{ url: string }, string | null>;
  "team.discard": Req<{ path: string }, void>;
  /** The GitHub layer reports the login github.com shows (for the setup's prefill). */
  "github.login": Req<{ login: string }, void>;
};
export type Kind = keyof Requests;
export type Args<K extends Kind> = Requests[K]["args"];
export type Result<K extends Kind> = Requests[K]["result"];

export type Message<K extends Kind = Kind> = { kind: K; args: Args<K> };
export type Answer<K extends Kind = Kind> = { ok: true; data: Result<K> } | { ok: false; error: string; status?: number };

/** Requests only extension pages (the panel) may send. */
export const PAGE_ONLY: readonly Kind[] = ["signin", "discover", "connect.space", "connect.address.start", "connect.address.poll", "disconnect", "settings.client-id", "settings.prefill", "workspace.set", "anchors.health", "quote.take", "team.connect", "team.reconnect", "team.disconnect", "team.repos", "team.home.get", "team.home.set", "team.recent"];

/** The synthetic topic the worker pushes when an item's team notes changed: `payload.items` lists `owner/repo#n`. */
export const TEAM_TOPIC = "ext.team";

/** An error of a request, with Home's HTTP status when there was one. */
export class RequestError extends Error {
  constructor(message: string, readonly status?: number) { super(message); }
}

/** Sends a request to the worker. */
export async function request<K extends Kind>(kind: K, ...args: Args<K> extends void ? [] : [Args<K>]): Promise<Result<K>> {
  const answer = await chrome.runtime.sendMessage<Message<K>, Answer<K> | undefined>({ kind, args: args[0] as Args<K> });
  if (!answer) throw new RequestError("Launchpad's background worker did not answer");
  if (!answer.ok) throw new RequestError(answer.error, answer.status);
  return answer.data;
}

// Subscriptions: a long-lived port named PORT. The client sends a `Subscribe`; the worker sends the current state at
// once, then every state change and the bus events of the topics asked for.

export const PORT = "launchpad";

/** A bus event of Home, as `/ws` and `/api/events` send it. */
export type BusEvent = { bus: number; seq: number; topic: string; type: string; payload: unknown };

export type Subscribe = { type: "subscribe"; topics: string[] | "*" };
export type Push =
  | { type: "state"; state: ConnectionState }
  | { type: "event"; event: BusEvent }
  /** Events were missed (Home restarted or the client lagged): reload what you show. */
  | { type: "resync" };

/** Subscribes to state changes and bus events. Returns the unsubscribe function; reconnects when the worker restarts. */
export function subscribe(topics: string[] | "*", on: { state?: (s: ConnectionState) => void; event?: (e: BusEvent) => void; resync?: () => void }): () => void {
  let port: chrome.runtime.Port | null = null;
  let closed = false;
  const open = () => {
    port = chrome.runtime.connect({ name: PORT });
    port.onMessage.addListener((m: Push) => {
      if (m.type === "state") on.state?.(m.state);
      else if (m.type === "event") on.event?.(m.event);
      else on.resync?.();
    });
    port.onDisconnect.addListener(() => { port = null; if (!closed) setTimeout(open, 500); });
    port.postMessage({ type: "subscribe", topics } satisfies Subscribe);
  };
  open();
  return () => { closed = true; port?.disconnect(); };
}
