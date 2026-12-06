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
| `app/src/ui` | 自建样式层：在 `nsh/base` 的行为上给外观，见 §13.6 |
| `app/src/features` | 业务界面，只组合 `ui` 与 `store` |
| `app/src/store` | 对 nshm 访问器与动作的薄封装；信号不外露，只导出读取函数与动作 |
| `app/src/i18n` | 时长、相对时间、单复数的格式化辅助 |
| `app/ext/s1-native` | nshm crate，只放 `#[module]` 胶水，逻辑全在 `s1-client-core` |
| `xtask` | 仓库检查任务，子命令见 `xtask/src/main.rs` |

NSH 的 mixed 模板让 `ext/` 下的 crate 自带空的 `[workspace]` 独立构建，因此根 workspace 排除 `app/ext`，`s1-native` 以路径依赖 `s1-client-core` 与 `s1-protocol`。代价是仓库里有三份锁文件，真正决定宿主与发布包版本的是 NSH 生成的 `app/.nsh/rust/Cargo.lock`；管理方式见 [DEVELOPMENT.md](./DEVELOPMENT.md) §6.1。

内部 crate 的依赖只向下层走：

```text
界面        app/src/features → app/src/ui、app/src/store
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
| Thread 流 | `thread.subscribe { thread_id, after_seq? }` | 条目级事件，游标 `seq` |

左栏的状态点、审批数量、子任务完成提示全部来自环境流，不要求客户端订阅每个 Thread。

Thread 流的订阅规则：

- 带 `after_seq` 且落后不多：补发缺失事件，然后转实时。
- 不带 `after_seq`，或落后超过阈值：返回最近 N 个条目的快照与 `snapshot_seq`，然后从该 `seq` 尾随。
- 更早的历史用 `thread.history { before_item, limit }` 向上分页。与快照一样，每一页都会附带其条目所属轮次的摘要，使更早的轮次也能像近期轮次一样折叠为 `Worked for`。

工作区与仓库读取是同步的只读请求，不走事件流，已有对话以线程工作区为作用域（优先使用工作树，其次是项目根目录）。新对话尚无线程，输入框用所选的项目标识搜索该项目根目录。`workspace.entries { thread_id, dir }` 只列出一层目录（目录在前、名称不分大小写排序，从不列出 `.git`），并用 `git status --porcelain=v2` 与 `git check-ignore` 标出 Git 状态、忽略项与「目录内有改动」；`workspace.search` 在 `git ls-files` 的结果（非仓库时走带重型目录跳过的有界遍历）上做模糊路径匹配。技能搜索只列出工作区内 `.agents/skills/` 与 `.claude/skills/` 下带 `SKILL.md` 的技能目录。`workspace.file.read { thread_id, path }` 返回单文件正文。三者由 `crates/s1-daemon/src/files.rs` 落实：路径必须是工作区内的相对路径，解析后必须仍在工作区内，二进制文件只标记不返回正文，超限文本文件在 UTF-8 边界截断后返回前段正文并标记 `truncated`。`git.summary`、`git.diff`、`git.refs`、`git.commits` 由 `crates/s1-daemon/src/git.rs` 直接调用 `git` 命令行（不引入 libgit2），设 `GIT_OPTIONAL_LOCKS=0` 且从不改动索引；Daemon 的每个 `git` 进程都经 `crates/s1-daemon/src/git/process.rs` 的 `GitCommand` 这一个出口启动，环境策略照 T3 `VcsProcess`：清除继承来的 `GIT_DIR` 等仓库选择变量，经 `GIT_CONFIG_COUNT` 注入 `safe.bareRepository=explicit`、`gc.auto=0`、`maintenance.auto=false`（不改用户配置与参数），全局并发 8、默认超时 30 秒（先 `SIGTERM`，1 秒后强杀）、输出默认 1 MB 截断，文件列表类调用放宽到 16 MB；`cargo xtask check-deps` 拦截出口之外的 `Command::new("git")`，比 T3 更严；检查点照 T3 `CheckpointStore`/`CheckpointService` 实现（`crates/s1-daemon/src/checkpoint.rs` 与 `git/checkpoint.rs`）：每线程按轮次序号写隐藏 ref `refs/s1/checkpoints/<thread>/ordinal/<n>`，序号 0 是第一轮之前的基线，序号 N 是第 N 轮结束后的整个工作区快照（遵守 `.gitignore`，含未跟踪文件，第一父是当时的 `HEAD`）；快照用以用户索引为种子的临时 `GIT_INDEX_FILE` 加 `write-tree`、`commit-tree`、`update-ref` 写出（与 T3 一样，有 `assume-unchanged`/`skip-worktree` 条目时不走「工作区干净就复用 `HEAD`」的捷径，并用 `update-index --index-info` 把这些条目以不带标记、不带 stat 缓存的形式重新放进临时索引，逼 Git 重读文件；稀疏检出里的 `skip-worktree` 是正常排除，不动），不碰用户的暂存区、stash、分支与 hooks；轮次开始、向 Agent 发提示词之前补缺失的基线（等目录锁、查 ref 与捕获共用一个 5 秒期限，同一目录连续超时两次后不再补），轮次结束后异步捕获并把 numstat 文件列表写入 `checkpoints` 表，同一目录的捕获互斥，同一线程下一轮的基线先等上一轮的捕获完成，避免把下一轮的改动记进上一轮；ref 已存在而数据库没有记录（写完 ref 后崩溃）时，只有归属对得上才直接采用：轮次快照与序号 N>0 的基线都在提交信息里写 `s1-turn: <id>`，必须等于该序号上的现存轮次，序号 0 的基线必须没有归属，否则重拍；暂存失败只在确实找到未提交的嵌套仓库时排除它们重试一次，且重试必须成功（比 T3 的 `--ignore-errors` 更严，不发布缺文件的快照）；非 git 工作区记为 `missing`，捕获失败记为 `error`；Daemon 重启时为最后一轮缺检查点的线程补捕获；删除线程（含移除项目带走的线程）时在同一事务里写一条 `checkpoint_cleanups` 记录，由后台任务取消其未完成的捕获并删掉 `ordinal/` 下的 ref（在项目根目录做，ref 本就在共享仓库里；只有项目根目录不是仓库时才退回 worktree 目录），成功才删记录，失败的留到 Daemon 下次启动重试，删除请求本身不等目录锁；只按记录清理、不按「库里没有的线程」扫 ref，因为开发版与正式版 Daemon 可能共用一个仓库；`backup/` 下回退失败留下的备份 ref 保留给用户找回；每次写入检查点都追加并广播 `ThreadEvent::Checkpoint`，轮次摘要随之带上 `checkpoint_files`（仅 `ready` 时有值，空列表表示没有改动），对话里的「改动的文件」优先用它，缺失时退回 Agent 自报的编辑；`git.diff` 的 `turn` 范围比较序号 N-1 与 N，`thread` 范围比较序号 0 与 N，缺检查点时返回 `not_found`（`kind: checkpoint`）；「回到这条消息之前」照 T3 `CheckpointRollbackService`：`checkpoint.rollback { thread_id, turn_id, restore_files }` 在线程运行时里执行，要求线程空闲且队列为空；保留第 N-1 轮时取该轮的原生游标（驱动经 `TurnCursor` 上报，存于 `turns.native_turn_id`）写入线程的 `resume_at`，下次启动驱动时交给 Agent 应用并在新一轮写出游标后清除；回到第一条消息则清掉会话、下次全新开始；被回退的轮次标记 `rolled_back_at`、删除其条目并广播 `ThreadEvent::RolledBack`，序号随之复用，序号大于 N-1 的检查点行与 ref 一并删除；`restore_files` 只在线程有独占 worktree 时允许，稀疏检出直接拒绝；每次尝试先把当前工作区拍成独立的备份 ref（`refs/s1/checkpoints/<thread>/backup/<id>`，以用户索引为种子，强制加入的被忽略文件也在内），再按 `restore --source --ignore-skip-worktree-bits`（索引与目标树都为空时跳过）、`clean -fd`（最多 4 遍）、`reset` 恢复，暂存区与 T3 一样回到 `HEAD`，失败时用该备份与保存的索引放回；失败统一返回 `rollback_failed` 加 `reason`（`rollback-target-invalid`、`active-provider-changed`、`provider-turn-unavailable`、`shared-workspace`、`unexpected-failure`）；能力位 `rollback` 只有原生驱动为真，ACP 与 agy 为假，界面据此在用户消息下显示「从这里编辑」（线程忙时禁用），确认框只在独占 worktree 时提供「同时还原文件」，成功后把原提示词放回输入框；未跟踪文件由 Daemon 自己拼出新增文件的补丁；单文件补丁超过 200 KB 或改动超过 1000 行时标记 `too_large`，只有按 `path` 单独请求时才返回正文；非仓库工作区的 `git.summary` 返回 `repo: false`，其余操作返回 `not_a_repository`。`editor.list` 与 `editor.open` 由 `crates/s1-daemon/src/editors.rs` 按应用包与 `PATH` 上的命令行探测编辑器，只返回类型化的编辑器代码，显示名由客户端决定。

时间线里的工作区图片用 `workspace.image.read { thread_id, path }` 按需读取。Agent 可报告相对路径或工作区内的绝对路径，Daemon 解析后仍检查工作区边界，并按 T3 的图片扩展名白名单和 10 MiB 文件上限返回 MIME 类型与 Base64。

斜杠菜单的 Agent 命令与技能来自 `agent.workspaceCatalog { agent_id, thread_id | project_id }`，作用域规则同上。Daemon 按（Agent，工作目录）缓存结果：成功 5 分钟、失败 10 秒，并发请求合并为一次，`agent.refresh` 清空缓存。来源只用官方接口：Claude Code 取 `initialize` 控制响应里的 `commands`，`builtin` 为命令，其余按 `descriptionEnding` 归为用户、项目、插件或系统技能；Codex 用 app-server 的 `skills/list`（Codex 在 s1code 里没有真正的压缩，因此不列命令）。agy 与通用 ACP 的 `available_commands_update` 只在会话内下发，暂返回空目录。

侧聊由 `thread.fork { parent_thread_id }` 创建：新线程设 `parent_thread_id` 与 `creation_source: side_chat`，继承父线程的项目、worktree、Agent、模型、强度、权限档位与交互模式；侧聊里不能再开侧聊，父线程没有用户消息时也拒绝。前言不按厂商分支，也暂不使用原生会话 fork：创建时登记一条 `side_chat` 类型的待消费上下文转交，首轮在 provider 连接就绪后把固定框定语与父线程用户和 Agent 文本的摘要（保留最新，至多 8000 字符）拼到提示词前面，因此 Claude Code、Codex、agy 与 Fake 走同一条路径。用户可见的时间线里只多一条 `side_chat_context` 系统项，不复制父线程历史。删除或归档（含取消归档）父线程时级联到它的侧聊；侧聊仍在 `EnvSnapshot.threads` 中，客户端按 `creation_source` 把它们从左栏隐藏。

`thread.create` 与 `s1_thread_launch` 共用工作区准备逻辑。工作区策略支持项目目录、已登记的工作树，以及从基准 ref 新建的工作树。创建时 Git 锁保护检出，Daemon 记录创建意图及锁标记，在同一条数据库记录保存线程、分支和路径后释放锁。重启时恢复已经登记到线程的检出，未登记的中断创建会出现在工作树管理列表。设置的工作树目录只影响新检出，Daemon 记录自定义目录的历史。新建工作树的临时分支在首次用户轮次启动驱动前由支持文本生成的 Agent 命名。命名失败或超过 20 秒会保留临时分支，并在线程中显示提示。重命名后，Daemon 同步该工作树上仍记录旧分支名的线程。 每轮结束和窗口聚焦时更新当前检出的分支、未提交文件数和相对上游的领先落后数。状态随线程写入环境快照，重连后可直接恢复。移除工作树时保留线程原路径并登记已移除状态，后续消息不会切到项目检出运行。移除前统一校验受管根目录、Git 注册反向链接、活跃会话、改动和分支可达性。

差异、文件、终端选区与文件提及以结构化 `context` 随 `message.send` 进入队列，并随用户消息写入时间线。Daemon 保留正文里的胶囊引用，发送和转向时由各 Agent 共用的投影生成 `<s1_context>`，已发送的胶囊可随快照或事件重放恢复。

每条工具输出最多保留八张 GIF、JPEG、PNG 或 WebP 图片。Daemon 将图片内容保存在服务端条目中，每张图片的 Base64 长度上限为 10 MiB 原始数据对应的编码长度。实时事件、订阅快照、历史分页和断线补齐只传图片标记。客户端展开详情时按线程、条目和图片序号调用 `tool.output.image.read` 逐张读取。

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
| Gemini（`agy`） | `s1-acp` | 每个 Thread 一个 `agy acp` 进程 | 标准 ACP JSON-RPC stdio（一次握手协商 v1 或 v2）；`agy models` 被动探测；3 档权限映射 |
| DeepSeek Harness（`dsh`） | `s1-acp` | 每个 Thread 一个 `dsh --profile acp` 进程 | 标准 ACP JSON-RPC stdio；`--patch` 将被动探测的会话历史重定向到临时目录并禁用投影缓存；通过 `configOptions` 选择模型与推理强度，支持 HTTP `mcpServers` 与 `session/resume`；权限档位映射到原生 `DSH_PERMISSION_MODE`（逐项审批 `read-only`、自动接受编辑与 `auto` `workspace-write`、完全访问 `danger-full-access`），中途换档在空闲时重启进程并 `session/resume` |
| pi | `s1-pi` | 每个 Thread 一个 `pi --mode rpc` 进程，换权限档时带当前会话重启 | JSONL RPC；会话扩展通过 HTTP 请求 `/mcp`，pi 0.99 起支持延迟加载工具；通过 `tool_call` 和 `ctx.ui.confirm` 审批；3 档权限（无 `auto`）；探测带 `--no-session`、`--offline` 和 `--no-extensions` |
| OpenCode | `s1-opencode` | 同一启动配置的 Thread 共用托管的 `opencode serve --hostname 127.0.0.1 --port <端口>`（随机 `OPENCODE_PASSWORD`），最后一个使用者释放后空闲 30 秒退出 | OpenCode 2.x HTTP + SSE。MCP 按工作目录注册，权限规则只放行当前 Thread 的托管 MCP。权限档位与 Plan 模式通过会话规则设置；只支持 OpenCode 2.x 及以上，旧版本在提供方设置中显示「此版本已不再支持，请升级到最新版本」 |
| 通用 ACP | `s1-acp` | 按 `settings.json` 中 ACP 实例的配置启动注册表已安装版本或本机自定义命令 | 标准 ACP JSON-RPC stdio，按握手返回的能力声明协商模型、`mcpServers` 与恢复方式；MCP 优先使用 HTTP，其次 stdio，再次 ACP |

两个驱动与假驱动都实现 `s1-provider` 里的 `Provider` trait：Daemon 下发「发一轮 / 打断 / 换档 / 回答审批 / 关闭」，驱动上报「会话就绪 / 流式文本 / 工具条目 / 计划 / 审批请求 / 一轮结束 / 进程退出」，运行时其余部分（增量合并、落盘、本会话白名单、轮次与状态）不区分来源。

**插话不丢。** 运行中或 Stop 之后才到的追加消息，驱动送不进当前轮时以 `DriverEvent::SteerRejected` 退回，运行时把它们合并为下一轮的提示，排在队列消息之前。

**环境与发现。** Daemon 启动时照 T3 服务端的 `fixPath` 读一次登录 shell：依次尝试 `$SHELL`、账户登录 shell、`/bin/zsh`，执行 `-ilc` 打印 `PATH` 等变量（5 秒，首次超时再等 20 秒；macOS 都失败时退到 `launchctl getenv PATH`），shell 的 `PATH` 排在继承的前面。之后所有 Agent 进程都用这份环境，所以从 Dock 打开也能找到 `~/.local/bin` 里的 CLI。

**状态。** Claude 用 `claude --version`，再做一次只握手、不发模型请求的启动探测读取账号，探测始终带 `--strict-mcp-config` 并只显式传入托管的 MCP 配置，所以被动探测不会加载用户的 MCP server；Codex 起一个短命的 app-server，`initialize` 后 `account/read`。启动时检查一次，之后按可配置的刷新间隔重复检查（默认 5 分钟；见 `crates/s1-daemon/src/engine.rs`、`crates/s1-protocol/src/settings.rs` 与 [SETTINGS.md](./SETTINGS.md)），还有 Agent 在检查中时 30 秒后重试。结果随 `AgentInfo.health` 下发，分别表示安装、状态与认证。诊断由类型化代码表示，显示文本由客户端本地化。旧的 `AgentInfo.status` 继续用于已有客户端。

**权限档位映射：**

| s1code | Claude `--permission-mode` | Codex `approvalPolicy` / `sandboxPolicy`（每次 `turn/start` 都带上） |
| :--- | :--- | :--- |
| `approval-required` | `default` | `untrusted` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `workspaceWrite` |
| `auto` | `auto` | `on-request` + `approvalsReviewer: auto_review` / `workspaceWrite` |
| `full-access` | `bypassPermissions`（另加 `--allow-dangerously-skip-permissions`） | `granular`（只保留 MCP 询问）/ `dangerFullAccess` |

Claude 换档时带 `--resume` 重启进程（T3 的做法），Codex 在下一轮生效。原生会话 id（Claude 的 session id、Codex 的 thread id）存在 `threads.agent_session_id`，重连与崩溃后都用它恢复。

**本会话允许。** Claude 按命令前缀放行（§10.3）。Codex 照 T3 按类别记忆：对命令或改文件选了本会话允许，同一 Thread 之后同类请求都自动回答 `acceptForSession`；Daemon 把它记为 `kind:<动作>`，换档或会话结束时清掉。强制询问的请求（如网络访问）由驱动处理会话授权，不读写该缓存。

设置页写入 `~/.s1code/settings.json`。每个实例用稳定 ID 寻址，已有线程的 `agent_id` 继续引用同一个 ID。同一驱动可以有多个实例，运行配置、探测缓存与可复用的驱动进程均按实例隔离。Launcher 为探测、正式会话和认证终端构建同一份命令环境。在 Codex 配了独立主目录时，Launcher 先准备共享条目的链接，再把该目录传给子进程；认证文件保留在独立目录。每个 Thread 在 SQLite 持久化自己的模型、推理强度与服务层级。选择器的最近选择由 Daemon 经由设置存储原子写入独立的 `model_memory` 字段，用既有设置快照和事件同步到 macOS 与 Web。迁移与配置变化后的生效时机见 [SETTINGS.md](./SETTINGS.md)。

Agent 默认继承用户本机的 `~/.claude`、`~/.codex` 配置（含 hooks）；hook 改写命令（如 `rtk`）不改变 s1code 的分类与裁决，见 §9.2。正式包内置仅编译真实驱动的 Daemon。演示包显式启用 `fake-agent`，使用独立的应用标识和数据目录，默认同时注册真实驱动与 `fake`；设置 `S1_FAKE_AGENT=1` 可只注册 `fake`。Web 开发沙盒预置侧栏开发回放，可在模型菜单选择子任务、工作树或审批场景。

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
- 通用 ACP 与 `dsh` 照 T3 `clientPolicy.ts` 回答 `session/request_permission`：读、搜、思考类请求一律放行；逐项审批档其余请求都询问用户；自动接受编辑档只在改动路径全部可解析且位于工作目录内时放行编辑、删除、移动，其余询问；`auto` 与完全访问档全部放行。Agent 不发权限请求而在自己进程内直接写入时，客户端无法拦截，这与 T3 一致。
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

单文件 `~/.s1code/s1code.db`，WAL 模式，开启外键，schema 版本记在 `PRAGMA user_version`。完整建表与迁移见 `crates/s1-daemon/src/db.rs`。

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
- `input_tokens` / `output_tokens` 是整轮累计；`context_tokens` 是这一轮最后一次模型请求时上下文里的 token 数，`context_window` 是模型的上下文上限，Agent 报告了才有。Claude 取最后一次顶层请求的 `input_tokens + cache_creation_input_tokens + cache_read_input_tokens`，上限取 `result.modelUsage[<model>].contextWindow`；Codex 取 `thread/tokenUsage/updated` 的 `tokenUsage.last.inputTokens` 与 `modelContextWindow`；ACP 取标准 `usage_update` 的 `used` / `size`。
- 设置的用量摘要与对话上下文分开。`usage.summary` 使用各 Agent 的原生会话记录计算 token 和费用。Claude 读取 `CLAUDE_CONFIG_DIR` 下的 `projects`，按消息与请求 ID 合并流式快照。Codex 读取 `CODEX_HOME` 下的 `sessions` 与 `archived_sessions`，优先按响应 ID 记账，旧记录用累计计数校验请求增量。Antigravity 读取本机对话数据库的用量元数据，按请求标识归并。重复看到的 s1code 轮次只提供流式速度。缺少原生读取器的 Agent 可从本地轮次贡献其已报告数据。扫描在后台线程进行，增量读取新追加的 JSONL 行并缓存解析结果。
- 上下文明细是另一条通路：驱动发出 `DriverEvent::Context(ContextReport)`，Daemon 把每个线程最新的一份存进 `threads.context_report`（JSON），并通过线程摘要的 `context_updated_at` 广播变化；客户端在看到时间戳变化时用 `thread.context` 取全量。明细只用类型化的 `ContextKind` 与数字，显示名由客户端翻译。来源按各 Agent 真实可得的数据定：Claude Code 在每轮结束后向同一进程发 `get_context_usage` 控制请求，得到按类别（消息、系统提示词、工具、MCP、技能、记忆文件、自动压缩预留、剩余空间、延迟加载工具）的拆分与 MCP 工具、记忆文件清单；Codex 只有最后一次请求的 token 拆分（缓存输入、新输入、输出、推理）与上限；ACP（含 agy）用 `usage_update` 的总量加 `session/prompt` 返回的 `usage` 拆分。没有报告的 Agent 不显示上下文模块。换 Agent 时清空明细。

---

## 12. 重启与崩溃恢复

Agent 进程随 Daemon 一起结束（Claude 由看护脚本在 Daemon 退出后结束整个进程组）。Daemon 启动时对账：

| 重启前的状态 | 处理 |
| :--- | :--- |
| `running` 的 Thread | 标记 `interrupted`，追加一条系统事件，未结束的条目标为已取消；下一次发消息时用保存的会话 id 恢复（Claude `--resume`，Codex `thread/resume`） |
| `running` 或 `queued` 的委派 | 照 T3 的恢复逻辑：子线程的会话按原生 id 恢复；已终态但未送达的结果在启动时投递唤醒（ORCHESTRATION.md §5.2） |
| `pending` 的权限请求 | 标记 `expired`，界面明确提示 |
| 队列中的消息 | 保留，Thread 恢复可用后继续发送 |

---

## 13. 客户端架构

### 13.1 分层

```text
features  →  ui  →  nsh/base  →  nsh
features  →  store  →  s1-native（nshm）  →  s1-client-core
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

`nsh/base` 只提供行为，外观由应用自己给。NSH 的设计指南也是这个要求：每个应用建立自己的 `ui` 层，业务界面只组合它。

- 位置：`app/src/ui/`，一个文件一个组件或组件族；业务组件放在 `app/src/features/`，导入边界见 [AGENTS.md](../AGENTS.md) §4。
- 样式入口：主部件用 `class`，其余部件用 `<part>Class`（如 `popupClass`、`backdropClass`、`itemClass`）；状态用 Tailwind 变体（`hover:`、`active:`、`focus-visible:`、`selected:`、`checked:`、`aria-expanded:`、`disabled:`）。
- 令牌：全部写在 `app/theme.json`，每个令牌有浅色与深色两个值；自定义令牌（如 `success`、`warning`）自动成为可用的类名。
- 图标：`Icon` 组件渲染 `assets/icons/` 里的单色 SVG，用 `tintColor` 跟随文字颜色。

视觉规则与组件约定见 [FRONTEND.md](./FRONTEND.md) §7、§8。

### 13.7 国际化

- 文案文件：`app/locales/app.yml`，rust-i18n 格式，一个文件里每个键同时列出 `en` 与 `zh-CN`。构建自动打包。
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
- 检查：`cargo xtask check-i18n` 校验代码里用到的键在 `app.yml` 中存在、两种语言齐全、没有无人使用的键。`App.test.tsx` 对两种语言各跑一遍，并断言界面上没有 `en.` / `zh-CN.` 前缀的缺键文案；中文用 `storage: { locale: "zh-CN" }` 预置保存的选择，因为启动时强制的 `en` 会覆盖 `locale` 选项。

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
