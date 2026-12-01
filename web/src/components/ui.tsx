// Shared UI primitives. Features use these instead of hand-building headers, tabs, filters,
// confirmations, loading/empty/error states, status pills, option tokens or settings rows.

import { refusalText, refusedFor } from "@/lib/maintenance";
import { useEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { Icon, type IconName } from "./Icon";
import { Popover } from "./Popover";
import { useIntro } from "@/lib/intros";

/** ⓘ next to a page title: shows or hides the page's explanation (open on the first visit only, `useIntro`). */
export function IntroButton({ open, toggle }: { open: boolean; toggle: () => void }) {
  return <IconButton icon="info" className="text-ink-3" aria-expanded={open} label={open ? "Hide the explanation" : "About this page"} onClick={toggle} />;
}

/**
 * The header of every laptop page: title (18/600, never an icon next to it), one meta line of facts (counts, sync state,
 * never the workspace name alone), right-aligned actions (one primary, up to two secondary, then ⋯) and optional tabs.
 * `intro` explains the page: on the first visit on this device, then behind ⓘ (`introId` defaults to the title); `info`
 * adds a longer note under it (or a plain ⓘ tooltip without an intro). Bodies use the same 20 px side padding (`px-5`).
 */
export function PageHeader({ title, meta, intro, introId, info, actions, tabs, className = "" }: { title: ReactNode; meta?: ReactNode; intro?: ReactNode; introId?: string; info?: string; actions?: ReactNode; tabs?: ReactNode; className?: string }) {
  const explain = useIntro(intro ? introId ?? (typeof title === "string" ? title : null) : null);
  return (
    <header className={`page-header border-b border-line-2 bg-paper px-5 pt-3 ${tabs ? "" : "pb-3"} ${className}`}>
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
        <div className="min-w-0 flex-1 basis-[240px]">
          <div className="flex min-w-0 items-center gap-1">
            <h1 className="m-0 truncate text-[18px] leading-tight font-semibold">{title}</h1>
            {intro ? <IntroButton {...explain} /> : info && <span className="text-ink-3" title={info} aria-label={info}><Icon name="info" size={14} /></span>}
          </div>
          {meta && <div className="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-ink-3">{meta}</div>}
          {intro && explain.open && <div className="mt-1 grid max-w-text gap-1 text-[12px] text-ink-2"><p className="m-0">{intro}</p>{info && <p className="m-0 text-ink-3">{info}</p>}</div>}
        </div>
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {tabs && <div className="mt-2">{tabs}</div>}
    </header>
  );
}

export type TabItem<T extends string> = { id: T; label: ReactNode; count?: number; countNeeds?: boolean; disabled?: boolean; title?: string; icon?: IconName };

/** Underline tabs: switch between views of one object (Summary/Trace/Changes, Conversation/Files). */
export function Tabs<T extends string>({ items, value, onChange, label, className = "", tour }: { items: TabItem<T>[]; value: T; onChange: (id: T) => void; label: string; className?: string; tour?: string }) {
  return (
    <div role="tablist" aria-label={label} data-tour={tour} className={`lp-tabs phone-tabs ${className}`}>
      {items.map((t) => (
        <button key={t.id} role="tab" type="button" data-tour-id={t.id} aria-selected={t.id === value} aria-pressed={t.id === value} disabled={t.disabled} title={t.title} className="lp-tab" onClick={() => onChange(t.id)}>
          {t.icon && <Icon name={t.icon} size={12} />}
          {t.label}
          {t.count != null && <Count n={t.count} needs={t.countNeeds} zero />}
        </button>
      ))}
    </div>
  );
}

/** Pill with an optional count: narrows a list (Today filters, Review groups). */
export function FilterChip({ active, onClick, children, count, countNeeds, title, disabled }: { active: boolean; onClick: () => void; children: ReactNode; count?: number; countNeeds?: boolean; title?: string; disabled?: boolean }) {
  return (
    <button type="button" className="lp-chip" aria-pressed={active} title={title} disabled={disabled} onClick={onClick}>
      {children}
      {count != null && <Count n={count} needs={countNeeds} zero />}
    </button>
  );
}

export function FilterChips({ label, children, className = "", tour }: { label: string; children: ReactNode; className?: string; tour?: string }) {
  return <div role="group" aria-label={label} data-tour={tour} className={`phone-tabs flex flex-wrap items-center gap-1.5 ${className}`}>{children}</div>;
}

/** One option of a setting (Profile, Tools, On/Off): raised when picked. Use FilterChip to narrow a list instead. */
export function Choice({ active, onClick, children, title, disabled, className = "" }: { active: boolean; onClick: () => void; children: ReactNode; title?: string; disabled?: boolean; className?: string }) {
  return <button type="button" className={`lp-seg-item ${className}`} aria-pressed={active} title={title} disabled={disabled} onClick={onClick}>{children}</button>;
}

export function Choices({ label, children, className = "", tour }: { label: string; children: ReactNode; className?: string; tour?: string }) {
  return <div role="group" aria-label={label} data-tour={tour} className={`lp-seg ${className}`}>{children}</div>;
}

/**
 * Destructive or publishing action. The first click arms it and shows the consequence on one line with Cancel;
 * the second click runs it. Never use window.confirm.
 */
export function ConfirmButton({ children, confirmLabel, consequence, onConfirm, tone = "danger", className = "", small = true, disabled, title, icon }: {
  children: ReactNode;
  confirmLabel?: ReactNode;
  consequence: ReactNode;
  onConfirm: () => unknown;
  tone?: "danger" | "publish";
  className?: string;
  small?: boolean;
  disabled?: boolean;
  title?: string;
  icon?: IconName;
}) {
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!armed) return;
    const away = (e: PointerEvent) => { if (!ref.current?.contains(e.target as Node)) setArmed(false); };
    const t = setTimeout(() => setArmed(false), 15000);
    document.addEventListener("pointerdown", away);
    return () => { clearTimeout(t); document.removeEventListener("pointerdown", away); };
  }, [armed]);
  const size = small ? "btn-sm" : "";
  if (!armed)
    return <button type="button" className={`btn ${size} ${className}`} disabled={disabled || busy} title={title} onClick={() => setArmed(true)}>{icon && <Icon name={icon} size={12} />}{children}</button>;
  return (
    <span ref={ref} role="group" className="inline-flex max-w-full flex-wrap items-center gap-1.5" aria-live="polite">
      <span className="min-w-0 text-[12px] text-ink-2">{consequence}</span>
      {/* The confirmation and Cancel stay together; only the consequence wraps. */}
      <span className="inline-flex flex-none items-center gap-1.5">
      <button
        type="button"
        className={`btn ${size} ${tone === "danger" ? "btn-danger" : "btn-primary"}`}
        disabled={busy}
        autoFocus
        onClick={async () => {
          setBusy(true);
          try { await onConfirm(); } finally { setBusy(false); setArmed(false); }
        }}
      >
        {icon && <Icon name={icon} size={12} />}
        {confirmLabel ?? children}
      </button>
      <button type="button" className={`btn btn-ghost ${size}`} onClick={() => setArmed(false)}>Cancel</button>
      </span>
    </span>
  );
}

/** Spinner plus the noun being loaded: <Loading what="pull requests" />. */
export function Loading({ what, className = "" }: { what?: string; className?: string }) {
  return (
    <div role="status" className={`flex items-center gap-2 p-4 text-[12px] text-ink-3 ${className}`}>
      <span className="lp-spin" aria-hidden="true" />
      {what ? `Loading ${what}…` : "Loading…"}
    </div>
  );
}

/** Icon, one line and at most one action. `fill` centers it in the available area. */
export function Empty({ icon, children, action, fill, className = "" }: { icon?: IconName; children: ReactNode; action?: ReactNode; fill?: boolean; className?: string }) {
  return (
    <div className={`${fill ? "grid h-full place-items-center" : ""} p-4 ${className}`}>
      <div className={`flex flex-col gap-2 text-[12px] text-ink-3 ${fill ? "items-center text-center" : "items-start"}`}>
        <div className="flex items-center gap-2">
          {icon && <Icon name={icon} size={fill ? 16 : 12} />}
          <span>{children}</span>
        </div>
        {action}
      </div>
    </div>
  );
}

/** Danger-soft banner with human text and an optional Retry. */
export function ErrorState({ error, onRetry, action, className = "" }: { error: unknown; onRetry?: () => void; action?: ReactNode; className?: string }) {
  return (
    <div role="alert" className={`flex flex-wrap items-center gap-2 rounded-card border border-danger/40 bg-diff-del px-3 py-2 text-[12px] text-danger-ink ${className}`}>
      <Icon name="alert" size={12} />
      <span className="min-w-0 flex-1 break-words">{humanError(error)}</span>
      {action}
      {onRetry && <button type="button" className="btn btn-sm" onClick={onRetry}><Icon name="refresh" size={12} />Retry</button>}
    </div>
  );
}

/** Daemon and OS error text, rewritten for people. Unknown messages pass through unchanged. */
export function humanError(error: unknown): string {
  const paused = refusedFor(error);
  if (paused) return refusalText(paused);
  const text = error instanceof Error ? error.message : typeof error === "string" ? error : String(error);
  if (/No such file or directory|os error 2\b|does not exist/i.test(text)) {
    const path = text.match(/(?:^|\s)((?:[\w.-]+:)?\/[^\s:]+)/)?.[1];
    return path ? `The folder ${path} no longer exists. It may have been removed after a merge.` : "This folder or file no longer exists. It may have been removed after a merge.";
  }
  if (/Permission denied|os error 13\b/i.test(text)) return "Launchpad does not have permission to open this folder or file.";
  if (/Failed to fetch|NetworkError|Load failed/i.test(text)) return "Launchpad cannot reach the daemon. Check the connection and try again.";
  return text;
}

/**
 * The one count shape (sidebar, tabs, chips, phone tab bar): an amber pill when the count needs you, a plain grey
 * number otherwise. Hidden at zero unless `zero`.
 */
export function Count({ n, needs = false, zero = false, title, className = "" }: { n: number; needs?: boolean; zero?: boolean; title?: string; className?: string }) {
  if (!n && !zero) return null;
  return (
    <span title={title} aria-label={title} className={`inline-block min-w-[18px] rounded-full px-1.5 text-center text-[11px] leading-[18px] font-semibold tabular-nums ${needs ? "bg-attn-soft text-attn" : "text-ink-3"} ${className}`}>
      {n}
    </span>
  );
}

/** Status colors: blue running, amber needs you, green done, red failed or interrupted, grey idle, stopped or archived. */
export type StatusTone = "running" | "needs" | "done" | "failed" | "idle";

export const STATUS_COLORS: Record<StatusTone, string> = {
  running: "bg-work-soft text-work",
  needs: "bg-attn-soft text-attn",
  done: "bg-diff-add text-gh-open",
  failed: "bg-diff-del text-gh-closed",
  idle: "bg-sunk text-ink-3",
};

/**
 * The one status pill of every list (sessions, bots, runs). `unseen` adds a small amber dot: a Done item stays green
 * until the owner saw it. Without `icon`, running shows a spinner and the other states a dot.
 */
export function StatusBadge({ tone, label, icon, unseen = false, title, className = "" }: { tone: StatusTone; label: ReactNode; icon?: IconName | null; unseen?: boolean; title?: string; className?: string }) {
  return (
    <span title={title} className={`inline-flex items-center gap-1 ${className}`}>
      <span className={`inline-flex h-5 items-center gap-1.5 rounded-full px-2 text-[11px] font-semibold whitespace-nowrap ${STATUS_COLORS[tone]}`}>
        {icon ? <Icon name={icon} size={12} /> : tone === "running" ? <span className="lp-spin" aria-hidden="true" /> : <span className="size-1.5 rounded-full bg-current" />}
        {label}
      </span>
      {unseen && <span className="size-1.5 flex-none rounded-full bg-attn" title="Not seen yet" aria-label="not seen yet" />}
    </span>
  );
}

/**
 * Icon-only button: only in a toolbar where every button is icon-only. One size (28 px laptop, 44 px phone, 14 px
 * icon); `label` is required and becomes the tooltip and the accessible name.
 */
export function IconButton({ icon, label, className = "", children, ...props }: { icon: IconName; label: string } & Omit<ButtonHTMLAttributes<HTMLButtonElement>, "title" | "aria-label">) {
  return (
    <button type="button" {...props} className={`iconbtn ${className}`} title={label} aria-label={label}>
      <Icon name={icon} size={14} />
      {children}
    </button>
  );
}

/**
 * Props for a message box's Send button: a press keeps the focus in the text field. On a phone, a tap that takes the
 * focus closes the keyboard and shows the tab bar again before the click, so the layout moves and the tap misses
 * Send; keeping the focus sends with one tap and leaves the keyboard open for the next message.
 */
export const keepFocus = {
  onPointerDown: (e: { preventDefault: () => void }) => e.preventDefault(),
  onMouseDown: (e: { preventDefault: () => void }) => e.preventDefault(),
};

/** The bottom part of a ⋯ menu that holds a ConfirmButton (its consequence shows in the menu). */
export function MenuSection({ children }: { children: ReactNode }) {
  return <div className="mt-0.5 border-t border-line-2 px-2 pt-1.5 pb-0.5 first:mt-0 first:border-t-0">{children}</div>;
}

/** ⋯ that opens a menu of actions (MenuItem, ActionMenuItem, ConfirmButton last). `children` gets `close`. */
export function MoreMenu({ label, width, children }: { label: string; width?: number; children: (close: () => void) => ReactNode }) {
  return (
    <Popover viewport align="right" width={width} label={label} trigger={({ open, toggle }) => <IconButton icon="more" label={label} aria-expanded={open} aria-haspopup="dialog" onClick={toggle} />}>
      {(close) => <div className="grid gap-px">{children(close)}</div>}
    </Popover>
  );
}

/**
 * The actions of a list row or card: one visible main action (an outline button with a label) in a column of at
 * least `width` px on the right, then ⋯ with the others. ⋯ shows on hover and keyboard focus of the row (the row
 * needs the `group` class) and always on touch screens. `more` renders the menu (MenuItem, ActionMenuItem,
 * ConfirmButton last); without it, an invisible placeholder keeps the columns aligned.
 */
export function RowActions({ main, more, label, width = 104, menuWidth }: { main?: ReactNode; more?: ((close: () => void) => ReactNode) | false | null; label: string; width?: number; menuWidth?: number }) {
  return (
    // max-w-full and min-w-0 keep an armed ConfirmButton (its consequence and buttons) inside the row: it wraps instead.
    <span className="flex max-w-full min-w-0 flex-none items-center gap-1">
      <span className="flex min-w-0 justify-end" style={{ minWidth: width }}>{main}</span>
      {more
        ? <span className="lp-row-more flex flex-none"><MoreMenu label={label} width={menuWidth}>{more}</MoreMenu></span>
        : <span className="iconbtn invisible" aria-hidden="true" />}
    </span>
  );
}

export type BadgeTone = "work" | "attn" | "done" | "neutral" | "danger" | "ok" | "teal";

const BADGE: Record<BadgeTone, string> = {
  work: "bg-work-soft text-work",
  attn: "bg-attn-soft text-attn",
  done: "bg-sunk text-ink-3",
  neutral: "bg-sunk text-ink-2",
  danger: "bg-diff-del text-gh-closed",
  ok: "bg-diff-add text-gh-open",
  teal: "bg-teal-soft text-teal-ink",
};

/** The one pill shape for states (Running, Done, Question, Failed, Quota paused, counts). */
export function Badge({ tone = "neutral", icon, dot, children, title, className = "" }: { tone?: BadgeTone; icon?: IconName; dot?: boolean; children: ReactNode; title?: string; className?: string }) {
  return (
    <span title={title} className={`inline-flex h-5 items-center gap-1.5 rounded-full px-2 text-[11px] font-semibold whitespace-nowrap ${BADGE[tone]} ${className}`}>
      {icon ? <Icon name={icon} size={12} /> : dot ? <span className="size-1.5 rounded-full bg-current" /> : null}
      {children}
    </span>
  );
}

/** The one token shape for options (profile, worktree, warnings) and folder chips. */
export function Token({ tone = "neutral", icon, children, title, className = "" }: { tone?: "neutral" | "warn" | "teal"; icon?: IconName; children: ReactNode; title?: string; className?: string }) {
  const color = tone === "warn" ? "border-attn-line bg-attn-soft text-attn" : tone === "teal" ? "border-teal/40 bg-teal-soft text-teal-ink" : "border-line-2 bg-chrome text-ink-2";
  return (
    <span title={title} className={`inline-flex h-5 max-w-full items-center gap-1 rounded-control border px-1.5 text-[11px] whitespace-nowrap ${color} ${className}`}>
      {icon && <Icon name={icon} size={12} />}
      <span className="truncate">{children}</span>
    </span>
  );
}

/** The bot a session belongs to, as a small chip before its title (Agents list, session header). Teal like every bot mark.
 * `routine`: the title of the routine that started the session, shown as a small repeat icon before the name. */
export function BotChip({ name, routine, className = "" }: { name: string; routine?: string | null; className?: string }) {
  const title = routine ? `Started by the routine “${routine}” of ${name}` : `This session belongs to ${name}'s thread`;
  return <span title={title} aria-label={routine ? `${name}, routine run` : undefined} className={`inline-flex h-4 max-w-[45%] shrink-0 items-center gap-1 rounded px-1.5 align-[1px] text-[11px] font-semibold whitespace-nowrap bg-teal-soft text-teal-ink ${className}`}>{routine && <Icon name="refresh" size={12} />}<span className="truncate">{name}</span></span>;
}

/** The GitHub issues or pull requests a chat is about (`repo#N`), as a small chip before its title (Chats list), shaped
 * like `BotChip`: the first one's number, and how many more. */
export function ItemChip({ items, className = "" }: { items: readonly string[]; className?: string }) {
  if (!items.length) return null;
  const first = items[0].slice(items[0].lastIndexOf("#"));
  return <span title={`About ${items.join(", ")}`} className={`inline-flex h-4 shrink-0 items-center gap-1 rounded px-1.5 align-[1px] text-[11px] font-semibold whitespace-nowrap bg-teal-soft text-teal-ink ${className}`}>{first}{items.length > 1 && <span className="font-normal">+{items.length - 1}</span>}</span>;
}

/** A routine run that is no bot's session, as a small repeat icon before its title (Agents list). */
export function RoutineMark({ routine }: { routine: string }) {
  return <span title={`Started by the routine “${routine}”`} aria-label="Routine run" className="inline-flex shrink-0 text-teal-ink"><Icon name="refresh" size={12} /></span>;
}

export type SettingScope = "device" | "all";

/** "This device" (browser storage) or "All devices" (daemon config). */
export function ScopeBadge({ scope }: { scope: SettingScope }) {
  return scope === "device"
    ? <Badge tone="neutral" title="Stored in this browser only">This device</Badge>
    : <Badge tone="teal" title="Stored by the daemon; applies to every paired browser">All devices</Badge>;
}

/** Inline save feedback for save-on-change fields. */
export type SaveState = "idle" | "saving" | "saved" | "error";

export function SavedMark({ state, error }: { state: SaveState; error?: string }) {
  if (state === "idle") return null;
  if (state === "saving") return <span className="text-[11px] text-ink-3" aria-live="polite">Saving…</span>;
  if (state === "error") return <span className="text-[11px] text-danger-ink" role="alert">{error ?? "Not saved"}</span>;
  return <span className="inline-flex items-center gap-1 text-[11px] text-gh-open" aria-live="polite"><Icon name="check" size={12} />Saved</span>;
}

/** Runs `save` and exposes the inline state; "Saved ✓" fades after two seconds. */
export function useSaveState() {
  const [state, setState] = useState<SaveState>("idle");
  const [error, setError] = useState<string>();
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const run = async (save: () => Promise<unknown>) => {
    clearTimeout(timer.current);
    setState("saving");
    try {
      await save();
      setState("saved");
      timer.current = setTimeout(() => setState("idle"), 2000);
    } catch (e) {
      setError(humanError(e));
      setState("error");
    }
  };
  return { state, error, run };
}

/** Label, one-line hint, control, scope badge and inline save state. */
export function SettingRow({ label, hint, info, scope, state, error, children, htmlFor }: { label: ReactNode; hint?: ReactNode; info?: string; scope?: SettingScope; state?: SaveState; error?: string; children: ReactNode; htmlFor?: string }) {
  return (
    <div className="phone-setting-row grid grid-cols-[minmax(0,240px)_minmax(0,1fr)] items-start gap-x-6 gap-y-1 border-b border-line-2 py-3 last:border-b-0">
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <label htmlFor={htmlFor} className="text-[13px] font-semibold">{label}</label>
          {info && <span className="cursor-help text-ink-3" title={info} aria-label={info}>ⓘ</span>}
          {scope && <ScopeBadge scope={scope} />}
        </div>
        {hint && <div className="mt-0.5 text-[12px] text-ink-3">{hint}</div>}
      </div>
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        {children}
        {state && <SavedMark state={state} error={error} />}
      </div>
    </div>
  );
}
