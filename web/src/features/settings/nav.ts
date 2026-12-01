// The Settings pages, listed by the settings list (app/SettingsNav.tsx) and found by its search.
// Kept light: the shell imports it.

import { create } from "zustand";
import type { IconName } from "@/components/Icon";

/** `keywords`: other words the Settings search finds the page by. */
export type NavEntry = { to: string; label: string; icon: IconName; exact?: boolean; keywords?: string };

/** Settings of the window's workspace. */
export const WORKSPACE_NAV: NavEntry[] = [{ to: "/settings/workspace", label: "Workspace", icon: "folder", keywords: "workspace name rename delete window default tools mcp servers bots" }];

/** Launchpad's settings, shared by every workspace. */
export const SETTINGS_NAV: { group: string; items: NavEntry[] }[] = [
  { group: "Agents", items: [
    { to: "/settings/profiles", label: "Profiles", icon: "agents", keywords: "harness claude codex opencode model effort billing subscription pay as you go api key quota logins login sign in" },
    { to: "/settings/presets", label: "Presets", icon: "preset", keywords: "instructions prompt snippets" },
    { to: "/settings/usage", label: "Usage", icon: "clock", keywords: "analytics activity cost tokens spend month" },
  ] },
  { group: "Integrations", items: [
    { to: "/settings/github", label: "GitHub", icon: "pr", keywords: "account login sign in gh git identity commit author name email" },
    { to: "/settings/slack", label: "Slack", icon: "send", keywords: "slack profiles token xoxp xoxb bot user app slackline read write messages" },
    { to: "/settings/tools", label: "Tools", icon: "sliders", keywords: "tools vault tokens secrets credentials api key mcp servers proxy leases launchpad cli access admin" },
    { to: "/settings/connections", label: "Connections", icon: "send", keywords: "webhook outbox hooks messages notifications notify alerts" },
  ] },
  { group: "Machines", items: [
    { to: "/settings/runners", label: "Home and runners", icon: "window", keywords: "runner home burst vm jail update connect approve jobs machines computer exit routes egress allow list organization tailscale proxy" },
    { to: "/settings/devices", label: "Devices", icon: "window", keywords: "browser pair qr phone sign out tailscale remote access connected apps notifications push firebase" },
  ] },
  { group: "This device", items: [
    { to: "/settings/appearance", label: "Appearance", icon: "sun", keywords: "device browser theme dark light zoom text size layout phone desktop" },
  ] },
  { group: "Help", items: [{ to: "/settings/onboarding", label: "Onboarding", icon: "info", keywords: "tour demo setup checklist help" }] },
];

/** The Settings search: kept while moving between Settings pages. */
export const useSettingsSearch = create<{ query: string; set: (query: string) => void }>((set) => ({ query: "", set: (query) => set({ query }) }));

/** Every word of `query` starts a word of the page's label or keywords. */
export function matches(e: NavEntry, query: string): boolean {
  const words = `${e.label} ${e.keywords ?? ""}`.toLowerCase().split(/[^a-z0-9]+/);
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((q) => words.some((w) => w.startsWith(q)));
}

/** The pages the sidebar shows for `query`: this workspace's, then Launchpad's groups. */
export function settingsPages(query: string) {
  const groups = SETTINGS_NAV.map((g) => ({ ...g, items: g.items.filter((e) => matches(e, query)) })).filter((g) => g.items.length > 0);
  return { workspace: WORKSPACE_NAV.filter((e) => matches(e, query)), groups };
}
