# s1code 实施路线图

> **近期执行计划**：2026-12 至 2027-02 的顺序、范围与已拍板决策见 [PLAN.md](./PLAN.md)。
> **历史快照说明**：下方 M0/M1 验收记录反映其 2026-11-30 节点状态，M2 勾选框滞后于已实现的 Daemon 与编排工作；当前已落地行为以 [ARCHITECTURE.md](./ARCHITECTURE.md) 与 [ORCHESTRATION.md](./ORCHESTRATION.md) 为准。
> **状态**：定稿 v2（2026-11-30），与 [ARCHITECTURE.md](./ARCHITECTURE.md) 配套。
> 前后端从 M0 起并行：后端按 M0 → M4 推进，前端先用固定场景数据在 NSH 的 Web 目标上开发，到 M1 接入真实 Daemon。
>
> **进度（2026-11-30）**：三个 Spike 完成，`mixed` 方案继续；M0 前后端完成并通过验收；M1 链路已打通，客户端接入本机 Daemon，验收项除需人工确认的几处外都已自动化验证（见 M1 验收）。下一步是 M2。开发与运行方式见 [DEVELOPMENT.md](./DEVELOPMENT.md)。

---

## 前置 Spike

先用最小 Demo 确认三个外部依赖的真实边界，再动手搭骨架。

### Spike A：NSH `mixed` 验证（2–3 天）　✅ [报告](./spikes/spike-a.md)（第 5、6 项与手感待人工确认，步骤见报告 §6）

建一个 `nsh init --template mixed` 工程，做一屏：流式 Markdown、一个 Diff、多行输入框、500 条变高列表。逐项记录结果。

| # | 验证项 | 通过标准 |
| :--- | :--- | :--- |
| 1 | Rust 后台线程每秒 60 批更新写入界面 | 滚动与输入不掉帧 |
| 2 | 能否从自有线程直接回推界面 | 记录结论；不可行则按 `background` + `spawn` 的模型 |
| 3 | `List` 500 条变高行，贴底跟随，向上加载更早内容 | 位置不跳动 |
| 4 | `TextView` 流式 Markdown，含代码块 | 逐段出现，不整段重排 |
| 5 | `DiffView` 2000 行 | 滚动流畅 |
| 6 | `Input` 多行，macOS 中文输入法 | 候选词与组合态正常 |
| 7 | `ext/` 下的 nshm 依赖根 workspace 里的 crate；能否成为 workspace 成员 | 能构建；记录锁文件方案 |
| 8 | 同一工程 `--target web` 运行，联网代码按 `cfg` 裁剪 | 固定场景在浏览器里可用，TSX 热更新生效 |
| 9 | `locales/app.yml` 热更新、运行时切换语言、缺键的显示 | 与 ARCHITECTURE §13.7 一致 |
| 10 | 自建 `ui/Button`、`ui/Menu`、`ui/Dialog` | 状态变体与各部件的类名入口够用 |
| 11 | 文字渐隐遮罩、透明度脉动 | 记录各目标的支持情况 |
| 12 | 改一行 TSX 到看见结果、改一行 Rust 到看见结果 | 记录两个时间 |

**不通过的处理**：1、3、4、6 任一项无法达标且没有绕法，改用 NSH 的纯 Rust 模板重测同一屏；仍不行则评估 GPUI。因为业务状态全在 `s1-client-core`，更换的只是视图层。

### Spike B：ACP 兼容矩阵（1–2 天）　✅ [报告](./spikes/spike-b.md)

对本机可装的 2–3 个 ACP CLI，实测 `initialize`、`session/new`（带 stdio `mcpServers`）、`session/prompt`、`session/update`、`session/request_permission`、`session/set_mode`、`session/load`。

- 产出一：每个 Agent 一行的兼容矩阵（哪些操作会询问、命令是否走客户端终端、支持哪些方法）。
- 产出二：原始报文存为测试 Fixture，供 `s1-fake-agent` 回放。

### Spike C：`rmcp` stdio 连通（半天）　✅ [报告](./spikes/spike-c.md)

用 `rmcp` 写一个 50 行的 stdio 工具服务，通过 `session/new` 的 `mcpServers` 注入，确认 Agent 能识别并调用；确认 token 可以经环境变量传入。

---

## Phase 1：MVP

### M0：骨架、协议内核、无头单 Agent

**后端**

- [x] Cargo workspace 与各 crate 目录，统一 lint 与日志。
- [x] `xtask`：无注释检查、文案键完整性检查，接入 CI。
- [x] `s1-protocol`：RPC 信封、错误码、归一化条目（含动作代码）、3 档权限枚举、版本协商。
- [x] `s1-acp`：单 Agent 子进程启动、握手、新建会话、流式接收、取消；Tool Normalizer；无头终端。（之后已整体移除，改为照 T3 Code 直连 Claude Code 与 Codex。）
- [x] `s1-fake-agent`：按脚本回放 Spike B 的报文。（已由 `s1-provider` 的 `FakeProvider` 取代。）
- [x] `s1-daemon`：SQLite 初始化与迁移；事件落盘、增量合并、物化条目；`LocalTransport`；调试用的命令行对话。
- [x] 提前完成（原属 M1）：快照加尾随与补帧、历史分页、消息幂等、持久化队列、3 档权限裁决与本会话白名单、`pending_permissions`、重启对账。

**前端（并行）**

- [x] `app/` 工程、`theme.json` 令牌、`locales/app.yml`、语言设置。
- [x] `ui/` 通用组件：`Icon`、`Button`、`IconButton`、`Input`、`Menu`、`Dialog`、`Sheet`、`Tabs`、`Toast`、`ListItem`。
- [x] `s1-client-core` 的固定场景数据源与 `s1-native` 的访问器接口。
- [x] 对话页：步骤行与三层展开、细节框、文件列表、输入区；两种语言、深浅主题、三个宽度档位。

**验收**

- ✅（2026-11-30 快照；按上文 M0 说明，`s1-acp` 后已移除，改为直连 Claude / Codex 驱动）命令行向 Daemon 发一条指令，拉起真实 ACP CLI（Claude、Codex 均已实测），流式打印归一化条目，SQLite 中 `seq` 严格递增且增量已合并（压缩会留下空洞，见 ARCHITECTURE §11）。
- ✅ 假 Agent 跑通同一流程，测试不依赖真实 CLI（`s1-daemon` 的端到端测试）。
- ✅ 浏览器里用固定场景看到与原型一致的对话页，英文与中文都完整，没有未翻译的键（ego-browser 实测，`nsh test` 无头与 Web 各 15 个用例通过）。
- ✅（2026-11-30 快照；`nsh test` 现已通过 `cargo xtask check-app` 在条件触发的 `App` CI 任务中运行）CI 的无注释检查与文案键检查通过。`nsh test` 暂未进 CI（CI 机器上没有 NSH）。

### M1：客户端接入本机 Daemon，权限与审批

- [x] `s1-native`：拉起并托管本机 Daemon，`LocalTransport`，按批合并（替代定时的 16 ms 合并）。
- [x] 环境流与 Thread 流：快照加尾随、断线重连补齐、历史向上分页、消息幂等（每次发送带新的 `client_msg_id`）、持久化队列。
- [x] 3 档权限引擎：`session/set_mode` 映射、权限请求裁决、`terminal/create` 关口、本会话允许的范围键、`pending_permissions`（M0 已完成）。
- [x] 界面：左栏（新建 Thread、添加项目）、新建页、审批停靠与审批列表、状态行（连接中 / 在线 / 离线及原因）。设置页沿用 M0（语言、主题），环境与 Agents 两节留到 M2。
- [x] 重启与崩溃恢复的对账；中断那一轮里未结束的条目标为已取消。
- [x] 审批系统通知；关窗不退出。

**验收**

- ✅ `nsh run` 启动 macOS 客户端，自动连上本机 Daemon（没在运行就拉起），可新建多个 Thread。添加项目走系统文件夹选择框，需人工确认一次。
- ✅ `approval-required` 下触发 Shell 命令，审批出现在输入框上方；允许后看到执行与结果（假 Agent 与真实 Claude 均已实测）。
- ✅ 运行中强杀 Daemon：客户端自动重新拉起它，Thread 显示已中断，待审批过期，队列里的消息在恢复后照常执行（`tests/session.rs` 与 `scripts/live-e2e.sh`）。
- ✅ 关闭再打开客户端，对话从快照恢复，不重放全部历史。
- ✅ 关窗不退出，`reopen` 后窗口回来（`App.test.tsx`）。系统通知需在打包后的应用里人工确认。

### M2：多 Agent、编排、写入隔离

- [ ] `agents.toml` 与 `PATH` 探测；Agent 与模型选择，模型列表取自 Agent 声明。（已提前完成：Claude Code 与 Codex 照 T3 Code 的方案直连已安装的 CLI，登录 shell 环境探测，安装与登录状态检查；模型与推理强度选择、Agent 配置的设置页已于 2026-12-01 完成，见 SETTINGS.md。）
- [ ] 编排（照搬 T3，见 ORCHESTRATION.md §13）：本机 HTTP `/mcp` 与每会话凭证、29 个工具（多环境 4 个随 M3）、唤醒批次与交付、四档权限与 plan 模式、Claude 与 Codex 注入、预算测试、移植 T3 的编排评测。
- [ ] Worktree：照 T3 的 `isolation: "worktree"` 与 `workspaceStrategy`，从父 checkout 的提交创建。
- [ ] 新上下文；更换 Agent 等同新上下文。
- [ ] 界面：委派行、子 Thread、工作台的变更与子任务标签。

**验收**

- 开启编排的 Thread 里，让 Agent A 同时委派两个子任务（一个只读审计、一个可写）；子任务的审批可在父 Thread 的输入框上方处理；两个都结束后父 Thread 被唤醒一次并汇总。
- 两个可写子任务用 `isolation: "worktree"` 并行执行且互不影响；在 Claude 线程里输入 `@` 选择 Codex 模型并要求审查，父 Agent 用 `delegate_task` 派给该模型。
- 新上下文后 Agent 不再记得之前的内容，界面仍在同一个 Thread。

### M3：远程连接（一）配对、Noise、Tailscale

- [ ] X25519 身份密钥；`s1://pair` 链接编解码；配对握手（`code` 作为预共享密钥）与失败限速。
- [ ] `s1-daemon pair`、`devices list`、`devices revoke`。
- [ ] 关联环境（照 T3 peer link）：OAuth 配对登录对方 `/mcp`、密钥库、`S1-Mode-Limit`、转发、远程子任务、移交与 `thread_import`、`@机器`、4 个环境工具。
- [ ] Noise_IK 包装层；`TailscaleTransport`；指数退避重连。
- [ ] 断线期间的消息、条目更新、子任务结束、待审批全部能补齐。
- [ ] 界面：配对弹窗、多环境左栏、连接状态与重连提示。

**验收**

- 远端 Linux 上执行 `pair`，把链接粘贴进 macOS 客户端即接入；吊销设备后立即断开。
- 远端跑耗时编排任务时，客户端退出或断网 30 秒再恢复，自动补齐全部事件与待审批。

### M4：远程连接（二）中继、打包

- [ ] `s1-relay`：注册握手、按 `daemon_id` 建隧、密文透传、帧上限、有界队列、可选准入密钥。
- [ ] `RelayTransport`；同时配置 Tailscale 与中继时优先直连，不通自动切换，界面显示当前路径。
- [ ] macOS 与 iOS 的私钥改存 Keychain。
- [ ] 集成测试：断网重连、中继篡改密文被拒、设备吊销、子进程回收。
- [ ] 打包：macOS 应用；Linux 静态 `s1-daemon` 与 `s1-relay`。

**验收**

- 中继部署在公网小 VPS 上；处于不同内网、没有 Tailscale 的远端与本机通过中继稳定连接；抓包只见密文；重启中继后双方自动恢复且不丢状态。

---

## Phase 2：多端与深度工作流

1. **iOS / Android**：复用同一套 TSX 与 `s1-native`（移动端不托管本机 Daemon，只走 Tailscale 与中继）；扫码配对；触控目标不小于 44pt。
2. **完整 Worktree 工作流**：合并、冲突提示、清理的界面。
3. **交互式终端与项目 Scripts**：接入 PTY，为项目配置 Dev / Test 脚本。
4. **更多传输**：直连 HTTPS（证书指纹校验）与局域网发现。
5. **工作台扩展**：文件浏览、完整 Diff 审阅、提交与推送。

## Phase 3：生态与自动化

- TUI 目标，以及 Linux / Windows 桌面打包。
- PR / Issue 关联，CI 失败与评审评论唤醒对应 Thread。
- 定时任务与 Webhook 触发。
- Agent 动态界面：利用 NSH 沙盒加载 TSX 模块，让 Agent 渲染受控的交互卡片。
