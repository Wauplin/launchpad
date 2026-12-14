// Settings → GitHub → Team notes: the workspace's team bucket, a private Hugging Face bucket that receives every new
// note about a GitHub item (agents' `launchpad note`, Home's own notes, your notes from the extension). Home checks it
// with its own Hugging Face login (read and write) when you connect it.

import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { TeamBucket } from "@/gen/TeamBucket";
import { ActionButton } from "@/components/ActionButton";
import { toast, toastError } from "@/components/Toast";
import { ErrorState, Loading, StatusBadge } from "@/components/ui";
import { api } from "@/lib/api";
import { ago } from "@/lib/format";
import { useScope } from "@/lib/workspace";
import { Card } from "./SettingsView";

export function TeamNotesCard() {
  const { workspace } = useScope();
  const qc = useQueryClient();
  const key = ["team", workspace.id];
  const q = useQuery({ queryKey: key, queryFn: () => api.get<TeamBucket | null>(`/api/team?workspace=${encodeURIComponent(workspace.id)}`), enabled: !!workspace.id });
  const refresh = () => qc.invalidateQueries({ queryKey: key });
  const team = q.data ?? null;
  return (
    <Card title="Team notes" end={team ? <ActionButton name="team.disconnect" params={{ workspace: workspace.id }} onDone={() => { toast("Team bucket disconnected"); return refresh(); }} /> : undefined}>
      <span className="text-[12px] text-ink-3">A private Hugging Face bucket that receives every new note about a GitHub item in {workspace.name || "this workspace"}: your agents' notes, Home's own and yours. Every member of the bucket reads every note. A note that cannot be uploaded is not sent; older Home notes stay on Home.</span>
      {q.isLoading ? <Loading what="team bucket" /> : q.error ? <ErrorState error={q.error} /> : team?.pending ? <Pending team={team} onDone={refresh} /> : team ? <Connected team={team} /> : <ConnectForm workspace={workspace.id} onDone={refresh} />}
    </Card>
  );
}

function Connected({ team }: { team: TeamBucket }) {
  return (
    <div className="grid gap-1 text-[13px]">
      <div className="flex flex-wrap items-center gap-2">
        <a className="font-semibold text-ink" href={`https://huggingface.co/buckets/${team.bucket}`} target="_blank" rel="noreferrer">{team.bucket}</a>
        {team.error ? <StatusBadge tone="failed" label="Last upload failed" title={team.error} /> : <StatusBadge tone="done" label="Read and write checked" />}
        {team.dry_run && <StatusBadge tone="idle" label="Local folder (dry run)" />}
      </div>
      <span className="text-ink-2">Repositories: {team.repos.join(", ")}</span>
      <span className="text-[12px] text-ink-3">Written as {team.hf_account} on Hugging Face and {team.github_login} on GitHub · checked {ago(team.checked_at)}</span>
      {team.error && <span className="text-[12px] text-danger">{team.error}</span>}
    </div>
  );
}

/** A setup that Home's checks refused: notes of the workspace are refused (never kept on Home) until it works. */
function Pending({ team, onDone }: { team: TeamBucket; onDone: () => unknown }) {
  return (
    <div className="grid gap-2 text-[13px]">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-semibold text-ink">{team.bucket}</span>
        <StatusBadge tone="failed" label="Setup not finished" title={team.error ?? undefined} />
      </div>
      <span className="text-[12px] text-danger">{team.error}</span>
      <span className="text-[12px] text-ink-3">Until it works, Home refuses this workspace's new notes and suggestions as not sent: they never stay on Home instead. Fix the access and connect again, or disconnect to keep new notes on Home.</span>
      <ConnectForm workspace={team.workspace_id} onDone={onDone} initial={team} />
    </div>
  );
}

function ConnectForm({ workspace, onDone, initial }: { workspace: string; onDone: () => unknown; initial?: TeamBucket }) {
  const [bucket, setBucket] = useState(initial?.bucket ?? "");
  const [repos, setRepos] = useState(initial?.repos.join(", ") ?? "");
  const list = repos.split(/[\s,]+/).map((r) => r.trim()).filter(Boolean);
  return (
    <div className="grid gap-2 text-[13px]">
      <div className="flex flex-wrap gap-2">
        <label className="grid gap-1"><span className="text-ink-2">Bucket</span><input className="field-input" placeholder="my-org/team-notes" value={bucket} onChange={(e) => setBucket(e.target.value)} /></label>
        <label className="grid min-w-0 flex-1 gap-1"><span className="text-ink-2">Repositories (owner/name, comma-separated)</span><input className="field-input" placeholder="my-org/my-repo" value={repos} onChange={(e) => setRepos(e.target.value)} /></label>
      </div>
      <div className="flex items-center gap-2">
        <ActionButton name="team.connect" primary disabled={!bucket.trim() || !list.length} body={() => ({ workspace, bucket: bucket.trim(), repos: list })} onDone={() => { toast("Team bucket connected"); return onDone(); }} onError={(e) => { toastError(e); void onDone(); }} />
        <span className="text-[12px] text-ink-3">Home checks that its Hugging Face login can read and write this private bucket. Create the bucket and share it with your team on Hugging Face, or from the Chrome extension.</span>
      </div>
    </div>
  );
}
