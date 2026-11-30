# s1code 架构设计文档

> **状态**：定稿 v2.2（2026-11-30）。取舍过程见 [REVIEW.md](./REVIEW.md)，界面规格见 [FRONTEND.md](./FRONTEND.md)，实施顺序见 [ROADMAP.md](./ROADMAP.md)。
> v2.1 依据 [Spike B](./spikes/spike-b.md)、[Spike C](./spikes/spike-c.md) 的实测与 M0 实现修订了 §5.1、§7.2、§7.3、§8.1、§9、§10、§11，变更见文末 §15。
> **定位**：极简、轻量的多 Agent 编程工作台。无头 Daemon 跑在任意开发机上驱动 ACP Agent，原生客户端在桌面与手机上看进度、点审批、发指令。
> NSH 相关内容依据官方文档 v0.7.2，尚未在本机实测；需要实测确认的点集中列在 ROADMAP 的 Spike A。

---

## 1. 已定决策

| 议题 | 决定 | 理由 |
| :--- | :--- | :--- |
| 客户端框架 | Native Shell（NSH）mixed 模板：TSX 写视图，Rust nshm crate 承载客户端核心 | 视图改动约 120 ms 热更新且保留状态；网络、加密、同步留在 Rust |
| 状态归属 | 业务状态全部在 Rust，以只读访问器暴露给 TSX；TSX 只持有界面状态 | 桥接面最小；日后更换视图层不动状态机 |
| 组件库 | `nsh/base`（只有行为、没有外观）之上自建样式层 `app/src/ui/`；不引入 `nsh-longbridge` | NSH 官方本来就要求每个应用自建 ui 层；外观完全自控 |
| 界面风格 | 文字优先的极简风格 | 见 FRONTEND.md §1 |
| 国际化 | 从第一行界面代码起走 i18n；默认语言 `en`，随附 `zh-CN` | 文案与代码分离，英文同时是最终回退语言 |
| 开发内环 | NSH Web 目标 + 固定场景数据；macOS 原生每日回归 | Web 目标迭代最快，但与原生差异最大，不能只看 Web |
| 远程认证 | 所有远程传输统一 Noise_IK | 一条握手路径，不再为 Tailscale 单独做签名挑战 |
| 并行写入 | 同一工作区同时只运行一个可写子任务；其余只读，或进入独立 Worktree | 避免两个 Agent 互相覆盖文件 |
| 子任务唤醒 | 全部结束或首个失败时才唤醒父 Thread | 避免父 Agent 被唤醒后只能回答「还在等」 |

## 2. 工程约定

- **语言**：文档、提交说明、评审与讨论用中文；代码标识符、日志、默认界面文案用英文。
- **代码不写注释**：适用于 Rust、TSX、脚本、配置、SQL 以及文档里的代码块，文档注释也不写。意图靠命名、类型与测试表达，解释写进 `docs/` 与提交说明。唯一例外是工具必须读取的指令（如 `// @ts-expect-error`）。NSH 官方编码指南要求公开属性带文档注释，本项目有意不采纳；NSH 0.7.2 对无文档注释的导出只打 `warn … exports items without a doc comment`，不阻断构建，CI 过滤这一条即可。CI 用各语言的词法分析器检查注释记号，不靠正则。
- **界面文案**：TSX 里不出现面向用户的字面量，一律 `t(key)`。Rust 客户端核心与 Daemon 不产生面向用户的句子，只发类型化的代码与参数，由视图层翻译。Agent 输出的内容不翻译。
- **颜色**：界面代码不写原始色值与调色板类名，只用主题令牌。
- **图标**：用自建的 `Icon`（单一 SVG 图标族），不用字符充当图标。

## 3. 设计原则与阶段边界

1. **轻量**：服务端无 GUI 依赖，单二进制可丢到任意 Linux / macOS 开发机；客户端由 NSH 渲染为各平台原生视图，没有 Electron 与 WebView。
2. **语言边界即职责边界**：长连接、加解密、设备私钥、本机 Daemon 托管、增量同步、状态折叠全部在 Rust；TSX 只做组合与呈现。
3. **协议收敛**：不为各家 Agent 维护私有驱动，全部走 ACP，再由 Daemon 侧的 Tool Normalizer 归一化成固定的条目模型。
4. **本地与远程同构**：本机与远程开发机走同一套协议、状态机与同步机制。
5. **上下文克制**：按需挂载 3 个编排工具，子会话过程隔离，事件唤醒而非轮询，手动开启新上下文。
6. **安全默认**：不暴露裸 HTTP 端口；远程流量端到端加密，中继看不到明文；私钥不出 Rust。

| 阶段 | 范围 |
| :--- | :--- |
| **Phase 1（MVP）** | 多 Agent 接入、自主编排、远程连接（本机托管 / Tailscale / 中继）、3 档权限与审批、macOS 桌面客户端；布局从第一天起支持窄屏 |
| **Phase 2** | iOS / Android 发布、完整 Worktree 工作流、交互式终端、项目 Scripts、直连 HTTPS / 局域网传输 |
| **Phase 3** | PR / Issue 监控、定时任务、Linux / Windows / TUI 目标、Agent 动态界面卡片 |

---

## 4. 总体拓扑

- **客户端**：桌面端启动时拉起并托管本机 `s1-daemon`（已在运行则复用），同时可连接任意多个远程 Daemon（称为环境）。关闭窗口不中断任何任务。
- **`s1-daemon`**：单二进制，负责 ACP 子进程生命周期、归一化、无头终端、编排调度、权限裁决与 SQLite 持久化。
- **`s1-relay`**：极简中继，只按 `daemon_id` 转发密文帧。

```mermaid
flowchart LR
    subgraph Client["客户端（NSH mixed）"]
        V["TSX 视图<br/>features → ui → nsh/base"]
        N["s1-native（nshm）<br/>访问器 + 动作"]
        C["s1-client-core<br/>连接 · 同步 · 状态折叠 · 固定场景"]
        V <--> N
        N --- C
    end

    subgraph Net["传输（统一 Transport + Noise_IK）"]
        L["Local<br/>Unix Socket"]
        TS["Tailscale<br/>WebSocket"]
        R["s1-relay<br/>WSS 密文转发"]
    end

    subgraph Host["开发机（Linux / macOS）"]
        D["s1-daemon<br/>SQLite · 编排器 · 归一化 · 权限"]
        B["mcp-bridge<br/>stdio MCP，3 个工具"]
        A1["ACP: Claude Code"]
        A2["ACP: Codex"]
        A3["ACP: Gemini / OpenCode"]
        D <-->|"ACP JSON-RPC (stdio)"| A1
        D <-->|"ACP JSON-RPC (stdio)"| A2
        D <-->|"ACP JSON-RPC (stdio)"| A3
        A1 -.->|"按需挂载"| B
        B <-->|"本机 IPC"| D
    end

    C <--> L
    C <--> TS
    C <--> R
    L <--> D
    TS <--> D
    R <--> D
```

---

## 5. 仓库结构

```text
s1code/
├── Cargo.toml
├── docs/
├── crates/
│   ├── s1-wire/
│   ├── s1-protocol/
│   ├── s1-transport/
│   ├── s1-acp/
│   ├── s1-provider/
│   ├── s1-claude/
│   ├── s1-codex/
│   ├── s1-daemon/
│   ├── s1-relay/
│   ├── s1-client-core/
│   └── s1-fake-agent/
├── app/
│   ├── nsh.json
│   ├── App.tsx
│   ├── theme.json
│   ├── locales/app.yml
│   ├── assets/icons/
│   ├── src/
│   │   ├── ui/
│   │   ├── features/
│   │   ├── store/
│   │   └── i18n/
│   └── ext/s1-native/
└── xtask/
```

| 路径 | 职责 |
| :--- | :--- |
| `crates/s1-wire` | 帧格式与路由头。中继只依赖它，不随业务协议变化 |
| `crates/s1-protocol` | RPC 信封、归一化事件与条目、DTO、错误码、版本协商 |
| `crates/s1-transport` | `Transport` trait，Local / Tailscale / Relay 实现，配对链接，Noise_IK |
| `crates/s1-acp` | ACP 客户端封装、Agent 注册表、Tool Normalizer、无头终端 |
| `crates/s1-provider` | 原生驱动的公共接口（会话配置、上报事件、下发命令、状态）与登录 shell 环境探测 |
| `crates/s1-claude` | Claude Code 驱动：照 T3 的方式启动 `claude`，stream-json 收发，归一化与审批 |
| `crates/s1-codex` | Codex 驱动：共享的 `codex app-server`，JSON-RPC 收发，归一化与审批 |
| `crates/s1-daemon` | 无头 Daemon 及 `mcp-bridge` / `pair` / `devices` 子命令，SQLite，编排器 |
| `crates/s1-relay` | 零知识中继 |
| `crates/s1-client-core` | 客户端核心：连接管理、同步、把事件折叠成界面可读的状态、固定场景数据源。不依赖 NSH，可用 `cargo test` 独立测试 |
| `crates/s1-fake-agent` | 脚本化的假 ACP Agent，回放录制的报文；用于测试、固定场景与演示 |
| `app/` | NSH mixed 工程。`App.tsx` 是入口，`theme.json` 是设计令牌，`locales/` 是文案 |
| `app/src/ui` | 自建样式层：在 `nsh/base` 的行为上给外观，见 §13.6 |
| `app/src/features` | 业务界面：thread、sidebar、approvals、composer、workbench、pairing、settings。只组合 `ui`，不直接写样式，也不直接引用 `nsh/base` |
| `app/src/store` | 对 nshm 访问器与动作的薄封装；信号不外露，只导出读取函数与动作 |
| `app/src/i18n` | 时长、相对时间、单复数的格式化辅助 |
| `app/ext/s1-native` | nshm crate，只放 `#[module]` 胶水，逻辑全在 `s1-client-core` |
| `xtask` | 检查任务：无注释、文案键完整性 |

NSH 的 mixed 模板让 `ext/` 下的 crate 自带空的 `[workspace]` 独立构建，因此根 workspace 排除 `app/ext`，`s1-native` 以路径依赖 `s1-client-core`（Spike A 验证两种方案都能构建，选路径依赖）。实际有三份锁文件：根 `Cargo.lock`；`app/ext/s1-native/Cargo.lock`，只供 `cargo check`；`app/.nsh/rust/Cargo.lock`，NSH 生成的宿主 workspace 用它，真正决定宿主与发布包的版本，重新生成时按最新版本解析。第三份默认在被忽略的 `.nsh/` 里。git 不能重新包含已排除目录下的文件，所以 `app/.gitignore` 要写四行：`.nsh/*`、`!.nsh/rust/`、`.nsh/rust/*`、`!.nsh/rust/Cargo.lock`；CI 比对它与根锁的共享依赖版本，`s1-native` 的关键依赖用 `=` 钉住。

```mermaid
flowchart TD
    F["app/src/features"] --> U["app/src/ui"]
    F --> S["app/src/store"]
    U --> NB["nsh/base"]
    S --> NA["app/ext/s1-native"]
    NA --> CC["s1-client-core"]
    CC --> PR["s1-protocol"]
    CC --> TR["s1-transport"]
    DA["s1-daemon"] --> PR
    DA --> TR
    DA --> AC["s1-acp"]
    AC --> PR
    TR --> WI["s1-wire"]
    PR --> WI
    RE["s1-relay"] --> WI
    FA["s1-fake-agent"] --> AC
```

### 5.1 第三方选型

| 领域 | 选型 | 说明 |
| :--- | :--- | :--- |
| 客户端框架 | Native Shell（`nsh.dev`）mixed | Rust 引擎 + 各平台原生视图；TSX 热更新；一份代码出 macOS / iOS / Android / Web |
| 界面行为层 | `nsh/base` | 虚拟列表、Markdown、Diff、输入、弹层等的行为，不带外观 |
| ACP | `agent-client-protocol-schema`（官方类型）+ 自写的 JSON-RPC 行协议层 | 只用官方 SDK 的类型定义；收发、录制、回放由 `s1-acp::jsonrpc` 完成，见 §9.4 |
| MCP 编排桥 | `rmcp` | 官方 Rust MCP SDK，stdio 传输 |
| 异步与网络 | `tokio`、`axum`、`tokio-tungstenite` | Daemon、中继与客户端原生端共用 |
| 加密 | `snow`、`x25519-dalek` | Noise 握手与静态密钥；不再使用 Ed25519 签名 |
| 持久化 | `rusqlite`（bundled，WAL） | 单文件、无外部依赖 |
| 序列化与配置 | `serde`、`serde_json`、`toml`、`ulid` | — |

---

## 6. 远程连接、配对与加密

### 6.1 传输

所有业务通信跑在统一的双向帧流 `Transport` 上：

| 实现 | 通道 | 用途 |
| :--- | :--- | :--- |
| `LocalTransport` | Unix Domain Socket（`~/.s1code/run/daemon.sock`），按文件权限鉴权 | 桌面端连接自己托管的本机 Daemon |
| `TailscaleTransport` | `ws://<host>.ts.net:<port>/ws` | Tailscale 内直连 |
| `RelayTransport` | 双方主动出站连 `wss://<relay>/v1/tunnel` | 无 Tailscale 时穿透 |

Tailscale 与 Relay 之上都再跑一层 **`Noise_IK_25519_ChaChaPoly_BLAKE2s`**。认证只有这一条路径：Daemon 用白名单校验对端静态公钥。握手失败与不在白名单返回同一个错误，不泄露设备是否已配对。

Phase 2 新增直连 HTTPS 或局域网传输时，只在 `s1-transport` 增加实现，业务协议与客户端不变。

**仅供 Web 目标开发使用的本机 WebSocket**：浏览器连不了 Unix Socket。Daemon 提供 `--dev-ws 127.0.0.1:<port>`，默认关闭，开启时必须校验一次性 token 与 `Origin`，否则任何网页都能驱动本机 Agent。发布构建不带这个开关。

### 6.2 身份与配对

每个 Daemon 与每台客户端设备各有一对长期 X25519 静态密钥，`daemon_id` / `device_id` 取公钥指纹。

1. 远端运行 `s1-daemon pair`，输出 10 分钟内有效、只能用一次的链接：
   ```text
   s1://pair?v=1&did=<daemon_id>&pk=<x25519_pub>&ep=ts:devbox.tailnet.ts.net:7420&relay=wss://relay.example.com&code=<one_time_secret>
   ```
2. 客户端粘贴链接，或由系统通过 `s1://` 协议直接拉起应用。视图层只把字符串交给 `pairEnvironment`，解析与握手全在 Rust。
3. 配对握手使用 `Noise_IKpsk2`，把一次性 `code` 作为预共享密钥混入。猜错 `code` 握手直接失败，Daemon 对失败次数限速。
4. 客户端展示对端指纹，由用户与远端终端显示的指纹核对后确认。
5. Daemon 把设备公钥写入 `trusted_devices`，此后的重连用普通的 Noise_IK，一个来回建立会话。

```mermaid
sequenceDiagram
    participant App as 客户端（s1-client-core）
    participant Net as Tailscale 或 s1-relay
    participant Daemon as s1-daemon

    App->>Net: Noise_IKpsk2 首包（psk = 一次性 code）
    Net->>Daemon: 透传密文
    Daemon->>Daemon: 校验 code 未过期、未使用
    Daemon-->>App: 握手完成 + Daemon 名称
    App->>App: 展示指纹，用户确认
    App->>Daemon: PairConfirm { device_name }
    Daemon->>Daemon: 写入 trusted_devices
    Daemon-->>App: PairAccepted
```

设备吊销：远端执行 `s1-daemon devices revoke <device_id>`，立即断开该设备并拒绝后续握手。

### 6.3 中继

- Daemon 向中继注册时先做一次 Noise_XX 握手，中继由此确认对方确实持有 `daemon_id` 对应的静态私钥，才接受注册。抢注他人的 `daemon_id` 因此不可行。
- 中继只看到路由头（`daemon_id`、`session_id`）与密文。
- 每连接帧大小上限 4 MB，发送队列有界，写满即断开，由客户端重连补帧。可选 `relay_access_key` 准入。

### 6.4 私钥存放

私钥只存在于 Rust 侧。MVP 阶段存 `~/.s1code/keys/`（权限 `0600`）；M4 之前在 macOS 与 iOS 上改存系统 Keychain。NSH 自带的 `Storage` 是明文键值存储，不用于密钥。

---

## 7. 同步协议

### 7.1 信封

```json
{ "id": "r_01J", "op": "message.send", "params": { } }
```

```json
{ "id": "r_01J", "ok": false, "error": { "code": "thread_busy", "params": { } } }
```

```json
{ "stream": "thread:thr_01J", "seq": 143, "event": { } }
```

- 连接建立后先交换 `hello`，协商协议版本。主版本不一致时拒绝连接，客户端按错误码提示升级。
- 错误只带 `code` 与 `params`，不带句子。

### 7.2 两条事件流

| 流 | 订阅 | 内容 |
| :--- | :--- | :--- |
| 环境流 | `env.subscribe` | 先给快照：项目、Thread 摘要（标题、状态、父子关系、Agent）、全部待审批、可用 Agent。之后推增量，游标 `env_seq` |
| Thread 流 | `thread.subscribe { thread_id, after_seq? }` | 条目级事件，游标 `seq` |

左栏的状态点、审批数量、子任务完成提示全部来自环境流，不要求客户端订阅每个 Thread。

Thread 流的订阅规则：

- 带 `after_seq` 且落后不多：补发缺失事件，然后转实时。
- 不带 `after_seq`，或落后超过阈值：返回最近 N 个条目的快照与 `snapshot_seq`，然后从该 `seq` 尾随。
- 更早的历史用 `thread.history { before_item, limit }` 向上分页。

### 7.3 事件与条目

- `thread_events` 是只追加的日志，每个 Thread 内 `seq` 严格递增。
- `thread_items` 是物化视图：每个条目一行，保存它的最新状态以及首末 `seq`。快照读它，不重放日志。
- 流式文本先在 Daemon 侧按 50–100 ms 合并再落盘。一条消息结束时写入完整的 `agent_msg` 并清理它的增量事件。
- 终端输出同样合并后进事件流。超长输出只保留头尾并标记截断位置，完整内容落盘到 `~/.s1code/artifacts/`。

### 7.4 幂等与排队

- `message.send` 带客户端生成的 `client_msg_id`，Daemon 去重，断线重发不会重复提问。
- Thread 正在运行时到达的消息进入持久化队列。队列里用户消息与子任务唤醒通知同等排队，先到先发。
- 客户端核心在写入界面状态前按 16 ms 再合并一次，避免高频更新穿过桥接。

### 7.5 多客户端

同一 Daemon 可被多台设备同时连接。审批先到先得，结果经环境流广播给所有设备；后到的回答收到 `already_resolved`。

---

## 8. 多 Agent 编排

### 8.1 按需挂载的 3 个工具

- 普通对话不注入任何编排工具，零额外开销。
- Thread 开启编排后，Daemon 在 ACP `session/new` 的 `mcpServers` 里挂载一个 stdio MCP server：
  ```text
  command: /path/to/s1-daemon
  args: ["mcp-bridge", "--socket", "/path/to/daemon.sock", "--thread", "<thread_id>"]
  env: [{ "name": "S1_BRIDGE_TOKEN", "value": "<ephemeral_ipc_token>" }]
  ```
  token 走环境变量，不出现在命令行参数里（Spike C 用 `ps` 核对过）。ACP 的 `env` 是 `{name, value}` 数组。MCP server 名固定为 `s1`：Claude 把工具报为 `mcp__s1__s1_delegate`，Codex 报为标题 `mcp.s1.s1_delegate` 加 `rawInput.server/tool/arguments`，归一化按「server 名 + 工具名」识别。两家都声明支持 MCP-over-ACP，可省掉 bridge 进程与 token，M2 之前评估。
- 三个工具的 Schema 合计约 400 tokens：

| 工具 | 参数 | 说明 |
| :--- | :--- | :--- |
| `s1_delegate` | `agent`, `task`, `access?: "read" \| "write"`, `isolation?: "shared" \| "worktree"`, `mode?: "async" \| "wait"` | 创建子 Thread 并派发任务，默认 `async` 立即返回 `task_id` |
| `s1_task` | `action: "status" \| "cancel"`, `task_id` | 查询已结束任务的结果，或取消运行中的任务 |
| `s1_thread` | `action: "list" \| "read" \| "send"`, `thread_id?`, `message?` | 列出子 Thread、读取结论、追发指令 |

### 8.2 写入隔离

| 组合 | 行为 |
| :--- | :--- |
| `access: "read"` | 可并行。子 Thread 的编辑与命令请求一律拒绝 |
| `access: "write"`, `isolation: "shared"` | 同一工作区同时只运行一个，其余排队 |
| `access: "write"`, `isolation: "worktree"` | 可并行。每个子任务在自己的 Worktree 与分支里工作，结束后回报分支名与增删行数；合并留给父 Agent 或用户 |

只读约束依赖 Agent 发起权限询问，见 §10.2；需要硬保证时用 Worktree。

### 8.3 上下文治理

1. **过程隔离**：子 Agent 的读文件、试错、日志全部留在子 Thread 的 ACP 会话里，不进父 Thread。
2. **结论完整回传**：子 Agent 结束时把最终回答完整交给父 Thread；超过 16 KB 才截断，并附完整内容的落盘路径。
3. **事件唤醒**：父 Agent 派发后结束当前轮，Thread 进入 `waiting_children`。它名下的子任务**全部结束**，或**任意一个失败**时，Daemon 把结果合并成一条通知，作为新一轮唤醒父 Thread。
4. **`wait` 模式有上限**：阻塞等待最多 60 秒，超时后工具返回「已转为异步，结束后会通知」。各家 CLI 对 MCP 工具调用都有超时。
5. **禁止轮询由 Daemon 执行**：对运行中的任务重复查询 `status`，Daemon 直接返回固定答复并计数，不只靠工具描述劝阻。
6. **新上下文**：用户可随时让 Thread 重开底层 ACP 会话。界面仍在同一个 Thread，插入一条分割线。更换 Agent 等同于新上下文。

### 8.4 上限

单个父 Thread 的并发子任务默认 4 个，嵌套深度默认 2 层，界面提供一键全部取消。

---

## 9. Agent 接入与归一化

### 9.1 接入方式与注册表

Claude Code 与 Codex 照 T3 Code v0.1.13（MIT 许可，github.com/pingdotgg/t3code）的做法直接驱动用户已安装的 CLI，不经 ACP 适配器；其他 Agent 走 ACP。依据是对 T3 源码的逐行调研（参数、环境变量、报文、超时、档位映射、审批应答都对照源码实现），不是推测。

| Agent | crate | 进程 | 协议 |
| :--- | :--- | :--- | :--- |
| Claude Code | `s1-claude` | 每个 Thread 一个常驻 `claude` 进程。外层是 T3 的 `/bin/sh` 看护脚本：fd 4 写入 `ready` 后放行，fd 3 断开（Daemon 退出或崩溃）时结束整个进程组 | stream-json，参数、环境与控制消息和 Claude Agent SDK 0.3.321 相同；审批是 CLI 发来的 `can_use_tool` 控制请求 |
| Codex | `s1-codex` | 所有 Thread 共用一个 `codex app-server -c thread_unload_delay_secs=0`，空闲 2 分钟释放，下次对话自动重启并 `thread/resume` | 按行 JSON-RPC（不带 `jsonrpc` 字段）：`initialize`、`thread/start` / `thread/resume`、`turn/start`、`turn/interrupt`；审批是服务端请求 |
| Gemini CLI、OpenCode 与 `agents.toml` 里的其他 Agent | `s1-acp` | 每个 Thread 一个子进程 | ACP，见 §9.2–§9.3 |

三个驱动都实现 `s1-provider` 里的同一组接口：Daemon 下发「发一轮 / 打断 / 换档 / 回答审批 / 关闭」，驱动上报「会话就绪 / 流式文本 / 工具条目 / 计划 / 审批请求 / 一轮结束 / 进程退出」，运行时其余部分（增量合并、落盘、本会话白名单、轮次与状态）不区分来源。

**环境与发现。** Daemon 启动时照 T3 服务端的 `fixPath` 读一次登录 shell：依次尝试 `$SHELL`、账户登录 shell、`/bin/zsh`，执行 `-ilc` 打印 `PATH` 等变量（5 秒，首次超时再等 20 秒；macOS 都失败时退到 `launchctl getenv PATH`），shell 的 `PATH` 排在继承的前面。之后所有 Agent 进程都用这份环境，所以从 Dock 打开也能找到 `~/.local/bin` 里的 CLI。

**状态。** Claude 用 `claude --version`，再做一次只握手、不发模型请求的启动探测读取账号；Codex 起一个短命的 app-server，`initialize` 后 `account/read`。启动时检查一次，之后每 5 分钟一次，还有 Agent 在检查中时 30 秒后重试。结果随 `AgentInfo.status` 下发：`checking`、`ready`、`not_installed`、`unauthenticated`。

**权限档位映射：**

| s1code | Claude `--permission-mode` | Codex `approvalPolicy` / `sandboxPolicy`（每次 `turn/start` 都带上） |
| :--- | :--- | :--- |
| `approval-required` | `default` | `untrusted` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `workspaceWrite` |
| `full-access` | `bypassPermissions`（另加 `--allow-dangerously-skip-permissions`） | `granular`（只保留 MCP 询问）/ `dangerFullAccess` |

Claude 换档时带 `--resume` 重启进程（T3 的做法），Codex 在下一轮生效。原生会话 id（Claude 的 session id、Codex 的 thread id）存在 `threads.acp_session_id`，重连与崩溃后都用它恢复。

**本会话允许。** Claude 与 ACP Agent 按命令前缀放行（§10.3）。Codex 照 T3 按类别记忆：对命令或改文件选了本会话允许，同一 Thread 之后同类请求都自动回答 `acceptForSession`；Daemon 把它记为 `kind:<动作>`，换档或会话结束时清掉。

`~/.s1code/agents.toml` 可以增加或覆盖 Agent：

```toml
[[agents]]
id = "gemini"
name = "Gemini CLI"
command = "gemini"
args = ["--experimental-acp"]

[[agents]]
id = "claude"
name = "Claude Code"
kind = "claude"
command = "/opt/homebrew/bin/claude"
```

`kind` 取 `claude`、`codex` 或 `acp`（默认）。覆盖 `claude` 时不写 `kind` 就会改走 ACP 适配器。Agent 默认继承用户本机的 `~/.claude`、`~/.codex` 配置（含 hooks）；hook 改写命令（如 rtk）不改变 s1code 的分类与裁决，见 §9.3 第 2 条。目录下若有 `s1-fake-agent` 可执行文件，Daemon 自动注册一个 `fake` Agent，用于演示与联调。

### 9.2 ACP 客户端能力声明

| 能力 | 取值 | 说明 |
| :--- | :--- | :--- |
| `fs.readTextFile` / `fs.writeTextFile` | `false` | 文件读写由各 Agent 自己的工具完成，Phase 1 不接管 |
| `terminal` | `true` | Daemon 用子进程执行命令，实时推送输出；不维护交互式 PTY。实测 Claude 与 Codex 从不调用 `terminal/*`，命令在 Agent 自己的进程里执行 |
| `_meta.terminal_output_delta` | `true` | 让两家通过 `tool_call(_update)._meta.terminal_info / terminal_output_delta / terminal_exit` 推送命令的工作目录、输出增量与退出码 |
| `session/request_permission` | 接管 | 交给 §10 的策略引擎 |

### 9.3 ACP 归一化

原生驱动各自把 CLI 的消息归一成同样的条目：Claude 从助手消息里的 `tool_use` 与随后的 `tool_result` 生成条目（Bash 输出取 `stdout` / `stderr`，Edit / Write 的 diff 取结果里的补丁），Codex 从 `item/started`、输出增量与 `item/completed` 生成（多文件改动拆成多个条目，`/bin/zsh -lc` 外壳在显示时剥掉）。以下规则针对 ACP Agent。

归一化分两步：`ToolCallTracker` 按 `toolCallId` 做 upsert（首帧可以是 `tool_call`、`tool_call_update` 或权限请求里的 `toolCall`，之后每帧只覆盖出现的字段，`_meta` 另行累积）；`normalize` 是纯函数，把累积状态映射成条目。

1. 判定优先级：`name`（Claude 另有 `_meta.claudeCode.toolName`）> `kind` > `_meta` 标记 > `title` / `rawInput`。两家的 `kind` 都不会给出 `delete`、`move`、`search`。
2. 单条简单 Shell 命令按程序名再归类：`grep/rg` → 搜索，`cat/head/tail/sed -n` → 读取，`ls/find/git ls-files` → 列目录，`rm` → 删除，`mv` → 移动；复合命令保持「运行」。`bash -lc '…'` 这类外壳先剥掉；环境变量赋值、`time`、`nice`、`timeout`、`env` 与 `rtk` 等透明代理由 `s1_protocol::shell::effective_words` 统一剥掉（`rtk read` 视为 `cat`，`rtk test|err|run …` 取后面的真实命令）。归一化、权限裁决、删除识别与本会话范围键都用它，所以经 rtk 改写的命令与原命令的分类、裁决、放行范围完全一致。
3. 命令输出与退出码依次取：客户端终端快照 → `_meta.terminal_output(_delta)` / `terminal_exit` → `rawOutput`（Claude 失败时以 `Exit code N` 开头）→ 结束后的文本 `content`。用时由 Daemon 按收帧时间计算。
4. 行级 Diff：Claude 优先用 `_meta.claudeCode.toolResponse.structuredPatch`，Codex 的 `diff._meta.kind`（`add` / `update` / `delete`）决定动作。一次调用带多个文件的 diff 时拆成多个条目，第二个起的条目 id 为 `<item_id>_<n>`。
5. `s1` server 上的 `s1_delegate` 映射为委派条目，`s1_task` / `s1_thread` 与其他 MCP 工具映射为 `generic` / `call`。Claude 的 `ToolSearch` 是工具发现的内部步骤，视图层可以隐藏。
6. Claude 首帧是 `rawInput: {}` 的占位，条目先以 `pending` 出现，后续帧补全。Claude 没有 `in_progress`：Daemon 在权限获批或被自动放行后把 `pending` 提升为 `running`。`_meta.claudeCode.nonExecutionKind = "user-rejected"` 映射为 `cancelled`。

归一化后的条目只有固定的几类，且**只携带代码与数据，不携带句子**：

| 类别 | 动作代码 | 携带的数据 |
| :--- | :--- | :--- |
| `read_search` | `read` / `search` / `list` | 路径或关键词、行数、匹配数 |
| `edit_diff` | `edit` / `create` / `delete` / `move` | 路径、增删行数、行级 Diff |
| `exec_command` | `execute` | 命令、工作目录、退出码、用时、输出 |
| `delegation` | `delegate` | 子 Thread、Agent、任务摘要、状态、结论 |
| `generic` | `fetch` / `call` | 工具名、目标、结构化结果 |
| `plan` | — | 清单与每项状态 |
| `thought` | — | 思考内容、用时 |

动作代码到「Read」「读取」这类文字的映射在视图层，见 FRONTEND.md §4。

各 Agent 的实际行为见 [Spike B 兼容矩阵](./spikes/spike-b.md)。36 份脱敏后的原始报文放在 `crates/s1-fake-agent/fixtures/recorded/`，`s1-acp` 的回归测试逐份回放。

### 9.4 ACP 连接层

`s1-acp` 不使用官方 SDK 的连接框架，只用 `agent-client-protocol-schema` 的类型：

- `RpcPeer` 读写换行分隔的 JSON-RPC，按 id 匹配响应，非 JSON 行（Agent 的日志）丢弃；可挂一个 tap 录下双向原始帧，格式与 Fixture 相同。
- `classify` 把入站消息分成会话更新、权限请求、终端请求、未支持与格式错误五类，Daemon 的线程运行时逐类处理。
- 协议版本固定 v1。v2 删除了 `session/set_mode`、`session/load` 与客户端终端，抽象层按「模式即 config option」「加载即 resume + replay」留出切换余地。

---

## 10. 权限

### 10.1 三档

| 模式 | Claude modeId | Codex modeId | Daemon 对权限请求的裁决 |
| :--- | :--- | :--- | :--- |
| `approval-required` | `default` | `read-only`（语义更弱：沙箱内的命令不询问；MVP 接受，暂不在界面说明） | 只读放行，其余等待用户 |
| `auto-accept-edits` | `acceptEdits` | `workspace-write`（工作区内命令也不询问） | `read` / `search` / `list` / `edit` / `create` / `move` 放行；`execute` 与 `delete` 等待用户 |
| `full-access` | `bypassPermissions` | `agent-full-access` | 全部放行 |

两家会话的初始模式都不在三档里（Claude 为 `auto`，Codex 为 `agent`），Daemon 在 `session/new` 或 `session/load` 之后立即 `set_mode`。映射按候选 modeId 列表匹配 Agent 声明的 `availableModes`，不写死 Agent 名。

### 10.2 保证范围

- 三档语义在 **Agent 发起权限询问的范围内**一致。`session/request_permission` 只在 Agent 决定询问时触发，文件读写由 Agent 自己的工具完成，Daemon 拦不住不询问的调用。
- Daemon 自己接管的 `terminal/create` 是硬关口：命令执行前按当前模式裁决，只有模式放行、本会话已放行，或本轮刚批准过一次运行，才会真正起进程。但 Claude 与 Codex 实测从不调用它，这道关口只对使用客户端终端的 Agent 有效。
- 对 Claude 与 Codex，真正的保证只能来自 Agent 自己的模式加沙箱或 Worktree。Codex 的 code mode 执行的命令既不产生 `tool_call` 也不发起询问（Spike B §3.7），界面需要说明这一点。

### 10.3 审批

- 三个回答：拒绝、允许一次、本会话允许。
- **本会话允许的范围**是「工具类别 + 可执行名或命令前缀」，写入该 Thread 的内存白名单，不扩大到同类别的其他命令。删除类操作不提供本会话允许。
- Daemon 保存 ACP 请求里 Agent 给出的 `options`，按对应的 `optionId` 回应。对 Agent 一律选 `allow_once`（没有时才退到 `allow_always`），拒绝选 `reject_once`：Claude Shell 的「don't ask again」与 Codex 的 `allow_always` / `accept_execpolicy_amendment` 会持久化到项目配置，超出「本会话」的语义。「本会话允许」由 Daemon 自己的内存白名单实现，命中即直接回 `allow_once`。
- 需要人工确认的请求落盘到 `pending_permissions`，同时进入 Thread 流与环境流。客户端掉线不影响挂起；重连后立即呈现。

### 10.4 子 Thread

子 Thread 默认继承父 Thread 的权限档位；委派时可以收窄，不能放宽，越权的请求降级为父级档位。

---

## 11. 数据模型

单文件 `~/.s1code/s1code.db`，WAL 模式，开启外键，schema 版本记在 `PRAGMA user_version`。

```sql
CREATE TABLE trusted_devices (
    device_id     TEXT PRIMARY KEY,
    device_name   TEXT NOT NULL,
    x25519_pub    BLOB NOT NULL,
    paired_at     INTEGER NOT NULL,
    last_seen_at  INTEGER NOT NULL,
    revoked_at    INTEGER
);

CREATE TABLE projects (
    project_id        TEXT PRIMARY KEY,
    name              TEXT NOT NULL,
    workspace_root    TEXT NOT NULL UNIQUE,
    default_agent_id  TEXT,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);

CREATE TABLE threads (
    thread_id              TEXT PRIMARY KEY,
    project_id             TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
    parent_thread_id       TEXT REFERENCES threads(thread_id) ON DELETE SET NULL,
    title                  TEXT NOT NULL,
    agent_id               TEXT NOT NULL,
    model_id               TEXT,
    permission_mode        TEXT NOT NULL,
    orchestration_enabled  INTEGER NOT NULL DEFAULT 0,
    acp_session_id         TEXT,
    status                 TEXT NOT NULL,
    worktree_path          TEXT,
    branch                 TEXT,
    last_seq               INTEGER NOT NULL DEFAULT 0,
    archived_at            INTEGER,
    created_at             INTEGER NOT NULL,
    updated_at             INTEGER NOT NULL
);

CREATE TABLE thread_events (
    thread_id     TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    seq           INTEGER NOT NULL,
    event_type    TEXT NOT NULL,
    item_id       TEXT,
    payload_json  TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    PRIMARY KEY (thread_id, seq)
);

CREATE TABLE thread_items (
    thread_id     TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    item_id       TEXT NOT NULL,
    turn_id       TEXT NOT NULL,
    kind          TEXT NOT NULL,
    payload_json  TEXT NOT NULL,
    first_seq     INTEGER NOT NULL,
    last_seq      INTEGER NOT NULL,
    PRIMARY KEY (thread_id, item_id)
);

CREATE TABLE turns (
    turn_id        TEXT PRIMARY KEY,
    thread_id      TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    trigger        TEXT NOT NULL,
    stop_reason    TEXT,
    input_tokens   INTEGER,
    output_tokens  INTEGER,
    started_at     INTEGER NOT NULL,
    ended_at       INTEGER
);

CREATE TABLE thread_queue (
    queue_id       TEXT PRIMARY KEY,
    thread_id      TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    kind           TEXT NOT NULL,
    client_msg_id  TEXT,
    payload_json   TEXT NOT NULL,
    created_at     INTEGER NOT NULL,
    UNIQUE (thread_id, client_msg_id)
);

CREATE TABLE delegations (
    task_id           TEXT PRIMARY KEY,
    parent_thread_id  TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    child_thread_id   TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    agent_id          TEXT NOT NULL,
    prompt            TEXT NOT NULL,
    access            TEXT NOT NULL,
    isolation         TEXT NOT NULL,
    depth             INTEGER NOT NULL,
    permission_mode   TEXT NOT NULL,
    status            TEXT NOT NULL,
    final_summary     TEXT,
    artifact_path     TEXT,
    created_at        INTEGER NOT NULL,
    completed_at      INTEGER
);

CREATE TABLE pending_permissions (
    request_id    TEXT PRIMARY KEY,
    thread_id     TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    tool_call_id  TEXT,
    kind          TEXT NOT NULL,
    scope_key     TEXT,
    detail_json   TEXT NOT NULL,
    options_json  TEXT NOT NULL,
    status        TEXT NOT NULL,
    resolved_by   TEXT,
    created_at    INTEGER NOT NULL,
    resolved_at   INTEGER
);

CREATE INDEX idx_threads_parent ON threads(parent_thread_id);
CREATE INDEX idx_events_item ON thread_events(thread_id, item_id);
CREATE INDEX idx_items_order ON thread_items(thread_id, first_seq);
CREATE INDEX idx_pending_status ON pending_permissions(status);
```

| 字段 | 取值 |
| :--- | :--- |
| `threads.status` | `idle` / `running` / `waiting_children` / `waiting_approval` / `completed` / `failed` / `cancelled` / `interrupted` |
| `thread_events.event_type` | `turn_started` / `turn_ended` / `user_msg` / `agent_delta` / `agent_msg` / `thought` / `plan` / `item` / `permission` / `context_reset` / `system` |
| `thread_queue.kind` | `user_msg` / `wake` |
| `turns.trigger` | `user` / `wake` / `resume` |
| `delegations.status` | `queued` / `running` / `completed` / `failed` / `cancelled` |
| `pending_permissions.status` | `pending` / `approved_once` / `approved_session` / `denied` / `expired` |

保留策略：消息结束即清理它的增量事件；工具条目进入终态时清理它之前的中间 `item` 事件；Thread 归档后，早于物化条目的事件可整体压缩。因此 `seq` 严格递增但允许有空洞，客户端按「条目 id upsert」折叠，不依赖 `seq` 连续。

一轮结束后 Thread 状态为 `completed`（正常结束）、`cancelled` 或 `failed`；`idle` 只用于从未运行过的 Thread。

---

## 12. 重启与崩溃恢复

ACP 子进程随 Daemon 一起结束。Daemon 启动时对账：

| 重启前的状态 | 处理 |
| :--- | :--- |
| `running` 的 Thread | 标记 `interrupted`，追加一条系统事件。Agent 支持 `session/load` 时，用户下一次发消息前先尝试恢复会话 |
| `running` 或 `queued` 的委派 | 标记 `failed`，原因 `daemon_restarted`，并按 §8.3 的规则唤醒父 Thread |
| `waiting_children` 的父 Thread | 子任务已全部进入终态，立即投递唤醒通知 |
| `pending` 的权限请求 | 标记 `expired`，界面明确提示 |
| 队列中的消息 | 保留，Thread 恢复可用后继续发送 |

---

## 13. 客户端架构

### 13.1 分层

```text
features  →  ui  →  nsh/base  →  nsh
features  →  store  →  s1-native（nshm）  →  s1-client-core
```

依赖只向下。`features` 不直接引用 `nsh/base` 的控件，也不直接写样式。

### 13.2 桥接契约

`s1-native` 是一个 nshm 模块，对 TSX 暴露三类东西。NSH 0.7.2 可用的原语是 `#[module]` 函数（同步或返回 Promise）与 `Callback<T>` 参数。文档里「Rust 返回 Signal、TSX 得到只读 Accessor」的写法是 main 分支 2026-11-29 合入的（#3652），0.7.2 编译不过（Spike A §3.1），所以状态读取写成「同步快照 + 变更监听」：

| 类别 | 接口 | 说明 |
| :--- | :--- | :--- |
| 状态 | `environments()`、`projects()`、`threads()`、`agents()`、`approvals()`、`turns(threadId)`、`scene()`，各配一个 `onX(cb) -> Stop` | 启动时取一次快照，之后 Rust 侧在变化时推送；`environments` 带连接状态（`connecting` / `online` / `offline`）与离线原因代码 |
| 状态 | `threadItems(threadId)` + `onThreadItems`；`item(itemId)` + `onItem` | 前者只是条目 id 列表，仅在增删时推送；后者是单个条目，推送 `ItemUpdate { kind: full \| append }`：流式文本推追加的片段，整条只在结束或重连补齐时推一次。某个 Thread 的第一个 `onThreadItems` 监听即向 Daemon 订阅它，最后一个停止时退订；再次订阅带上已知的 `seq`，落后不多时只补事件 |
| 动作（M1 已有） | `connectLocal`、`startScene`、`pickFolder`、`createProject`、`createThread`、`resolvePermission`、`sendMessage`、`cancelRun`、`updateThread`、`archiveThread`、`freshContext`、`loadOlder`（配 `hasOlder`） | 都返回 Promise，结果是 `{ ok, code, id }`；`id` 是新建对象或新消息的 id。固定场景下除审批外返回「只读回放」 |
| 动作（M3 起） | `pairEnvironment(uri)`、`removeEnvironment(envId)` | 返回 Promise |
| 通知 | `onNotice(callback)` | 一次性提示，只带代码与参数，如重连完成与补齐的事件数 |

所有失败以 `{ code, params }` 返回。TSX 的类型声明由 NSH 从 Rust 签名生成，不手写。`src/store` 把快照与推送镜像成 TSX signal，对 features 只导出读取函数与动作；日后升级到带 Accessor 的 NSH 版本时只改 `src/store`。`Stop` 随调用方的 owner 自动释放。

### 13.3 线程模型

- 自有线程不能写 Signal，也不能持有 `Callback`：`Callback` 含 `Rc`，编译期就拒绝；`Signal<T>` 实现了 `Send`，能编译，但在自有线程上 `set()` 会运行时 panic（`no reactive runtime`）。这一条编译器拦不住，列入评审清单，并由测试覆盖。
- 网络 I/O 跑在引擎自带的 tokio 线程（`background`）或自有线程上，数据经跨线程通道交给引擎线程上的 `spawn` 任务，由它更新状态并 `post` 给 TSX。Spike A 实测通道一跳平均 0.02–0.05 ms，60 批/秒下宿主保持 56–61 fps。
- 不做定时的 16 ms 合并：引擎线程上的任务每次醒来先把通道里积压的更新全部取出，合并成一个 `FrameChange` 再推送。同一条目在一批里只追加文字时推合并后的片段，有其他变化时推整条。
- 连接会话跑在独立线程的单线程 tokio 运行时上（`enable_all`），不依赖 NSH 自带运行时的驱动配置；它把响应与事件按到达顺序处理，订阅的快照一定先于该 Thread 的后续事件交给引擎线程。
- 会调用 `spawn` 的同步模块函数必须带 `&mut ModuleCx` 参数（TSX 侧因此返回 Promise）；不带的话运行时 panic `no reactive runtime`，编译器同样拦不住。

### 13.4 固定场景

`s1-client-core` 内置一个不联网的数据源，回放 `s1-fake-agent` 录制的事件序列。启动参数指定场景后，应用直接进入对应状态。界面开发、截图比对、演示都用它，前端不依赖后端进度。

### 13.5 开发内环

- 日常用 `nsh run App.tsx --target web`：TSX 热更新约 60 ms，Rust 改动约 3.5 s 且状态丢失。浏览器端的日志只在浏览器控制台，不在 `nsh run` 的终端。
- Web 目标需要 rustup 的 `wasm32-unknown-unknown` 目标与 `llvm-ar`（Homebrew llvm，或 rustup `llvm-tools` 加 `AR_wasm32_unknown_unknown` 环境变量），`CC` 用 Apple clang 即可。
- 客户端的 wasm 依赖图里不能出现 `wasm-bindgen`，否则 NSH 要求装同版本的 `wasm-bindgen-cli`。`s1-protocol` 的 id 生成（`ulid`，它在 wasm 上会带入 `web-time` → `wasm-bindgen`）因此放在默认 feature `ids` 后面，`s1-client-core` 与 `s1-native` 以 `default-features = false` 引用；客户端需要生成 id 时（如 M1 的 `client_msg_id`）另行实现。
- 浏览器端的 Rust 编译为 wasm，单线程，没有 `background`，不能用 tokio 网络、Unix Socket 与子进程。`s1-native` 把联网部分放在 `cfg(not(target_arch = "wasm32"))` 之后，Web 目标默认只接固定场景；需要连真实 Daemon 时走 §6.1 的开发用 WebSocket。
- Web 是 NSH 里与原生差异最大的目标（布局由 Taffy 计算后绝对定位、文字由浏览器度量、原生组件为空）。每个功能完成前在 macOS 原生目标上过一遍，不留到最后。

### 13.6 自建组件层

`nsh/base` 只提供行为，外观由应用自己给。NSH 的设计指南也是这个要求：每个应用建立自己的 `ui` 层，业务界面只组合它。

- 位置：`app/src/ui/`，一个文件一个组件或组件族，另有 `tokens`、`motion`、`icons`。
- 样式入口：主部件用 `class`，其余部件用 `<part>Class`（如 `popupClass`、`backdropClass`、`itemClass`）；状态用 Tailwind 变体（`hover:`、`active:`、`focus-visible:`、`selected:`、`checked:`、`aria-expanded:`、`disabled:`）。
- 令牌：全部写在 `app/theme.json`，每个令牌有浅色与深色两个值；自定义令牌（如 `success`、`warning`）自动成为可用的类名。
- 图标：`Icon` 组件渲染 `assets/icons/` 里的单色 SVG，用 `tintColor` 跟随文字颜色。
- 通用组件：`Icon`、`Button`、`IconButton`、`Input`、`Switch`、`Menu`、`Popover`、`Tooltip`、`Dialog`、`Sheet`、`Tabs`、`Toast`、`ListItem`、`Separator`、`Spinner`、`Kbd`。
- 领域组件放在 `features/`：`StepLine`、`DetailBox`、`DiffBlock`、`FileList`、`ApprovalDock`、`Bubble`、`Composer`、`StatusGlyph`。

规格与每个组件的状态见 FRONTEND.md。

### 13.7 国际化

- 文案文件：`app/locales/app.yml`，rust-i18n 格式，一个文件里每个键同时列出 `en` 与 `zh-CN`。构建自动打包。NSH 0.7.2 的 `nsh run` 不监听 `locales/`：保存 `app.yml` 后要再保存任一 TSX 文件或重启才生效。
  ```yaml
  _version: 2

  approval.run:
    en: "%{agent} wants to run a command"
    zh-CN: "%{agent} 请求运行命令"
  ```
- 取用：`t("approval.run", { agent })`，来自 `nsh/i18n`。它是响应式的，切换语言后界面自动更新；必须在显示处调用，不能提前存进常量。
- 默认语言：NSH 默认跟随系统语言，本项目启动时同步 `setLocale("en")`，再异步读 `Storage` 里保存的选择覆盖。设置页提供 English、简体中文、跟随系统三个选项，选择存入 `Storage`。冷启动保存为中文时可能先闪一帧英文，若明显，把语言选择改由 Rust 侧同步读取。
- 回退：键在当前语言缺失时回退到 `en`；`en` 也没有时界面显示 `<语言>.<键>`，缺口一眼可见。
- 单复数：NSH 没有复数规则。需要区分的键拆成 `.one` 与 `.other`，由 `src/i18n` 的辅助函数按数量选择；中文两者相同。
- 时长与相对时间：NSH 没有相对时间格式化，由 `src/i18n` 用文案键拼出（如 `2m 08s` 与 `2 分 08 秒`）。数字与日期用 `Intl`，`nsh.json` 的 `locales` 声明 `en` 与 `zh-CN`。
- 来自 Rust 与 Daemon 的一切面向用户的信息都是代码加参数：动作代码、状态、错误码、通知。翻译只发生在 TSX。
- 检查：`xtask` 校验代码里用到的键在 `app.yml` 中存在、两种语言齐全、没有无人使用的键；宿主日志里的 `warn i18n: no translation for …` 也作为 CI 的检查输入。测试对两种语言各跑一遍，中文用 `open("./App.tsx", { storage: { locale: "zh-CN" } })` 预置保存的选择：启动时强制的 `en` 会覆盖 `locale` 选项。

### 13.8 系统集成

| 能力 | 做法 |
| :--- | :--- |
| `s1://` 链接 | `nsh.json` 的 `schemes`，点链接直接拉起配对 |
| 审批通知 | 窗口不在前台时，新出现的审批用 `Notifications.show` 发系统通知（id 为 `approval:<requestId>`），审批消失时收回；点通知打开窗口并跳到对应 Thread |
| 关窗不退出 | 启动时 `Application.setQuitMode("explicit")`，窗口的 `open` 受控；Dock 的 `reopen` 重新打开窗口。托盘留到打包时再做 |
| 单实例 | `singleInstance` |
| 隐藏标题栏 | 左栏顶部留出窗口控制按钮的位置 |

---

## 14. 风险与应对

| 风险 | 影响 | 应对 |
| :--- | :--- | :--- |
| NSH 很新（v0.7） | 桥接、虚拟列表、输入法、Diff 等可能有未知问题 | Spike A 设通过标准；状态全在 Rust，视图层可整体更换；备选依次为 NSH 纯 Rust 模板、GPUI |
| 各 ACP CLI 实现不一 | 条目缺字段、不支持某些方法、权限询问不完整 | Spike B 产出兼容矩阵；归一化兜底；终端关口不依赖 Agent 询问 |
| 子 Agent 失控 | 资源与账单 | 并发与深度上限；一键全部取消；轮询限流 |
| 并行写入冲突 | 文件互相覆盖 | 共享工作区内可写子任务串行；Worktree 隔离 |
| 私钥泄露 | 远程机器被冒充接入 | 私钥不出 Rust；Keychain；设备可吊销 |
| 中继滥用 | 内存与带宽被打满 | 帧上限、有界队列、注册鉴权、可选准入密钥 |
| 文案键漂移 | 界面出现未翻译的键 | `xtask` 校验；测试覆盖两种语言 |
| Web 与原生表现不一致 | 只在一端出现的问题被晚发现 | macOS 每日回归；验收以原生目标为准 |

---

## 15. 变更记录

**v2.4（2026-11-30）**：Claude Code 与 Codex 改为照 T3 Code 的方案直连已安装的 CLI（stream-json、`codex app-server`），ACP 只用于其他 Agent；Daemon 启动时读取登录 shell 的环境，并定期探测 Agent 的安装与登录状态（§9.1）。

**v2.3（2026-11-30）**：依据 M1 实现。桥接动作按实际接口重写，环境带连接状态，Thread 订阅随监听自动开关（§13.2）；不做定时合并，改为按批合并；连接会话的线程与顺序保证（§13.3）；审批通知与关窗不退出的做法（§13.8）。

**v2.2（2026-11-30）**：依据 [Spike A](./spikes/spike-a.md)。桥接改为「同步快照 + 变更监听」（§13.2）；线程模型写明自有线程的限制（§13.3）；三份锁文件与宿主锁入库（§5）；Web 内环的工具要求（§13.5）；国际化热更新与测试方式（§13.7）；无文档注释的 warn 处理（§2）。

**v2.1（2026-11-30）**：依据 Spike B / C 与 M0 实现。

1. ACP 连接层改为「官方 schema 类型 + 自写 JSON-RPC」（§5.1、§9.4）。
2. 客户端额外声明 `_meta.terminal_output_delta`；`terminal/create` 关口对 Claude / Codex 不生效，安全边界改由 Agent 模式加沙箱或 Worktree 承担（§9.2、§10.2）。
3. 三档权限改为逐 Agent 的 modeId 映射，会话建立后立即 `set_mode`；对 Agent 只回 `allow_once`，「本会话允许」由 Daemon 白名单实现（§10.1、§10.3）。
4. 归一化改为按 `toolCallId` 增量合并、逐 Agent 规则、Shell 命令再归类、多文件 diff 拆条目（§9.3）。
5. MCP bridge 的 `env` 改为数组，server 名固定为 `s1`（§8.1）。
6. 事件类型增加 `turn_started` / `turn_ended`，`seq` 允许压缩产生的空洞，一轮结束后的状态明确（§11）。

