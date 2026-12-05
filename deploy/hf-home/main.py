"""Private Home-only Space. The Hub authenticates visitors; runners keep their own credential."""
import asyncio
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import signal

import aiohttp
from aiohttp import web
import tomlkit

from gateway.proxy import CORS_HEADERS, Proxy, canonical_path, cors, from_extension, from_native, from_phone
from onboarding import KEY_MISMATCH, MIN_KEY, Setup, derive_key


def validate_config(method, value):
    if not isinstance(value, dict):
        raise ValueError("Expected a configuration object")
    if method == "PUT" and value.get("home", {}).get("backup") != "/backups":
        raise ValueError("Home backup is required and its bucket mount is managed by the deployment")


class HomeProxy(Proxy):
    def __init__(self, origin, token, setup, port=7319):
        super().__init__(origin, token, port)
        self.setup = setup

    async def handle(self, request):
        path = self.guard(request)
        if from_extension(request) or from_native(request):
            response = await (self.extension(request, path) if from_extension(request) else self.native(request, path))
            if response is not None:
                return response
        response = await self.setup.handle(request, path)
        if response is not None:
            return response
        body = None
        if path == "/api/config" and request.method in ("PUT", "PATCH"):
            body = await request.read()
            try:
                validate_config(request.method, json.loads(body))
            except (ValueError, AttributeError):
                return web.json_response({"error": "Home backup is required and managed by the deployment; legacy trace sync settings do not apply"}, status=400)
        return await super().handle(request, body=body)

    async def extension(self, request, path):
        """The extension's own routes; None lets a call with its device header through to Home."""
        if request.method == "OPTIONS":
            return web.Response(status=204, headers=CORS_HEADERS)
        if path == "/_home/status" and request.method == "GET":
            return self.status()
        if path == "/_home/extension/connect" and request.method == "POST":
            return await self.connect(request, "/api/devices/extension")
        if path.startswith("/_home/"):
            raise web.HTTPForbidden(text="Not available to the extension")
        return None

    async def native(self, request, path):
        """The own routes of the desktop companion (`X-Launchpad-Client: desktop/…`) and the Android app
        (`android/…`): no Origin, no CORS; None lets a call with its device header through to Home. Each client
        connects only as its own device kind."""
        kind = "phone" if from_phone(request) else "desktop"
        if path == "/_home/status" and request.method == "GET":
            return self.status()
        if path == f"/_home/{kind}/connect" and request.method == "POST":
            return await self.connect(request, f"/api/devices/{kind}")
        if path.startswith("/_home/"):
            raise web.HTTPForbidden(text="Not available to this client")
        return None

    def status(self):
        # Discovery: is this a Launchpad Home, and does it answer? Nothing of the setup page's state.
        return web.json_response({"launchpad": True, "space": self.setup.space, "complete": self.setup.complete,
                                  "unlocked": self.setup.unlocked}, headers={"Cache-Control": "no-store"})

    async def connect(self, request, route):
        """A new device of Home for the extension, the desktop companion or the Android app: the Hub's private-Space check (the owner's
        Hugging Face token) stands for pairing. Home's own route (owner bearer only) creates it."""
        if not self.setup.complete or not self.setup.api:
            return web.json_response({"error": "Finish Home setup first.", "setup": "/_home/setup"}, status=503)
        try:
            body = await request.json()
        except ValueError:
            body = None
        name = " ".join(str(body.get("name", "")).split()) if isinstance(body, dict) else ""
        if not name or len(name) > 80:
            return web.json_response({"error": "Use a device name of 1 to 80 characters"}, status=400)
        try:
            device = await self.setup.api("POST", route, {"name": name})
        except (ValueError, aiohttp.ClientError) as error:
            return web.json_response({"error": str(error) or "Home did not answer"}, status=502)
        return web.json_response({"id": device.get("id"), "device": device.get("device"), "name": name},
                                 headers={"Cache-Control": "no-store"})

    def guard(self, request):
        path = canonical_path(request.raw_path)
        machine = (path in ("/api/runners/request", "/api/runners/tunnel")
                   or re.fullmatch(r"/api/runners/request/[^/]+", path)
                   or path.startswith("/api/git/")
                   or (path.startswith("/api/plain/") and "X-Launchpad-Runner" in request.headers))
        # Native clients have no browser Origin. Browser requests still use the normal CSRF checks.
        if machine and "Origin" not in request.headers and "Sec-Fetch-Site" not in request.headers:
            headers = request.headers.copy()
            headers["Origin"] = self.origin
            return super().guard(request.clone(headers=headers))
        return super().guard(request)


async def verify_private(space):
    # No management credential on Home. Public/protected metadata is readable anonymously; private is not.
    async with aiohttp.ClientSession(trust_env=False) as client:
        async with client.get(f"https://huggingface.co/api/spaces/{space}", timeout=aiohttp.ClientTimeout(total=30)) as r:
            if r.status not in (401, 404):
                raise RuntimeError("Home requires a private Space: anonymous Hub metadata must be denied")


def configure(backup, config):
    if not backup.is_mount() or not os.access(backup, os.W_OK):
        raise RuntimeError("Mount the private backup bucket read-write at /backups before starting Home")
    config.parent.mkdir(parents=True, exist_ok=True)
    # Recover settings before adding the fixed front door. The daemon restores state.db itself.
    if not config.exists():
        data = backup_config(backup / "home")
        if data is not None:
            config.write_bytes(data)
    document = tomlkit.parse(config.read_text() if config.exists() else "")
    document.setdefault("server", {}).update(bind="127.0.0.1", public_origin="https://" + os.environ["SPACE_HOST"], auto_tailnet=False)
    document.setdefault("home", {})["backup"] = str(backup)
    config.write_text(tomlkit.dumps(document))
    config.chmod(0o600)


def backup_config(root):
    """config.toml of the newest backup that has a readable copy: one missing or damaged object never stops Home."""
    for path in sorted((root / "backup").glob("*/manifest.json"), reverse=True):
        try:
            manifest = json.loads(path.read_bytes())
            obj = next(o for o in manifest["objects"] if o["name"] == "config.toml")
            data = (root / "blobs/sha256" / obj["sha256"]).read_bytes()
        except (OSError, ValueError, KeyError, StopIteration) as e:
            print(f"Backup {path.parent.name}: no readable config.toml ({e}), trying an older backup", flush=True)
            continue
        if hashlib.sha256(data).hexdigest() == obj["sha256"]:
            return data
        print(f"Backup {path.parent.name}: config.toml failed its checksum, trying an older backup", flush=True)
    return None


def stop_event():
    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        loop.add_signal_handler(sig, stop.set)
    return stop


MISMATCH_HTML = """<!doctype html><meta charset="utf-8"><title>Launchpad Home: key does not match</title>
<body style="font: 13px system-ui, sans-serif; max-width: 560px; margin: 48px auto; padding: 0 16px; color: #1f2328">
<h1 style="font-size: 18px">Key does not match</h1>
<p>The <code>LP_HOME_KEY</code> Space secret does not open the credentials an earlier Home saved in this bucket, so Home did not start.</p>
<p>In the Space settings, set <code>LP_HOME_KEY</code> to that Home's key, then restart the Space. Nothing in the bucket was changed.</p>
</body>"""


FAILURE_HTML = """<!doctype html><meta charset="utf-8"><title>Launchpad Home: did not start</title>
<body style="font: 13px system-ui, sans-serif; max-width: 720px; margin: 48px auto; padding: 0 16px; color: #1f2328">
<h1 style="font-size: 18px">Home did not start</h1>
<p>Home stopped before it was ready and is waiting here instead of restarting in a loop. It runs no agents, backups or schedules, and nothing in the bucket was changed after the failure.</p>
<pre style="white-space: pre-wrap; padding: 12px; border: 1px solid #d0d7de; border-radius: 6px">{reason}</pre>
<p>The Space logs have the details. Fix the cause, then restart the Space.</p>
</body>"""


async def static_page(stop, html, message):
    app = web.Application()
    app.router.add_route("*", "/{path:.*}", lambda _: web.Response(text=html, content_type="text/html", status=503, headers={"Cache-Control": "no-store"}))
    runner = web.AppRunner(app, access_log=None)
    await runner.setup()
    await web.TCPSite(runner, "0.0.0.0", 7860).start()
    print(f"Home stopped: {message}", flush=True)
    try:
        await stop.wait()
    finally:
        await runner.cleanup()


async def mismatch_page(stop):
    await static_page(stop, MISMATCH_HTML, KEY_MISMATCH)


async def failure_page(reason):
    """Startup failed: explain why on the Space's port until the Space stops, instead of a restart loop."""
    await static_page(stop_event(), FAILURE_HTML.format(reason=html_escape(reason)), reason)


def html_escape(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


class StartupFailed(Exception):
    """Home could not start: shown on the failure page (`failure_page`)."""


class HomeStopped(RuntimeError):
    """Home stopped after it was ready."""


async def main():
    space = os.environ["SPACE_ID"]
    host = os.environ["SPACE_HOST"]
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", space) or not re.fullmatch(r"[a-z0-9-]+\.hf\.space", host):
        raise RuntimeError("Expected an HF Space ID and exact hf.space host")
    await verify_private(space)
    backup = Path("/backups")
    home = Path.home()
    secret = os.environ.pop("LP_HOME_KEY", "").strip()
    key = derive_key(secret) if secret else None
    if secret and key is None:
        raise RuntimeError(f"The LP_HOME_KEY Space secret must have at least {MIN_KEY} characters. Restore its original value.")
    # Home's own HF and GitHub logins: decrypted on this container's disk, encrypted in the bucket.
    os.environ["HF_HOME"] = str(home / ".cache/huggingface")
    os.environ["GH_CONFIG_DIR"] = str(home / ".config/gh")
    configure(backup, home / ".config/launchpad/config.toml")
    bucket = os.environ.get("LP_HOME_BUCKET", space + "-bucket")
    setup = Setup(space, host, bucket, backup / "home/credentials", key)
    if key and not setup.key_matches(key):
        # Home cannot open its credentials or backups with this key: say so instead of restarting in a loop.
        await mismatch_page(stop_event())
        return
    setup.restore()
    await setup.check()
    # The bucket behind /backups: Home checks each backup in the bucket itself (hf), not only in the mount's cache,
    # before its runners drop their records and before an update replaces it (`home_backup::verify`).
    env = dict(os.environ, LAUNCHPAD_HOME_BACKUP=str(backup), LAUNCHPAD_HOME_BACKUP_REMOTE="hf://buckets/" + bucket,
               LAUNCHPAD_PORT="7319", LAUNCHPAD_DELEGATED_ACCESS="true")
    if key:
        env["LAUNCHPAD_HOME_KEY"] = base64.b64encode(key).decode()
    daemon = await asyncio.create_subprocess_exec("launchpad", "daemon", "--role", "home", env=env)
    stop = stop_event()
    runner = api_client = None
    try:
        token_path = home / ".local/share/launchpad/token"
        async with aiohttp.ClientSession() as client:
            for _ in range(600):
                if daemon.returncode is not None:
                    raise StartupFailed(f"The Home daemon exited with code {daemon.returncode} while starting.")
                try:
                    async with client.get("http://127.0.0.1:7319/api/health") as res:
                        if res.status == 200 and token_path.exists():
                            break
                        # The daemon could not start and explains why (its recovery mode).
                        if res.status == 503:
                            reason = (await res.json(content_type=None)).get("recovery")
                            if reason:
                                raise StartupFailed(reason)
                except (aiohttp.ClientError, ValueError):
                    pass
                await asyncio.sleep(1)
            else:
                raise StartupFailed("Home did not answer within ten minutes of starting.")
        proxy = HomeProxy("https://" + host, token_path.read_text().strip(), setup, port=7319)
        api_client = aiohttp.ClientSession(timeout=aiohttp.ClientTimeout(total=60))
        api_headers = {"Host": host, "Origin": "https://" + host, "Authorization": f"Bearer {proxy.token}"}

        async def api(method, path, body=None):
            async with api_client.request(method, "http://127.0.0.1:7319" + path, json=body, headers=api_headers) as res:
                text = await res.text()
                data = json.loads(text) if text.strip().startswith(("{", "[")) else {}
                if res.status >= 400:
                    raise ValueError((data.get("error") if isinstance(data, dict) else None) or f"Home answered {res.status}")
                return data

        setup.api = api
        try:
            await setup.check_home(force=True)
        except Exception:
            pass  # The setup page checks again.
        app = web.Application(client_max_size=4 << 30)
        app.on_startup.append(proxy.start)
        app.on_cleanup.append(proxy.close)
        app.router.add_route("*", "/{path:.*}", proxy.handle)
        app.on_response_prepare.append(cors)
        # Pass request bodies through unchanged: Git gzips large fetch requests and `git http-backend` inflates them.
        runner = web.AppRunner(app, access_log=None, auto_decompress=False)
        await runner.setup()
        await web.TCPSite(runner, "0.0.0.0", 7860).start()
        print(f"Home ready: https://{host}", flush=True)
        stopped = asyncio.create_task(stop.wait())
        exited = asyncio.create_task(daemon.wait())
        await asyncio.wait([stopped, exited], return_when=asyncio.FIRST_COMPLETED)
        stopped.cancel()
        await asyncio.gather(stopped, return_exceptions=True)
        if daemon.returncode is not None and not stop.is_set():
            raise HomeStopped(f"Home exited with {daemon.returncode}")
    finally:
        await setup.close()
        if api_client:
            await api_client.close()
        if runner:
            await runner.cleanup()
        if daemon.returncode is None:
            daemon.terminate()
            # Let the daemon save a final backup before the container exits (best effort: a planned update does not
            # rely on it, its checkpoint is taken and checked before the Space commit).
            await daemon.wait()


async def run():
    try:
        await main()
    except StartupFailed as e:
        await failure_page(str(e))
    except HomeStopped:
        # Home stopped after it was ready: exit, and the Space restarts it.
        raise
    except Exception as e:
        # Before Home was ready (a missing mount, a bad secret): explain instead of restarting in a loop.
        import traceback
        traceback.print_exc()
        await failure_page(f"{type(e).__name__}: {e}")


if __name__ == "__main__":
    asyncio.run(run())
