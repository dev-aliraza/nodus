<p align="center">
<a href="https://saleem-hadad.github.io/nodus/"><img src=".github/assets/screenshot.webp" alt="The Nodus board for a storefront repo. Two session cards sit in a Checkout frame beside the archive pile, and a session started from both is open as a chat on the board. A Tests view lists a failing test circled in red ink, a goal tile shows checkout conversion two thirds of the way to its target, and a red ring marks a session that needs you."></a>
</p>

<h1 align="center">Agentic coding, on one board</h1>

<p align="center">
Chat with Claude Code and OpenAI Codex in live cards on the same board. <br>
See which ones need you, give Claude goals, and start new sessions from what the others already did.
</p>

<p align="center">
<a href="https://github.com/saleem-hadad/nodus/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/saleem-hadad/nodus/ci.yml?branch=main&label=build" alt="Build"></a>
<a href="https://github.com/saleem-hadad/nodus/releases"><img src="https://img.shields.io/github/v/release/saleem-hadad/nodus?label=release" alt="Latest release"></a>
<img src="https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-blue" alt="macOS, Apple Silicon and Intel">
<img src="https://img.shields.io/badge/Windows-x64%20%7C%20Arm-blue" alt="Windows, x64 and Arm">
<a href="LICENSE"><img src="https://img.shields.io/github/license/saleem-hadad/nodus" alt="MIT license"></a>
</p>

<p align="center">
<a href="https://github.com/saleem-hadad/nodus/releases/latest/download/Nodus-arm64.dmg"><strong>Download for Mac</strong></a> ·
<a href="https://github.com/saleem-hadad/nodus/releases/latest/download/Nodus-x64.dmg">Intel</a> ·
<a href="https://github.com/saleem-hadad/nodus/releases/latest/download/Nodus-Setup-x64.exe"><strong>Windows</strong></a> ·
<a href="#linux-desktop"><strong>Linux (.deb)</strong></a> ·
<a href="https://saleem-hadad.github.io/nodus/">Website</a>
</p>

---

## 🚀 Get started

1. Download Nodus for [Apple Silicon](https://github.com/saleem-hadad/nodus/releases/latest/download/Nodus-arm64.dmg) or [Intel](https://github.com/saleem-hadad/nodus/releases/latest/download/Nodus-x64.dmg) and drag it into Applications. On Windows, run the installer for [x64](https://github.com/saleem-hadad/nodus/releases/latest/download/Nodus-Setup-x64.exe) or [Arm](https://github.com/saleem-hadad/nodus/releases/latest/download/Nodus-Setup-arm64.exe). On Linux, [install the desktop package](#linux-desktop).
2. Click **New Project** and pick a repo.
3. In the board’s prompt bar, click the provider name and select **Claude Code** or **OpenAI Codex**. Press **N** to open a card, or type a prompt in the bar to start it with a message.

### Choose a provider

Install and sign in to the CLI you want to use. For Claude, put `claude` on your `PATH`. For Codex, install the CLI and run `codex login` in your terminal. Then start Nodus so it picks up your shell’s `PATH`. [Claude Code setup](https://code.claude.com/docs/en/overview) · [OpenAI Codex CLI setup](https://developers.openai.com/codex/cli/)

On a local board, choose the provider, model, effort and permission in **Settings → Board**, the prompt bar, or when creating a session, view, automation, goal or coordinator. Nodus remembers your last provider and its selections. For Codex, **Ask for approval** opens the card terminal when a decision is needed. **Approve for me** sends requests to Codex for review. **Full access** runs without the Codex sandbox or approval prompts. Saved automations keep their choices for manual and scheduled runs. Click any of the five most recent runs on an automation tile to open its result. Existing sessions keep their provider when reopened. Hosted projects and message-level forks use Claude Code.

To set a rail’s provider, click the provider name in its header and choose **Claude Code** or **OpenAI Codex**. You can also right-click the rail and choose **Provider**. New rails start with your last selected provider. Each rail remembers its own choice for drafting tickets and starting workers or brains. Existing conversations keep their provider.

Local sessions and automations have network access by default, subject to the provider’s permission policies.

## ✨ Features

- 🟠 working · 🔴 needs you · 🔵 done, on every session's card
- Chat with any session right on the board, typed or spoken, with the real `claude` terminal one click away
- Up to four sessions side by side, and **Fork from here** on any reply to try another way
- Start a session from what other sessions already did
- Goals: one session works toward an outcome over days, with how far along it is on a tile
- Action buttons, and automations that run on a schedule
- A coordinator (beta) that every session on the board reports to
- A worktree per session, with the pull requests and servers it started under its card
- A whiteboard Claude can see and draw on: ink, shapes, sticky notes, frames and links
- Views: ask your selected provider for a live table of your deploys or tickets
- ⌘K (Ctrl+K on Windows and Linux) searches everything every session said and did
- An archive of finished sessions. Drag one out to pick it back up
- Sessions keep running when you quit the app, and you can answer them from your phone
- Focus mode hides every project but this week's
- Double-tap ⇧ in any app to start a session, jot a note or reply to one

## Linux desktop

The visual board runs on X11, including XWayland on Wayland desktops. GPUI draws the board using your graphics driver, and WebKitGTK runs embedded views.

For Ubuntu 24.04 and compatible desktops such as Pop!_OS 24.04, download the package for your machine from this repository’s **Releases** page. Run the matching command in your downloads folder, then open **Nodus** from the applications menu.

| Architecture (`dpkg --print-architecture`) | Install command |
| --- | --- |
| `amd64` (Intel or AMD) | `sudo apt install ./Nodus-linux-x64.deb` |
| `arm64` | `sudo apt install ./Nodus-linux-arm64.deb` |

To build from source instead, install [Rust with rustup](https://rustup.rs) and the build dependencies. Run these commands from the repository root.

```sh
sudo apt update
sudo apt install build-essential cmake pkg-config libwebkit2gtk-4.1-dev libfontconfig-dev \
  libx11-xcb-dev libxkbcommon-x11-dev libwayland-dev libssl-dev libzstd-dev
cargo run --locked -p nodus
```

A debug build registers its dock icon on first launch. You can pin **Nodus (Debug)** from the dock. If you already registered that binary as **Nodus**, your existing launcher and pin are used. To register a source-built release binary manually, run the following command.

```sh
python3 packaging/linux/install-desktop.py target/release/nodus
```

Choose **New Project** and select a local folder. Terminal cards work with your shell. Agent cards use the selected provider’s CLI from your `PATH`. The folder picker uses your desktop’s file chooser portal, and saving server credentials uses your desktop’s Secret Service keyring. The Linux build currently omits the global double-Shift shortcut, system screen capture, microphone recording, desktop notifications and automatic desktop updates.

## 🖥️ Run a server

Put your team's projects on a Linux server you run. They show in everyone's grid beside their own, sessions keep going while laptops sleep, and each card works on a branch of its own. Members sign in with GitHub, and pushes go through the server's own GitHub App.

```sh
curl -fsSL https://github.com/saleem-hadad/nodus/releases/latest/download/install-server.sh | sudo bash -s -- --tailscale
```

Then choose **Connect to Server…** in the app. [Running a server](docs/server.md) covers setup and the security rules.

## 🔒 Private by design

Local boards and session records live on your machine. Hosted projects and their sessions live on the server you run. Nodus reads Claude transcripts from Claude Code. For Codex cards it saves the thread ID and a chat transcript in the Nodus data folder. Each CLI sends prompts to its configured provider. Spoken prompts use xAI's speech to text with your own key. Floating capture asks Claude where each capture goes when you send it, so what you send there reaches Anthropic. Answering from your phone uses Claude Code's own Remote Control, which stays off until you turn it on.

## 📖 Learn more

[How it works](docs/how-it-works.md) covers the architecture, every shortcut and the known limitations.

<details>
<summary>Build from source</summary>

You need [Rust](https://rustup.rs) and macOS, Windows or a [Linux desktop](#linux-desktop). Nodus is a native app, written in Rust.

```sh
cargo run -p nodus                    # build and run the app
cargo test --workspace
packaging/macos/bundle.sh arm64       # build the app into dist/
packaging/macos/dmg.sh arm64          # and its DMG (on Windows: packaging/windows/installer.sh x64)
```

More in [Development](docs/how-it-works.md#development).

</details>

## 📄 License

MIT. Made by [Saleem Hadad](https://github.com/saleem-hadad).

⭐ If Nodus saves you time, star the repo. It helps other people find it.

<sub>Nodus is an independent project, not affiliated with or endorsed by Anthropic. Claude is a trademark of Anthropic, PBC.</sub>
