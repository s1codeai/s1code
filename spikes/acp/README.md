# spikes/acp

Spike B（ACP 兼容矩阵）与 Spike C（rmcp stdio 连通）的代码与产物。结论见 `docs/spikes/spike-b.md` 与 `docs/spikes/spike-c.md`。

| 路径 | 内容 |
| :--- | :--- |
| `package.json` | 本地安装的 ACP 适配器：`@agentclientprotocol/claude-agent-acp` 0.113.0、`@agentclientprotocol/codex-acp` 2.12.1 |
| `driver/acp-client.mjs` | 原始 JSON-RPC 客户端：逐帧录制，实现 `terminal/*` |
| `driver/run.mjs` | 跑单个场景：`node driver/run.mjs --agent claude --scenario execute [--term-meta] [--protocol 2] [--env K=V] [--user-settings]` |
| `driver/scenarios.mjs` | 场景定义与三档 modeId 映射 |
| `driver/run-all.sh` | 重跑全部场景，然后脱敏并校验 |
| `driver/redact.mjs` | `.raw/` → `fixtures/` 的脱敏 |
| `driver/check-fixtures.mjs` | 校验每份 Fixture 完整、请求均有响应 |
| `driver/analyze.mjs`、`driver/brief.mjs` | 录制摘要 |
| `driver/reset-sandbox.sh` | 从 `sandbox-template/` 重建 `sandbox/<agent>/` |
| `sandbox-template/` | 一次性沙盒仓库模板（带一个失败测试的极小 JS 项目） |
| `mcp-probe/` | rmcp 3.12 stdio MCP server，工具 `s1_probe` |
| `fixtures/` | 已脱敏的原始报文，`<agent>-<scenario>.jsonl` |

被忽略的目录：`node_modules/`、`sandbox/`、`.raw/`（未脱敏的原始录制、stderr、probe 日志）、`mcp-probe/target/`。

```sh
npm install
cargo build --release --manifest-path mcp-probe/Cargo.toml
driver/run-all.sh
```

全部场景会使用本机已登录的 Claude 与 Codex 账号，产生少量真实费用。
