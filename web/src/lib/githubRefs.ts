// Short GitHub references in prose (`huggingface/huggingface_hub#5516`): GitHub's owner and repository characters, a
// word boundary before the owner (not inside a URL, a path or an address) and none after the number. The Markdown
// renderer links them to github.com (`components/Markdown.tsx`); Home finds the same ones in bots' answers to tag
// their chats (`github::items_in_text`).

const SHORT_REF = /(?<![\w./@#:\\-])([A-Za-z0-9][A-Za-z0-9-]{0,38})\/([A-Za-z0-9._-]{1,100})#([1-9]\d{0,9})(?![\w-])/g;

export type ShortRef = { index: number; text: string; repo: string; number: number; url: string };

/** The `owner/repo#N` references of plain text (no code, no links), in order. */
export function shortRefs(text: string): ShortRef[] {
  const out: ShortRef[] = [];
  if (!text.includes("#")) return out;
  for (const m of text.matchAll(SHORT_REF)) {
    if (m[2] === "." || m[2] === "..") continue;
    const repo = `${m[1]}/${m[2]}`;
    out.push({ index: m.index ?? 0, text: m[0], repo, number: Number(m[3]), url: `https://github.com/${repo}/issues/${m[3]}` });
  }
  return out;
}
