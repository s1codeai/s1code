<p align="center">
  <a href="https://s1code.dev">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="app/assets/logo/mark-inverse.svg">
      <img src="app/assets/logo/mark.svg" width="96" height="96" alt="s1code">
    </picture>
  </a>
</p>

<h1 align="center">s1code</h1>

<p align="center">Many agents. One quiet window.</p>

<p align="center">
  <a href="https://s1code.dev">Website</a> ·
  <a href="#download">Download</a> ·
  <a href="docs/ROADMAP.md">Roadmap</a> ·
  <a href="https://s1code.dev/privacy">Privacy</a>
</p>

s1code is a native workbench for supervising many coding agents from one window, on your machine or on remote ones. A headless Rust daemon does the work and a Native Shell client draws it. There is no Electron, no Chromium and no Node.js inside.

It is [inspired by T3 Code](#inspired-by-t3-code) and follows its contracts and behaviour closely.

## What you get

- **Your agents, as you already run them.** s1code drives the agent CLIs installed on your machine and inherits their sign-ins, subscriptions, hooks, skills and MCP servers. No keys to paste, no tokens resold.
- **A text-first interface.** The agent's answer is the largest thing on the page. Every tool call is one gray line, a whole turn folds into `Worked for 2m 08s`, and detail opens only when you ask for it.
- **A worktree per thread.** Each thread can work in its own git worktree. Commit, push, open the pull request, read CI logs and stack follow-ups from the same window. GitHub only.
- **Checkpoints.** Every turn is captured, so you can go back to before any message, files included.
- **Agents that delegate.** Any thread can hand work to sub-threads on other agents. Approvals bubble up to the thread you are watching.
- **Remote machines.** Add a server or another computer from the app, over SSH, S1 Connect, Tailscale or a link, and keep several of them at once.
- **Small.** The macOS download is 32 MB, signed with Developer ID and notarized by Apple.
- **No telemetry.** No analytics, usage tracking or crash reporting, and nothing to opt out of. [Privacy](https://s1code.dev/privacy) lists every request the app makes.

## Download

[Code signing policy](#code-signing-policy)

| Platform | Installer |
| :--- | :--- |
| macOS 14+ on Apple silicon | [s1code-macos-arm64.dmg](https://github.com/s1codeai/s1code/releases/latest/download/s1code-macos-arm64.dmg) |
| macOS 14+ on Intel | [s1code-macos-x64.dmg](https://github.com/s1codeai/s1code/releases/latest/download/s1code-macos-x64.dmg) |
| Windows 10 and 11 on x64, preview | [s1code-windows-x64-setup.exe](https://github.com/s1codeai/s1code/releases/latest/download/s1code-windows-x64-setup.exe) |
| Linux desktop | In progress ([roadmap M17](docs/ROADMAP.md)) |

On macOS, open the disk image and drag **s1code** onto **Applications**. On Windows, run the installer and open **s1code** from the Start menu. Windows may warn about unsigned or unfamiliar releases. Once installed, open `s1code://` to bring the app to the front. Install the first updater-enabled build manually to receive subsequent in-app updates.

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

Choose **Add machine** in the app and pick how to reach it:

- **SSH.** Type the address, username and password of a server. s1code sets itself up there and keeps working after you close the app.
- **S1 Connect.** For your own machines on any network. Sign in with the same account and turn on S1 Connect on the other computer. On a server, run one command and approve it in the app (from v0.1.4):

  ```sh
  curl -fsSL https://github.com/s1codeai/s1code/releases/latest/download/install.sh | sh -s -- --for you@example.com
  ```

  Run it again with `--uninstall` instead of `--for you@example.com` to remove s1code from that server. Your chats stay there until you delete `~/.s1code`.

- **Link.** Paste a link made with **Invite a device** on another computer, or with `s1-daemon pair` on a server.

That machine's threads then appear next to your local ones. A machine can keep several of these at once, and Tailscale as well. s1code uses the best one and switches on its own when it drops.

S1 Connect is optional. Its relay assigns Cloudflare Tunnel addresses and never carries your sessions. The traffic is encrypted but not yet end to end, because Cloudflare ends TLS at its edge. Turn on **Approve each new device** in the S1 Connect menu under **Settings › Machines** if you want your machine to approve every new device itself. [Privacy](https://s1code.dev/privacy) has the details.

## Repository

| Path | What it is |
| :--- | :--- |
| `crates/s1-daemon` | The daemon: threads, agents, git, GitHub, MCP orchestration, remote access |
| `crates/s1-protocol`, `crates/s1-wire`, `crates/s1-transport` | The contract between daemon and client, and how it travels |
| `crates/s1-claude`, `s1-codex`, `s1-acp`, `s1-pi`, `s1-opencode` | One driver per agent protocol, behind the `s1-provider` trait |
| `crates/s1-client-core`, `app/` | Client state in Rust and the Native Shell TSX interface |
| `infra/relay` | The S1 Connect relay on Cloudflare Workers |
| `infra/site` | The pages at [s1code.dev](https://s1code.dev) |

## Development

Start with [AGENTS.md](AGENTS.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). `./scripts/dev.sh` starts the one preview a worktree needs.

## Inspired by T3 Code

s1code exists because [T3 Code](https://t3.codes) ([pingdotgg/t3code](https://github.com/pingdotgg/t3code)) showed what a control plane for coding agents should be. We read its source before every milestone and follow its contracts and behaviour wherever we can. In particular:

- The agent drivers follow T3 Code's process handling, messages and permission mapping.
- The orchestration MCP tools, their descriptions and the orchestration prompt mirror T3 Code's, with the product name changed. The cases in `evals/mcp-tool-use` are ported from its repository.
- Git, pull request and CI flows, checkpoints, provider settings, usage limits and updates follow T3 Code's contracts.
- Remote pairing, Tailscale routing and the service launcher follow its design. `infra/relay` is derived directly from T3 Code's `infra/relay`; the upstream commit and the MIT notice are in [infra/relay/LICENSE](infra/relay/LICENSE).

### How it differs

| | T3 Code | s1code |
| :--- | :--- | :--- |
| Built with | TypeScript server, Electron 44 | Rust daemon, Native Shell client |
| macOS download | 224 MB | 32 MB |
| Installed size | 546 MB | 69 MB |
| Telemetry | On by default, opt out with `DO_NOT_TRACK=1` | None |
| Platforms | macOS, Windows, Linux, web, iOS, Android | macOS, Windows preview |
| Built-in agents | 9, plus any ACP agent | 6, plus any ACP agent |
| Code hosts | GitHub, GitLab, Bitbucket, Azure DevOps, Forgejo and more | GitHub |
| Only here | Browser preview, phone notifications, voice input, workflows, SSH hosts | Worktree storage budget, commit graph per thread |

Measured on 2026-12-11 with T3 Code 0.1.15 and s1code 0.1.1 on Apple silicon. Download sizes come from the release files and installed sizes from `swift scripts/bench-macos.swift --size-only`.

What is ours is the stack and the surface: a daemon in idiomatic Rust, a native client, and a quieter, text-first interface. The places where s1code knowingly differs from T3 Code are listed in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) §15. If you want the original, with more platforms, phone apps and a far larger community, use T3 Code.

The interface language also draws on Cursor's Agents window.

s1code is an independent project. It is not affiliated with or endorsed by T3 Tools, Inc., and T3 Code's name and logos remain theirs.

## License

s1code is available under the [MIT License](LICENSE). Third-party code retains its original notices, including the [T3 Code relay notice](infra/relay/LICENSE).

## Code signing policy

We are seeking free Windows code signing from [SignPath.io](https://signpath.io/) through the [SignPath Foundation](https://signpath.org/). No current release is signed by the Foundation.

For Foundation signing, only Windows builds produced by the project's [release workflow](.github/workflows/release.yml) from reviewed source are eligible. Repository maintainers review contributions and a designated release approver must authorize each signing request. Signers must use multi-factor authentication on GitHub and SignPath. The [privacy policy](https://s1code.dev/privacy) describes network access and data handling.
