// Connections part of the demo world: one incoming hook to the Maintainer bot. No secret exists.

import type { Hook } from "@/gen/Hook";
import { clock } from "../daemon";
import { BOT } from "./bots";

export function connectionsWorld() {
  const hooks: Hook[] = [{ id: "demo-hook-ci", name: "Nightly CI", target: { kind: "bot", id: BOT }, created_at: clock.ago(60 * 24 * 2), last_at: clock.ago(60 * 9), count: 4, last_session: "demo-s-bot-maintainer" }];
  return { hooks };
}
