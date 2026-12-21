// Chapter 9: Start later, routines and the Schedules page, quota protection and scheduled follow-ups.

import type { Chapter } from "../tour/types";
import { useComposer } from "@/stores/composer";
import { useWorkspace } from "@/stores/workspace";
import { WS } from "@/demo/world/ids";
import { world } from "@/demo/world";
import { clock } from "@/demo/daemon";
import { continueQuota } from "@/demo/player";
import { meta } from "./meta";

const PAUSED = "demo-s-quota";
const paused = () => world.sessions.find((s) => s.id === PAUSED)?.status === "quota_paused";

/** Moves the demo clock past the quota reset of the paused agent, then lets it continue. */
function fastForward() {
  const resets = world.sessions.find((s) => s.id === PAUSED)?.quota_pause?.blockers.map((b) => (b.resets_at ?? 0) * 1000) ?? [];
  const until = Math.max(0, ...resets);
  if (until > clock.now()) clock.fastForward(until - clock.now() + 60_000);
  continueQuota(PAUSED);
}

export const automation: Chapter = {
  ...meta("automation"),
  learned: ["Tasks group your commitments by whose move it is; bots keep them true with keys and evidence", "Start later waits for a time, other agents or quota; all conditions must be met", "Repeat on a schedule creates a routine; Schedules lists every routine and scheduled launch",
    "Oracles answer True, False or Failed; a routine gated on one runs only when it says so", "Quota protection pauses agents before paid usage, and continues them when quota is back", "Send later delivers a message to an agent later"],
  setup: () => useWorkspace.getState().switchTo(WS.acme),
  steps: [
    {
      id: "automation.later", route: "/agents", anchor: "composer.launch",
      title: "Start later",
      body: "The arrow next to Launch offers Start later: after a delay, at a time, after other agents are Done, or when quota is back. A launch can combine conditions; all must be met.",
      enter: async () => { await new Promise((r) => setTimeout(r, 400)); const c = useComposer.getState(); if (!c.open) c.start(); else if (c.minimized) c.setMinimized(false); },
    },
    {
      id: "automation.cron", route: "/schedules", anchor: "schedules.page",
      title: "Schedules",
      body: "Repeat on a schedule turns a launch into a routine. Schedules lists every routine, with its last runs (Report, No update, Skipped, Failed), and every scheduled launch. Runs more than an hour late are skipped, never caught up. The morning brief is a routine of Ask Launchpad.",
      enter: () => useComposer.getState().setMinimized(true),
    },
    {
      id: "automation.oracles", route: "/schedules?tab=oracles", anchor: "oracles.list",
      title: "Oracles",
      body: "An oracle is a small Python check that Home runs to answer True, False or Failed, like “CI is red on main”. A routine can run only when one says so: the Maintainer's “Fix red CI” checks every ten minutes and starts a run only when CI turns red; the other checks stay quiet. Oracles run in Monty, a sandboxed Python, and reach only the tools their header lists (http, github, huggingface, launchpad, slack); Home checks every file before it saves or runs it. A failing or broken oracle gets one row in Today. Ask Launchpad writes and tests new ones, and a card that gives an oracle a tool the bot does not hold waits for your click.",
    },
    {
      id: "automation.quota", route: `/agents?session=${PAUSED}`, anchor: "session.primary",
      title: "Quota protection",
      body: "When a subscription's included quota runs out, protected agents pause instead of using paid credits. Paid usage stays off unless you allow it for a launch or a session.",
    },
    {
      id: "automation.continue", route: `/agents?session=${PAUSED}`, anchor: "statusbar.quota",
      title: "Back when quota is",
      body: "The agent continues by itself once a fresh reading confirms quota in both windows. It never guesses from the reset time alone.",
      tryIt: { text: "fast-forward the demo clock past the reset.", done: () => !paused(), doIt: fastForward },
    },
    {
      id: "automation.followup", route: `/agents?session=${PAUSED}`, anchor: "session.reply",
      title: "Scheduled launches and follow-ups",
      body: "The quota reset also started the scheduled launch that waited for it. Send later, from an agent's message box, delivers a message to that same agent at a time or when quota is back.",
    },
    {
      id: "automation.tasks", route: "/tasks", anchor: "tasks.page",
      title: "Tasks",
      body: "Tasks is a todo list you share with your agents. Type a title and press Enter to add one; tick the box when it is done, and untick it in Done to bring it back. Agents read and write the same list with `launchpad task`, and look a link up before they add a task for it.",
    },
    {
      id: "automation.task", route: "/tasks/T-4", anchor: "task.page",
      title: "One task",
      body: "A task is its title, free-form notes and its links (a Slack thread, a pull request). Title and notes read as Markdown; Edit changes them and Save keeps them, and + adds a link. T-4 is its short ID, to name it in a message or `lp:task/T-4`. ⋯ → Send to… attaches it to a new agent or a chat and opens the box for you to send; in any prompt, # or Add context → Task… adds a task as context.",
    },
  ],
};
