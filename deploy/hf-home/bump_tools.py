"""Bumps the agent CLI and oracle tool pins of Home's image and Burst jobs in release.json, with the rule runners follow
on their own (launchpad_setup::cli_update): Claude Code and Codex (FOLLOW_LATEST) to npm's `latest`, also a new major
version; the other tools to the newest release of the same major version (semver; for 0.x the same minor): OpenCode
from npm, Ruff from PyPI, slackline from its GitHub releases. A new major version of those is only reported; pass
--major to pin it. Monty's worker is not bumped here: it speaks the protocol of the monty crates Home is built with, so
its pin changes only together with theirs (`crates/automation/Cargo.toml`). Run it from the repository root, review the
diff, then commit: the next release (or main package) builds the image with the new pins.

CI runs `--only claude,codex --release <package>/release.json` on a copy of release.json when it packages a release or
main build, so every new image gets the newest Claude Code and Codex while the package still names exact versions.

    python3 deploy/hf-home/bump_tools.py [--major] [--dry-run] [--only tool,...] [--release <file>]
"""
import argparse
import json
import re
import urllib.request
from pathlib import Path

PACKAGES = {"claude": "@anthropic-ai/claude-code", "codex": "@openai/codex", "opencode": "opencode-ai"}
# Pinned to npm's `latest` whatever its version (CliPackage::follow_latest): their vendors support only the newest release.
FOLLOW_LATEST = {"claude", "codex"}
PYPI = {"ruff": "ruff"}
GITHUB = {"slackline": "co42/slackline"}
# The archive install_tools.py downloads per GitHub tool; its digest is pinned in release.json's "checksums", so the
# image build never calls api.github.com (the Space builder's shared address hits its rate limit).
ASSETS = {"slackline": "slackline-v{v}-x86_64-unknown-linux-gnu.tar.gz"}
RELEASE = Path(__file__).with_name("release.json")
SEMVER = re.compile(r"v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+.*)?")


def parse(v):
    m = SEMVER.fullmatch(v.strip())
    return (int(m[1]), int(m[2]), int(m[3]), m[4] or "") if m else None


def line(v):
    """The versions compatible with v: same major; for 0.x the same minor; for 0.0.x only v."""
    major, minor, patch, _ = v
    return (0, 0, patch) if major == 0 and minor == 0 else (0, minor, 0) if major == 0 else (major, 0, 0)


def key(v):
    return (v[0], v[1], v[2], v[3] == "", v[3])


def plan(installed, latest, versions=(), follow_latest=False):
    """(auto, major): the newest compatible release, and latest when it is a new major version. follow_latest: latest
    is auto, also a new major version."""
    i, l = parse(installed), parse(latest)
    if not i or not l or key(l) <= key(i) or l[3]:
        return None, None
    if follow_latest or line(l) == line(i):
        return latest, None
    ok = [(parse(v), v) for v in versions]
    ok = [(p, v) for p, v in ok if p and not p[3] and line(p) == line(i) and key(p) > key(i)]
    return (max(ok, key=lambda x: key(x[0]))[1] if ok else None), latest


def npm(path, accept="application/json"):
    req = urllib.request.Request(f"https://registry.npmjs.org/{path}", headers={"Accept": accept})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def get(url):
    req = urllib.request.Request(url, headers={"Accept": "application/json", "User-Agent": "launchpad-bump-tools"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def pypi_versions(doc):
    """(latest, versions) of a PyPI project's JSON: its current version and every release with a file left unyanked."""
    versions = [v for v, files in doc["releases"].items() if any(not f.get("yanked") for f in files)]
    return doc["info"]["version"], versions


def github_versions(releases):
    """(latest, versions) of a GitHub releases list: the newest published, stable semver tag, without its "v"."""
    versions = [r["tag_name"].removeprefix("v") for r in releases if not r.get("draft") and not r.get("prerelease")]
    ok = [v for v in versions if parse(v) and not parse(v)[3]]
    return (max(ok, key=lambda v: key(parse(v))) if ok else None), versions


def asset_digest(release, name):
    """The SHA-256 GitHub records for a release asset, without its "sha256:" prefix."""
    digest = next(a for a in release["assets"] if a["name"] == name).get("digest") or ""
    if not digest.startswith("sha256:"):
        raise ValueError(f"{name}: GitHub records no SHA-256 digest")
    return digest.removeprefix("sha256:")


def releases(tool):
    """(latest, versions) of a tool's source; versions is None when only latest was read (npm, until a major shows)."""
    if tool in PACKAGES:
        return npm(PACKAGES[tool].replace("/", "%2F") + "/latest")["version"], None
    if tool in PYPI:
        return pypi_versions(get(f"https://pypi.org/pypi/{PYPI[tool]}/json"))
    return github_versions(get(f"https://api.github.com/repos/{GITHUB[tool]}/releases?per_page=100"))


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--major", action="store_true", help="also pin new major versions")
    ap.add_argument("--dry-run", action="store_true", help="print the changes, write nothing")
    ap.add_argument("--only", help="comma-separated tools to bump (default: all)")
    ap.add_argument("--release", type=Path, default=RELEASE, help="the release.json to change (default: this folder's)")
    args = ap.parse_args()
    release_file = args.release
    data = json.loads(release_file.read_text())
    changed = False
    tools = [*PACKAGES, *PYPI, *GITHUB]
    if args.only:
        only = [t.strip() for t in args.only.split(",") if t.strip()]
        unknown = [t for t in only if t not in tools]
        if unknown:
            ap.error(f"unknown tools: {', '.join(unknown)}")
        tools = [t for t in tools if t in only]
    for tool in tools:
        pinned = data["tools"][tool]
        latest, versions = releases(tool)
        follow = tool in FOLLOW_LATEST
        auto, major = plan(pinned, latest or "", versions or (), follow)
        if major and versions is None:
            versions = npm(PACKAGES[tool].replace("/", "%2F"), "application/vnd.npm.install-v1+json")["versions"].keys()
            auto, major = plan(pinned, latest, versions, follow)
        target = major if major and args.major else auto
        if major and not args.major:
            print(f"{tool}: {major} is a new major version (pinned {pinned}); --major pins it")
        if target:
            print(f"{tool}: {pinned} -> {target}")
            data["tools"][tool] = target
            changed = True
        checksums = data.setdefault("checksums", {})
        if tool in ASSETS and (target or tool not in checksums):
            version = data["tools"][tool]
            release = get(f"https://api.github.com/repos/{GITHUB[tool]}/releases/tags/v{version}")
            digest = asset_digest(release, ASSETS[tool].format(v=version))
            if checksums.get(tool) != digest:
                print(f"{tool}: checksum of {version} pinned")
                checksums[tool] = digest
                changed = True
    if changed and not args.dry_run:
        release_file.write_text(json.dumps(data, indent=2) + "\n")
    if not changed:
        print(f"{release_file} is up to date")


if __name__ == "__main__":
    main()
