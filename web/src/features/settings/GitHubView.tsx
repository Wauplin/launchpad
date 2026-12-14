// Settings → GitHub: how agents appear on GitHub. Home's GitHub login (Clone from GitHub, publication, suggestions) and
// the Git identity of agents' commits. Launchpad reads GitHub only when something asks; github.com shows items.

import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { VaultOverview } from "@/gen/VaultOverview";
import { toast, toastError } from "@/components/Toast";
import { ErrorState, Loading } from "@/components/ui";
import { api } from "@/lib/api";
import { GitHubCard } from "./ProfilesView";
import { Card, ConfigError, SettingsPage } from "./SettingsView";
import { TeamNotesCard } from "./TeamNotes";
import { useVault } from "./Vault";

export function GitHubView() {
  const vault = useVault();
  const qc = useQueryClient();
  return (
    <SettingsPage title="GitHub" intro="How agents appear on GitHub: the account Home uses for Clone from GitHub, publication and suggestions, and the author of agents' commits. Notifications, issues and pull requests open on github.com.">
      <ConfigError />
      <GitHubCard />
      <TeamNotesCard />
      {vault.isLoading ? <Loading what="Git identity" /> : vault.error ? <ErrorState error={vault.error} /> : vault.data && <Identity key={`${vault.data.git_name}\n${vault.data.git_email}`} v={vault.data} onDone={() => qc.invalidateQueries({ queryKey: ["vault"] })} />}
    </SettingsPage>
  );
}

function Identity({ v, onDone }: { v: VaultOverview; onDone: () => unknown }) {
  const [name, setName] = useState(v.git_name);
  const [email, setEmail] = useState(v.git_email);
  const changed = name !== v.git_name || email !== v.git_email;
  return (
    <Card title="Git identity" end={changed ? <button className="btn btn-sm btn-primary" onClick={() => void api.put("/api/vault/identity", { name, email }).then(() => { toast("Saved"); return onDone(); }, toastError)}>Save</button> : undefined}>
      <span className="text-[12px] text-ink-3">The author of agents' commits on every runner. Runners never read the machine's Git config.</span>
      <div className="flex flex-wrap gap-2 text-[13px]">
        <label className="grid gap-1"><span className="text-ink-2">Name</span><input className="field-input" value={name} onChange={(e) => setName(e.target.value)} /></label>
        <label className="grid gap-1"><span className="text-ink-2">Email</span><input className="field-input" value={email} onChange={(e) => setEmail(e.target.value)} /></label>
      </div>
    </Card>
  );
}