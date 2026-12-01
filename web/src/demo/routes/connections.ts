// Demo routes: Settings → Connections (incoming hooks). Simulated: nothing leaves the browser.

import type { CreatedHook } from "@/gen/CreatedHook";
import { clock, DemoError, publish, route } from "../daemon";
import { world } from "../world";

const ORIGIN = "https://demo-user-launchpad.hf.space";
const changed = () => publish("connections", "changed", null);
route("GET", "/api/connections", () => ({
  here: true, origin: ORIGIN, hooks: world.hooks,
}));
route("DELETE", "/api/connections/hooks/:id", ({ params }) => { world.hooks = world.hooks.filter((h) => h.id !== params.id); changed(); return { ok: true }; });
route("POST", "/api/connections/hooks", ({ body }): CreatedHook => {
  if (!String(body?.name ?? "").trim()) throw new DemoError(400, "give the hook a short name");
  const hook = { id: `demohook${clock.now().toString(36)}`, name: String(body.name).trim(), target: body.target, created_at: clock.now(), last_at: null, count: 0, last_session: null };
  world.hooks = [...world.hooks, hook];
  changed();
  return { hook, secret: "lph_demo_secret_not_real" };
});
