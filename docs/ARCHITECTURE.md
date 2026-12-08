# s1code 架构设计文档

> **定位**：极简、轻量的多 Agent 编程工作台。无头 Daemon 跑在任意开发机上驱动本机 coding agent，原生客户端在桌面与手机上看进度、点审批、发指令。
> Agent 开发护栏与接入红线见 [AGENTS.md](../AGENTS.md)，构建与测试见 [DEVELOPMENT.md](./DEVELOPMENT.md)，界面规格见 [FRONTEND.md](./FRONTEND.md)，设置规格见 [SETTINGS.md](./SETTINGS.md)，开发流程见 [DEV-WORKFLOW.md](./DEV-WORKFLOW.md)，实施顺序见 [ROADMAP.md](./ROADMAP.md)。

---

## 1. 已定决策

| 议题 | 决定 | 理由 |
| :--- | :--- | :--- |
| 客户端框架 | Native Shell（NSH）mixed 模板：TSX 写视图，Rust nshm crate 承载客户端核心 | 视图改动约 120 ms 热更新且保留状态；网络、加密、同步留在 Rust |
| 状态归属 | 业务状态全部在 Rust，以只读访问器暴露给 TSX；TSX 只持有界面状态 | 桥接面最小；日后更换视图层不动状态机 |
| 组件库 | `nsh/base`（只有行为、没有外观）之上自建样式层 `app/src/ui/` | NSH 官方本来就要求每个应用自建 `ui` 层；外观完全自控 |
| 界面风格 | 文字优先的极简风格 | 见 FRONTEND.md §1 |
| 国际化 | 从第一行界面代码起走 i18n；默认语言 `en`，随附 `zh-CN` | 文案与代码分离，英文同时是最终回退语言 |
| 开发内环 | NSH Web 目标连接隔离的 Fake Daemon；原生专属改动在 macOS 验证 | Web 目标迭代最快，但与原生差异最大，不能只看 Web |
| 远程认证 | 客户端与远程 Daemon 之间统一 Noise_IK | 一条握手路径，不再为 Tailscale 单独做签名挑战 |
| 编排 | 完全照搬 T3 Code 的实现模式：33 个工具、本机 HTTP `/mcp`、唤醒与权限规则、peer link | T3 已经用真实使用与 eval 验证过；见 [ORCHESTRATION.md](./ORCHESTRATION.md) |
| 并行写入 | 照 T3：子任务默认在父 checkout 里运行，需要隔离时用 `isolation: "worktree"` | 串行会把并行调研也拖成串行 |
| 子任务唤醒 | 照 T3：异步子任务一到终态就唤醒父 Thread，同时已终态的合并为一条 | 父 Agent 能先处理早到的结果 |
| 并发与嵌套 | 不设上限 | 编排交给 Agent 与用户 |

## 2. 工程约定

语言、零注释、文案 i18n 与组件层导入边界见 [AGENTS.md](../AGENTS.md) §4；颜色令牌与图标的视觉规则见 [FRONTEND.md](./FRONTEND.md) §7、§8。

## 3. 设计原则与阶段边界

1. **轻量**：服务端无 GUI 依赖，单二进制可丢到任意 Linux / macOS 开发机；客户端由 NSH 渲染为各平台原生视图，没有 Electron 与 WebView。
2. **语言边界即职责边界**：长连接、加解密、设备私钥、本机 Daemon 托管、增量同步、状态折叠全部在 Rust；TSX 只做组合与呈现。
3. **接入照搬 T3 Code**：Claude Code 与 Codex 用各自的原生协议直连用户已安装的 CLI，做法与 T3 Code 一致；驱动层把两家的消息归一化成同一套条目模型，上层不区分来源。
4. **本地与远程同构**：本机与远程开发机走同一套协议、状态机与同步机制。
5. **编排照搬 T3**：所有线程默认挂载编排工具（Claude 下按需加载），子会话过程隔离，事件唤醒而非轮询，手动开启新上下文。
6. **安全默认**：客户端连接不暴露裸 HTTP 端口；Daemon 只在本机回环地址提供 `/mcp` 给自己的 Agent（每会话 Bearer token），Daemon 之间照 T3 走 HTTPS 或 Tailscale 上的 OAuth；远程流量端到端加密，中继看不到明文；私钥不出 Rust。

| 阶段 | 范围 |
| :--- | :--- |
| **Phase 1（MVP）** | 多 Agent 接入、自主编排、远程连接（本机托管 / Tailscale / 中继）、4 档权限与审批、macOS 桌面客户端；布局从第一天起支持窄屏 |
| **Phase 2** | iOS / Android 发布、完整 Worktree 工作流、交互式终端、项目 Scripts、直连 HTTPS / 局域网传输 |
| **Phase 3** | PR / Issue 监控、定时任务、Linux / Windows / TUI 目标、Agent 动态界面卡片 |

---

## 4. 总体拓扑

- **客户端**：桌面端启动时拉起并托管本机 `s1-daemon`（已在运行则复用），同时可连接任意多个远程 Daemon（称为环境）。关闭窗口不中断任何任务。
- **`s1-daemon`**：单二进制，负责 Agent 进程生命周期、归一化、本机编排调度（§8）、权限裁决与 SQLite 持久化。
- **`s1-relay`**：极简中继，只按 `daemon_id` 转发密文帧。

图中标「设计」的节点（Tailscale、`s1-relay`）尚未实现，设计见 §6（多环境 peer link 见 §8 与 [ORCHESTRATION.md](./ORCHESTRATION.md) §9）。

```mermaid
flowchart LR
    subgraph Client["客户端（NSH mixed）"]
        V["TSX 视图<br/>features → ui → nsh/base"]
        N["s1-native（nshm）<br/>访问器 + 动作"]
        C["s1-client-core<br/>连接 · 同步 · 状态折叠"]
        V <--> N
        N --- C
    end

    subgraph Net["传输（统一 Transport + Noise_IK）"]
        L["Local<br/>Unix Socket"]
        TS["Tailscale（设计）<br/>WebSocket"]
        R["s1-relay（设计）<br/>WSS 密文转发"]
    end

    subgraph Host["开发机（Linux / macOS）"]
        D["s1-daemon<br/>SQLite · 编排器 · 归一化 · 权限"]
        B["/mcp<br/>本机 HTTP · 每会话 Bearer"]
        A1["claude<br/>stream-json"]
        A2["codex app-server<br/>JSON-RPC"]
        D <-->|"stdio"| A1
        D <-->|"stdio"| A2
        A1 -.->|"HTTP"| B
        A2 -.->|"HTTP"| B
        B <--> D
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

| 路径 | 职责 |
| :--- | :--- |
| `crates/s1-wire` | 帧格式与路由头。中继只依赖它，不随业务协议变化 |
| `crates/s1-protocol` | RPC 信封、归一化事件与条目、DTO、错误码、版本协商 |
| `crates/s1-transport` | 帧连接与本机 Unix Socket 的监听与连接；§6 设计的 `Transport` 抽象、远程传输、配对与 Noise_IK 将落在这里 |
| `crates/s1-provider` | 驱动的公共接口（`Provider` trait、会话配置、上报事件、下发命令、状态）、Agent 注册表、登录 shell 环境探测、输出截断与行级 Diff。Daemon 集成测试通过开发依赖启用 `fake-agent`，用 `FakeProvider` 离线验证会话 |
| `crates/s1-acp` | 通用 ACP 驱动：JSON-RPC stdio 握手（一次握手协商 v1 或 v2）、能力协商、`configOptions`、权限、HTTP `mcpServers` 与声明式配置（内置 `agy`、`dsh` 与自定义 `kind = "acp"`） |
| `crates/s1-claude` | Claude Code 驱动：照 T3 的方式启动 `claude`，stream-json 收发，归一化与审批 |
| `crates/s1-codex` | Codex 驱动：共享的 `codex app-server`，JSON-RPC 收发，归一化与审批 |
| `crates/s1-pi` | pi 原生驱动：`pi --mode rpc` 严格 JSONL、`--extension` 桥接 `/mcp` 与审批、`--no-session` 被动探测 |
| `crates/s1-opencode` | OpenCode 原生驱动：托管带随机密码的 `opencode serve`（v2 API）、HTTP + SSE 归一化、`/mcp` 与指令注入 |
| `crates/s1-daemon` | 无头 Daemon（`serve` / `agents` / `chat` CLI；`pair` / `devices` 规划见 §6）、SQLite、编排器与 `/mcp` |
| `crates/s1-client-core` | 客户端核心：连接管理、同步、把事件折叠成界面可读的状态。不依赖 NSH，可用 `cargo test` 独立测试 |
| `app/` | NSH mixed 工程。`App.tsx` 是入口，`theme.json` 是设计令牌，`locales/` 是文案 |
| `app/src/lib` | 响应式写法的唯一归属：`watch`、`task`、定时与帧、持久化信号。只依赖 `nsh`，其余各层都可引用 |
| `app/src/ui` | 自建样式层：在 `nsh/base` 的行为上给外观，见 §13.6 |
| `app/src/store` | 对 nshm 访问器与动作的薄封装，唯一导入 `s1-native` 的地方；信号不外露，只导出读取函数与动作 |
| `app/src/shared` | 多个功能共用的界面状态与反馈：面板、布局、草稿、确认框、快捷键表、失败文案 |
| `app/src/features` | 业务界面，按区域分目录，只组合 `ui`、`store`、`shared` 与 `lib` |
| `app/src/i18n` | 时长、相对时间、单复数的格式化辅助 |
| `app/ext/s1-native` | nshm crate，只放 `#[module]` 胶水，逻辑全在 `s1-client-core` |
| `xtask` | 仓库检查任务，子命令见 `xtask/src/main.rs` |

NSH 的 mixed 模板让 `ext/` 下的 crate 自带空的 `[workspace]` 独立构建，因此根 workspace 排除 `app/ext`，`s1-native` 以路径依赖 `s1-client-core` 与 `s1-protocol`。代价是仓库里有三份锁文件，真正决定宿主与发布包版本的是 NSH 生成的 `app/.nsh/rust/Cargo.lock`；管理方式见 [DEVELOPMENT.md](./DEVELOPMENT.md) §5.1。

内部 crate 的依赖只向下层走：

```text
界面        app/src/features → app/src/shared → app/src/ui、app/src/store → app/src/lib
客户端      app/ext/s1-native → s1-client-core
Daemon      s1-daemon → s1-acp、s1-claude、s1-codex、s1-pi、s1-opencode → s1-provider
协议与传输  s1-protocol；s1-transport → s1-wire
```

`cargo xtask check-deps` 强制校验（同时覆盖根 workspace 与 `app/ext/s1-native`），允许表 `ALLOWED` 在 `xtask/src/check_deps.rs`，是唯一的事实来源；新增内部依赖必须改它并说明理由。`s1-daemon → s1-client-core` 是正式依赖，供调试子命令 `chat` 使用 `DaemonClient`。`xtask mcp-tool-use` 使用 Daemon 的工具定义、协议和驱动运行编排评测。

### 5.1 第三方选型

| 领域 | 选型 | 说明 |
| :--- | :--- | :--- |
| 客户端框架 | Native Shell（`nsh.dev`）mixed | Rust 引擎 + 各平台原生视图；TSX 热更新；一份代码出 macOS / iOS / Android / Web |
| 界面行为层 | `nsh/base` | 虚拟列表、Markdown、Diff、输入、弹层等的行为，不带外观 |
| Agent 接入 | 自写的 stream-json 与 JSON-RPC 行协议层 | 照 T3 Code 的报文与流程实现，不依赖任何 Agent SDK，见 §9 |
| MCP 编排桥 | `rmcp` | 官方 Rust MCP SDK，`/mcp` 上的 Streamable HTTP（`crates/s1-daemon/src/mcp/server.rs`） |
| 异步与网络 | `tokio`；远程传输用 `axum`、`tokio-tungstenite`（设计） | Daemon、中继与客户端原生端共用 |
| 加密 | `snow`、`x25519-dalek`（设计） | Noise 握手与静态密钥；不使用 Ed25519 签名 |
| 持久化 | `rusqlite`（bundled，WAL） | 单文件、无外部依赖 |
| 序列化与配置 | `serde`、`serde_json`、`toml`、`ulid` | — |

---

## 6. 远程连接、配对与加密

> 本节除本机 Unix Socket 连接（`crates/s1-transport/src/local.rs`）外都是设计，尚未实现。

### 6.1 传输

所有业务通信跑在统一的双向帧流 `Transport` 上：

| 实现 | 通道 | 用途 |
| :--- | :--- | :--- |
| `LocalTransport` | Unix Domain Socket（`~/.s1code/run/daemon.sock`），按文件权限鉴权 | 桌面端连接自己托管的本机 Daemon |
| `TailscaleTransport` | `ws://<host>.ts.net:<port>/ws` | Tailscale 内直连 |
| `RelayTransport` | 双方主动出站连 `wss://<relay>/v1/tunnel` | 无 Tailscale 时穿透 |

Tailscale 与 Relay 之上都再跑一层 **`Noise_IK_25519_ChaChaPoly_BLAKE2s`**。认证只有这一条路径：Daemon 用白名单校验对端静态公钥。握手失败与不在白名单返回同一个错误，不泄露设备是否已配对。

Phase 2 新增直连 HTTPS 或局域网传输时，只在 `s1-transport` 增加实现，业务协议与客户端不变。

**仅供 Web 目标开发使用的本机 WebSocket**：`scripts/dev.sh`（日常预览）与 `scripts/web.sh`（自动化测试）通过同一个回环地址提供 NSH 页面与 Daemon 连接，参考 [T3 Code 的同源开发代理](https://github.com/pingdotgg/t3code/blob/main/apps/web/vite.config.ts#L1740-L1767)。代理校验 `Host` 和 WebSocket 的 `Origin`，消费短时一次性 ticket，再用进程内共享的独立凭证访问 Daemon 自己的回环端口。Daemon 的 `--dev-ws` 通过脚本在 debug 构建启用，验证凭证和 `Origin` 后按文本帧收发 JSON，复用原生客户端的 RPC 处理和状态归约。`dev.sh` 的数据目录与沙盒按 worktree 常驻在 `.s1dev/`，`web.sh` 每次用临时目录。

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

- Daemon 向中继注册时先做一次 `Noise_XX` 握手，中继由此确认对方确实持有 `daemon_id` 对应的静态私钥，才接受注册。抢注他人的 `daemon_id` 因此不可行。
- 中继只看到路由头（`daemon_id`、`session_id`）与密文。
- 每连接帧大小上限 16 MiB（容纳 10 MiB 工作区图片的 Base64 响应），发送队列有界，写满即断开，由客户端重连补帧。可选 `relay_access_key` 准入。

### 6.4 Daemon 之间

照 T3 的 peer link（[ORCHESTRATION.md](./ORCHESTRATION.md) §9）：一台 Daemon 以 OAuth MCP 客户端身份登录另一台的 `/mcp`，只接受 HTTPS，明文 HTTP 只允许本机与 Tailscale 地址。云端 Daemon 在 NAT 后面时，`s1-relay` 承担 T3 Connect 的角色，转发 `/mcp` 的 HTTPS 流量。客户端与 Daemon 之间仍按 §6.1 到 §6.3。

### 6.5 私钥存放

私钥只存在于 Rust 侧。MVP 阶段存 `~/.s1code/keys/`（权限 `0600`）；打包发布前在 macOS 与 iOS 上改存系统 Keychain。NSH 自带的 `Storage` 是明文键值存储，不用于密钥。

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
| 环境流 | `env.subscribe` | 先给左栏与设置所需的整份环境快照（`EnvSnapshot`，见 `crates/s1-protocol/src/ops.rs`），之后推增量，游标 `env_seq` |
| Thread 流 | `thread.subscribe { thread_id, after_seq? }` | 条目与 Git 动作进度，游标 `seq` |

左栏的状态点、审批数量、子任务完成提示全部来自环境流，不要求客户端订阅每个 Thread。

Thread 流的订阅规则：

- 带 `after_seq` 且落后不多：补发缺失事件，然后转实时。
- 不带 `after_seq`，或落后超过阈值：返回最近 N 个条目的快照与 `snapshot_seq`，然后从该 `seq` 尾随。
- Git 动作以 `action_id` 关联进度。Git 进程出口先脱敏，再把有限的近期输出随线程快照恢复。进度事件不改变线程的活动时间。
- `git.runStackedAction` 由 Daemon 执行分支、提交和推送步骤。客户端断开时请求结果仍通过线程进度保留。提交完成后推送失败会返回已提交的分支和提交 ID，客户端只重试推送。
- 更早的历史用 `thread.history { before_item, limit }` 向上分页。与快照一样，每一页都会附带其条目所属轮次的摘要，使更早的轮次也能像近期轮次一样折叠为 `Worked for`。

#### 工作区与仓库

已有对话以线程的检出目录为作用域（worktree 优先，其次项目根目录）；新对话尚无线程，按所选项目搜索其根目录。工作区文件和仓库内容通过同步的只读请求获取。

- **路径边界**：`workspace.*` 只接受工作区内的相对路径，解析后必须仍在工作区内；二进制文件只标记不返回正文，超限文本在 UTF-8 边界截断并标记 `truncated`。图片读取照 T3 的扩展名白名单与 10 MiB 上限。
- **Git 只走命令行**：不引入 libgit2，读取从不改动索引。Daemon 的每个 `git` 进程都经 `GitCommand` 这一个出口启动（lint 拦截其他出口，比 T3 更严），环境策略照 T3 `VcsProcess`：清除继承的仓库选择变量，只经 `GIT_CONFIG_COUNT` 注入配置，限并发、限时、截断输出。
- **检出目录监听**：同一检出目录的线程订阅共享一个 `HEAD` 监听器，最后一个订阅结束时释放。每次开始监听先读当前分支，用于补齐断线期间的变更。外部切换后，Daemon 先通过环境流的 `ThreadUpserted` 更新绑定线程的分支，再刷新完整 Git 状态。
- **分支操作**：`vcs.listRefs`、`vcs.switchRef` 和 `vcs.createRef` 按线程或项目 ID 解析检出目录。切换和创建前由 Daemon 复核检出目录是否空闲，Git 负责拒绝会覆盖本地改动的切换。
- **降级**：非仓库工作区的 `git.summary` 返回 `repo: false`，`vcs.listRefs` 返回空页，需要 Git 仓库的请求返回 `not_a_repository`；过大的单文件补丁标记 `too_large`，按 `path` 单独请求才返回正文。
- **类型化代码**：`editor.list` 只返回编辑器代码，显示名由客户端决定。

#### 检查点与回退

照 T3 `CheckpointStore`、`CheckpointService` 与 `CheckpointRollbackService`。

- **存储**：每线程按轮次序号写隐藏 ref `refs/s1/checkpoints/<thread>/ordinal/<n>`。序号 0 是第一轮之前的基线，序号 N 是第 N 轮结束后的整个工作区快照（遵守 `.gitignore`，含未跟踪文件）。
- **不碰用户状态**：快照用临时索引写出，不动暂存区、stash、分支与 hooks；`assume-unchanged` 与 `skip-worktree` 条目强制重读，稀疏检出的排除保持不变。
- **时序**：发提示词之前补缺失的基线，轮次结束后异步捕获。同一目录的捕获互斥，下一轮的基线等上一轮捕获完成，避免把下一轮的改动记进上一轮。非 Git 工作区记 `missing`，捕获失败记 `error`。
- **崩溃恢复**：ref 已存在而数据库没有记录时，只有提交信息里的归属（`s1-turn: <id>`）对得上才采用，否则重拍；Daemon 重启时为最后一轮缺检查点的线程补捕获。
- **比 T3 更严**：暂存失败只在确实找到未提交的嵌套仓库时排除它们重试一次，不发布缺文件的快照（T3 用 `--ignore-errors`）。
- **清理**：删除线程在同一事务里写清理记录，由后台任务删 ref，失败的留到下次启动重试。只按记录清理、不扫描「库里没有的线程」，因为开发版与正式版 Daemon 可能共用一个仓库。
- **Diff 范围**：`git.diff` 的 `turn` 比较序号 N-1 与 N，`thread` 比较序号 0 与 N，缺检查点返回 `not_found`。对话里的「改动的文件」优先用轮次摘要的 `checkpoint_files`，缺失时退回 Agent 自报的编辑。
- **回退**（`checkpoint.rollback`）：要求线程空闲且队列为空。对话回退用驱动上报的原生游标在下次启动时恢复到第 N-1 轮，回到第一条消息则全新开始；被回退的轮次删除条目，序号随之复用。
- **文件恢复**：`restore_files` 只在线程有独占 worktree 时允许，稀疏检出直接拒绝。恢复前先把当前工作区拍成备份 ref（`…/backup/<id>`），失败时放回，备份保留给用户找回。失败统一返回 `rollback_failed` 加类型化原因。
- **能力位**：`rollback` 只有原生驱动为真，ACP 与 `agy` 为假；界面据此显示「从这里编辑」。

#### 斜杠目录

斜杠菜单的命令与技能来自 `agent.workspaceCatalog`，Daemon 按（Agent，工作目录）缓存并合并并发请求，`agent.refresh` 清空缓存。来源只用官方接口：Claude Code 取 `initialize` 响应里的 `commands`，Codex 用 `skills/list`；`agy` 与通用 ACP 的命令只在会话内下发，暂返回空目录。

#### 侧聊

`thread.fork` 新建带 `creation_source: side_chat` 的线程，继承父线程的项目、检出、Agent、模型与权限。侧聊里不能再开侧聊。

- **前言不按厂商分支**：不使用原生会话 fork。创建时登记一条待消费的上下文转交，首轮把固定框定语与父线程摘要拼到提示词前面，所有 Agent 走同一条路径。
- **时间线**：用户只多看到一条 `side_chat_context` 系统项，不复制父线程历史。
- **级联**：删除、归档与取消归档父线程时级联到侧聊；侧聊仍在环境快照里，由客户端按 `creation_source` 从左栏隐藏。

#### 工作区准备与 worktree

`thread.create` 与 `s1_thread_launch` 共用工作区准备逻辑：项目目录、已登记的 worktree，或从基准 ref 新建的 worktree。

- **崩溃安全**：创建时 Daemon 先记录创建意图与锁标记，线程、分支和路径写入同一条数据库记录后才释放。重启时恢复已登记的检出，未登记的中断创建出现在 worktree 管理列表。
- **临时分支命名**：新建 worktree 的分支在首轮启动驱动前命名。固定模式为临时名与生成名应用配置前缀。语义和自定义模式使用通用文本生成模型，可回落至线程 Agent 自带的文本模型。自定义分支名经过 Git 校验，冲突、生成失败或超时会保留临时分支并在线程里提示。
- **状态随快照**：分支、未提交文件数与领先落后数随线程写入环境快照，重连后直接恢复。
- **移除不换目录**：移除 worktree 时线程保留原路径并登记已移除状态，后续消息不会改到项目检出里运行。移除前统一校验受管根目录、Git 注册反向链接、活跃会话、改动和分支可达性。

#### 上下文胶囊与工具图片

- 差异、文件、终端选区与文件提及以结构化 `context` 随 `message.send` 入队并写入时间线。发送和转向时由各 Agent 共用的投影生成 `<s1_context>`，已发送的胶囊可随快照或事件重放恢复。
- 工具输出的图片保存在服务端条目里。实时事件、快照、历史分页和断线补齐只传图片标记，客户端展开详情时按 `tool.output.image.read` 逐张读取。

### 7.3 事件与条目

- `thread_events` 是只追加的日志，每个 Thread 内 `seq` 严格递增。
- `thread_items` 是物化视图：每个条目一行，保存它的最新状态以及首末 `seq`。快照读它，不重放日志。
- 流式文本先在 Daemon 侧短暂合并再落盘，避免每个增量一次写入。一条消息结束时写入完整的 `agent_msg` 并清理它的增量事件。
- 终端输出同样合并后进事件流。超长输出只保留头尾并标记截断位置；完整内容落盘到 `~/.s1code/artifacts/` 是设计，尚未实现。

### 7.4 幂等与排队

- `message.send` 带客户端生成的 `client_msg_id`，Daemon 去重，断线重发不会重复提问。
- Thread 正在运行时到达的消息进入持久化队列。队列里用户消息与子任务唤醒通知同等排队，先到先发。
- 客户端核心不在引擎线程做定时合并，而是每次醒来把通道里积压的更新按批合并后再穿过桥接，见 §13.3。

### 7.5 多客户端

同一 Daemon 可被多台设备同时连接。审批先到先得，结果经环境流广播给所有设备；后到的回答收到 `already_resolved`。

---

## 8. 多 Agent 编排

完全照搬 T3 Code 的实现模式，规格见 [ORCHESTRATION.md](./ORCHESTRATION.md)，工具定义见 [orchestration-tools.json](./orchestration-tools.json)。要点：

- **工具**：[orchestration-tools.json](./orchestration-tools.json) 中内嵌 33 个工具定义（除品牌名替换外与 T3 逐字一致；尚未实现的非编排产品功能暂不列入）。运行时可见范围更窄，由 `crates/s1-daemon/src/mcp/catalog.rs` 按会话解析：4 个关联环境工具在 M3 前保持隐藏，`s1_background_wait` 仅对支持的 provider（Claude）开放，线程内工具对外部客户端隐藏。所有线程默认挂载，不提供关闭开关。
- **传输**：Daemon 在本机 HTTP 监听上提供 `/mcp`，每个 Agent 会话一枚 Bearer token；Claude 用 `mcp_set_servers` 注册 HTTP 服务，Codex 在 `thread/start` 配置里注册 `s1code` 与只放阻塞工具的 `s1code-direct`。
- **规则**：`async` 与 `wait`（≤45 秒，超时升级唤醒），异步子任务逐个唤醒、同批合并、结果内联 16 KB，子任务权限不越级，子线程照常挂工具，不设并发与深度上限。
- **注入**：Claude 用 `initialize` 的 `appendSystemPrompt`，Codex 用每轮 `turn/start` 的 `additionalContext`，文本取 T3 原文，只去掉未挂载工具的说明。
- **多环境**：所有工具带 `environmentId`，Daemon 之间照 T3 peer link（§6.4）。

---

## 9. Agent 接入与归一化

### 9.1 接入方式与注册表

当前直连 Claude Code 与 Codex 两个本机已安装的 CLI，做法照 T3 Code v0.1.13（MIT 许可，`github.com/pingdotgg/t3code`）源码逐行实现（参数、环境变量、报文、超时、档位映射、审批应答都对照源码实现，不是推测）。正式版与开发环境也接入 Gemini（`agy acp`），通过 ACP 建立、恢复会话并处理审批。

所有驱动的接入规则：

- **官方接口与严格遵守 ACP**：通用 ACP Agent 遵守 ACP 规范（`https://agentclientprotocol.com/`）。共用 ACP 会话适配层按能力协商；后台探测为 `dsh` 隔离会话历史。当某个 Agent 不合规范或缺少能力时，通过能力声明降级，并附最小协议报文与规范章节向上游提 issue。
- **诚实声明能力**：只声明 Agent 真正支持的能力，其余交由编排与界面降级；声明了一项运行时会失败的能力属于 s1code 的 bug。
- **只暴露原生权限档位**：原生驱动只暴露 Agent 支持的权限档位，保留既定的只读自动放行策略。通用 ACP 与 `dsh` 照 T3 `clientPolicy.ts` 在客户端按四档处理权限请求，见 §10.2。
- **被动探测**：后台检查安装、登录状态与模型目录时，不启动用户 MCP server、触发 prompt hooks 或拉起登录流程。ACP 参考 T3 在临时目录建立探测会话，若 Agent 声明支持 `session/delete` 则删除。会话建立成功只表示可探测，登录状态仍未知。
- **真实录制回放验证**：通过回放真实 Agent 录制的轨迹来验证驱动行为（见 [evals/tool-trace/README.md](../evals/tool-trace/README.md)）；单元测试用于纯逻辑和真实 Agent 无法按需触发的失败路径。

| Agent | crate | 进程 | 协议 |
| :--- | :--- | :--- | :--- |
| Claude Code | `s1-claude` | 每个 Thread 一个常驻 `claude` 进程。外层是 T3 的 `/bin/sh` 看护脚本：fd 4 写入 `ready` 后放行，fd 3 断开（Daemon 退出或崩溃）时结束整个进程组 | stream-json，参数、环境与控制消息和 Claude Agent SDK 0.3.321 相同；审批是 CLI 发来的 `can_use_tool` 控制请求 |
| Codex | `s1-codex` | 同一提供方实例的 Thread 共用一个 `codex app-server -c thread_unload_delay_secs=0`，空闲 2 分钟释放，下次对话自动重启并 `thread/resume` | 按行 JSON-RPC（不带 `jsonrpc` 字段）：`initialize`、`thread/start` / `thread/resume`、`turn/start`、`turn/interrupt`；审批是服务端请求 |
| Gemini（`agy`） | `s1-acp` | 每个 Thread 一个 `agy acp` 进程 | 标准 ACP JSON-RPC stdio（一次握手协商 v1 或 v2）；`agy models` 被动探测；前 3 档映射到原生模式，`full-access` 照 T3 映射到原生 `default` 并在客户端自动放行 `session/request_permission` |
| DeepSeek Harness（`dsh`） | `s1-acp` | 每个 Thread 一个 `dsh --profile acp` 进程 | 标准 ACP JSON-RPC stdio；`--patch` 将被动探测的会话历史重定向到临时目录并禁用投影缓存；通过 `configOptions` 选择模型与推理强度，支持 HTTP `mcpServers` 与 `session/resume`；权限档位映射到原生 `DSH_PERMISSION_MODE`（逐项审批 `read-only`、自动接受编辑与 `auto` `workspace-write`、完全访问 `danger-full-access`），中途换档在空闲时重启进程并 `session/resume` |
| pi | `s1-pi` | 每个 Thread 一个 `pi --mode rpc` 进程，换权限档时带当前会话重启 | JSONL RPC；会话扩展通过 HTTP 请求 `/mcp`，pi 0.99 起支持延迟加载工具；通过 `tool_call` 和 `ctx.ui.confirm` 审批；3 档权限（无 `auto`）；探测带 `--no-session`、`--offline` 和 `--no-extensions` |
| OpenCode | `s1-opencode` | 同一启动配置的 Thread 共用托管的 `opencode serve --hostname 127.0.0.1 --port <端口>`（随机 `OPENCODE_PASSWORD`），最后一个使用者释放后空闲 30 秒退出 | OpenCode 2.x HTTP + SSE。MCP 按工作目录注册，权限规则只放行当前 Thread 的托管 MCP。权限档位与 Plan 模式通过会话规则设置；只支持 OpenCode 2.x 及以上，旧版本在提供方设置中显示「此版本已不再支持，请升级到最新版本」 |
| 通用 ACP | `s1-acp` | 按 `settings.json` 中 ACP 实例的配置启动注册表已安装版本或本机自定义命令 | 标准 ACP JSON-RPC stdio，按握手返回的能力声明协商模型、`mcpServers` 与恢复方式；MCP 优先使用 HTTP，其次 stdio，再次 ACP |

两个驱动与假驱动都实现 `s1-provider` 里的 `Provider` trait：Daemon 下发「发一轮 / 打断 / 换档 / 回答审批 / 关闭」，驱动上报「会话就绪 / 流式文本 / 工具条目 / 计划 / 审批请求 / 一轮结束 / 进程退出」，运行时其余部分（增量合并、落盘、本会话白名单、轮次与状态）不区分来源。

**插话不丢。** 运行中或 Stop 之后才到的追加消息，驱动送不进当前轮时以 `DriverEvent::SteerRejected` 退回，运行时把它们合并为下一轮的提示，排在队列消息之前。

**环境与发现。** Daemon 启动时照 T3 服务端的 `fixPath` 读一次登录 shell 的 `PATH` 等变量（实现见 `crates/s1-provider/src/shell_env.rs`），此后所有 Agent 进程都用这份环境，所以从 Dock 打开也能找到 `~/.local/bin` 里的 CLI。

**状态。** 探测只做握手、不发模型请求，也不加载用户的 MCP server：Claude 的启动探测始终带 `--strict-mcp-config`，Codex 起一个短命的 app-server 读账号。启动时检查一次，之后按可配置的间隔重复（见 [SETTINGS.md](./SETTINGS.md)）。结果随 `AgentInfo.health` 下发，诊断是类型化代码，文本由客户端本地化。

**权限档位映射：**

| s1code | Claude `--permission-mode` | Codex `approvalPolicy` / `sandboxPolicy`（每次 `turn/start` 都带上） |
| :--- | :--- | :--- |
| `approval-required` | `default` | `untrusted` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `workspaceWrite` |
| `auto` | `auto` | `on-request` + `approvalsReviewer: auto_review` / `workspaceWrite` |
| `full-access` | `bypassPermissions`（另加 `--allow-dangerously-skip-permissions`） | `granular`（只保留 MCP 询问）/ `dangerFullAccess` |

Claude 换档时带 `--resume` 重启进程（T3 的做法），Codex 在下一轮生效。原生会话 id（Claude 的 session id、Codex 的 thread id）存在 `threads.agent_session_id`，重连与崩溃后都用它恢复。

**本会话允许。** Claude 按命令前缀放行（§10.3）。Codex 照 T3 按类别记忆：对命令或改文件选了本会话允许，同一 Thread 之后同类请求都自动回答 `acceptForSession`；Daemon 把它记为 `kind:<动作>`，换档或会话结束时清掉。强制询问的请求（如网络访问）由驱动处理会话授权，不读写该缓存。

**实例。** 每个提供方实例用稳定 ID 寻址，已有线程的 `agent_id` 继续引用同一个 ID。同一驱动可以有多个实例，运行配置、探测缓存与可复用的驱动进程按实例隔离；Launcher 为探测、正式会话和认证终端构建同一份命令环境。线程在 SQLite 中保存自己的模型、推理强度与速度档。Daemon 将选择器的最近选择原子写入设置的 `model_memory` 字段，通过设置快照与事件同步到 macOS 和 Web。配置变化后的生效时机见 [SETTINGS.md](./SETTINGS.md)。

**用户配置与 Fake。** Agent 默认继承用户本机的 `~/.claude`、`~/.codex` 配置（含 hooks）；hook 改写命令（如 `rtk`）不改变 s1code 的分类与裁决，见 §9.2。正式包只编译真实驱动；演示包与开发环境启用 `fake-agent`，使用独立的应用标识和数据目录。

### 9.2 归一化

两个驱动各自把 CLI 的消息归一成同一套条目：

1. Claude 从助手消息里的 `tool_use` 与随后的 `tool_result` 生成条目：Bash 输出取结果的 `stdout` / `stderr`，Edit / Write 的 diff 取结果里的补丁，TodoWrite 变成计划。只流式转发顶层的文本与思考增量。
2. Codex 从 `item/started`、输出增量与 `item/completed` 生成条目：命令输出边跑边追加，结束时以 `aggregatedOutput` 与退出码为准；多文件改动拆成多个条目，第二个起的条目 key 为 `<itemId>_<n>`；`/bin/zsh -lc '…'` 外壳在显示时剥掉。
3. Shell 命令的分类（读、搜、列、删）统一用 `s1_protocol::shell::effective_words`：环境变量赋值、`time`、`nice`、`timeout`、`env` 与 `rtk` 等透明代理先剥掉（`rtk read` 视为 `cat`），所以经 `rtk` 改写的命令与原命令的分类、裁决、放行范围完全一致。
4. 条目先以 `pending` 出现（等待审批），获批或被自动放行后提升为 `running`，结束为 `completed` / `failed`，被拒绝为 `cancelled`。

归一化后的条目只有固定的几类，且**只携带代码与数据，不携带句子**：类别与动作代码见 `crates/s1-protocol/src/item.rs` 的 `ItemBody` 与 `ActionCode`。动作代码到 `"Read"` / `"读取"` 这类文字的映射在视图层，见 FRONTEND.md §4。

### 9.3 原生子 Agent

照 T3：Agent 自己开的子 Agent（Codex 的 `subAgentActivity` / `spawnAgent`、Claude 的 `Agent` / `Task`、Gemini 的 `invoke_subagent`）也得到一个子 Thread。驱动把子 Agent 的事件包成 `DriverEvent::Subagent { key, update }`，`key` 等于父对话里那一行委派条目的 key；`update` 依次是 `Started`（标题与模型）、`Prompt`（子 Agent 收到的任务）与 `Event`（子 Agent 自己的文本、工具、计划、审批与轮次结束）。

- Daemon 第一次见到某个 `key` 时在父对话下建子 Thread（`creation_source = provider`，沿用父对话的 Agent、权限档位与工作目录），把父对话那一行改写为带 `child_thread_id` 的委派条目，再把 `Event` 回放成子 Thread 的一轮「镜像轮次」。子 Agent 的审批落在子 Thread 上，答复经父对话的驱动回给 Agent；子 Agent 结束时，用它最后一段回答更新父对话那一行的结果与状态。后台子 Agent 可以在父对话这一轮结束后才收尾。
- 各 Agent 能拿到的信息不同：
  - Codex 在同一连接上推送子线程的全部事件。multi-agent v2 拒绝直接向子线程输入（`direct app-server input is not allowed for multi-agent v2 sub-agents`），子 Thread 因此不记原生线程 id。子 Agent 收到的任务在模型层是加密的，子 Thread 只有任务名、没有任务原文。
  - Claude 从带 `parent_tool_use_id` 的 sidechain 帧还原子 Agent 的文本与工具。同步运行的子 Agent 不单独发出最终文本，驱动用 `task_notification` 的 `summary` 或 `Agent` 工具结果里的 `tool_use_result.content` 补上（通知先到）；`can_use_tool` 不标明来源，驱动按 `tool_use_id` 属于哪个子 Agent 把审批路由到子 Thread。
  - Gemini（agy）的 ACP 只转发需要审批的子 Agent 调用（带 `<子会话 id>:` 前缀）。照 T3，驱动另外读 agy 落盘的子会话：父会话 `brain/<id>/.system_generated/subagents/` 给出子会话 id，子会话 `logs/transcript.jsonl` 给出思考、工具与回报，父会话 `messages/` 收件箱表明子 Agent 已回报。驱动在子 Agent 运行期间每秒读一次，与 ACP 转发的同一调用按工具名和参数合并成一行；子 Agent 回报（`send_message`）后停下即提前收尾，回报作为子 Thread 的最终回答和父对话那一行的结论，回报之后不再调用工具的收尾步骤不显示。
- 三家的原生子会话都不能从外部续接（T3 把这类子对话设为只读）。子 Thread 被追问时，Daemon 先把它自己的历史作为上下文交给新会话（与分叉相同的上下文转交），再发送这条消息。

---

## 10. 权限

### 10.1 四档

| 模式 | Daemon 对 Agent 审批请求的裁决 |
| :--- | :--- |
| `approval-required` | 只读放行，其余等待用户 |
| `auto-accept-edits` | `read` / `search` / `list` / `edit` / `create` / `move` 放行；`execute` 与 `delete` 等待用户 |
| `auto` | 照 T3：常规操作由 provider 的自动审查放行（Claude `auto`、Codex `auto_review`），送到 Daemon 的请求等待用户；provider 不支持时退回逐项审批 |
| `full-access` | 全部放行；Codex 涉及网络访问等 T3 总会询问的请求仍然询问 |

各档对应的 Claude `--permission-mode` 与 Codex 审批、沙箱策略见 §9.1。

### 10.2 保证范围

- 四档语义在 **Agent 发起审批请求的范围内**一致：Claude 的 `can_use_tool`、Codex 的服务端审批请求只在 Agent 决定询问时出现，命令都在 Agent 自己的进程里执行，Daemon 拦不住不询问的调用。
- 通用 ACP 与 `dsh` 照 T3 `clientPolicy.ts` 回答 `session/request_permission`：读、搜、思考类请求一律放行；逐项审批档其余请求都询问用户；自动接受编辑档只在改动路径全部可解析且位于工作目录内时放行编辑、删除、移动，其余询问；`auto` 与完全访问档全部放行。`agy` 前三档交给原生模式，`full-access` 映射到原生 `default` 并由客户端自动放行 `session/request_permission`。Agent 不发权限请求而在自己进程内直接写入时，客户端无法拦截，这与 T3 一致。
- 执行隔离由 Agent 自己的模式加沙箱提供，例如 Codex 的 `readOnly` / `workspaceWrite`。

### 10.3 审批

- 三个回答：拒绝、允许一次、本会话允许。
- **本会话允许的范围**是「工具类别 + 可执行名或命令前缀」，写入该 Thread 的内存白名单，不扩大到同类别的其他命令。删除类操作不提供本会话允许。
- 回答 Agent 时用 T3 的应答体：Claude 的 `can_use_tool` 回 `allow` / `deny` 控制响应，Codex 回 `accept` / `acceptForSession` / `decline`。Claude 的本会话允许把权限更新的目标设为 `session`，Codex 的 `acceptForSession` 按 T3 的做法同时交给 Codex。
- 需要人工确认的请求落盘到 `pending_permissions`，同时进入 Thread 流与环境流。客户端掉线不影响挂起；重连后立即呈现。
- pi 由会话扩展判断自动放行范围。`approval-required` 放行内置只读工具与桥接服务明确标注只读的工具；自动接受编辑档额外放行工作目录内的内置编辑和写入。本会话允许只覆盖相同工具与相同参数，换档重启后清除。

### 10.4 子 Thread

照 T3：子 Thread 默认继承父 Thread 的权限档位；委派时可以收窄，不能放宽。继承来的档位目标 provider 不支持时降到它支持的最高一档，显式请求高于父级的直接拒绝（`runtime_mode_escalation_denied`）。

---

## 11. 数据模型

单文件 `~/.s1code/s1code.db`，WAL 模式，开启外键，schema 版本记在 `PRAGMA user_version`。完整建表与迁移见 `crates/s1-daemon/src/store/schema.rs`。

| 表 | 职责 |
| :--- | :--- |
| `trusted_devices` | 已配对的客户端设备（§6.2，设计） |
| `projects` | 工作区；`kind = scratch` 的一行是内置的「无工作区」项目 |
| `threads` | Thread 元数据与原生会话 id |
| `thread_events` | 只追加的事件日志 |
| `thread_items` | 物化条目视图，快照直接读它 |
| `turns` | 每轮的来源、结束原因与用量 |
| `thread_queue` | 持久化消息队列（用户消息与唤醒通知） |
| `delegated_tasks` | 编排委派任务（§8） |
| `pending_permissions` | 审批请求，保证断线重连后仍可呈现 |

不变量与保留策略：

- 消息结束即清理它的增量事件；工具条目进入终态时清理它之前的中间 `item` 事件；Thread 归档后，早于物化条目的事件可整体压缩。因此 `seq` 严格递增但允许有空洞，客户端按「条目 id upsert」折叠，不依赖 `seq` 连续。
- 一轮结束后 Thread 状态为 `completed`（正常结束）、`cancelled` 或 `failed`；`idle` 只用于从未运行过的 Thread。
- 「无工作区」对话照搬 T3 Code 的 Scratch 项目，而不是把 `project_id` 改成可选：那样要改动协议与 Daemon 里所有按项目取工作目录的路径，而一个内置项目让排序、归档、审批、编排与断线重连全部原样复用。`project.ensure_scratch` 懒创建并幂等返回这一行（根目录 `<S1_HOME>/scratch`，位于 Git 检出内时拒绝，否则子目录会被当成外层仓库的一部分）。每个对话在创建时得到自己的子目录 `<日期>-<首条消息前五个词>-<thread id 尾部>`，记为 `worktree_path`，运行时本就优先用它作工作目录；它从不是 Git 仓库，所以没有分支与 `git_status`，工作台的 Git 视图按「非仓库」降级。对这一行的工作树、分支请求一律降级为该对话的文件夹，委派子任务共用父对话的文件夹；它不能重命名或移除，MCP 的项目列表照常列出并标出 `kind`。
- 置顶由 `thread.update` 的 `pinned` 设置或清除，只改置顶不动 `updated_at`，归档不清除置顶。
- `input_tokens` / `output_tokens` 是整轮累计；`context_tokens` 是这一轮最后一次模型请求时上下文里的 token 数，`context_window` 是模型的上下文上限，Agent 报告了才有。
- 设置页的用量摘要（`usage.summary`）与对话上下文分开：它读各 Agent 的原生会话记录，因此包含 s1code 之外的用量；缺少原生读取器的 Agent 只贡献 s1code 记录的轮次。扫描在后台线程增量进行。
- 上下文明细是另一条通路：驱动上报 `ContextReport`，Daemon 只存每个线程最新的一份，经线程摘要的 `context_updated_at` 广播变化，客户端看到时间戳变化再用 `thread.context` 取全量。明细只用类型化的 `ContextKind` 与数字；没有报告的 Agent 不显示上下文模块，换 Agent 时清空。

---

## 12. 重启与崩溃恢复

Agent 进程随 Daemon 一起结束（Claude 由看护脚本在 Daemon 退出后结束整个进程组）。Daemon 启动时对账：

| 重启前的状态 | 处理 |
| :--- | :--- |
| `running` 的 Thread | 标记 `interrupted`，追加一条系统事件，未结束的条目标为已取消；下一次发消息时用保存的会话 id 恢复（Claude `--resume`，Codex `thread/resume`） |
| `running` 或 `queued` 的委派 | 照 T3 的恢复逻辑：子线程的会话按原生 id 恢复；已终态但未送达的结果在启动时投递唤醒（ORCHESTRATION.md §5.2） |
| `pending` 的权限请求 | 标记 `expired`，界面明确提示 |
| 队列中的消息 | 保留，Thread 恢复可用后继续发送 |

主动重启走 `daemon.restart`：只有以 `serve --supervised` 启动的 Daemon 接受，否则回 `restart_unsupported`，`daemon.info` 的 `restart_unavailable` 同样给出这个错误码，设置页据此禁用按钮并说明原因。接受后 Daemon 先回复，再关闭所有连接，以退出码 `75` 结束；Web 预览的看护进程（`scripts/web-daemon.mjs`）见到 `75` 就重新拉起，macOS 客户端在重连时自己重新拉起 Daemon（`crates/s1-client-core/src/net/launch.rs` 以 `--supervised` 启动）。客户端重连后重取 `daemon.info`，显示新的 PID。

---

## 13. 客户端架构

### 13.1 分层

```text
features  →  shared  →  ui  →  nsh/base  →  nsh
features  →  shared  →  store  →  s1-native（nshm）  →  s1-client-core
lib（只依赖 nsh）在最底层，各层都可引用
```

依赖只向下，导入边界见 [AGENTS.md](../AGENTS.md) §4。

### 13.2 桥接契约

`s1-native` 是一个 nshm 模块，对 TSX 暴露状态与动作两类接口（具体导出函数见 `app/ext/s1-native/src/client.rs`）。NSH 0.7.2 可用的原语是 `#[module]` 函数（同步或返回 Promise）与 `Callback<T>` 参数；文档里「Rust 返回 Signal、TSX 得到只读 Accessor」的写法在 0.7.2 编译不过，因此状态读取采用「同步快照 + 变更监听」：

- **环境与列表状态**：启动时取一次快照，之后由 Rust 在变更时推送（环境、工作区、Thread 摘要、Agent、待审批、设置等），每个订阅返回 `Stop` 句柄并随 owner 自动释放。
- **Thread 条目按需订阅**：条目分两级订阅。一级只推某 Thread 的条目 id 列表（增删时变化）；二级推单个条目的 `ItemUpdate`（`full` 或 `append`），一批更新里某条目只有文字追加时只传追加的片段，其他变化（新建、状态或字段变化、结束、重连补齐）才推整条，避免高频全量穿过桥接。某 Thread 的首个条目列表监听触发向 Daemon 订阅，最后一个停止时退订；再次订阅带上已知 `seq` 补齐缺失事件。
- **动作**：改变状态的动作在 TSX 侧都是 Promise，以 `{ ok, code, id }` 报告结果，失败只给错误码，不返回自然语言错误句。`code` 的类型是 `s1-native` 的 `FailureCode`（`PropEnum`，TSX 里是字符串联合）：协议的 `ErrorCode` 经穷举的 `From` 映射进来，界面用 `Record<FailureCode, …>` 为每个码选文案，新增码时 Rust 编译与 `nsh check` 都会要求补齐两端。视图字段与动作参数里的状态、类别、动作与权限档位也用同样的 `PropEnum`（多数由 `codes.rs` 从协议枚举生成，双向穷举映射），TSX 不经手协议字符串，未知值在桥接边界就被拒绝。线程状态由 `s1-client-core` 统一给出：已知轮次全部结束而环境流的状态更新未到时，按最后一轮的结束原因给出落定状态，界面不自行推断。`revealPath` 这类本机系统操作同步返回是否成功，`pickFolder`、`daemonInfo` 这类查询返回值或空。

TSX 类型声明由 NSH 从 Rust 签名自动生成，不手写。`app/src/store/` 把快照与推送镜像成 TSX signal，对 `features` 只导出读取函数与动作；日后升级到带 Rust Accessor 的 NSH 版本时只改 `src/store`。

### 13.3 线程模型

- 自有线程不能写 `Signal`，也不能持有 `Callback`：`Callback` 含 `Rc`，编译期就拒绝；`Signal<T>` 实现了 `Send`，能编译，但在自有线程上 `set()` 会运行时 panic（`no reactive runtime`）。这一条编译器拦不住，列入评审清单，并由测试覆盖。
- 网络 I/O 跑在引擎自带的 tokio 线程（`background`）或自有线程上，数据经跨线程通道交给引擎线程上的 `spawn` 任务，由它更新状态并 `post` 给 TSX。Spike A 实测通道一跳平均 0.02–0.05 ms，60 批/秒下宿主保持 56–61 fps。
- 不做定时的 16 ms 合并：引擎线程上的任务每次醒来先把通道里积压的更新全部取出，合并成一个 `FrameChange` 再推送。同一条目在一批里只追加文字时推合并后的片段，有其他变化时推整条。
- 连接会话跑在独立线程的单线程 tokio 运行时上（`enable_all`），不依赖 NSH 自带运行时的驱动配置；它把响应与事件按到达顺序处理，订阅的快照一定先于该 Thread 的后续事件交给引擎线程。
- 会调用 `spawn` 的同步模块函数必须带 `&mut ModuleCx` 参数（TSX 侧因此返回 Promise）；不带的话运行时 panic `no reactive runtime`，编译器同样拦不住。

### 13.4 开发场景

开发环境启动独立的 `s1-daemon` 和 Git 沙盒。Fake 通过正常的模型探测接口列出场景；新对话与已有对话都使用同一模型选择器。消息、工具事件、审批和历史数据走正常的协议与状态归约路径。

### 13.5 开发内环

- Web 目标迭代最快，但它是 NSH 里与原生差异最大的目标（布局由 Taffy 计算后绝对定位、文字由浏览器度量、原生组件为空），日常开发停在 Web；只有窗口、焦点、快捷键、输入法与打包相关改动才做原生核对。命令见 [DEV-WORKFLOW.md](./DEV-WORKFLOW.md)。
- 浏览器端的 Rust 编译为单线程 wasm，没有 `background`，不能用 tokio 网络、Unix Socket 与子进程。`s1-native` 把联网部分放在 `cfg(not(target_arch = "wasm32"))` 之后，Web 开发环境连接隔离 Daemon，走 §6.1 的开发用 WebSocket。
- 客户端的 wasm 依赖图里不能出现 `wasm-bindgen`，否则 NSH 要求装同版本的 `wasm-bindgen-cli`。`s1-protocol` 的 id 生成（`ulid` 在 wasm 上会带入 `web-time` → `wasm-bindgen`）因此放在默认 feature `ids` 后面，客户端侧以 `default-features = false` 引用。

### 13.6 自建组件层

`nsh/base` 只提供行为，外观由应用自己给，这也是 NSH 设计指南的要求。组件约定、令牌与图标规则见 [FRONTEND.md](./FRONTEND.md) §7、§8。

### 13.7 国际化

- 文案在 `app/locales/app.yml`（rust-i18n 格式，每个键同时列出 `en` 与 `zh-CN`），用 `nsh/i18n` 的 `t(key, params)` 取用。`t` 是响应式的，必须在显示处调用，不能提前存进常量。
- 默认语言：NSH 默认跟随系统语言，本项目启动时同步 `setLocale("en")`，再异步读保存的选择覆盖。测试因此用 `storage: { locale: "zh-CN" }` 预置中文，`locale` 选项会被启动时的 `en` 覆盖。
- 回退：键在当前语言缺失时回退到 `en`；`en` 也没有时界面显示 `<语言>.<键>`，缺口一眼可见。
- NSH 没有复数规则与相对时间格式化：需要区分数量的键拆成 `.one` 与 `.other`，时长与相对时间由 `app/src/i18n` 用文案键拼出。
- 来自 Rust 与 Daemon 的一切面向用户的信息都是代码加参数，翻译只发生在 TSX。

### 13.8 系统集成

| 能力 | 做法 |
| :--- | :--- |
| `s1://` 链接 | 规划：在 `nsh.json` 声明 `schemes`，点链接直接拉起配对（尚未声明） |
| 审批通知 | 窗口不在前台时，新出现的审批用 `Notifications.show` 发系统通知（id 为 `approval:<requestId>`），审批消失时收回；点通知打开窗口并跳到对应 Thread |
| 关窗不退出 | 启动时 `Application.setQuitMode("explicit")`，窗口的 `open` 受控；Dock 的 `reopen` 重新打开窗口。托盘留到打包时再做 |
| 单实例 | 规划：在 `nsh.json` 声明 `singleInstance`（尚未声明） |
| 隐藏标题栏 | 左栏顶部留出窗口控制按钮的位置 |

---

## 14. 风险与应对

| 风险 | 影响 | 应对 |
| :--- | :--- | :--- |
| NSH 很新（v0.7） | 桥接、虚拟列表、输入法、Diff 等可能有未知问题 | 关键组件已在 0.7.2 实测；状态全在 Rust，视图层可整体更换；备选依次为 NSH 纯 Rust 模板、GPUI |
| Claude / Codex CLI 协议变化 | 字段改名、新增请求类型 | 照 T3 Code 跟进；未知请求按 T3 的方式回 `-32601` 或取消；探测版本，T3 标记为不可用的版本拒绝启动 |
| 子 Agent 失控 | 资源与账单 | 一键全部取消；轮询限流 |
| 并行写入冲突 | 文件互相覆盖 | 需要隔离时用 Worktree |
| 私钥泄露 | 远程机器被冒充接入 | 私钥不出 Rust；Keychain；设备可吊销 |
| 中继滥用 | 内存与带宽被打满 | 帧上限、有界队列、注册鉴权、可选准入密钥 |
| 文案键漂移 | 界面出现未翻译的键 | `xtask` 校验；测试覆盖两种语言 |
| Web 与原生表现不一致 | 只在一端出现的问题被晚发现 | macOS 专属改动做原生核对；视觉回归走 `walk.test.tsx` |

---

## 15. 与 T3 的偏离

默认照搬 T3 Code（`pingdotgg/t3code`，对照基线 `b1f4a74`，2026-12-05）的契约与行为，对照时直接读它的源码。下表是开发者拍板的全部偏离；不在表里的差异都算缺陷。新增偏离先由开发者决定，再记到这里。

GitHub API 凭证按 [r11 M7](./roadmap/revisions/r11.toml) 的约定仅驻留在 Daemon 内存。HTTP 客户端禁止自动跟随重定向。`ci_logs` 读取作业日志时可处理一次 `302`：校验 `Location` 的 HTTPS 协议和 GitHub Actions 日志存储域名白名单后，经统一出网模块发起一次没有 `Authorization` 或 Cookie 的 GET。签名地址只在内存使用，错误、日志及事件不携带该地址。下载限制响应体大小，工具只返回有界的日志尾部。域名范围依据 [GitHub Actions 日志存储公告](https://github.blog/changelog/2023-01-31-github-actions-job-summary-updates/)。

| 范围 | T3 | s1code | 理由 |
| :--- | :--- | :--- | :--- |
| `git` 进程出口 | 约定走 `VcsProcess` | lint 强制单一出口 | 机械保证环境策略不被绕过 |
| GitHub App 会话 | 登录保存在设置，退出时清除设置里的会话 | 会话只驻留 Daemon 内存，通过 `sourceControl.signOut` 清除 | 遵守 r11 M7 的凭证驻留约定 |
| 发布 GitHub 仓库 | 使用常规 Forge 凭证优先级 | 使用个人凭据 | `s1code-app` 没有创建仓库所需的管理权限 |
| GitHub Actions 日志 | HTTP 客户端下载重定向后的作业日志 | `ci_logs` 校验并单独发起一次匿名下载 | 限定凭证与短时签名地址的使用范围 |
| GitHub 原生栈变基 | 将 Forge 凭证放入 Git 子进程的请求头 | 用项目配置的同仓库远端和 Git 认证，在临时 Git 仓库中逐层变基并使用带预期 SHA 的 lease 推送 | 遵守 r11 M7 的 Forge 凭证驻留约定，保留工作区和并行提交 |
| 检查点暂存失败 | `--ignore-errors` | 只排除未提交的嵌套仓库重试一次 | 不发布缺文件的快照 |
| 线程提交图 | 无 | 工作台显示线程的提交关系与历史文件差异 | 开发者于 2026-12-08 确认 |
| 分离 HEAD 上提交 | 允许 | 要求先检出分支 | 避免产生会被 `gc` 回收的提交 |
| MCP 推送钩子审批 | 客户端无法询问时跳过钩子并推送 | 需要审批且客户端无法询问时中止推送，返回 `push_hook_approval_unavailable` | 开发者于 2026-12-07 决定 |
| Worktree 管理 | 只有清理规则 | 另有设置内管理列表、逐个与批量移除、存储概览 | 开发者要求看得见、管得了 |
| 构建缓存与存储预算 | 无 | 保留 worktree 的同时清理构建产物；按预算与低磁盘提醒主动回收 | 重复构建产物是磁盘占用的主因 |
| 详情卡分组 | 环境行含机器与 worktree 选择 | 环境行只管运行环境，分支行管检出位置与分支 | 一行一个概念 |
| 选区加入侧聊 | 只能加入主对话 | 另有「加入侧聊」与 `⇧⌘S` | 按 Cursor 的入口 |
| OpenCode 版本 | 支持 1.x 与 2.x | 只支持 2.x 及以上 | 不维护旧 API |
| `dsh` 权限 | 不设 `DSH_PERMISSION_MODE` | 按档位设置，换档时空闲重启并恢复会话 | 让「每次询问」名副其实 |
| pi 版本 | 跟随最新 | 保留 0.73.x 兼容 | 本机常见版本 |
| MCP 克隆项目 | 克隆后由调用方另行登记 | `s1_project_clone` 在克隆成功后登记项目并返回 `projectId`，MCP 项目增改工具不移植 | 开发者于 2026-12-07 决定 |
| 跨工作区拉取请求与议题 | 支持多个托管平台与跟踪器，左栏提供入口 | GitHub 列表通过 `⌘K` 或工作台的「查看全部」打开 | 开发者于 2026-12-08 决定 |
| 对话框外观与按键 | 居中，有副标题、右上角关闭图标和底部灰条 | 靠上显示并压暗背景，去掉副标题、关闭图标和灰条；单行输入框回车提交，`⌘↵` 执行主操作、`⇧⌘↵` 执行次操作；忙碌时 `Esc` 和遮罩不关闭 | 开发者于 2026-12-08 采用键盘优先的对话框设计 |
| 发布 GitHub 仓库流程 | 提供方、仓库、摘要三步向导，可见性用两张卡片 | 一屏完成，账号显示在页脚，可见性用分段控件；未登录时主按钮改为「设置 GitHub」；成功后关闭对话框并用带「打开」按钮的提示条报告，只有需要手动推送或加远端时才留在对话框 | 同上 |
| 提交对话框 | 文件列表在前，勾选需进入编辑模式 | 提交信息框自动聚焦并排在文件列表之上，复选框常驻 | 同上 |
| 添加项目与克隆 | 只能点选；克隆地址回车不提交 | 选择页支持 `O`、`C`、`N` 单键，克隆回车提交 | 同上 |
| 确认框焦点 | 聚焦「取消」 | 普通确认聚焦主按钮；破坏性确认仍聚焦「取消」 | 同上 |
| 关联 PR 与议题对话框 | 底部按钮为「关闭」 | 改叫「完成」，因为关联与取消关联即时生效 | 同上 |
| 项目管家（M14，待定） | Labs Workflows 做仓库分诊 | 规则巡检加提议卡，不搬 Workflows 引擎 | 开发者尚未拍板 |

