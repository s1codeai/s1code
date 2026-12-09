# s1code

A minimal, text-first workbench for supervising many coding agents from one window, on your machine or on remote ones. A headless Rust daemon does the work; a native NSH client draws it. No Electron, no Chromium, no Node.js.

## Download

| Platform | Installer |
| :--- | :--- |
| macOS 14+ on Apple silicon | [s1code-macos-arm64.dmg](https://github.com/s1codeai/s1code/releases/latest/download/s1code-macos-arm64.dmg) |
| macOS 14+ on Intel | [s1code-macos-x64.dmg](https://github.com/s1codeai/s1code/releases/latest/download/s1code-macos-x64.dmg) |
| Windows, Linux desktop | In progress ([roadmap M17](docs/ROADMAP.md)) |

Open the disk image and drag **s1code** onto **Applications**. Until builds are notarized, macOS blocks the first launch: open **System Settings → Privacy & Security** and click **Open Anyway**.

s1code drives the agent CLIs you already have installed and inherits their configuration: Claude Code, Codex, Gemini (`agy`), DeepSeek Harness, pi, OpenCode, and any ACP agent.

## Development

Start with [AGENTS.md](AGENTS.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
