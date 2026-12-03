// Today cleanup: a preview of what no longer needs you in the workspace's Today (Suggestions and report cards about
// GitHub items now closed or merged, or superseded by a newer one of the same author; finished automation threads
// with nothing waiting), then one confirmed removal of exactly those (`today.cleanup`, which checks each one again
// on Home and reads GitHub again before each write).

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { refreshThreads } from "@/lib/bots";
import { runAction } from "@/lib/actions";
import { ConfirmButton, Empty, ErrorState, Loading } from "@/components/ui";
import { toast, toastError } from "@/components/Toast";
import { Dialog } from "@/features/chats/Dialog";
import type { CleanupPreview } from "@/gen/CleanupPreview";
import type { CleanupOutcome } from "@/gen/CleanupOutcome";

const KIND: Record<string, string> = { suggestion: "Suggestion", report: "Report", thread: "Thread" };

export function TodayCleanupDialog({ workspace, onClose }: { workspace: string; onClose: () => void }) {
  const qc = useQueryClient();
  const preview = useQuery({ queryKey: ["today-cleanup", workspace], queryFn: () => api.get<CleanupPreview>(`/api/context/today-cleanup?${new URLSearchParams({ workspace })}`), staleTime: 0 });
  const items = preview.data?.items ?? [];
  const kept = preview.data?.kept ?? [];

  const apply = async () => {
    try {
      const out = await runAction<CleanupOutcome>("today.cleanup", { workspace }, { ids: items.map((i) => i.id) });
      await Promise.all([qc.invalidateQueries({ queryKey: ["today"] }), qc.invalidateQueries({ queryKey: ["proposals"] }), qc.invalidateQueries({ queryKey: ["suggestions"] }), qc.invalidateQueries({ queryKey: ["sessions"] }), refreshThreads(qc)]);
      const left = out.kept.length + out.failed.length;
      if (out.failed.length) toastError(new Error(`${out.title}. ${out.failed.length} could not be confirmed: check them by hand. ${out.failed[0].title}: ${out.failed[0].reason}`));
      else toast(left ? `${out.title}. ${left} changed since the preview and stayed.` : out.title);
      onClose();
    } catch (e) { toastError(e); }
  };

  return <Dialog title="Clean up Today" wide onClose={onClose}>
    <p className="text-[13px] text-ink-2">Suggestions and reports about GitHub issues and pull requests that are now closed or merged (read on GitHub now, and again before each change), or that a newer one of the same bot replaces, and finished automation threads with nothing waiting. Questions, failures, open items and your own threads stay.</p>
    {preview.isLoading ? <Loading what="Today" /> : preview.error ? <ErrorState error={preview.error} onRetry={() => void preview.refetch()} /> : <>
      {items.length === 0 ? <Empty icon="check">Nothing to clean up.</Empty> : <div className="grid gap-1">
        <b className="text-[13px]">{items.length} to remove</b>
        <ul className="grid rounded-card border border-line">
          {items.map((i) => <li key={i.id} className="flex min-w-0 items-center gap-2 border-b border-line-2 px-3 py-1.5 text-[12px] last:border-b-0">
            <span className="w-20 shrink-0 text-ink-3">{KIND[i.kind] ?? i.kind}</span>
            {i.bot_name && <span className="shrink-0 text-ink-3">{i.bot_name}</span>}
            <span className="min-w-0 flex-1 truncate" title={i.title}>{i.title}</span>
            <span className="min-w-0 max-w-[40%] shrink-0 truncate text-ink-3" title={i.why}>{i.why}</span>
          </li>)}
        </ul>
      </div>}
      {kept.length > 0 && <details className="text-[12px] text-ink-2">
        <summary className="cursor-pointer">{kept.length} stay</summary>
        <ul className="mt-1 grid gap-0.5">
          {kept.map((k) => <li key={`${k.kind}:${k.id}`} className="min-w-0 truncate" title={`${k.title}: ${k.reason}`}>{KIND[k.kind] ?? k.kind} · {k.title}: <span className="text-ink-3">{k.reason}</span></li>)}
        </ul>
      </details>}
      {items.length > 0 && <div className="flex justify-end">
        <ConfirmButton small={false} icon="check" consequence={`Remove these ${items.length} from Today?`} confirmLabel="Clean up" onConfirm={apply}>{`Clean up ${items.length}`}</ConfirmButton>
      </div>}
    </>}
  </Dialog>;
}
