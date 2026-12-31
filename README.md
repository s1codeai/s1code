<p align="center">
  <a href="https://s1code.dev">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme-dark.png">
      <img src=".github/assets/readme-light.png" alt="s1code. Every agent. Native speed.">
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://s1code.dev">Website</a> ·
  <a href="#download">Download</a> ·
  <a href="https://s1code.dev/privacy">Privacy</a>
</p>

s1code runs Claude Code, Codex, Gemini and your other coding agents side by side in one native app, on your computer or on remote ones. The window is made of real macOS views. The core and the daemon behind it are written in Rust.

## Performance

| | s1code |
| :--- | ---: |
| Launch to a window on screen | 188 ms |
| Memory, idle | 84 MB |
| Memory, five chats streaming at once | 101 MB |
| CPU, five chats streaming at once | 17% of one core |
| CPU, idle | 0.2% of one core |
| Daemon alone, as it runs on a server | 6 MB |

Measured on 30 December 2026 with a 0.1.5 nightly build on a Mac mini (M4, 16 GB). Each figure except the daemon's is the median of three runs. Every chat streamed a scripted answer at 80 tokens per second. The figures cover s1code's own two processes, not the agents, which are separate programs.

## What you get

- **Your agents, as you already run them.** s1code starts the agent CLIs installed on your machine and uses their sign-ins, subscriptions, hooks, skills and MCP servers. There are no keys to paste.
- **Chats that lead other chats.** Any chat can hand work to chats on other agents. Their approvals come back to the chat you are watching.
- **Projects.** Give a project a goal. It starts the chats it needs, reports results and asks you when a decision is yours. From v0.1.5.
- **A text-first interface.** The agent's answer is the largest thing on the page. Each tool call is one gray line, and detail opens when you ask for it.
- **A worktree per chat.** A chat can work in its own git worktree. Commit, push, open the pull request and read CI logs from the same window. GitHub only.
- **Checkpoints.** Every turn is saved, so you can go back to before any message, files included.
- **Remote machines.** Add a server or another computer over SSH, S1 Connect, Tailscale or a link. Its chats appear next to your local ones.
- **No telemetry.** No analytics, usage tracking or crash reporting. [Privacy](https://s1code.dev/privacy) lists every request the app makes.

## Download

[Code signing policy](#code-signing-policy)

| Platform | Installer |
| :--- | :--- |
| macOS 14+ on Apple silicon | [s1code-macos-arm64.dmg](https://github.com/s1codeai/s1code/releases/latest/download/s1code-macos-arm64.dmg) |
| macOS 14+ on Intel | [s1code-macos-x64.dmg](https://github.com/s1codeai/s1code/releases/latest/download/s1code-macos-x64.dmg) |
| Windows 10 and 11 on x64, preview | [s1code-windows-x64-setup.exe](https://github.com/s1codeai/s1code/releases/latest/download/s1code-windows-x64-setup.exe) |
| Linux desktop | In progress |

On macOS, open the disk image and drag **s1code** onto **Applications**. On Windows, run the installer and open **s1code** from the Start menu. Windows may warn about an unknown publisher. Later updates arrive in the app.

The [releases page](https://github.com/s1codeai/s1code/releases/latest) also has the headless daemon for Linux, macOS and Windows, and a signed `SHA256SUMS`.

## Agents

Install and sign in to an agent with its own CLI first. s1code finds it and shows only the controls that agent supports.

| Agent | Command s1code runs | Protocol |
| :--- | :--- | :--- |
| Claude Code | `claude` | stream-json |
| Codex | `codex app-server` | JSON-RPC |
| Gemini | `agy acp` | ACP |
| Grok Build | `grok agent stdio` | ACP |
| DeepSeek Harness | `dsh --profile acp` | ACP |
| pi | `pi --mode rpc` | JSONL RPC |
| OpenCode | `opencode serve` | HTTP + SSE |
| Any other ACP agent | your command, or one from the ACP registry | ACP |

## Remote machines

Choose **Add machine** in **Settings › Machines** and pick how to reach it:

- **SSH.** Type the address, username and password of a server. s1code sets itself up there and keeps working after you close the app.
- **S1 Connect.** For your own machines on any network. Sign in with the same account and turn on S1 Connect on the other computer. On a server, run one command and approve it in the app (from v0.1.4):

  ```sh
  curl -fsSL https://github.com/s1codeai/s1code/releases/latest/download/install.sh | sh -s -- --for you@example.com
  ```

  Run it again with `--uninstall` instead of `--for you@example.com` to remove s1code from that server. Your chats stay there until you delete `~/.s1code`.

- **Link.** Paste a link made with **Invite a device** on another computer, or with `s1-daemon pair` on a server.

That machine's chats then appear next to your local ones. A machine can keep several of these at once, and Tailscale as well. s1code uses the best one and switches on its own when it drops.

S1 Connect is optional. Its relay assigns Cloudflare Tunnel addresses and never carries your sessions. The traffic is encrypted but not yet end to end, because Cloudflare ends TLS at its edge. Turn on **Approve each new device** in the S1 Connect menu under **Settings › Machines** if you want your machine to approve every new device itself. [Privacy](https://s1code.dev/privacy) has the details.

## Repository

| Path | What it is |
| :--- | :--- |
| `crates/s1-daemon` | The daemon: chats, agents, git, GitHub, MCP orchestration, remote access |
| `crates/s1-protocol`, `crates/s1-wire`, `crates/s1-transport` | The contract between daemon and client, and how it travels |
| `crates/s1-claude`, `s1-codex`, `s1-acp`, `s1-pi`, `s1-opencode` | One driver per agent protocol, behind the `s1-provider` trait |
| `crates/s1-client-core`, `app/` | Client state in Rust and the Native Shell TSX interface |
| `infra/relay` | The S1 Connect relay on Cloudflare Workers |
| `infra/site` | The pages at [s1code.dev](https://s1code.dev) |

## Development

Start with [AGENTS.md](AGENTS.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). `./scripts/dev.sh` starts the one preview a worktree needs.

## Credits

s1code was inspired by [T3 Code](https://t3.codes). The way chats start, follow and wake each other comes from T3 Code's orchestrator, rewritten in Rust, and the S1 Connect relay is derived from T3 Code's relay. Thank you to the T3 Code team for building it in the open.

[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists everything s1code takes from other projects. s1code is an independent project. It is not affiliated with or endorsed by T3 Tools, Inc. or the makers of the agents it runs.

## License

s1code is available under the [MIT License](LICENSE). Work by others keeps its own license, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Code signing policy

macOS builds are signed with an Apple Developer ID and notarized. Windows builds are not signed yet, so Windows may warn about an unknown publisher. `SHA256SUMS` lists every file of a release and is signed with the release key.

Releases are built only by the [release workflow](.github/workflows/release.yml), from the source in this repository. The [privacy policy](https://s1code.dev/privacy) describes network access and data handling.
