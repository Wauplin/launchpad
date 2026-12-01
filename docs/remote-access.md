# Remote access and phones

Home serves the app and every record. Your browsers and phones are clients of Home: they see the same agents, drafts and review state. Agents run on runners, which connect to Home on their own (see [Home and runners](home-and-runners.md)).

```mermaid
flowchart LR
    subgraph H["Home (Space or your server)"]
        D["launchpad daemon<br/>records, Home Git"]
    end
    T[Private HTTPS<br/>Hub sign-in or Tailscale Serve] --> D
    P[Phone] -->|paired browser| T
    L[Laptop browser] -->|paired browser| T
    R1[Runner: Linux machine] -->|outbound WebSocket| D
    R2[Burst job] <-->|tunnel| D
```

A Home in a Hugging Face Space is reached at the Space's address, behind the Hub's sign-in. There, **Settings → Devices** (in the Settings list like on any Home) lists only connected apps (the Chrome extension and the desktop companion), with **Revoke**, and holds Phone notifications; browsers need no pairing. The rest of this page is about a self-hosted Home.

By default the daemon listens only on `127.0.0.1`. Every paired browser has full access to Launchpad, so only pair your own devices and keep the daemon on a private network.

## Pair a device

1. On a paired device, open **Settings → Devices → Create pairing link** (or run `launchpad pair` on Home's machine to print a QR code).
2. Scan the QR code with your phone, or open the link in the other browser.
3. Enter a device name and click **Pair browser**.

Pairing links work once and expire after five minutes. Browser credentials last one year. **Settings → Devices** lists every paired device with its kind (Browser, Chrome extension or Desktop companion) and when it was last active. **Revoke** signs a device out and closes its live streams; **Sign out** does the same for this browser. Both ask you to confirm first.

![Settings → Devices](images/devices.webp)

**Reverse pairing**: on the unpaired browser, choose **Show pairing code**. On a paired device, enter the eight-character code in **Settings → Devices** and click **Approve browser**. Keep the requesting tab open until approval. Only approve a code you can see on your own device. When the code comes from the desktop companion, the dialog says so and the button reads **Approve desktop companion**.

The [Chrome extension](../extension/README.md) pairs the same way with **Use an address**: it shows the code in its side panel. With a Home in a Space, it uses Sign in with Hugging Face instead. Either way, it shows in **Settings → Devices** as “Chrome on <system>”, and **Revoke** disconnects it at once.

The [Linux desktop companion](desktop.md) is another client of the same kind. It pairs with a code like a browser (or connects to a Space through the gateway) and shows in **Settings → Devices** as a Desktop companion.

## Reach Home from other devices

### Tailscale (recommended)

With [Tailscale](https://tailscale.com/) running on Home's machine, Launchpad discovers it at startup:

- If a private [Tailscale Serve](https://tailscale.com/kb/1312/serve) HTTPS route points to the daemon's port, pairing links use that HTTPS URL.
- Otherwise the daemon also listens on its tailnet IP, and pairing links use plain HTTP on the tailnet.

To set up HTTPS, open **Settings → Devices → Pair a device** and click **Run command**. Launchpad runs a fixed `tailscale serve --bg` command for this daemon only. It never overwrites other routes and refuses public Funnel ports. You can also run it yourself:

```sh
tailscale serve --bg 7317
```

HTTPS is required for installing Launchpad as an app on a phone. Set `[server] auto_tailnet = false` to disable discovery.

### Another reverse proxy

Set the exact external origin in `config.toml` and restart the daemon:

```toml
[server]
bind = "127.0.0.1"
public_origin = "https://launchpad.example.com"
```

- Serve Launchpad at the root of a host name, not under a path prefix.
- Forward `/`, `/api/*` and `/ws` (runners use `/api/runners/tunnel`) to `http://127.0.0.1:7317`, with WebSocket upgrades and long-lived connections. Do not buffer `/api/events`, the server-sent events stream of the Chrome extension.
- Preserve the browser's `Host` and `Origin` headers.
- Never expose port 7317 directly to the internet. Put a VPN or an identity-aware proxy in front.

## Phone layout

Screens narrower than 720 px get a phone layout (or choose it in **Settings → This device → Appearance**):

- Tabs: **Today** (what waits for you, with the card buttons in place), **Chats**, **Agents** and **More**. A tab shows an amber count when something there needs you.
- **Chats** lists every chat with the workspace's bots and every channel and DM, grouped by state like the laptop's list (Needs you, Unread, Running, Quota paused, Sleeping, Failed, Done, Channels, Archived), with the same rows, search, **Bots** filter and **⋯** (Pin, Rename, Archive or Unarchive, Open in Agents; Settings for a channel). See [Chats](bots.md#chats). **New chat** in the bar opens the tiles of every bot and channel, alphabetical, each with a gear for its settings; a bot's tile starts a new chat, and **New bot** and **⋯ → New channel** create one. Tap the tab again to open the last chat or channel. A chat that needs you, and a channel that mentions or asks you, add to the tab's count. A bot's Today card and its phone notifications open its chat; the full trace stays in Agents (**⋯ → Open in Agents** on the chat's row), and a bot's session page there links back to the chat. Over a chat's message box, the bot's starters show as quick chips, as on a laptop: they send common questions (**What needs me?**, **How are my agents doing?**) or start a message for you to finish (**Start an agent to …**). They are normal messages, hidden once the box has text, attachments, context or presets.
- **More** lists Schedules, Folders, Knowledge, Folios (with your unsent marks), Terminals, Settings and Finish setup, each with its state (for example a failed routine).
- The workspace button at the top left opens the workspace sheet: one row per workspace with the count of what waits in it; tap one to switch, or **New workspace**. The button shows how many items wait in the other workspaces.
- Each screen has one title bar. On a tab page (Today, Chats, Agents, More and the pages listed in More), it shows the workspace button, the section title, the page's main button and **⋯** when it has them (**New chat** on Chats, **Add folder** on Folders, **⋯** on Knowledge), and the status button. The page content starts right under the bar. On a detail page (an agent, a chat, a bot's or channel's settings, a channel or DM, a Local PR, a folder, Files, a Settings page, Setup, a routine or a scheduled launch), it shows **‹**, the page title and **⋯** with the page's other actions. **‹** returns to the page you came from, or to the page's list when you opened it from a link or a notification. Files goes back to the page that opened it, even after you opened several files.
- Android's back button does the same as **‹**, one step at a time: it first closes the topmost menu, sheet, the composer (its draft is kept), the full-screen or Reply mode of a session, an opened Today card, the Files tree or an image; then it goes back one page (a note back to Knowledge, a Local PR file back to its file list). From any tab, back goes to Today, and back on Today leaves the app. A page opened from a link or notification has Today and its list under it. Unsaved text in an editor (BOT.md, a note, a Local PR description) is kept when back closes it and shows "Draft kept" when you return.
- Pull down Today or Agents from the top to refresh them. Today keeps its scroll position and open cards while you visit other pages.
- The status button turns amber with a count when something is wrong: no connection, Home unreachable, outdated, offline or refused runners, a missing harness that a profile uses, quota near its limit or without a fresh reading, a spending limit reached, or a low GitHub rate limit. Its sheet says why, with a link to the page that fixes it. On a detail page, the status button shows only while something is wrong.
- **Files** shows the open file right under the bar. The bar holds the file name and the tree button (**Tree and search**); the row under it has the folder path, **Find**, **Preview** and **⋯** as icons. Each opened file is a step of **‹**, so there are no file tabs.
- Short status messages (with **Undo** when there is one) show under the title bar, so they never cover the tab bar.
- On a Hugging Face Space opened from its huggingface.co page, the Hub draws a floating button over the bottom-right corner. The phone layout keeps that corner free: the tab bar leaves an empty fifth slot, and message boxes, the composer's **Launch**, sheets and the terminal keys keep their buttons out of it.
- A chat fills the screen. The bar shows **‹** (back to the list), the chat's title with its bots and status under it, the archive icon and a gear for the bot's settings. A channel's bar has a gear for its settings too. A bot's or channel's settings are a page of their own, opened from the gear of its tile; **‹** or Android back returns, with your unsent text still in the chat's box. Cards are one line each, with the title and its second line on up to two lines and a button without its icon. See [The bot's page](bots.md#the-bots-page).
- Session pages have Summary, Trace and Changes. **⋯ → Rename** renames the agent. A bottom bar holds **Reply** and the session's main action, or **Merge into** the base branch when merging is safe and no question is open; the next steps in Summary then do not repeat Merge. **Reply** opens the message box; it stays open while it holds a draft, and opens by itself when you answer a question. In Summary or Trace, tap the expand icon beside the view tabs to fill the screen with a compact header. Tap collapse to restore the layout and your draft. **Stop** of an agent that asks a question is in **⋯**.
- The Local PR bar holds one button: **Publish** (its branch name and draft options are in its sheet) for a folder on GitHub, else **Merge**; the others are in **⋯**. Today's **Start all** shows in the Approve filter.
- Tap an image in a trace or chat to view it full screen (pinch to zoom, **Download**, **✕** or back to close).
- **Settings** gives access to every settings page, including profiles, tools, Home and runners and This device → Appearance (zoom, theme and layout), grouped like the laptop: Workspace, Agents, Integrations, Machines, This device, Help and the setup checklist. On a Settings page, **‹** goes back to Settings.

<table>
  <tr>
    <td><img src="images/phone-today.webp" alt="Today on a phone" width="300"></td>
    <td><img src="images/phone-session.webp" alt="A session on a phone, with Reply and Merge into main" width="300"></td>
  </tr>
</table>

### Install as an app and get notifications

Open the paired HTTPS origin in the phone's browser and use **Install** or **Add to Home Screen**.

On Android, open Home in Chrome and use the menu → **Install app**. A long press on the app icon shows the shortcuts **Ask**, **Today** and **New agent**, and other apps can share a link or text to Launchpad: it opens the composer with the shared text as the prompt. The installed app keeps its page and assets, so it still opens when the phone is offline and shows the lists it saved last. On a private Hugging Face Space, the page fetches the manifest with your Hub sign-in. If Chrome still offers only **Add to Home Screen**, open `chrome://inspect` on a computer with the phone plugged in, inspect the page and read the reason under **Application → Manifest**.

Home sends notifications only to the Android app: once a Firebase key is saved in **Settings → Devices → Phone notifications** and the app is signed in, Home wakes the phone (the wake-up carries no text) and the app shows questions, failures, bot answers, finished agents and routine reports from Home's own list. Home shows no desktop or Web Push notifications. On Ubuntu, the optional [desktop companion](desktop.md#notifications) shows its own desktop notifications of what needs you.

## Run Home on your own server

On a Linux server (a VPS, a home server or a desktop that stays on), install Home:

```sh
packaging/install.sh --headless             # build from source
packaging/install.sh --headless --prebuilt  # from an extracted prebuilt package
```

This installs `~/.local/bin/launchpad` and the systemd user unit, which runs Home (`launchpad daemon`), and enables lingering so Home starts at boot and survives logout. Then:

1. Set up Tailscale Serve (see above) or a private reverse proxy.
2. Run `launchpad pair` over SSH and scan the QR code.
3. Sign Home in to GitHub with `gh auth login` on the server, and open **Finish setup** for the other steps.
4. Pair at least one runner (see [Home and runners](home-and-runners.md#pair-a-runner)). Home runs no agents.
5. Routines run in the time zone of the browser that saved them; set `[home] time_zone` (or the server's time zone) for the rest.

Operations:

- Restarting Home does not stop agents: they keep running on their runners, which resend what Home missed when the link is back. Restarting a runner interrupts its running turns.
- Set `[home] backup` to a folder (or a bucket) for Home backups, or back up `state.db` while Home runs: `sqlite3 ~/.local/share/launchpad/state.db ".backup /backups/launchpad-state.db"`.
- Logs: `journalctl --user -u launchpad -f`.

## Several devices at once

- Only a window that you used in the last minute marks sessions as seen or suppresses notifications, so an unattended laptop does not hide work from your phone.
- Composer drafts, PR viewed markers and unsent review comments are stored by the daemon and shared between devices.
- After a network drop, the UI reconnects and replays missed updates.
