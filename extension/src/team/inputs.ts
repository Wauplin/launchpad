// Pure helpers of the team bucket setup and pages (no Chrome, no network): what a person types, the bucket's README and
// the item of a github.com URL. Tested in tests/teamInputs.test.ts.

/** An error a person can act on (the worker's RequestError has the same shape). */
class InputError extends Error {}

const BUCKET = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,95}\/[A-Za-z0-9][A-Za-z0-9_.-]{0,95}$/;
const REPO = /^[a-z0-9-]{1,39}\/[a-z0-9_.-]{1,100}$/;

/** Pure: a bucket id typed by a person (`namespace/name`, or its Hub URL). */
export function bucketId(input: string): string {
  const s = input.trim().replace(/^https:\/\/huggingface\.co\/buckets\//, "").replace(/^hf:\/\/buckets\//, "").replace(/\/+$/, "");
  if (!BUCKET.test(s) || s.split("/").some((p) => p === "." || p === "..")) throw new InputError("A bucket is namespace/name (your account or an organization, then the bucket's name)");
  return s;
}

/** Pure: allowed repositories typed by a person (`owner/repo`, one per line or comma separated), lowercase. */
export function repoList(input: string[]): string[] {
  const out = [...new Set(input.flatMap((r) => r.split(/[\s,]+/)).map((r) => r.trim().replace(/^https:\/\/github\.com\//, "").replace(/\/+$/, "").toLowerCase()).filter(Boolean))];
  for (const r of out) if (!REPO.test(r) || r.endsWith("/.") || r.endsWith("/..")) throw new InputError(`Not a GitHub repository: ${r}`);
  if (!out.length) throw new InputError("Name at least one repository (owner/repo)");
  return out;
}

/** Pure: the body of the request that creates the team bucket (`POST /api/buckets/{namespace}/{name}`). The Hub's
 * field is `visibility`, as its own clients send it; the older `private` flag is not sent, since a server that ignored
 * it would create a public bucket. The caller still checks that the new bucket is private before using it. */
export function newBucketBody(): { visibility: "private"; description: string } {
  return { visibility: "private", description: "Launchpad team notes" };
}

/** Pure: the bucket's README, written once when this browser creates the bucket. */
export function readme(bucket: string): string {
  const repo = "https://github.com/Wauplin/launchpad";
  return `# Team notes\n\nThis private bucket (${bucket}) holds team notes: shared notes and suggestions about GitHub issues and pull requests, written by the team and their agents with [Launchpad](${repo}). Everyone who can read this bucket reads every note.\n\n- Format: [PROTOCOL.md](PROTOCOL.md) (records under \`v1/items/\`).\n- Agent skill: [skills/team-notes/SKILL.md](${repo}/blob/main/skills/team-notes/SKILL.md)\n- Read and write from a terminal or an agent, without a Launchpad Home: [install \`launchpad team\`](${repo}/blob/main/docs/team-notes.md#without-a-home-the-launchpad-team-cli)\n- Install the browser extension: [README](${repo}#install-the-browser-extension)\n`;
}

/** Pure: the `owner/repo`, number and kind of a github.com item page. */
export function itemOfUrl(url: string): { repo: string; number: number; kind: "pr" | "issue" } | null {
  try {
    const u = new URL(url);
    if (u.origin !== "https://github.com") return null;
    const m = u.pathname.match(/^\/([A-Za-z0-9-]+)\/([A-Za-z0-9_.-]+)\/(pull|issues)\/(\d+)(?:\/|$)/);
    if (!m) return null;
    return { repo: `${m[1]}/${m[2]}`, number: Number(m[4]), kind: m[3] === "pull" ? "pr" : "issue" };
  } catch { return null; }
}

