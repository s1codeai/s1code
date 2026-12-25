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
| 远程认证 | 配对码交换会话与 WebSocket 票据 | 对齐 `T3 Code` 的认证和撤销行为 |
| 编排 | 完全照搬 T3 Code 的实现模式：33 个工具、本机 HTTP `/mcp`、唤醒与权限规则、peer link | T3 已经用真实使用与 eval 验证过；见 [ORCHESTRATION.md](./ORCHESTRATION.md) |
| 并行写入 | 照 T3：子任务默认在父 checkout 里运行，需要隔离时用 `isolation: "worktree"` | 串行会把并行调研也拖成串行 |
| 子任务唤醒 | 照 T3：异步子任务一到终态就唤醒父 Thread，同时已终态的合并为一条 | 父 Agent 能先处理早到的结果 |
| 并发与嵌套 | 不设上限 | 编排交给 Agent 与用户 |

## 2. 工程约定

语言、零注释、文案 i18n 与组件层导入边界见 [AGENTS.md](../AGENTS.md) §4；颜色令牌与图标的视觉规则见 [FRONTEND.md](./FRONTEND.md) §7、§8。

## 3. 设计原则与阶段边界

1. **轻量**：服务端无 GUI 依赖，单二进制可丢到任意 Linux / macOS 开发机；客户端界面由 `NSH` 渲染为原生视图。工作台浏览器、文件面板的文档预览和行内渲染沙盒 `app/src/ui/RenderFrame.tsx` 使用权限相互隔离的 `WebView`。围栏 `mermaid` 与 `html_render` 页面放进受限 WebView（macOS 为 `WKWebView`，Web 为沙盒化 `iframe`），页面开头的内容安全策略禁止一切网络请求，导航一律拒绝，页面只能向宿主报告高度（夹在 80 到 2000）。
2. **语言边界即职责边界**：长连接、加解密、设备私钥、本机 Daemon 托管、增量同步、状态折叠全部在 Rust；TSX 只做组合与呈现。
3. **接入照搬 T3 Code**：Claude Code 与 Codex 用各自的原生协议直连用户已安装的 CLI，做法与 T3 Code 一致；驱动层把两家的消息归一化成同一套条目模型，上层不区分来源。
4. **本地与远程同构**：本机与远程开发机走同一套协议、状态机与同步机制。
5. **编排照搬 T3**：所有线程默认挂载编排工具（Claude 下按需加载），子会话过程隔离，事件唤醒而非轮询，手动开启新上下文。
6. **安全默认**：本机编排的 `/mcp` 使用独立回环监听器和按会话签发的凭据。远程会话校验票据与授权范围。直连和 `S1 Connect` 的信任边界见 §6。

| 阶段 | 范围 |
| :--- | :--- |
| **Phase 1（MVP）** | 多 Agent 接入、自主编排、远程连接（本机托管 / Tailscale / 中继）、4 档权限与审批、macOS 桌面客户端；布局从第一天起支持窄屏 |
| **Phase 2** | iOS / Android 发布、完整 Worktree 工作流、交互式终端、项目 Scripts、直连 HTTPS / 局域网传输 |
| **Phase 3** | PR / Issue 监控、定时任务、Linux / Windows / TUI 目标、Agent 动态界面卡片 |

---

## 4. 总体拓扑

- **客户端**：桌面端启动时拉起并托管本机 `s1-daemon`（已在运行则复用），同时可连接任意多个远程 Daemon（称为环境）。关闭窗口不中断任何任务；退出应用后，`Daemon` 只在还有任务或开着远程访问时留下（见 §13）。「在这台电脑上运行智能体」关闭时桌面端不连接也不拉起本机 Daemon，只恢复远程环境（见 [设置 §3.11](./SETTINGS.md)）。
- **`s1-daemon`**：单二进制，负责 Agent 进程生命周期、归一化、本机编排调度（§8）、权限裁决与 SQLite 持久化。
- **`S1 Connect`**：中继处理账号和环境授权。会话流量经过独立的 `Cloudflare Tunnel`。

远程传输见 §6。多环境 peer link 的规划见 §8 与 [多 Agent 编排 §9](./ORCHESTRATION.md)。

```mermaid
flowchart LR
    subgraph Client["客户端（NSH mixed）"]
        V["TSX 视图<br/>features → ui → nsh/base"]
        N["s1-native（nshm）<br/>访问器 + 动作"]
        C["s1-client-core<br/>连接 · 同步 · 状态折叠"]
        V <--> N
        N --- C
    end

    subgraph Net["传输（本地套接字与远程 WebSocket）"]
        L["Local<br/>Unix Socket"]
        TS["Tailscale Serve<br/>HTTPS / WebSocket"]
        R["S1 Connect<br/>Cloudflare Tunnel"]
        W["Worker<br/>发现与签名授权"]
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
    C <-->|"DPoP"| W
    W <-->|"签名回调"| R
    L <--> D
    TS <--> D
    R <--> D
```

---

## 5. 仓库结构

| 路径 | 职责 |
| :--- | :--- |
| `crates/s1-wire` | 客户端与 Daemon 共用的帧格式和会话头 |
| `crates/s1-protocol` | RPC 信封、归一化事件与条目、DTO、错误码、版本协商 |
| `crates/s1-transport` | 本机 Unix 套接字与远程 WebSocket 字节流上的帧连接，以及大块内容的分片与限流。客户端核心和 Daemon 的测试通过开发依赖启用 `testing`，共用同一条模拟慢链路 |
| `crates/s1-provider` | 驱动的公共接口（`Provider` trait、会话配置、上报事件、下发命令、状态）、Agent 注册表、登录 shell 环境探测、输出截断与行级 Diff。Daemon 集成测试通过开发依赖启用 `fake-agent`，用 `FakeProvider` 离线验证会话 |
| `crates/s1-acp` | 通用 ACP 驱动：JSON-RPC stdio 握手（一次握手协商 v1 或 v2）、能力协商、`configOptions`、权限、HTTP `mcpServers` 与声明式配置（内置 `agy`、`grok`、`dsh` 与自定义 `kind = "acp"`） |
| `crates/s1-claude` | Claude Code 驱动：照 T3 的方式启动 `claude`，stream-json 收发，归一化与审批 |
| `crates/s1-codex` | Codex 驱动：共享的 `codex app-server`，JSON-RPC 收发，归一化与审批 |
| `crates/s1-pi` | pi 原生驱动：`pi --mode rpc` 严格 JSONL、`--extension` 桥接 `/mcp` 与审批、`--no-session` 被动探测 |
| `crates/s1-opencode` | OpenCode 原生驱动：托管带随机密码的 `opencode serve`（v2 API）、HTTP + SSE 归一化、`/mcp` 与指令注入 |
| `crates/s1-daemon` | 无头 Daemon（`serve`、`service`、`agents`、`chat`、`pair` 和 `devices`）、SQLite、编排器与 `/mcp` |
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
| 异步与网络 | `tokio`、`hyper`、`tokio-tungstenite` | Daemon 与原生客户端共用 |
| 加密 | `ring` | DPoP 的 ES256 验证与环境的 Ed25519 挑战签名 |
| 持久化 | `rusqlite`（bundled，WAL） | 单文件、无外部依赖 |
| 序列化与配置 | `serde`、`serde_json`、`toml`、`ulid` | — |

---

## 6. 远程连接、配对与加密

### 6.1 传输

本机客户端在 Unix 使用私有套接字，在 Windows 从用户数据目录的 `run/daemon.sock` 读取随机命名管道。Daemon 先创建管道再原子发布名称，重启时替换失效的名称。远程客户端通过独立的 HTTP 服务交换凭据，再用有效的 `rpc` 票据升级 `/ws`。升级后，WebSocket 二进制消息承载连续的字节流，读写双方沿用本机连接的 `FrameCodec`、协议协商、快照和事件序号。WebSocket 消息边界可以落在帧内。开发预览的 `--dev-ws` 与 Agent 的 `/mcp` 继续使用各自的监听器与认证。

远程监听器默认绑定回环地址。首次使用系统分配的端口并将端口写入数据目录，重启时重新绑定。本机的「局域网访问」偏好开启时绑定通配地址，偏好存放在数据目录，切换后重启 Daemon 生效；显式设置 `--remote-bind` 或 `S1_REMOTE_BIND` 时以参数为准并锁定该偏好。服务检查 TCP 连接两端的地址。通配绑定只公布可达的私网接口，忽略容器和隔离网桥。客户端可匿名读取 `/.well-known/s1/environment`，按环境身份识别路由。

主机可通过 `s1-daemon pair --tailscale` 使用 MagicDNS 的 HTTPS 地址。它检查 `tailscale status --json`、证书能力、已响应的环境身份和 Serve 根路径的现有占用者，再使用 `tailscale serve --bg` 建立持久映射，默认端口为 `443`。证书尚在配置时，配对命令提示等待；环境描述只公布已验证的地址，已验证的地址连续三次自检失败才撤下。DPoP 的目标地址按已保存的 Serve 配置核对，不依赖这份自检缓存。客户端并行探测已保存的路由，为首选路由保留最多 500 毫秒的优先时间，通过可用路由重新协商协议、获取快照并恢复线程和终端订阅。会话就绪以收到首份环境快照为准；快照同步有独立的超时。首选路由完成身份核对和快照同步后才切换，切换成功前旧会话保持可用，界面不经过「连接中」。

建立连接时把能并行的往返合在一起。环境描述和 WebSocket 票据同时请求，身份不符就丢弃票据。明文 HTTP 上的普通令牌例外，先核对身份再发出。原生端在取得票据的那条连接上直接升级 WebSocket，省掉一次 TCP 和 TLS 握手，浏览器做不到这一步。握手、环境快照和当前对话的订阅接连发出，不逐个等回复。断线后的首次重拨不等待。

存活只看对端有没有发来数据，本地写入进度不能无限延长寿命。空闲 20 秒后探测一次，交互请求等待 3 秒且没有收到数据时提前探测，同时最多一个未回应的探测。应答时限从探测写进套接字后起算，再按排在它前面、对端尚未确认的字节放宽，放宽有上限。写入完全停滞、应答超时，或主机的描述接口明确拒绝连接，才判定断开。大文件占满上行时因此不会误判，断网时也不会一直等下去。收到完整消息或未完成帧的新增字节都算进展，单帧最多延长 3 分钟。系统唤醒使用更短的时限。单个交互等待超过 60 秒时提示结果未知，其他操作继续使用健康连接。续签和更优路由检查失败不会中止当前会话。首选路由验证身份和环境快照后才接手，交接时保留两条连接中较新的环境状态。

文件和大块回复不能占满用户的慢速链路。两个方向共用 `s1-transport` 的同一条限流规则：用小回执的往返时延估计排队，时延平稳时放大在途字节，明显高于最快值时收缩。客户端在 `hello` 声明能合并分片后，主机把大块回复压缩并切成小段，控制回复和事件可以插在两段之间。附件上传走独立的 HTTP 请求。本机套接字不探测、不分片、不压缩、不限流。

附件在选中时就开始上传，已提交消息的文件优先，同一环境最多并行 3 个，共用一份在途额度。客户端先经 RPC 申请短时授权，再向 `/api/attachments/upload` 发送小块字节。授权绑定设备、会话、附件类型与大小，令牌只放在请求头，不进地址和日志。每块带起始偏移，主机按已收到的区间合并，重发同一块没有副作用，断线后只补缺失部分。每台设备的待认领文件有数量和总量上限，磁盘保留余量，磁盘已满、超出配额和授权过期各有独立的错误码。取消留下记录，迟到的数据不能让附件复活，也不能改动已经完成的文件。没有声明 `attachmentTransfer` 的旧主机继续使用 `attachment.upload` 的 `base64` 请求，旧客户端经这个请求上传时同样计入设备配额。每块在发送前才从磁盘读取，文件在选中后被改动或移走就停止上传。只有粘贴的图片和浏览器选中的文件留在内存里，等待上传的合计不超过 256 MiB。

附件不按类型拒绝，单个上限 10 GiB。不超过 10 MiB 的 GIF、JPEG、PNG、WebP 作为图片交给 Agent，其余都是普通文件。本机 Daemon 会向所有者声明 `attachmentHandoff`，原生端据此直接把文件写到授权给出的暂存路径（同一卷上用 APFS 克隆，否则分块复制），再用 `attachment.store` 登记；这条路径只对本机所有者开放，配对设备拿不到。读取用户文件的始终是应用自己，Daemon 不需要额外的磁盘权限。

每个 Agent 都会在提示里得到附件的本机路径。`docx`、`pptx`、`xlsx`、`odt`、`ods`、`odp`、`epub`、`ipynb`、`rtf` 入库时另存一份提取出的正文并一并给出路径，提取失败不影响附件本身。能直接接收的内容再按各自声明的能力附上：图片给所有声明支持的 Agent，音频给模型目录声明支持的 Codex，`wav` 给声明支持音频的 ACP Agent。共用 ACP 层只看能力声明，不按厂商区分。

历史翻页、文件与仓库查询、消息与附件受理和其他后台工作分别限制并发和排队数，慢的后台查询排满时附件仍能立即交付。同一连接上发往同一线程的消息、设置修改和检查点回退按收到顺序受理，从它开出的旁聊等先到的修改生效后再创建。终端写入和尺寸变化按终端排队，阻塞的输入不占用连接的读取循环。拉取请求、议题等后台查询的结果按请求身份交付，不进入订阅队列。分片传输时，快照和后续事件只在所属的环境、对话或终端流内保持顺序，其他流的短消息可以在分片之间发出。已在写入的帧必须写完。历史翻页与后台查询各有独立的编码字节预算，超出预算的单帧独占对应预算。请求超过排队上限返回 `server_busy`，不认识它的旧客户端仍收到 `disconnected`。线路拥塞时回复排队等待，只有积压超过上限或事件无法追平才断开并重建订阅。连接诊断写入数据目录下的 `logs/connections.log`，记录路线、握手和同步耗时，以及等待超过 1 秒的远程交互和每次附件上传，不含正文、路径和令牌。主机用 `debug` 日志区分请求排队、处理以及启动轮次的耗时。两台机器的时钟不相减。

以后计划在已认证的 WebSocket 字节流和 RPC 编帧之间加入 `Noise`。经过 Relay 和 Cloudflare 的应用数据届时为密文，现有配对、会话与权限检查继续生效。

### 6.2 身份与配对

环境的持久身份是随机 UUID。主机上的配对命令经 Unix 套接字申请 12 位一次性配对码，默认五分钟有效。配对链接将码放在 `/pair#token=…` 的片段中，应用链接用 `s1code://pair?pairingUrl=…` 包装它。`NSH` 转交冷启动和运行时的应用链接。扫码页面提供应用入口；随 Daemon 安装 Web 静态资源后也可进入同源 Web 客户端。客户端在本机识别配对链接，浏览器随即清除地址片段。用户可以先填写设备名，主机身份核验通过并显示环境名和地址后才能确认连接。

客户端在 `/oauth/token` 将配对码换成有效期 30 天的会话；消费配对码与保存会话在同一个 SQLite 事务内完成。Bearer 凭据随会话到期。原生和 Web 客户端在兑换前准备 ES256 证明，主机支持续签且签名可用时获得绑定 DPoP 公钥的一小时访问令牌；持有该密钥的客户端可在 30 天会话窗口内续签令牌并延长窗口。客户端先用会话换取五分钟有效的专用 WebSocket 票据。DPoP 检查签名、请求方法、目标 URL、时间、令牌摘要及已使用的证明编号。撤销设备会关闭该设备的现有连接，并使其所有会话与票据失效。本机所有者可管理配对链接和会话。远程会话通过 `access:read` 查看授权快照，通过 `access:write` 撤销授权或在自己的权限范围内签发新链接。撤销其他会话保留当前连接，管理主机的 Tailscale 映射仍由本机所有者执行。`pair --scope` 可重复指定工作台权限。兑换请求可以进一步缩小权限，已签发会话在每个 RPC 入口校验所需权限。缺少 `providers:manage` 的客户端读取设置或订阅环境时不会收到供应商配置。

主机为标准配对链接和会话保留授权类型。升级后按当前标准权限校验已有凭据，不改变有效期、设备审批和吊销状态。显式指定范围、只读和兑换时主动缩小范围的授权维持原有边界。远程设备代发的链接仍以自身权限为上限。

旧库只保存展开后的权限列表。`v43` 迁移只识别已发布的完整标准列表。`S1 Connect` 的主机按标准签发，直连凭据还要区分浏览器上线后手动排除浏览器的情形。与旧标准完全相同的直连记录只在首个浏览器发布版 `v0.1.3-nightly.20261217.24` 之前签发时继承新权限。无法区分时保留原范围。

`v45` 从会话和配对链接中去掉废弃的画面读取和操作权限。只有这些权限的凭据失效。标准访问跟随当前标准，受限凭据不会因曾有预览权限而获得 `preview:forward`。

### 6.3 S1 Connect

`S1 Connect` 让同一账号的客户端发现开发机并建立会话。控制面是 `infra/relay` 中的 `Cloudflare Worker`。`Clerk` 负责登录，`PostgreSQL` 保存关联、环境凭据摘要和防重放记录。原生客户端和本机交互式 CLI 用系统浏览器授权，经 `PKCE` 和 `state` 校验的回环回调取得账号。Web 客户端、SSH、非交互式 CLI 和 `--headless` 使用设备码。账号登录、主机关联、隧道就绪和客户端取得首份快照是四个独立状态。

关联时，Daemon 用持久的 `Ed25519` 身份签署中继挑战，将环境 ID、公钥、授权范围和自己的回环源绑定在同一份证明中。中继验证签名、有效期和一次性编号后分配隧道。主机保存中继签发者、公钥和环境凭据。远程管理端在本端向中继出示账号令牌，主机只接收关联证明的挑战和安装配置。配对会话申请关联需要 `relay:configure`。本机所有者通过 Unix 套接字操作。

无头主机可用 `s1-daemon connect --for <email>` 发起关联。中继按邮箱摘要将请求交给拥有该已验证邮箱的账号。签入设备从主机公钥独立计算指纹和核对码，批准时提交匹配的指纹。主机用环境密钥轮询审批结果；中继只允许领取一次，再走现有关联流程。请求保存在主机本地，Daemon 重启后继续处理。

`cloudflared` 将专用回环监听器连接到 `Cloudflare Tunnel`。连接器令牌经进程环境传递。主机核对连接数和边缘下发的主机名、源地址后才报告在线。进程退出或长期未就绪会触发退避重启。主机用自己的签名和环境凭据登记或恢复隧道。解除关联先在本机停用回调、撤销 Connect 授权并关闭对应会话。中继不可达或用户已退出时，本机保留待解除状态，重新认证后可重试。CLI 在 Daemon 停止时通过同一份独占锁记录撤销，启动过程中先收回旧授权再开放连接。主机执行 `connect logout` 同时解除发布并清除本机账号，应用退出账号只清除客户端授权。独立直连配对仍能使用。

客户端将账号凭据换成绑定自身 `ES256` 公钥的中继访问令牌。中继向主机发出签名的健康检查或签发请求，主机检查账号、受众、权限、有效期、`jti` 和随机数。中继核对环境签名和请求随机数后，向客户端交付绑定同一证明密钥的一次性配对码。客户端在环境的 `/oauth/token` 兑换一小时的 Connect 会话，再申请 WebSocket 票据。续接使用新的中继签发；同一证明密钥上已有权限不缩小的新会话时，主机让现有 WebSocket 跟随新会话继续存活，会话到期不再强制重连。设备审批默认关闭。开启后，陌生密钥须经管理员批准。两端可以比对由公钥指纹导出的核对码。拒绝使待用凭据失效，撤销设备会关闭使用该证明密钥的会话，同时使绑定该密钥的待用 Connect 凭据失效。客户端沿用 §6.1 的多路由监督器恢复订阅，独立保存各路由的授权来源。登录后自动加入账号下兼容的远程环境。本设备移除的环境会在之后的发现中跳过，手动配对可重新加入。退出账号时移除中继路由并清空移除记录，同一环境的独立直连路由保留。

中继可以读取账号与环境标识、公钥、端点以及暂时经手的配对凭据。`Cloudflare` 边缘终止客户端的 `TLS`，可以读取经过隧道的应用数据。端到端 `Noise` 留待后续阶段。回归测试使用签名中继、托管连接器替身和两台隔离 Daemon，替身中继按真实中继的规则校验请求体中的证明密钥指纹，并模拟 `Clerk` 开发实例对浏览器来源的限制。

部署由 `infra/relay/alchemy.run.ts` 描述，状态存放在 `Cloudflare` 账号中的 `Alchemy` 状态库。`prod` stage 部署到 `relay.s1code.dev`，使用 `Clerk` 正式实例和 `Neon` 的 `prod` 分支；`prod` 持有并保留 `s1code.dev` 区域，其他 stage 只引用它。`dev-owner` 是开发 stage，只在有人用 debug 构建开发 S1 Connect 时部署，用完即拆；拆除保留区域和数据库，但签名密钥随之重建，重新部署后机器需要重新关联。每个 stage 有自己的 `Hyperdrive` 配置，迁移以单独的迁移角色执行，运行时角色只有读写数据的权限。`Clerk` 开发实例拒绝不带开发浏览器令牌的浏览器来源请求，客户端遇到这个错误时先领取令牌再重试，原生客户端不受影响；Web 客户端只用于开发，连的是开发实例。

端点是构建期常量：release 构建内置正式中继、`Clerk` 正式实例和对应的公开 Client ID，debug 构建和只用于开发的 Web 客户端内置 `dev-owner`，测试通过环境变量覆盖。发布流水线拒绝含开发端点字符串的产物。客户端保存的账号与构建的中继不一致时作废并提示一次重新登录。主机的关联属于另一个中继时，客户端提示重新开启；重新开启用新账号关联并替换旧关联，旧隧道尽力释放。

### 6.4 Daemon 之间

`S1 Connect` 的隧道入口仅承载环境描述、会话兑换、WebSocket 票据、附件上传、`/ws`，以及签名的 `/api/s1-connect/health` 和 `/api/s1-connect/mint-credential`。客户端携带的路径无法把请求转发到本机的其他监听器。`/mcp` 由各自的 Daemon 单独提供。将来建立跨 Daemon 的 peer link 时，需要为远端 `MCP` 单独选择可达地址并进行 OAuth 授权。见 [多 Agent 编排 §9](./ORCHESTRATION.md)。

### 6.5 私钥存放

Daemon 在数据目录内的 `environment-id` 保存环境 UUID，并在 `secrets/environment-ed25519.pk8` 独立保存 Ed25519 签名密钥。密钥文件由权限为 `0600` 的临时文件原子发布，并发初始化复用先发布的密钥。Connect 注册和回调都使用该密钥签名。SQLite 中配对码、会话凭据和票据只保存摘要。客户端按环境 UUID 保存各配对地址的独立凭据。学习到的地址记录凭据来源，每次连接都复核传输策略。通过 HTTPS、回环或 Tailnet 签发的凭据只能用于原地址、HTTPS 或环境公布的 Tailnet 路由。原生端以权限 `0600` 的文件原子更新；Web 端通过宿主回调执行 `IndexedDB` 事务，逐条迁移旧站点存储。密钥以不可导出的 `CryptoKey` 保存在浏览器，签名由 `Web Crypto` 完成。证明内容、续签和路由策略由 Rust 负责。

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

- 连接建立后先交换 `hello`，协商协议版本。普通远程连接的票据请求与 WebSocket 升级遇到主版本不一致时返回 `426`。客户端可以用 `x-s1-maintenance: true` 申请绑定维护模式的票据，再以 `maintenance=true` 升级连接。直连与 Connect 共用这个入口。维护连接完成 `hello` 尝试后只开放 `daemon.info`、`daemon.release` 和 `daemon.update`，继续检查传输凭据与各项权限。本机 `Unix socket` 核对对端进程的有效用户 ID，所有者在主版本不兼容时还可调用 `daemon.restart`。
- 维护入口的请求头、升级查询参数和票据格式、`hello` 的 `protocol_mismatch` 参数（`daemon_version`、`protocol_version`、按会话权限裁剪的 `update`）、三个恢复 RPC 的请求与响应及 `hello.update_outcome` 的线格式跨主版本冻结。客户端用这些字段为较旧的 Daemon 计划更新，重启后通过正常会话取得快照、恢复订阅，并核验更新 ID、提交状态和版本。旧版握手只返回 `local_major` 时，客户端仍能指出哪一端需要升级。自动恢复需要主机明确声明更新能力。远端主版本较新时，界面提示更新当前应用。
- 错误只带 `code` 与 `params`，不带句子。

### 7.2 两条事件流

| 流 | 订阅 | 内容 |
| :--- | :--- | :--- |
| 环境流 | `env.subscribe` 或 `env.sync` | 首次发送环境快照（`EnvSnapshot`），重连可以只传变化的对话。订阅建立后按 `env_seq` 接收事件 |
| Thread 流 | `thread.subscribe { thread_id, after_seq? }` | 条目与 Git 动作进度，游标 `seq` |

`Daemon` 从 `Git` 远端推导 `ProjectSummary.repository_identity`，只包含规范化仓库键和检出根路径。`env.sync` 和请求后台核验的 `env.subscribe` 先交付对话列表与已知标识。首次订阅和重连在后台核验，同一工作区共享正在进行的查询。标识改变或消失时通过 `project_upserted` 补发当前项目信息。一次性读取仍可取得核验后的完整快照。客户端按仓库键组合各环境中的工作区，按环境和项目 `ID` 保留每份检出，缺少标识的项目单独显示。

支持 `environmentSync` 的远程主机可以在冷启动时接连收到 `hello` 和 `env.sync`。客户端只在同一连接管理任务内保留重连基线。主机核对进程代次和授权范围，重新读取设置和待审批项。项目列表和 `Agent` 目录分别按内容摘要核对，只有与上次快照一致的列表才可从基线还原。两次快照之间的实时事件不会改写基线。

新版客户端通过 `thread_cursor` 请求增量。守护进程按需在当前 `SQLite` 连接中建立临时索引，随写入事务记录影响对话摘要的变更。同一个对话只保留最新版本，重连按 `ID` 返回当前行和删除项。只有订阅内的事件使用 `env_seq`，增量游标独立于该序号。主机重启、权限范围改变、其他连接写入数据库或游标超出保留范围时，主机改发完整快照。客户端合并前检查游标、成员数量和重复项，校验失败就清空基线再连接。旧版 `env.sync` 继续按分组摘要复用，缺少该操作时回退到 `env.subscribe`。

左栏的状态点、审批数量、子任务完成提示全部来自环境流，不要求客户端订阅每个 Thread。

评审导览只在环境流中传递任务状态。重连时用快照核对已观察到的运行，补发断线期间的完成通知。导览正文按需读取，按主机、仓库、拉取请求编号和提交 `SHA` 缓存，优先读取当前提交，缺失时显示最近一次导览并标明过期。

Thread 流的订阅规则：

- `thread.subscribe` 在后台读取首屏并准备补发。先挂接实时流，再读取有界的已提交事件，最后按同一线程的顺序交付订阅响应和后续事件。快速切换会取消已离开的订阅，迟到的响应不会覆盖新订阅。
- 带 `after_seq` 且缺失事件在条数与字节预算内时补发。启用 `coalesce_events` 的客户端允许合并同一轮、同一条目和同一通道的连续文本，或只接收同一运行中命令的最新连续状态。合并仅处理已经排队的数据，保留最后一个序号。审批、完成、其他条目与序号缺口都划分边界。
- 不带 `after_seq` 或落后超出预算时，先返回近期快照和 `snapshot_seq`。快照在同一读事务里带上当前尚未结束的轮次。即使首条消息尚未写入，客户端也能接续已计入 `snapshot_seq` 的 `turn_started` 事件。应用首屏最多取最近十个用户轮次，向上每次最多补四十个，另有条目数和字节上限。逐条读取，达到轮次或条目上限后不再解码更早的正文。命令输出和工具图片先转成客户端预览，再计入字节预算。超大单条仍至少返回一条，待处理消息另附。
- 发给客户端的条目（快照、历史页、补发与实时事件）都带 `ordinal`，即该条目首个事件的序号，照 T3 的 `item.ordinal`。实时写入直接取回首次写入的序号，避免每个订阅者再查一次数据库。补发只保留每个条目的最后一次事件，近期快照之外的旧条目（如轮次结束时收尾的待办清单）也会在之后更新，所以客户端不按到达先后排列：新认识的条目按 `ordinal` 插入，早于已加载范围的留给历史翻页。这样中途打开的客户端和从头看着的客户端顺序一致。
- Git 动作以 `action_id` 关联进度。Git 进程出口先脱敏，再把有限的近期输出随线程快照恢复。进度事件不改变线程的活动时间。
- `git.runStackedAction` 由 Daemon 执行分支、提交和推送步骤。客户端断开时请求结果仍通过线程进度保留。提交完成后推送失败会返回已提交的分支和提交 ID，客户端只重试推送。
- 更早的历史用 `thread.history { before_item, limit }` 向上分页。与快照一样，每一页都会附带其条目所属轮次的摘要，使更早的轮次也能像近期轮次一样折叠为 `Worked for`。轮次摘要读取失败时整页返回错误。遇到无法解码的记录，Daemon 在错误参数中返回可选的 `retryable: false`，新版客户端只停止自动重试该对话的订阅，其他订阅继续接收事件。缺少该标记时保持原有重试策略。

#### 工作区与仓库

已有对话以线程的检出目录为作用域（worktree 优先，其次项目根目录）；新对话尚无线程，按所选项目搜索其根目录。工作区文件和仓库内容通过同步的只读请求获取。

- **路径边界**：`workspace.*` 只接受工作区内的相对路径，解析后必须仍在工作区内；二进制文件只标记不返回正文，超限文本在 UTF-8 边界截断并标记 `truncated`。图片读取照 T3 的扩展名白名单与 10 MiB 上限。
- **Git 只走命令行**：不引入 libgit2，读取从不改动索引。Daemon 的每个 `git` 进程都经 `GitCommand` 这一个出口启动（lint 拦截其他出口，比 T3 更严），环境策略照 T3 `VcsProcess`：清除继承的仓库选择变量，只经 `GIT_CONFIG_COUNT` 注入配置，限并发、限时、截断输出。
- **检出目录监听**：同一检出目录的线程订阅共享一个 `HEAD` 监听器，最后一个订阅结束时释放。每次开始监听先读当前分支，用于补齐断线期间的变更。外部切换后，Daemon 先通过环境流的 `ThreadUpserted` 更新绑定线程的分支，再刷新完整 Git 状态。
- **分支操作**：`vcs.listRefs`、`vcs.switchRef` 和 `vcs.createRef` 按线程或项目 ID 解析检出目录。切换和创建前由 Daemon 复核检出目录是否空闲，Git 负责拒绝会覆盖本地改动的切换。
- **仓库与读取权限**。仅在确认目录不属于仓库时，`git.summary` 才返回 `repo: false`，`vcs.listRefs` 返回空页。损坏的检出和读取失败不提供初始化。摘要在 `Read` 权限下只传统计值。小面板通过 `git.diff` 的 `stat_only` 读取文件名和增删行数，仍需 `FilesRead` 权限。完整差异把过大的单文件补丁标记为 `too_large`，按 `path` 单独请求才返回正文。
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
- **回退**（`checkpoint.rollback`）：要求线程空闲且队列为空。对话回退用驱动上报的原生游标在下次启动时恢复到第 N-1 轮，回到第一条消息则全新开始；被回退的轮次删除条目，序号随之复用。Grok Build 的提示序号会被自唤醒占用而不连续，所以游标记这一轮结束的时间，恢复时在 `_x.ai/rewind/points` 里找到之后的第一条提示，再从它开始截断。
- **文件恢复**：`restore_files` 只在线程有独占 worktree 时允许，稀疏检出直接拒绝。恢复前先把当前工作区拍成备份 ref（`…/backup/<id>`），失败时放回，备份保留给用户找回。失败统一返回 `rollback_failed` 加类型化原因。
- **能力位**：`rollback` 对 Claude Code、Codex 与 Grok Build 为真，其余为假；界面据此显示「从这里编辑」。

#### 斜杠目录

斜杠菜单的命令与技能来自 `agent.workspaceCatalog`，Daemon 按（Agent，工作目录）缓存并合并并发请求，`agent.refresh` 清空缓存。来源只用官方接口：Claude Code 取 `initialize` 响应里的 `commands`，Codex 用 `skills/list`，Grok Build 取 `initialize` 的 `availableCommands` 与 `grok inspect --json` 的技能；`agy` 与通用 ACP 的命令只在会话内下发，暂返回空目录。

#### 侧聊

`thread.fork` 新建带 `creation_source: side_chat` 的线程，继承父线程的项目、检出、Agent、模型与权限。侧聊里不能再开侧聊。

- **前言不按厂商分支**：不使用原生会话 fork。创建时登记一条待消费的上下文转交，首轮把固定框定语与父线程摘要拼到提示词前面，所有 Agent 走同一条路径。
- **时间线**：用户只多看到一条 `side_chat_context` 系统项，不复制父线程历史。
- **级联**：删除、归档与取消归档父线程时级联到侧聊；侧聊仍在环境快照里，由客户端按 `creation_source` 从左栏隐藏。

#### 工作区准备与 worktree

`thread.create` 与 `s1_thread_launch` 共用工作区准备逻辑：项目目录、已登记的 worktree，或从基准 ref 新建的 worktree。

添加项目的目录浏览由目标环境的 Daemon 处理。`filesystem.browse` 需要 `filesystem:read` 权限，`~` 指向该 Daemon 用户的主目录。`sourceControl.searchRepositories` 使用该环境已有的 GitHub 凭据。`projects.createNew` 可指定尚未创建的目录或空目录。省略路径时，Daemon 在 `addProjectBaseDirectory` 下按项目名称分配唯一目录，设置为空时使用该用户的主目录。

- **崩溃安全**：创建时 Daemon 先记录创建意图与锁标记，线程、分支和路径写入同一条数据库记录后才释放。重启时恢复已登记的检出，未登记的中断创建出现在 worktree 管理列表。
- **临时分支命名**：新建 worktree 的分支在首轮启动驱动前命名。固定模式为临时名与生成名应用配置前缀。语义和自定义模式使用通用文本生成模型，可回落至线程 Agent 自带的文本模型。自定义分支名经过 Git 校验，冲突、生成失败或超时会保留临时分支并在线程里提示。
- **审阅差异**。上游每次返回整份差异。面板按传输容量交付，避免客户端每取一小页就重新向上游下载全文。`MCP` 工具仍按上下文预算分页。面板按环境、目标仓库、项目、基线分支、提交和分页游标复用近期读取，切换提交或重新授权后重新读取。
- **会话关联项**。`PR` 的关联与监听、议题的关联及来源随线程摘要进入环境快照，重连直接重建。根据当前分支自动关联时，部分克隆的过滤器不参与解析仓库地址，其他人 `fork` 的同名分支也不能自动匹配。仓库和主机名比较忽略大小写，编号只在各自仓库内唯一。客户端核心按可见关联和栈关系选出当前项，界面按环境与会话保存工作台标签。`hello.forge_access` 分别声明管理关联和写入源码托管平台的权限，旧版服务不显示新监听入口。评论分页沿用首次读取的线程关联或项目仓库校验。
- **跨项目审阅**。`Daemon` 按 `GitHub` 主机合并仓库搜索，额外查询当前用户发起和待审阅的 `PR` 以及分配给当前用户的议题，让团队请求和主列表之外的项目也能进入对应分组。`s1-client-core` 按环境和主机区分登录账户，合并各页后分组排序。独立于线程的读写请求须核对项目、主机与仓库，写入还需 `SourceControl` 权限。每次写入 `PR` 前复核客户端看到的 `head`，合并、提交评审和删除源分支时也将该提交传给 `GitHub`。
- **审阅交接**。关联记录只说明对话可引用该 `PR`。修复任务还要由 `Daemon` 从当前登记的检出读取实际路径、分支和提交，再由 `s1-client-core` 按项目、路径和远端提交选择可复用的对话。准备新工作树后还要对比用户看到的提交，防止推送和检出并发时把旧任务交给新版本。
- **等通过后合并**。仓库允许时交给 `GitHub` 自己的自动合并，否则由 `Daemon` 保存一条等待记录（目标提交、合并方式、是否删除分支），随线程快照同步，`Daemon` 重启后继续。每次读取 `PR` 状态时重新核对，条件满足才按记录的提交合并。出现新提交、检查失败、冲突、被要求修改、转为草稿、落后基准或被 `GitHub` 拒绝时停止等待并写明原因，由用户重新决定；`PR` 已合并或关闭时直接清除记录。这台机器关机期间不会合并。
- **状态随快照**。分支、未提交文件数与领先落后数随线程写入环境快照，重连后直接恢复。分支上的 `PR` 查询失败时，界面标明缓存状态，不能将其视为可以创建新 `PR` 的证据。
- **合并确认**。快照用于提醒，只有完整详情能给出合并建议。客户端核心保留并发阻塞原因，按优先级选择一个主要去向。检查详情缺页、版本未知、评审无结论或平台未明确允许合并时不能确认。写入前 `Daemon` 重新读取目标、确认版本、合并方式与适用的栈信息。排队和结果未知都要重新核实。
- **移除不换目录**：移除 worktree 时线程保留原路径并登记已移除状态，后续消息不会改到项目检出里运行。移除前统一校验受管根目录、Git 注册反向链接、活跃会话、改动和分支可达性。压缩合并后本地提交不在基准分支上，手动移除时改用已合并 `PR` 的最后提交判断：检出停在该提交就视为已合并。用户在 PR 小面板里清理时，先关闭空闲的 `Agent` 会话再移除，正在运行的会话仍会阻止移除。自动清理的规则不变。

#### 上下文胶囊与工具图片

- 用户主动引用对话内的结果时，草稿中的 `result` 记录保存来源条目、内容格式和点击当时的可读文本。引用按环境与线程隔离，删除和回显沿用已有的正文偏移。投影给各驱动时使用同一份上下文封套，引用中的链接或标记不递归求值。主机必须在握手中声明支持，避免旧主机过滤掉不认识的记录而让消息丢失上下文。旧客户端只认识原来的引用种类。

- 草稿按正文的 `UTF-16` 偏移保存附件位置，同一位置保留编辑器顺序。发送时在非空正文中插入 `s1-context` 的 `image` 或 `file` 引用，视频用 `file` 和视频的媒体类型。上传和认领只更新记录绑定的附件，正文中的引用标识保持稳定。编辑重发时还原行内位置，主机只允许复用目标对话已有的附件。纯附件消息保持空正文，供标题生成识别。旧消息中的行内代码恰好等于本条消息的附件名时，客户端将其显示为引用。

- 差异、文件、终端选区与文件提及以结构化 `context` 随 `message.send` 入队并写入时间线。发送和转向时由各 Agent 共用的投影生成 `<s1_context>`，已发送的胶囊可随快照或事件重放恢复。
- 线程订阅与历史请求可通过 `compact_commands` 将大段命令输出投影为末尾预览。展开后按线程和条目调用 `command.output` 读取当前保存的头尾，运行中读完一次再读最新的一次，往返时延长于更新间隔时也能持续显示。收起后停止读取，已结束命令的输出读过一次后留在客户端内存。退出码和失败状态始终随条目发送。
- 工具输出的图片保存在服务端条目里。实时事件、快照、历史分页和断线补齐只传图片标记，客户端展开详情时按 `tool.output.image.read` 逐张读取。
- `Agent` 成功查看图片时，线程所在的 `Daemon` 在写入条目时保存当时的图片。同一路径的每次查看按条目分别保留，重复完成事件不覆盖原图。客户端用 `tool.viewed.image.read` 按线程和条目读取，旧条目或当时无法保存图片时才读当前文件。
- 对话附件按标识读取。回复里的文件链接、指向文件的行内代码和 `Markdown` 本机图片按线程所在环境解析。源码和行号预览沿用 `workspace.file.read`，多媒体、文档预览和下载通过 `asset.url` 取得地址。两者都需要 `filesystem:read`，共用路径校验。相对路径从线程工作区算起，不能用 `..` 越出，途经的符号链接照 T3 按目标路径读取。工作区外的绝对路径和 `~/`（该环境 `Daemon` 用户的主目录）可读。拒绝网络共享路径和 `Daemon` 数据目录，数据目录里只开放 `worktrees`、`scratch`、`attachments` 与线程自己的工作区，数据库、密钥、设置和浏览器资料一律不可读。
- `Daemon` 在独立的回环端口提供文件内容，与 `MCP` 端口隔离。地址用 `HMAC` 签名，一小时有效，绑定规范路径、设备、文件标识和用途。读取支持 `Range` 与 `If-Range`，下载响应指定 `Content-Disposition: attachment`。工作区 `HTML` 在 `CSP` 沙盒中运行，可以加载和请求 `https` 外部资源，相对资源只能从页面目录树下的预览资源白名单中加载，脚本不能用 `fetch` 读取同目录文件。附件只授权单个文件。
- 远程环境还需要 `preview:forward`，每条流都由主机重新鉴权。原生客户端用 `preview.forward` 把远程端口映射到本机回环地址，保存文件时先写同目录的临时文件，核对长度后再替换。开发版 `Web` 直接读取本机回环地址，远程文件由 `Service Worker` 把请求交给持有配对会话的页面，经同一转发协议流式读取。地址按环境、文件和用途在内存中复用，到期前重签，断线清除旧流，重连或重新取得快照后为可见内容重新签发。
- 待办：`Office`、`EPUB`、`ipynb`、`SQLite` 和字体暂用文件信息卡与下载。三维模型归入 `model`，使用同一张卡片。

### 7.3 事件与条目

- `thread_events` 是只追加的日志，每个 Thread 内 `seq` 严格递增。
- `thread_items` 是物化视图：每个条目一行，保存它的最新状态以及首末 `seq`。快照读它，不重放日志。
- 流式文本的首段立即落盘并广播，后续增量由 `Daemon` 短暂合并。一条消息结束时写入完整的 `agent_msg` 并清理它的增量事件。
- 终端输出同样合并后进事件流。超长输出只保留头尾并标记截断位置；完整内容落盘到 `~/.s1code/artifacts/` 是设计，尚未实现。

### 7.4 幂等与排队

- 主机声明 `reliableDispatch` 后使用 `thread.launch` 和 `message.dispatch`。创建命令、线程和随附首条消息同事务落库。侧聊使用 `thread.launchSide`，父对话的上下文转交与创建回执一起写入；结果未知时再次发起沿用原命令，找到的侧聊已删除或已经用过才另建，与 T3 `unconfirmedSideChatFork` 一致。主机分配线程身份，同一命令重放时校验调用者和载荷摘要。创建回执跨重启保留，删除后原命令无法再创建。发送回执保留至线程删除，消息被撤回或回滚后拒绝重放。重连最多自动重试两次，覆盖主机受理，不保证外部工具只执行一次。
- 每次发送携带该线程的配置修订号，入队和交给驱动前复核配置与远程授权。权限、模式、模型或驱动的变更未落定时，之后写下的消息先留在客户端，变更成功后随新设置发出，变更失败或连接中断则留给发送者处理，更早写下的消息不受影响。切换驱动未落定时，之后的设置变更带上完整的目标设置，避免落到旧驱动上。同一连接上对同一线程的设置变更与发送按发出的顺序生效。发送者自己的设备之后改了权限、模式、模型或驱动，尚未交给驱动的消息随新设置执行，驱动启动期间的改动也在交出提示前同步；别的设备改了则拒收，由发送者决定是否重发。插话并入正在运行的一轮，沿用这一轮开始时的设置，与 T3 相同。会话到期后续签不影响已排队的消息，撤销授权才拒收。停止操作携带当前轮次身份，过期的请求不能中止下一轮。旧主机保留 `thread.create`、`thread.provision`、`message.send` 和 `run.cancel`，创建结果未知时需人工核对。
- 一次提交是不可变的快照，归客户端核心所有，包含正文、附件、目标和命令身份，输入框只编辑下一份草稿。离开页面不算取消，附件传完后自动投递。同一线程的后续消息按顺序等待，其他线程不受影响，停止和审批不进这个队列。重连后用同一命令身份重新投递，由主机去重。结果未知的消息在主机明确答复前不能退回草稿，主机因积压而拒绝时还没有查过回执，不算明确答复。上传失败或被拒绝时整条退回为可编辑的副本，不会变成只有文字的消息。改动正文、附件或目标后使用新的命令身份。关闭环境开关时消息留在客户端核心，重新打开后继续，移除环境才丢弃。应用重启后不自动投递。
- 本地待发消息按环境和线程隔离，使用 `client_msg_id` 关联事件、队列和快照。一次只等一条消息受理。置顶、改名、标为完成与放回、对话设置的预览也留在客户端核心，按操作身份撤销，用与写入同时更新的修订号区分迟到的线程摘要。
- 新对话先显示客户端从首条消息提取的临时标题。`Daemon` 接受第一条实际请求后在后台生成短标题，通过 `ThreadUpserted` 同步给各端。普通文本可以随创建一起入队，附带文件、关联议题、拉取请求和临时工作区保留分步受理。分配线程身份前，客户端按本次创建操作保存排队追问和正在编辑的草稿。创建成功后移交给对应的线程，放回草稿或应用重启时按原顺序合并成可编辑的内容。手动改名或归档会使尚未返回的标题失效，生成失败则保留临时标题。
- `message.send` 可以用 `follow_up` 指定这一条消息的去向，省略时采用项目和机器设置。每条消息先持久化。插话只投递给接收时正在运行的轮次，不能插话时保留到下一轮。用户的 `/compact` 自成一轮，运行期间不接受插话，由存储层的 `steerable_turn` 统一判断。后续插话或设置变更不会带走已排队的消息。
- 排队中的用户消息与队列变更事件在同一事务内写入。客户端用 `item_id` 合并快照和事件，送达后才计入对话历史。创建工作树时的首条消息仍在对话中显示，后台唤醒通知不进输入框队列。用户移除的待发消息在 `Daemon` 内存中保留最近几条，撤销时恢复到原来的位置；此时已没有运行中的轮次，则保持待发，不自动发送，用户再发消息时一起放行。编辑、删除和撤销由 `Daemon` 直接写存储，不经过对话的运行时，拉起 Agent 期间也立即生效；一条消息只会被删除或开始其中一个，由存储事务判定。
- 客户端核心不在引擎线程做定时合并，而是每次醒来把通道里积压的更新按批合并后再穿过桥接，见 §13.3。

### 7.5 多客户端

同一 Daemon 可被多台设备同时连接。审批先到先得，结果经环境流广播给所有设备；后到的回答收到 `already_resolved`。

### 7.6 工作台浏览器

原生客户端的工作台、悬浮预览和应用内链接由本机 `NSH WebView` 加载。滚动、输入、页面脚本和标注命中都留在本机。网页是外部输入。注入脚本只报告选择、矩形和有限的诊断信息，不能调用宿主操作。标注用页面的 `CSS` 坐标，用户确认后才将网址、备注、元素信息和可用的裁剪图送入对话。行内 `RenderFrame` 独立禁网。

`HTML` 文件和开发服务走两条路径。文件标签以路径为身份，内容由 `asset.url` 读取，不再为它的端口建立第二份浏览器转发，签名地址也不显示给用户。续签不重载页面，刷新时重新签发，因此文件被原子替换后也能读到新内容。标注交给 Agent 的是文件路径。

Web 客户端没有本机监听能力，链接交给系统浏览器，不提供工作台浏览器。

部分网站会按首个请求的 `User-Agent` 返回简化页面。工作台在首次加载网页前读取空白视图的原生标识，保留设备与内核信息。`macOS` 用本机 `Safari` 的版本补齐浏览器标识，`iOS` 用系统版本，`Android` 保留设备上 `Chromium` 的版本。`Windows` 和 `Linux` 沿用 `WebView2` 与 `WebKitGTK` 的默认标识。无法识别格式或版本时保留系统原值。这里的调整只作用于用户浏览的网页。

在 `macOS` 上，`s1-native` 在主线程按节点和窗口定位 `WKWebView`。原生视图缓存不含网页的合成层，因此用 `takeSnapshot` 裁剪页面。网页消息不能提供图片。其他平台只发送文字和元素信息。

标签页记录 `localhost` 指向哪台机器，默认是线程所在环境，用户可以换成另一台已连接的机器。原生客户端只在回环地址监听，通过已认证的会话转发字节，主机再次检查 `preview:forward` 权限且只连接回环端口。连接方式由环境选路决定。可用时保留原端口，冲突时显示实际映射。给 Agent 的网址使用主机端口。断线时清理旧流，重连后按当前授权重建映射，不重放请求。`NSH` 在启动脚本变化时重载整个页面，所以其他服务增减端口时只更新当前页面内的映射表。公网网页始终由本机网络加载，不受所选机器影响。转发和 Agent 对浏览器的访问分别授权。

六个 `preview_*` 工具使用线程所在主机的 `Chromium`。默认只查找已安装的浏览器。内置运行时由用户在目标主机上主动安装并校验摘要。启动的浏览器使用独立数据目录；显式连接已有调试会话时，Agent 可以接触该浏览器的登录状态。工作台不把自己的登录凭据交给 Agent。工具返回页面信息和按需截取的图片。`preview_open(show=true)` 额外通知正在查看该主对话或侧聊的原生客户端打开网址，不转交调试目标或控制权。

---


### 7.7 本地先行

用户在界面上的操作，结果先由客户端核心在本机显示；本机或远程 Daemon 的回执只用来确认或撤回。界面不等回执才跳转、关闭或移走行。远程主机经 S1 Connect 往返常要几百毫秒，机器负载高时本机也会慢，等回执就会让每次点击都慢半拍。

这类延迟反复出现，原因有四个：

1. TSX 的动作函数返回 `Promise<ActionResult>`，最顺手的写法是等它返回再改界面，代码读起来没有问题。
2. 本地预览和测试连的是同机 Fake Daemon，回执几乎没有延迟。只有接真实 Agent、远程主机或机器繁忙时才看得出来，测试和评审都发现不了。
3. 客户端核心的预览只覆盖写它时已有的字段（置顶、改名、对话设置）。后来给 `thread.update` 加上完成状态时，编译器没有任何提示，新字段就默认走了等回执的路径。
4. 「TSX 不修正线程状态」挡住了在 TSX 里造假状态，但原先没写明应该由 Rust 核心先显示，于是默认变成了等待。

做法：

- 线程元数据的修改一律经过客户端核心的编辑预览：发出前先显示，回执到达后合并，失败则撤回。`Edit::show` 逐个解构 `ThreadUpdateParams` 的字段，新增字段不在这里处理就编译不过，必须明确它如何先显示。
- 先显示的规则和 Daemon 共用一份实现，例如完成状态用 `Organization::settle` 与 `unsettle`，不在客户端另写一份。
- Daemon 可能拒绝时不先显示，等回执再变化，与 T3 一致。例如对话正在运行、在等回应、有占住对话的后台任务时标为完成。回执带回的状态直接合并，不等之后的 `ThreadUpserted`，免得行先回来再消失。
- 界面跟着核心状态动，不跟着回执动。标为完成后的跳转在该对话显示为已完成的那一刻发生；被拒绝时核心撤回预览，如果界面还停在跳转后的位置，就回到原对话。
- 回归测试在 Web 用例里拦下 Daemon 回执（`routeWebSocket`），先断言界面已经变化，再分别放行成功和拒绝，见 `tests/web/done.spec.ts`。

仍需等回执的，是要靠主机返回内容才能继续的操作：创建对话要拿到线程身份，删除后要拿到工作树路径才能询问是否一并移除。这类操作在按下的控件上显示进行中，不移动界面。

## 8. 多 Agent 编排

完全照搬 T3 Code 的实现模式，规格见 [ORCHESTRATION.md](./ORCHESTRATION.md)，工具定义见 [orchestration-tools.json](./orchestration-tools.json)。要点：

- **工具**：[orchestration-tools.json](./orchestration-tools.json) 中内嵌 33 个工具定义（除品牌名替换外与 T3 逐字一致；尚未实现的非编排产品功能暂不列入）。运行时可见范围更窄，由 `crates/s1-daemon/src/mcp/catalog.rs` 按会话解析：4 个关联环境工具在 M3 前保持隐藏，`s1_background_wait` 仅对支持的 provider（Claude）开放，线程内工具对外部客户端隐藏。所有线程默认挂载，不提供关闭开关。
- **传输**：Daemon 在本机 HTTP 监听上提供 `/mcp`，每个 Agent 会话一枚 Bearer token；Claude 用 `mcp_set_servers` 注册 HTTP 服务，Codex 在 `thread/start` 配置里注册 `s1code` 与只放阻塞工具的 `s1code-direct`。
- **规则**：`async` 与 `wait`（≤45 秒，超时升级唤醒），异步子任务逐个唤醒、同批合并、结果内联 16 KB，子任务权限不越级，子线程照常挂工具，不设并发与深度上限。
- **注入**：Claude 用 `initialize` 的 `appendSystemPrompt`，Codex 用每轮 `turn/start` 的 `additionalContext`，pi 用 `--append-system-prompt`，OpenCode 用会话 `instructions` 条目，ACP Agent 照 T3 前置到提示词并在交互模式、工具或压缩变化后重发（[ORCHESTRATION.md](./ORCHESTRATION.md) §7.4）。文本取 T3 原文，只去掉未挂载工具的说明。
- **延迟暴露**：不能自己延迟加载工具的 ACP Agent 用 `s1code-tool-exposure: deferred-proxy`，只直接看到核心工具、`tool_search` 与 `tool_call`；Claude 交给自己的 ToolSearch，Codex 与 pi 各自延迟。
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
| Claude Code | `s1-claude` | 每个 Thread 一个 `claude` 进程，空闲 2 分钟关闭；仍有后台 Agent、后台命令或 Monitor 时照 T3 不关闭，后台工作结束后 Claude 自行发起的回合记为新一轮。在 Unix 外层是 T3 的 `/bin/sh` 看护脚本：fd 4 写入 `ready` 后放行，fd 3 断开（Daemon 退出或崩溃）时结束整个进程组 | stream-json，参数、环境与控制消息和 Claude Agent SDK 0.3.321 相同；审批是 CLI 发来的 `can_use_tool` 控制请求 |
| Codex | `s1-codex` | 同一提供方实例的 Thread 共用一个 `codex app-server -c thread_unload_delay_secs=0`，空闲 2 分钟释放，下次对话自动重启并 `thread/resume` | 按行 JSON-RPC（不带 `jsonrpc` 字段）：`initialize`、`thread/start` / `thread/resume`、`turn/start`、`turn/interrupt`；审批是服务端请求 |
| Gemini（`agy`） | `s1-acp` | 每个 Thread 一个 `agy acp` 进程 | 标准 ACP JSON-RPC stdio（一次握手协商 v1 或 v2）；`agy models` 查询目录，`agy login --status` 和 `agy usage --json` 按版本探测账号与额度；前 3 档映射到原生模式，`full-access` 照 T3 映射到原生 `default` 并在客户端自动放行 `session/request_permission`；`/mcp` 照 T3 用 `deferred-proxy` 暴露 |
| Grok Build（`grok`） | `s1-acp` | 每个 Thread 一个 `grok agent stdio` 进程，换权限档时重启并恢复会话 | 官方为工具集成提供的 ACP 入口，同时支持 1.x 与 2.x；`_x.ai/*` 扩展（提问、计划、插话、后台任务、子 Agent、自唤醒）只在 `grok/` 里翻译成标准更新；一次被动 `initialize` 同时得到版本、登录状态与模型目录，已登录时在同一连接上再查账号与额度；3 档权限（无 `auto-accept-edits`）；计划模式用 `CLI` 自己的 `session/set_mode`，它会把模式存盘，所以每轮开始前都按线程设置重设一次；计划提交后回复 `cancelled` 让这一轮停下，等用户确认；`/mcp` 用 `deferred-proxy` 暴露 |
| DeepSeek Harness（`dsh`） | `s1-acp` | 每个 Thread 一个 `dsh --profile acp` 进程 | 标准 ACP JSON-RPC stdio；版本号取 `dsh --version`，因为它的 ACP `agentInfo.version` 写死为 `0.0.1`；`--patch` 将被动探测的会话历史重定向到临时目录并禁用投影缓存；通过 `configOptions` 选择模型与推理强度，支持 HTTP `mcpServers` 与 `session/resume`；权限档位映射到原生 `DSH_PERMISSION_MODE`（逐项审批 `read-only`、自动接受编辑与 `auto` `workspace-write`、完全访问 `danger-full-access`），中途换档在空闲时重启进程并 `session/resume`；`/mcp` 照 T3 用 `deferred-proxy` 暴露 |
| pi | `s1-pi` | 每个 Thread 一个 `pi --mode rpc` 进程，换权限档时带当前会话重启 | JSONL RPC；会话扩展通过 HTTP 请求 `/mcp`，pi 0.99 起照 T3 只直接列出三个核心工具，其余交给 pi 的 `tool_search`；通过 `tool_call` 和 `ctx.ui.confirm` 审批；3 档权限（无 `auto`）；探测带 `--no-session`、`--offline` 和 `--no-extensions` |
| OpenCode | `s1-opencode` | 同一启动配置的 Thread 共用托管的 `opencode serve --hostname 127.0.0.1 --port <端口>`（随机 `OPENCODE_PASSWORD`），最后一个使用者释放后空闲 30 秒退出 | OpenCode 2.x HTTP + SSE。MCP 按工作目录注册，权限规则只放行当前 Thread 的托管 MCP。权限档位与 Plan 模式通过会话规则设置；只支持 OpenCode 2.x 及以上，旧版本在智能体页显示「此版本已不再支持，请升级到最新版本」 |
| 通用 ACP | `s1-acp` | 按 `settings.json` 中 ACP 实例的配置启动注册表已安装版本或本机自定义命令 | 标准 ACP JSON-RPC stdio，按握手返回的能力声明协商模型、`mcpServers` 与恢复方式；MCP 优先使用 HTTP，其次 stdio，再次 ACP，以 `deferred-proxy` 暴露 |

**执行中提问。** 各 Agent 的提问统一成 `Question` 条目，由 `question.answer` 作答：Claude 是 `AskUserQuestion`；Codex 在 Plan 模式是 `item/tool/requestUserInput`；默认模式通过 `features.default_mode_request_user_input` 开放（§15），Codex 0.179 把提问作为带 `questions` 的 `delivery: "async"` 消息发出，再用一个接一个的 10 分钟 `sleep` 项挂起等待。驱动照 T3 上报「靠消息作答」的提问（`MessageQuestion`），`sleep` 项不进时间线。Daemon 把答案按「题目 + 换行 + 答案」拼成一条消息：轮次还在就 steer 进当前轮，轮次已结束就开新一轮发出，不另起用户气泡。这种提问不随轮次结束、停止或 Daemon 重启取消，只在作答或用户用 `question.dismiss` 不答关掉时结束。轮次结束后线程状态照常反映这一轮的结果，待答提问由线程摘要的 `pending_request` 带出，侧栏据此标为需要处理；OpenCode 把 `question` 工具的表单（`form.created`）转成提问，选项回传原值，跳过或无法显示时带说明取消表单，让本轮继续；ACP 在握手中声明 `elicitation.form`，`elicitation/create` 表单按字段转成提问，`agy` 的 `q<N>_other` 这类可选补充字段并入对应题目，作为自定义回答；Grok Build 用 `_x.ai/ask_user_question`，按题目原文回传选项，自己输入的内容放进 `annotations.notes`。`dsh` 的 ACP 模式不加载提问工具，pi 没有内置提问工具，两者不支持。

两个驱动与假驱动都实现 `s1-provider` 里的 `Provider` trait：Daemon 下发「发一轮 / 打断 / 换档 / 回答审批 / 关闭」，驱动上报「会话就绪 / 流式文本 / 工具条目 / 计划 / 审批请求 / 一轮结束 / 进程退出」，运行时其余部分（增量合并、落盘、本会话白名单、轮次与状态）不区分来源。

**插话不丢。** 运行中或 Stop 之后才到的追加消息，驱动送不进当前轮时以 `DriverEvent::SteerRejected` 原样退回，提示自带消息身份。运行时逐条复核授权和设置，失效的单独拒收，其余合并为下一轮的提示，排在队列消息之前。

**环境与发现。** Daemon 启动时照 T3 服务端的 `fixPath` 读一次登录 shell 的 `PATH` 等变量（实现见 `crates/s1-provider/src/shell_env.rs`），此后所有 Agent 进程都用这份环境，所以从 Dock 打开也能找到 `~/.local/bin` 里的 CLI。同一次读取还带上让 Agent 能用的变量：`*_API_KEY`、`ANTHROPIC_*`、云服务凭据，以及 `Codex`、`Grok Build` 配置里 `env_key` 与 `env_http_headers` 点名的变量（见 `crates/s1-daemon/src/agent/shell_access.rs`），已有的值不覆盖。`Claude Code` 在非交互模式下见到 `ANTHROPIC_API_KEY` 就用，会让有订阅的用户改为按量计费，所以启动它之前按 `.claude.json` 里用户在终端作过的选择决定是否保留：批准过就用，拒绝过或已登录账号而没批准过就去掉。设置里显式填写的环境变量不受此限。

**状态。** 探测通过官方只读命令和协议请求获取账号、模型与限额，不发模型请求，也不加载用户的 MCP server：Claude 的启动探测始终带 `--strict-mcp-config`，Codex 起一个短命的 app-server 读账号。启动时检查一次，之后按可配置的间隔重复（见 [SETTINGS.md](./SETTINGS.md)）。每个 Agent 查完就单独下发，不等其他 Agent。只有用户要求的检查会显示「正在检查」，定期、额度和切回窗口时的检查只更新结果。安装和登录流程先重新检查受影响的账号，再报告成功或失败，以账号的实际状态为准，不只看命令的退出码。状态和额度随 `AgentInfo.health` 和 `AgentInfo.limits` 下发，诊断是类型化代码，文本由客户端本地化。额度刷新复用 `agent.refresh` 和现有环境订阅。完整快照替换上次结果，会话事件按周期和适用范围增量合并，避免多个模型组的周额度互相覆盖。账号变化、退出登录或实例重新配置时清除旧额度。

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

1. Claude 从助手消息里的 `tool_use` 与随后的 `tool_result` 生成条目：前台 `Bash` 的最终输出取结果的 `stdout` / `stderr`，后台 `Bash` 从 `task_started` 对应的任务文件持续读到任务结束，Edit / Write 的 diff 取结果里的补丁，TodoWrite 变成计划。只流式转发顶层的文本与思考增量。
2. Codex 从 `item/started`、输出增量与 `item/completed` 生成条目：命令输出边跑边追加，结束时以 `aggregatedOutput` 与退出码为准；多文件改动拆成多个条目，第二个起的条目 key 为 `<itemId>_<n>`；`/bin/zsh -lc '…'` 外壳在显示时剥掉。
3. Shell 命令的分类（读、搜、列、删）统一用 `s1_protocol::shell::effective_words`：环境变量赋值、`time`、`nice`、`timeout`、`env` 与 `rtk` 等透明代理先剥掉（`rtk read` 视为 `cat`），所以经 `rtk` 改写的命令与原命令的分类、裁决、放行范围完全一致。
4. 条目先以 `pending` 出现（等待审批），获批或被自动放行后提升为 `running`，结束为 `completed` / `failed`，被拒绝为 `cancelled`。

后台命令通过 `BackgroundWork.item_id` 关联启动它的命令条目。回合结束后，驱动继续向原条目发送有界的输出快照，后续回合和重新订阅都沿用这个标识。`Codex` 使用 `outputDelta`，`OpenCode` 按服务端返回的字节游标读取 `shell.output`，`ACP` 使用工具调用更新里的内容。任务停止或进程退出时，尚未收到最终状态的命令记为取消。

归一化后的条目只有固定的几类，且**只携带代码与数据，不携带句子**：类别与动作代码见 `crates/s1-protocol/src/item.rs` 的 `ItemBody` 与 `ActionCode`。动作代码到 `"Read"` / `"读取"` 这类文字的映射在视图层，见 FRONTEND.md §4。

**ACP 后台命令。** 轮次结束时，驱动只把仍未完成的工具调用列入后台工作，按 `toolCallId` 跟踪后续状态。`dsh` 的 `0.2.2-rc.5` 版在启动后台命令后就把 `bash` 调用标为 `completed`，没有通过 `ACP` 提供任务生命周期或单独停止任务的接口。因此后台栏无法列出或停止这类命令。模型仍能使用 `job_list`、`job_output` 和 `job_kill`。驱动不从工具结果或助手文字推断任务状态。Grok Build 把转入后台的命令也标为 `completed`，驱动按 `_x.ai/task_backgrounded` 与 `_x.ai/task_completed` 让原条目保持运行到任务真正结束；只有这类任务列入后台工作；被停止的前台命令收不到结束更新，驱动在轮次结束时标为已取消。后台任务或子 Agent 结束后，Grok 会用新的 `promptId` 自行开始一轮，驱动据此上报 `WakeStarted`，由同一 `prompt_id` 的 `turn_completed` 结束。

### 9.3 原生子 Agent

照 `T3`，Agent 自己开的子 Agent 也得到一个子 Thread。驱动把子 Agent 的事件包成 `DriverEvent::Subagent { key, update }`，其中 `key` 对应父对话里的本次委派条目。首次调用发出 `Started`。追问另有调用标识时，驱动通过 `Resumed` 指明首次调用。之后的 `Prompt` 与 `Event` 把任务、文本、工具、计划和审批写入子线程。

- `Daemon` 按父线程、提供方实例、原生会话和首次调用标识保存关联，重连后仍能续写同一子线程。子线程沿用父对话的 Agent、权限档位和工作目录。每轮镜像记住对应的父条目，避免相邻追问的结果互相覆盖。
- 子 Agent 的审批落在子线程上，答复经父对话的驱动回给 Agent。父轮结束后，后台子 Agent 继续接收事件和审批，直到它自己结束或被停止。工具确认收到追问只代表派发成功。
- `Codex` 在同一连接上推送子线程事件。空闲释放后，已有子线程可能只发来 `interacted`，驱动据此重建路由。子线程给父线程发消息时，路由方向不变。`multi-agent v2` 拒绝从外部直接向子线程输入，原生线程标识只用于关联。只有提供方传来了明文 `userMessage`，子线程才会显示任务原文。
- `Claude` 的 `SendMessage` 可以在后台恢复已结束的子 Agent。新一轮的启动与结束通知引用这次发送，文本与工具帧的 `parent_tool_use_id` 仍引用首次调用。驱动按 `task_id` 关联两者，重连后可从子会话元数据找回首次调用。排队回执只给正在运行的子 Agent 追加消息。同步调用缺少最终文本时，用 `task_notification` 的 `summary` 或 `tool_use_result.content` 补上。审批按工具调用标识路由。
- `Gemini`（`agy`）的 `ACP` 只转发需要审批的子 Agent 调用（带 `<子会话 id>:` 前缀）。驱动读取 `agy` 落盘的子会话记录、`logs/transcript.jsonl` 和双方的 `messages/` 收件箱。子 Agent 运行期间每秒读一次，按工具名和参数合并重复调用。收到 `send_message` 的成功回执后，用子会话收件箱确认追问和首次调用，只接受追问之后的回报，避免用上一轮的回报提前结束。
- Grok Build 在同一连接上推送子会话的更新，`subagent_spawned` 给出子会话标识，驱动按描述与先后对应到启动它的调用。子 Agent 的审批以 `x.ai/requestingSessionId` 归属。带 `resumed_from` 的启动续写原来的子 Thread。
- 各家的原生子会话都不能从外部续接（T3 把这类子对话设为只读）。子 Thread 被追问时，Daemon 先把它自己的历史作为上下文交给新会话（与分叉相同的上下文转交），再发送这条消息。父对话的 Agent 仍在驱动它时，消息一律排队，等这一轮结束再发，不能插话；客户端按父线程的后台工作列表判断，列表里带 `delegated` 的一项由 s1code 自己运行，不算被驱动。
- 单独停止一个原生子 Agent 照 T3 只有 `Claude` 支持（能力位 `stop_subagent`，控制请求 `stop_task`），父轮和其他子 Agent 照常运行，父 Agent 从工具结果或通知里得知它被停止。其余 Agent 不显示停止键，请求返回 `stop_unsupported`。`Claude` 停止后拒绝再用 `SendMessage` 续接它，所以继续只能走上一条的新会话。
- 用户追问子 Thread 时，Daemon 照 T3 给父线程记一个新的委派任务，这一轮结束后把结果唤醒给父线程，`/compact` 除外。T3 只对 `delegate_task` 的子线程这样做，s1code 的原生子 Thread 也能追问，因此同样处理。

### 9.4 云端 Agent

`delegate_task` 的 `isolation: "cloud"` 让子任务在提供方的云端机器上跑。它仍是普通的子 Thread，委派、结果回传和唤醒都与本机子任务相同，`ThreadSummary.cloud` 标记它并带云端页面地址。能力位 `cloud` 目前只有 Grok Build 为真，其余 Agent 收到时直接拒绝。

- **驱动**：`crates/s1-acp/src/grok/cloud.rs`。`grok cloud send` 创建任务，随后用本机已登录的 `grok agent stdio` 以 `session/load` 接入这个 `bc-` 会话，与本机 Grok 共用同一套 ACP 驱动，过程实时显示。`session/resume` 只接受空闲会话，所以一律用 `session/load`。
- **前提**：当前分支已在远端，父对话是完全访问档，因为云端 Agent 不会询问审批。未提交的改动由 `grok` 推到远端的临时分支。这些前提写在 `orchestrator_capabilities` 的 `constraints` 里。`grok` 只从受信任的文件夹启动云端任务：s1code 自己创建的 worktree 在启动时带上官方的 `--trust`，项目原目录和用户自己的检出仍由用户决定，失败时原样给出 CLI 的提示。
- **介入**：插话、停止、追问都落在同一个云端任务上，与本机 Grok 用同样的方法（`_x.ai/interject`、`session/cancel`、`session/prompt`）。附件只支持图片，本机路径对云端没有意义。云端会话没有计划模式。
- **离开不等于停止**：运行中发 `session/close`，或者让发出 `session/prompt` 的那个进程正常退出，都会停掉云端任务；只是旁观的连接怎么退出都不影响。所以追问被云端接受后，驱动立刻强制结束这条连接，换成旁观身份重新接入；运行中断开时从不发 `session/close`，只有用户停止时才发。
- **断线与重启**：`session/load` 会重放整段历史。驱动把读到的位置（最近一个工具、其后写完的文字段数、未结束的工具）存进原生会话标识，重放时跳过已显示的部分。连接断开后自动重连。每 30 秒用 `grok cloud get` 核对一次状态，补上错过的结束。
- **云端文件**：`grok` 拒绝读取云端机器的文件，但每次写入都带回整份新内容，整份读取和看过的图片也会带回。驱动据此发出 `CloudFile`，Daemon 按原路径存进 `<S1_HOME>/cloud-files/<thread>/`，对话删除时一并清掉。这个子 Thread 里的路径只对应这些副本，绝对路径绝不落到本机同名文件；父对话打不开的绝对路径也会到云端子任务的副本里找。交给父 Agent 的结果写明副本目录。只读了一部分的文件、录屏和由 Shell 生成又没看过的文件不会带回，界面给出云端页面入口。图片只在运行当时带回，重放时没有内容。
- **本机目录**：云端任务拿到页面地址后就不再占用本机检出，切换分支和自动拉取不用等它。它所在的 worktree 仍受保护，因为重新接入要从那里启动 `grok`。
- **云端桌面**：`grok` 没有桌面入口，实时画面只在云端页面里。需要看画面时让 Agent 截图并查看，图片随对话回来。s1code 不为它加常驻界面。
- **云端自己开的机器**：显示为这个子 Thread 的原生子任务，过程随 `session/load` 一并送达。它们不能单独接入，也不能单独插话。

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
- 通用 ACP 与 `dsh` 照 T3 `clientPolicy.ts` 回答 `session/request_permission`：读、搜、思考类请求一律放行；逐项审批档其余请求都询问用户；自动接受编辑档只在改动路径全部可解析且位于工作目录或该会话获准的跟踪目录内时放行编辑、删除、移动，其余询问；`auto` 与完全访问档全部放行。Grok Build 沿用同一套规则，但 `auto` 档送到客户端的请求都是它自己拒绝放行的，一律询问用户；「本会话允许」只使用随会话失效的 `allow-edits-session`，其他 `allow_always` 选项会写入项目授权，不提供。`agy` 前三档交给原生模式，`full-access` 映射到原生 `default` 并由客户端自动放行 `session/request_permission`。Agent 不发权限请求而在自己进程内直接写入时，客户端无法拦截，这与 T3 一致。
- 执行隔离由 Agent 自己的模式加沙箱提供，例如 Codex 的 `readOnly` / `workspaceWrite`。
- 项目根目录中的对话可使用已跟踪的外部目录。Daemon 同时传递已保存的绝对路径和解析后的真实路径，跳过已消失或已位于项目根目录内的目录。工作树对话没有额外目录。驱动沿用当前权限档位，ACP 仅在 Agent 声明 `additionalDirectories` 时向其发送目录。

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

单文件 `~/.s1code/s1code.db`，使用 `WAL` 模式，开启外键，版本记在 `PRAGMA user_version`。完整建表与迁移见 `crates/s1-daemon/src/store/schema.rs`。

聊天首屏、历史和事件补发通过有限数量的只读连接查询。一次读取在一个事务内完成，保证条目、轮次和进度属于同一时点。打开对话先挂接实时流，再开始读取，期间提交的变化由序号衔接。内存数据库、未开启 `WAL` 或无法建立只读连接时使用主连接。

| 表 | 职责 |
| :--- | :--- |
| `client_devices`、`auth_sessions` | 已配对的设备、绑定的证明密钥、会话权限和撤销状态 |
| `pairing_links`、`ws_tickets`、`dpop_proofs` | 一次性配对授权、限定用途的短期票据和证明重放记录 |
| `projects` | 工作区；`kind = scratch` 的一行是内置的「无工作区」项目 |
| `threads` | Thread 元数据与原生会话 id |
| `thread_events` | 只追加的事件日志 |
| `thread_items` | 物化条目视图，快照直接读它 |
| `viewed_images` | 成功查看的图片原始字节，随条目级联删除，避免历史分页和事件补发携带图片正文 |
| `turns` | 每轮的来源、结束原因与用量 |
| `thread_queue` | 持久化消息队列（用户消息与唤醒通知） |
| `delegated_tasks` | 编排委派任务（§8） |
| `pending_permissions` | 审批请求，保证断线重连后仍可呈现 |

不变量与保留策略：

- 消息结束即清理它的增量事件；工具条目进入终态时清理它之前的中间 `item` 事件；Thread 归档后，早于物化条目的事件可整体压缩。因此 `seq` 严格递增但允许有空洞，客户端按「条目 id upsert」折叠，不依赖 `seq` 连续。
- 一轮结束后 Thread 状态为 `completed`（正常结束）、`cancelled` 或 `failed`；`idle` 只用于从未运行过的 Thread。
- 「无工作区」对话照搬 T3 Code 的 Scratch 项目，而不是把 `project_id` 改成可选：那样要改动协议与 Daemon 里所有按项目取工作目录的路径，而一个内置项目让排序、归档、审批、编排与断线重连全部原样复用。`project.ensure_scratch` 懒创建并幂等返回这一行（根目录 `<S1_HOME>/scratch`，位于 Git 检出内时照 T3 拒绝，否则子目录会被当成外层仓库的一部分；错误码 `scratch_inside_checkout` 带外层仓库路径，客户端提示移走误建的 `.git` 或把 `S1_HOME` 设到仓库之外，并撤回「无工作区」选择）。每个对话在创建时得到自己的子目录 `<日期>-<首条消息前五个词>-<thread id 尾部>`，记为 `worktree_path`，运行时本就优先用它作工作目录；它从不是 Git 仓库，所以没有分支与 `git_status`，工作台的 Git 视图按「非仓库」降级。对这一行的工作树、分支请求一律降级为该对话的文件夹，委派子任务共用父对话的文件夹；它不能重命名或移除，MCP 的项目列表照常列出并标出 `kind`。
- 置顶由 `thread.update` 的 `pinned` 设置或清除，只改置顶不动 `updated_at`，归档不清除置顶。
- 手动移入「已完成」时，客户端通过 `thread.update` 写入 `settled`，与 `MCP` 的 `settle` 共用 `engine/settle.rs` 的阻塞条件与状态变换。被阻塞时返回 `settle_blocked` 和类型化的 `reason`，文案由客户端给出。手动整理会结束线程的全部拉取请求监听。`Agent` 整理本线程后又在同一轮开始的监听优先，这次整理作废。任何新消息入队都会清除整理状态，置顶一个已完成的线程也会把它放回。
- 自动完成由对话所属机器的 `Daemon` 执行，与手动完成共用阻塞检查和状态变换，保留原有更新时间。启动、规则变更、事件落后和定期检查都会重新读取候选对话。闲置时间从最后一次用户发送、轮次结束或稍后提醒唤醒算起。合并依据是 `GitHub` 的合并时间，补关联的历史 `PR` 和新消息之前的合并不触发。仍有打开的关联项时只检查闲置时间。自动完成跳过置顶、手动放回、仍在监听 `PR` 或终端有前台进程的对话。写入前在同一事务内复核对话、队列、审批、轮次和委派状态，避免覆盖并发操作。
- `input_tokens` / `output_tokens` 是整轮累计；`context_tokens` 是这一轮最后一次模型请求时上下文里的 token 数，`context_window` 是模型的上下文上限，Agent 报告了才有。
- 输出速度由驱动按每次模型请求上报 `DriverEvent::Generated`：只计模型从开始输出到停止输出的时间，不含首字等待和工具执行，token 数与时长成对。Daemon 累加到当前轮次，写入 `stream_ms` 与 `stream_tokens` 并发布 `turn_progress`，因此轮次进行中和重连后都有值。Codex 没有请求边界，取两次用量通知之间首末输出信号的间隔；ACP 只有整轮用量，因此只测没有调用工具的轮次。量不出的请求不计入，不估算。
- 设置页的用量摘要（`usage.summary`）与对话上下文分开：它读各 Agent 的原生会话记录，因此包含 s1code 之外的用量；缺少原生读取器的 Agent 只贡献 s1code 记录的轮次。扫描在后台线程增量进行。
- 上下文明细是另一条通路：驱动上报 `ContextReport`，Daemon 只存每个线程最新的一份，经线程摘要的 `context_updated_at` 广播变化，客户端看到时间戳变化再用 `thread.context` 取全量。明细只用类型化的 `ContextKind` 与数字；它是界面上唯一的上下文来源，轮次里的 `context_tokens` 只作记录。不知道窗口大小时 `window` 为 0，界面只显示数量。换 Agent、清空上下文、恢复会话失败和回退之后都要清空。

---

## 12. 重启与崩溃恢复

Windows 会话的 Agent 进程在恢复执行前加入启用 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 的 Job Object。会话退出或 Daemon 崩溃关闭句柄时，系统会结束 Job 中的进程，包括在父进程退出后仍存活的后代。Unix 的 Claude Code 通过看护脚本在 Daemon 退出后结束整个进程组。Daemon 启动时对账：

| 重启前的状态 | 处理 |
| :--- | :--- |
| `running` 的 Thread | 标记 `interrupted`，追加一条系统事件，未结束的条目标为已取消；下次启动轮次时用保存的会话 id 恢复（Claude `--resume`，Codex `thread/resume`） |
| 提供方的后台工作随重启丢失 | 原会话中，仍在运行的轮次或结束后仍在等结果的轮次可自动继续一次。原生子任务和后台任务默认等待，命令和监视器只在明确等待时触发。其余工作随下次消息提示。续跑资格与新轮次一起提交，提示则等轮次成功结束才算送达 |
| `running` 或 `queued` 的委派 | 照 T3 的恢复逻辑：子线程的会话按原生 id 恢复；已终态但未送达的结果在启动时投递唤醒（ORCHESTRATION.md §5.2） |
| 正在跟进云端 Agent 的 Thread | 不中断。云端任务不受本机重启影响，Daemon 启动后在同一轮里重新接入，从已显示的位置继续，对应的委派保持运行 |
| `pending` 的权限请求 | 标记 `expired`，界面明确提示 |
| 队列中的消息 | 保留，Thread 恢复可用后继续发送 |

主动重启走 `daemon.restart`：由服务 launcher 或以 `serve --supervised` 启动的 Daemon 才接受，否则回 `restart_unsupported`，`daemon.info` 的 `restart_unavailable` 同样给出这个错误码，设置页据此禁用按钮并说明原因。接受后 Daemon 先回复，再关闭所有连接，以退出码 `75` 结束；Web 预览的看护进程（`scripts/web-daemon.mjs`）见到 `75` 就重新拉起，macOS 客户端在重连时自己重新拉起 Daemon（`crates/s1-client-core/src/net/launch.rs` 以 `--supervised` 启动）。旧进程收尾期间仍持有数据目录锁，`--supervised` 的新进程最多等 15 秒接手，不再因抢锁失败退出。客户端重连后重取 `daemon.info`。

关闭「在这台电脑上运行智能体」走 `daemon.stop`：同样先回复，再取消运行中的轮次、关闭终端、远程监听器和 Connect 隧道，以退出码 `0` 结束，看护进程和客户端都不会重新拉起；客户端在发请求前先停止本机连接的重连。作为服务运行的 Daemon 回 `stop_unsupported`，`daemon.info` 的 `stop_unavailable` 给出同一个错误码，客户端保留服务、照常关闭本地环境。

通过 `service install` 安装的 `systemd` 或 `launchd` 服务启动固定的 launcher。已有服务重跑安装命令后切换到这条路径。launcher 持有独占锁，只有它写入 `runtime/service-state.json`。Daemon 按指定版本下载 GitHub Release 归档，验证已签名的 `SHA256SUMS`，再启动候选二进制以只读方式核对数据库和 launcher 协议。预检成功才原子发布 `runtime/versions/<version>/`。单独暂存只走到这一步。

更新时，launcher 经私有 IPC 接受请求并持久化待更新记录，然后停止旧子进程。它为当前更新 ID 拍摄 SQLite 主文件、WAL 和 SHM 的快照。候选子进程取得数据库独占锁并等到 launcher 确认后才打开数据库，防止 launcher 已退出的候选进程写入恢复后的库。候选子进程做好迁移并绑定监听器后发送 `prepared`，在收到 `committed` 前暂停接收请求和运行后台任务。试运行失败、超时或 launcher 在提交前中断时，launcher 在拉起原版本前恢复快照。快照覆盖 SQLite，数据目录中的其他文件继续由各自的机制管理。Connect 保留已登记的隧道和本地源端口。客户端用更新 ID 与重连时 `hello.update_outcome` 对账。

launcher 在启动恢复、提交确认和回滚落盘后，持锁清理旧 runtime 与已结束更新的数据库快照。它保留当前版本、上一个成功提交前的版本、状态或 launcher 引用的版本，以及运行中的二进制所在目录。完成或暂存不足一小时的目录留待以后清理。有待处理更新时暂停清理。待删除目录先原子重命名，下次启动可继续清理中断后留下的目录。`Linux` 在清理期间持有二进制的只写描述符，借助内核的可执行文件互斥保护当前进程命名空间以外的使用者。`macOS` 在重命名后复核进程引用，发现占用时还原本次移动的目录。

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

`s1-native` 是一个 nshm 模块，对 TSX 暴露状态与动作两类接口（具体导出函数见 `app/ext/s1-native/src/client.rs`）。桥接用的原语是 `#[module]` 函数（同步或返回 Promise）与 `Callback<T>` 参数，状态读取采用「同步快照 + 变更监听」：

- **环境与列表状态**：启动时取一次快照，之后由 Rust 在变更时推送（环境、工作区、Thread 摘要、Agent、待审批、设置等），每个订阅返回 `Stop` 句柄并随 owner 自动释放。`Thread` 摘要按环境订阅。普通更新只推送变化行，`TSX` 按更新时间降序、同一时间按线程 ID 升序归并，保留其余行的对象引用。收到完整快照时整份替换该环境的列表。平时和增量重连都按对话标识发送变化行和删除项。对话移入、移出或移除共享工作树时，旧、新工作树下的关联行一并更新成员数。
- **对话按批次更新**。主对话与侧聊分别订阅所选 `Thread`。首次打开或整页恢复时，`Rust` 推送排列条目所需的字段。平时只发连续插入的区间、待发消息所在的尾部或发生变化的条目，无法合并为一个区间时重发排列。轮次摘要从最早发生变化的位置开始替换。只有文字追加时只传片段，排版不变的轮次复用已有行。正文和工具详情按需从本机 `Rust` 状态读取，界面只缓存近期读取的条目。读取结果带有序号，防止已读到的文字在回调抵达时再次追加。
- 第一个条目或 `Git` 进度监听触发向 `Daemon` 订阅，最后一个停止时退订。再次打开时带上已知 `seq` 补齐缺失事件。上翻优先展开内存里已有的历史，耗尽后再请求上一页。原生端写盘时共享条目快照，后续修改按需复制。删除缓存以环境流实际接受的删除项为准，迟到的旧事件不会清掉已恢复的对话。
- **动作**：改变状态的动作在 TSX 侧都是 Promise，以 `{ ok, code, id }` 报告结果，失败只给错误码，不返回自然语言错误句。`code` 的类型是 `s1-native` 的 `FailureCode`（`PropEnum`，TSX 里是字符串联合）：协议的 `ErrorCode` 经穷举的 `From` 映射进来，界面用 `Record<FailureCode, …>` 为每个码选文案，新增码时 Rust 编译与 `nsh check` 都会要求补齐两端。视图字段与动作参数里的状态、类别、动作与权限档位也用同样的 `PropEnum`（多数由 `codes.rs` 从协议枚举生成，双向穷举映射），TSX 不经手协议字符串，未知值在桥接边界就被拒绝。线程状态由 `s1-client-core` 统一给出：已知轮次全部结束而环境流的状态更新未到时，按最后一轮的结束原因给出落定状态，界面不自行推断。`revealPath` 这类本机系统操作也返回 Promise，结果是是否成功，`pickFolder`、`daemonInfo` 这类查询返回值或空。

TSX 类型声明由 NSH 从 Rust 签名自动生成，不手写。`app/src/store/` 把快照与推送镜像成 TSX signal，对 `features` 只导出读取函数与动作。NSH 0.8 起 `#[module]` 函数可以直接返回 `Signal` 或 `Memo`、TSX 得到受跟踪的 `Accessor`；这套桥接是在 0.7.2 上定型的，尚未迁移。迁移要让 `s1-native` 为每份状态持有 NSH 信号，并重新核对订阅的释放与重连补齐，是单独的一项工作，届时 TSX 侧只改 `src/store`。

查询结果的寿命可以长于面板。`s1-client-core` 分别计算最近使用时间和最后一次成功读取时间。前者控制内存回收，后者决定重开时是否需要核对。`s1-native` 按查询合并进行中的读取，清除缓存时也撤销旧请求写回缓存的资格。审阅页与线程面板需要不同的授权校验，读取键必须区分项目和线程。写入和手动刷新会重新核对相关结果。重建环境快照或更换账号时，清理相应环境的读取结果和跨环境的汇总视图，保留其他环境的单项缓存与分页位置。文件可能被外部编辑器修改，所以重新打开工作区文本时先显示旧值，同时重新读取。工作区外的路径不缓存正文。`html_render` 附件按不可变内容处理，仅在所有分块读取成功后复用。聊天图片按环境、线程和来源隔离，草稿与已发送消息分别核验附件。工具输出还区分条目版本和图片序号，工作区图片区分检出和路径并在过期后复核。缩略图和大图共享同一读取结果，临时断线保留已经显示的图片，明确读取失败不复用旧内容。上述查询缓存不落盘。

工作区文件、图片、目录、拉取请求和议题详情可以使用 `if_none_match`。服务端照常授权并读取，按本次结果计算 `SHA-256` 摘要。拉取请求面板忽略本次查询时间 `synced_at`，权限、检查结果和补丁仍参与校验。相同内容只回传 `not_modified` 和摘要，客户端只复用发出请求时持有的同一份结果。错配、读取失败和权限拒绝不能被解释为内容未变。旧主机仍可直接返回正文。

草稿通过同一份 `NSH Storage` 快照跨启动恢复。每个存储键按顺序写入，写入期间积压的变更只保存最后一份快照。`s1-client-core` 按键解码，保留无法识别的单条记录，让其他草稿仍能保存。桥接区分完整恢复、部分恢复和读取失败。整份快照无法读取时，客户端保留内存内容并暂停写回，避免用空集合覆盖原数据。写入失败时报告错误，下次编辑仍可保存。

### 13.3 线程模型

- 自有线程不能写 `Signal`，也不能持有 `Callback`：`Callback` 含 `Rc`，编译期就拒绝；`Signal<T>` 实现了 `Send`，能编译，但在自有线程上 `set()` 会运行时 panic（`no reactive runtime`）。这一条编译器拦不住，列入评审清单，并由测试覆盖。
- 网络 I/O 跑在引擎自带的 tokio 线程（`background`）或自有线程上，数据经跨线程通道交给引擎线程上的 `spawn` 任务，由它更新状态并 `post` 给 TSX。Spike A 实测通道一跳平均 0.02–0.05 ms，60 批/秒下宿主保持 56–61 fps。
- 不做定时的 16 ms 合并：引擎线程上的任务每次醒来先把通道里积压的更新全部取出，合并成一个 `FrameChange` 再推送。同一条目在一批里只追加文字时推合并后的片段，有其他变化时推整条。
- 连接会话跑在独立线程的单线程 tokio 运行时上（`enable_all`），不依赖 NSH 自带运行时的驱动配置；它把响应与事件按到达顺序处理，订阅的快照一定先于该 Thread 的后续事件交给引擎线程。
- 会直接或间接调用 `spawn` 的同步模块函数须接收 `&mut ModuleCx`。这样 `NSH` 会把调用排入引擎队列，在响应式运行时内按顺序执行。返回 `()` 的函数在 `TSX` 侧仍返回 `void`，有返回值的函数返回 `Promise`。

### 13.4 开发场景

开发环境启动独立的 `s1-daemon` 和 Git 沙盒。Fake 通过正常的模型探测接口列出场景；新对话与已有对话都使用同一模型选择器。消息、工具事件、审批和历史数据走正常的协议与状态归约路径。

### 13.5 开发内环

- Web 目标迭代最快，但它是 NSH 里与原生差异最大的目标（布局由 Taffy 计算后绝对定位、文字由浏览器度量、原生组件为空），日常开发停在 Web；只有窗口、焦点、快捷键、输入法与打包相关改动才做原生核对。命令见 [DEV-WORKFLOW.md](./DEV-WORKFLOW.md)。
- 浏览器端的 Rust 编译为单线程 wasm。远程会话复用原生端的配对、选路、退避和帧同步逻辑，通过 NSH 提供的 HTTP、WebSocket 和计时器访问浏览器。Web 开发环境的本机入口继续走 §6.1 的开发用 WebSocket。
- `NSH 0.10.1` 的编辑器滚动会改变选区矩形。原生辅助功能需要这些坐标，`Web` 的无障碍属性只编码数值与正文。项目的 `Web` 构建保留引擎中的选区，但仅在浏览器可见的属性改变时才重发正文。源码和差异视图沿用框架的逐行回收模式，避免一次替换整屏造成长帧。若展开文件和跳转到文件头发生在同一帧，显式跳转会在布局前解除原先的贴底状态，避免新增内容的高度被加到跳转目标上。构建方式见 [开发手册](./DEVELOPMENT.md)。
- 客户端的 wasm 依赖图里不能出现 `wasm-bindgen`，否则 NSH 要求装同版本的 `wasm-bindgen-cli`。`s1-protocol` 的 id 生成（`ulid` 在 wasm 上会带入 `web-time` → `wasm-bindgen`）因此放在默认 feature `ids` 后面，客户端侧以 `default-features = false` 引用。

### 13.6 自建组件层

`nsh/base` 只提供行为，外观由应用自己给，这也是 NSH 设计指南的要求。组件约定、令牌与图标规则见 [FRONTEND.md](./FRONTEND.md) §7、§8。

### 13.7 国际化

- 文案在 `app/locales/app.yml`（rust-i18n 格式，每个键同时列出 `en` 与 `zh-CN`），用 `nsh/i18n` 的 `t(key, params)` 取用。`t` 是响应式的，必须在显示处调用，不能提前存进常量。
- 默认语言：跟随系统，取系统语言列表里第一个中文或英文，都没有时用英文，再异步读保存的选择覆盖。不能直接用 `setLocale(null)`：`macOS` 报的是 `zh-Hans-CN`，NSH 只会逐段截短去匹配，匹配不到 `zh-CN`。测试用 `storage: { locale: "zh-CN" }` 预置语言，用 `localeSettings` 模拟系统语言。
- 回退：键在当前语言缺失时回退到 `en`；`en` 也没有时界面显示 `<语言>.<键>`，缺口一眼可见。
- NSH 没有 `Intl.PluralRules`：需要区分数量的键拆成 `.one` 与 `.other`。时长与相对时间是本项目自己的紧凑写法（如 `4m`），由 `app/src/i18n` 用文案键拼出，不用 `Intl.RelativeTimeFormat` 的完整句式；数字与日期用 `Intl`。
- 来自 Rust 与 Daemon 的一切面向用户的信息都是代码加参数，翻译只发生在 TSX。

### 13.8 系统集成

| 能力 | 做法 |
| :--- | :--- |
| `s1code://` 与 `s1code://open` | 由 `NSH` 转交冷启动和运行中链接，`reopen` 恢复并聚焦主窗口。普通唤起不触发配对 |
| `s1code://pair` 链接 | `nsh.json` 声明应用协议，冷启动和运行时打开事件进入配对预览 |
| 审批通知 | 窗口不在前台时，新出现的审批用 `Notifications.show` 发系统通知（id 为 `approval:<requestId>`），审批消失时收回；点通知打开窗口并跳到对应 Thread |
| 关窗与退出 | `Windows` 和 `macOS` 关窗后保留客户端，从系统托盘或 `Dock` 重新打开。普通退出不中断任务，`Daemon` 是否留下见下一行。「完全退出」在 `Windows` 托盘菜单和 `macOS` 应用菜单里，`⌘Q` 是普通退出 |
| 完全退出 | 每次本机上线时重新读取 `Daemon` 的停止权限，未知时禁用。确认前关窗即取消，重连后旧确认失效。确认后先中断本机启动等待与重连，再请求 `daemon.stop`，收到确认才退出。失败恢复本机连接。保留本地环境开关，下次启动仍连接本机。独立后台服务、远程环境和 `Web` 不提供此操作 |
| 退出后的 `Daemon` | 客户端以 `serve --supervised --app <应用程序路径>` 启动本机 `Daemon`。最后一个本机连接断开后，`Daemon` 连续两次检查都不再被需要时，按 `daemon.stop` 的流程退出。以下任一情况算被需要：有运行中或等待回应的对话、排队消息、后台任务、`PR` 监视或等待合并、工作树准备、克隆、智能体安装或更新，终端里有程序在运行（`Windows` 无法区分空闲终端，未关闭就算），或其他设备可以连接（`S1 Connect`、局域网访问、`Tailscale Serve`、有效的配对设备或配对码）。取舍见 §15 |
| 卸载 | 同一处检查发现应用程序路径连续两次不存在时视为已卸载，有任务也停止。应用更新在同一路径上瞬间替换文件，不会触发。盯应用而不是 `Daemon` 自己，是因为 `Windows` 删不掉正在运行的 `s1-daemon.exe`。`Windows` 卸载器会先运行 `s1-daemon stop`，等它退出再删文件。通过 `service install` 或 `connect` 安装的后台服务是用户单独装的，不随应用退出或卸载，用 `s1-daemon service uninstall` 移除 |
| 本机重连 | 只有套接字或管道不存在、拒绝连接时才尝试启动。客户端通过数据目录里的 `client-launch.lock` 串行启动，并检查 `Daemon` 和服务启动器的持锁状态。锁文件存在不等于正在运行。已有进程占用时继续重连，手动重连仅提前下一次连接尝试 |
| 单实例 | `nsh.json` 声明 `singleInstance` 与 `schemes`。`nsh package` 把两者写进 `Windows` 包的 `nsh/app.json`，宿主在启动应用前读取它，并把 `schemes` 注册到当前用户，让重复启动和登录回调都转交给运行中的实例；demo 包去掉 `schemes`，不抢正式版的链接，也因此不打 MSIX（清单会直接声明协议）。`macOS` 由系统转交链接 |
| 隐藏标题栏 | 左栏顶部留出窗口控制按钮的位置 |

---

## 14. 风险与应对

| 风险 | 影响 | 应对 |
| :--- | :--- | :--- |
| NSH 很新（v0.10） | 桥接、虚拟列表、输入法、Diff 等可能有未知问题；小版本之间会改行为 | 版本钉死，升级时跑全量无头测试并复核本项目绕开的限制；状态全在 Rust，视图层可整体更换；备选依次为 NSH 纯 Rust 模板、GPUI |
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
| 登录 shell 里的 API key | 只读 `PATH` 等变量，从 Dock 打开时看不到 `.zshrc` 里的 key | 一并读取，`Claude Code` 按用户在终端批准过的选择决定是否使用。欢迎页与账号页可直接填 key | 开发者于 2026-12-25 确认：平时用 API key 的人装好就能用，不再被要求登录 |
| 左栏对话悬停 | 标题截断，工作区、环境、分支、检出目录和模型逐项换行 | 前两行固定，长标题在原位滚动，分支和工作区改动并排显示；关联项与运行中的子对话列在分隔线下。卡片和 T3 一样随指针逐行即时切换，但滚动时不收起，继续跟随指针下的行 | 2026-12-17 确认，关联项列表于 2026-12-21 加入。滚动跟随是开发者于 2026-12-21 按 T3 的逐行切换要求的，T3 滚动时会收起。快速浏览多条对话时，固定摘要高度可减少遮挡，优先保留分支末尾和改动数量。见[前端规格](./FRONTEND.md) |
| 左栏对话行标记 | 行尾可同时出现 PR、议题等徽标，PR 与议题徽标各有自己的悬停卡，卡片末尾附 PR 小列表 | 行尾只留一个标记，按 PR、议题、云标的顺序取；多个 PR 只显示一个图标、不带数字；运行中的子对话数不上行。标记只响应点击，关联项与子对话数都列在对话行唯一的悬停摘要里 | 开发者于 2026-12-21 确认。多个徽标和多张悬停卡在同一行上互相遮挡、来回跳动，标记数量变化也会让各行错列。见[前端规格](./FRONTEND.md) |
| 左栏「展示更多」 | 每个工作区先显示 6 条，「Show N more」一次展开全部，再显示「Show less」 | 先显示 7 条，第一次点击再显示 7 条并改为「展开全部 (N)」加右侧「收起」；余下不超过 10 条时一次全部展开 | 开发者于 2026-12-21 确认。对话很多的工作区一次展开会把其他工作区推出视野 |
| 对话工具与结果 | 工作分组、整窗媒体弹层与回复引用 | 轮次可带简短改动摘要，组头随展开状态切换信息。同名路径补足目录。结果操作随悬停出现，放大只覆盖来源对话栏，点击主体外或右上角关闭。引用按结果类型配图标，文字蓝色、悬停才着底。点击按来源条目、格式与片段定位，引用时的内容可从菜单查看。图片走附件通道 | 2026-12-16 确认。便于并排核对文件，避免重复展示同一步，后续输出不会改写已引用内容 |
| 客户端动效 | 左栏线程行始终显示手形，列表增删带位移和淡出，普通折叠可改变高度 | 线程行与其他控件都用箭头，只有链接显示手形。按下不改底色，按钮类控件整体缩到 0.97。左栏小分组只裁切高度，设置、工作台和对话内直接开合。删除和补位同帧开始。远距离对话跳转只平滑接近目标的一段 | 开发者于 2026-12-16 确认共用交互规则，避免等待动画、长途滑动和正文反复换行。2026-12-20 选定按 macOS HIG 处理指针，按下只缩放。具体边界见 [前端规格](./FRONTEND.md) |
| 已展开的对话历史 | 最后一个读者离开后保留 5 分钟恢复快照，之后回到有界窗口，展开过的历史不写入缓存 | 本次运行内一直保留已加载和已展开的更早消息，重新打开对话不再折回最近窗口；原生客户端把空闲对话连同已展开的历史写入 `<S1_HOME>/cache/threads/<环境>/`，单个对话超过 4 MiB 时从最早的整轮开始裁掉，每个环境合计不超过 64 MiB；Web 只用于开发，不写磁盘缓存 | 开发者于 2026-12-18 要求加载过的历史一直保留，切回对话和重启后都不必再次加载 |
| 弱网下的输出和恢复 | `T3 Code` 默认成段显示，环境按快照序号追平 | 正文首段立即显示，后续连续追加。环境按当前授权快照的内容摘要复用线程组，置顶和配置各用独立的修订号 | 2026-12-15 确认连续输出与远程交互方案。环境序号无法证明摘要新旧，主机重启也会重置序号 |
| 后台 `Bash` 输出 | `Claude` 只对前台命令跟读任务文件，工具返回后停止 | 后台命令也保留跟读，直到任务结束或用户停止 | 后台工作详情需要在回合结束后显示新输出 |
| `Connect` 应用登录 | Web 与桌面外壳使用 `Clerk` 会话模板，CLI 浏览器授权经托管页转到 `Clerk` | 原生应用直接打开 `Clerk /oauth/authorize`，使用 `PKCE` 和回环回调。`macOS` 和 `Windows` 按窗口前后顺序选最近的已知浏览器，无法识别时交给系统。仅在凭据保存成功后通过 `s1code://open` 唤起应用，链接不携带凭据。Web 客户端保留设备授权 | 两端共用 Rust 账号生命周期，浏览器签名和存储沿用宿主适配器 |
| `Connect` 托管隧道上限 | 每账户默认 3 条，`T3 Chat` 付费档提高到 10 或 100，可按用户单独覆盖 | 每账户默认 10 条，保留按用户覆盖，无付费档 | s1code 没有订阅体系，开发者拍板默认给 10 条 |
| 环境连接图 | 展示环境间的链接，使用中继发现状态 | 展示本应用到本机及保存环境的路由。待添加机器在页面打开或账号列表刷新时通过 `checkConnectEnvironment` 检查中继状态 | 客户端快照提供已保存路由的状态。s1code 的账号列表没有中继在线字段，也没有环境间链接功能 |
| 本机配对管理 | CLI 发现活动实例后访问数据库 | CLI 经 Unix 套接字向当前 Daemon 申请配对码、列举或撤销设备 | 本机权限与运行实例在同一处校验 |
| 客户端凭据存放 | 桌面安全存储与浏览器 `IndexedDB` | 原生用权限为 `0600` 的文件，Web 通过宿主适配器访问 `IndexedDB` | 两端由 Rust 管理凭据，沿用 NSH 的无绑定生成器构建流程 |
| Codex 默认模式提问 | `request_user_input` 只在 Plan 模式提供，默认模式让模型用正文提问 | 打开 `features.default_mode_request_user_input`，默认模式的异步提问也弹出提问卡片 | 开发者于 2026-12-20 确认，避免默认模式把选项写成正文列表 |
| OpenCode 无法显示的提问表单 | 无法转成提问的表单让本轮失败 | 带说明取消表单（`DELETE …/form/{id}?message=`），工具收到说明后本轮继续 | 开发者于 2026-12-21 确认，一个表单显示不了不该让整轮作废 |
| `git` 进程出口 | 约定走 `VcsProcess` | lint 强制单一出口 | 机械保证环境策略不被绕过 |
| GitHub App 会话 | 登录保存在设置，退出时清除设置里的会话 | 会话只驻留 Daemon 内存，通过 `sourceControl.signOut` 清除 | 遵守 r11 M7 的凭证驻留约定 |
| 发布 GitHub 仓库 | 使用常规 Forge 凭证优先级 | 使用个人凭据 | `s1code-app` 没有创建仓库所需的管理权限 |
| GitHub Actions 日志 | HTTP 客户端下载重定向后的作业日志 | `ci_logs` 校验并单独发起一次匿名下载 | 限定凭证与短时签名地址的使用范围 |
| GitHub 原生栈变基 | 将 Forge 凭证放入 Git 子进程的请求头 | 用项目配置的同仓库远端和 Git 认证，在临时 Git 仓库中逐层变基并使用带预期 SHA 的 lease 推送 | 遵守 r11 M7 的 Forge 凭证驻留约定，保留工作区和并行提交 |
| 检查点暂存失败 | `--ignore-errors` | 只排除未提交的嵌套仓库重试一次 | 不发布缺文件的快照 |
| 线程提交图 | 无 | 工作台显示线程的提交关系与历史文件差异 | 开发者于 2026-12-08 确认 |
| 右侧工作台面板（Diff、提交图、关联项、PR） | Diff 工具栏直接露出视图开关，点文件名打开文件；PR 分摘要、时间线等分页，确认时换成更短的确认文案，刷新期间写操作不可用 | 视图选项收进一个菜单，小改动默认展开，并排只在 720 px 以上，点文件头任意处收起或展开。PR 照 Cursor 只分「摘要」和「更改」：审查、检查、标签是一张卡片里的三行，点一行原地展开；描述、导览、栈和活动在同一个滚动区。合并固定在右上角，不能合并时置灰，悬停写明原因。「更改」与 Diff 面板共用同一套文件列表。会换文案的按钮按最宽的文案定宽。刷新不禁用按钮、不清空内容、不插入行，失败时在刷新按钮旁标出数据时间。读请求在客户端 45 秒超时 | 开发者于 2026-12-21 批准右侧面板重设计，2026-12-22 批准 PR 面板改为 Cursor 的两页结构 |
| PR 面板的读取节奏 | 面板可见时按固定间隔重读 | 只在检查未结束或合并状态未知时重读详情：前 1 分钟每 15 秒，5 分钟内每 30 秒，之后每分钟；窗口失焦或 6 分钟没有操作就停。活动只在提交、更新时间、评论数或检查结论变化时重读，差异只在提交变化时重读。写操作后最多核对 4 次 | 开发者于 2026-12-22 要求页面不要一直请求 |
| 等检查通过后再合并 | 只启用托管平台自己的自动合并 | 仓库允许时同样交给 `GitHub`；不允许时由本机 `Daemon` 等检查和评审通过后合并，有新提交就取消 | 很多仓库没有打开自动合并。开发者于 2026-12-22 批准 |
| 就 PR 或议题对话 | 把问题写进主对话的输入框 | PR 与议题面板右下角有独立的浮动小面板，收起后是一个圆形按钮，外观与主对话相同。从对话里打开时是该对话的侧聊，从「审阅」打开时在该工作区新建对话。首条消息自动带上链接，每个 PR 或议题记住自己的对话 | 开发者于 2026-12-22 提出 |
| PR 合并后的分支 | 只看有没有打开的 PR，压缩合并后仍提示创建 PR | 当前提交已包含在合并的 PR 里时显示「已合并」，不提示推送或创建 PR；有新改动或新提交时恢复 | 压缩合并后分支相对默认分支永远领先，按领先数判断会一直提示。开发者于 2026-12-23 指出 |
| 分离 HEAD 上提交 | 允许 | 要求先检出分支 | 避免产生会被 `gc` 回收的提交 |
| MCP 推送钩子审批 | 客户端无法询问时跳过钩子并推送 | 需要审批且客户端无法询问时中止推送，返回 `push_hook_approval_unavailable` | 开发者于 2026-12-07 决定 |
| Worktree 管理 | 只有清理规则 | 另有设置内管理列表、逐个与批量移除、存储概览 | 开发者要求看得见、管得了 |
| 构建缓存与存储预算 | 无 | 保留 worktree 的同时清理构建产物；按预算与低磁盘提醒主动回收 | 重复构建产物是磁盘占用的主因 |
| 操作反馈 | 成功、失败与可撤销操作都在右上角弹全局提示条，可堆叠 | 失败显示在被按下的控件、确认框页脚或所在行，成功在原处体现。只有屏幕上看不出结果的操作才用标题栏下方的一行提示：菜单与快捷键复制、没有落点的失败、撤销（标为完成、丢弃草稿、移除待发消息、取消关联），以及后台失败的兜底；同时只显示一条 | 开发者于 2026-12-19 去掉提示条，认为它有损界面的安静感；2026-12-22 决定以更窄的范围加回，避免操作后没有反应、误删无法撤销和后台失败无从发现 |
| 追问原生子 Agent | 子线程只读，要改它的工作只能给父线程发消息 | 子线程可以追问，由新会话带着它的历史继续，结束后结果唤醒父线程 | `Claude` 停止子 Agent 后不能再续接，只读会让停掉的工作无法恢复（待开发者确认） |
| 主机压力提示 | 左栏底部提示条，列出最占资源的 Agent 并可强制停止，对话行带警告图标，线程详情有 `Machine load`；macOS 内存门槛按应用及其子进程统计 | 设置按钮右侧的警告图标，悬停显示标题和一句说明，点击只给三种隐藏方式；不做 Agent 归因、强制停止、对话行图标与详情面板；macOS 内存门槛按 Daemon 进程树统计 | 开发者于 2026-12-14 决定，详情与归因以后另行设计；判定阈值、回差与问题段照搬 T3 |
| 插话与自动压缩后的收起 | 每次插话把一轮切成几段，各有自己的收起行；最后一条压缩分隔线始终显示 | 一轮只有一个 `Worked for`，收起整轮的过程和压缩分隔线，插话气泡仍显示 | 开发者于 2026-12-25 要求：插话和 Agent 自动压缩都属于同一次对话，结束后要能一起收起 |
| 停止后的排队消息 | 按停止挂起排队消息，等用户点继续或再发一条消息；有排队消息的对话不能标为完成 | 停止只结束当前一轮，排队消息按顺序继续发出；标为完成或删除对话时一并删掉 | 开发者于 2026-12-24 要求。挂起的消息仍标着「排队中」，看起来像发不出去 |
| 模型与对话交接 | `T3` 将选择变更与后续发送分开处理 | 选择器在本地预览。`message.dispatch` 绑定所选配置和发送时的轮次，去重、校验后才能停止该轮。下一轮开始才写入模型并归属用量。同一 `Agent` 复用会话，跨 `Agent` 按时间顺序带入最近清空后的消息、附件名、改动路径和计划，合计最多 8,000 个字符 | 开发者于 2026-12-17 确认发送才生效。避免试选、延迟发送与重试打断后来的工作 |
| 侧聊命令 | 侧对话支持侧栏和主视图 | 主对话的 `/btw`、`/sidechat` 与 `/side` 共用右侧工作台，来源仅标在侧聊顶部 | 开发者于 2026-12-17 确认沿用右侧面板 |
| 输入框周围的状态 | 整宽横条堆叠在输入框上方；打字时到达的提问在停顿、失焦或发送后展开 | 小按钮与后台任务放在输入框上方的同一行，机器的更新与离线显示在输入框下方的机器图标上，待发消息放进对话。自动重连只改变环境图标，压缩只在所属对话显示。打字时到达的提问只在草稿发出、清空或点击按钮后展开 | 多条横条同时出现时挤占对话，且提问不应在停顿时抢走输入框。开发者于 2026-12-17 确认，2026-12-22 将后台任务移到上方、机器状态并入图标 |
| 消息导航的当前条 | 标记屏幕里最上面的一条用户消息 | 标记屏幕上完整露出的最新一条，停在底部时总是最后一条；点击跳转后保持所点的那条，直到用户滚动 | 一屏放得下两条消息时，标在上面那条与用户关注的最新一条不符。开发者于 2026-12-22 提出 |
| 对话工具条 | 线程详情面板集合各项操作 | 摘要、直达工作台、信息分三组，可原地展开为折叠式完整面板。工作台关着时直接显示，没有开关；并排打开时由对话顶栏的开关控制；最大化或盖住对话时连开关一起隐藏。检出操作在输入区下方，编辑器、目录与环境信息在工具条的「打开方式」 | 开发者于 2026-12-13 确认保留单层小面板和按对话恢复的工作台，同日选定折叠式展开面板，展开与收起用 `rail-expand` / `rail-collapse`，其余沿用现有图标。2026-12-24 定为点其他地方不关闭工具条，右侧栏全屏时才隐藏它，开关只在右侧栏打开且未全屏时出现 |
| 展开面板的操作 | 每个 PR 行带检查子行与行尾操作，多个 PR 用「Show N more」 | 全面板只有一个「下一步」分体行，PR、议题与子任务都是单行，同类超过 4 个以「全部 N 个」进入工作台 | 开发者于 2026-12-18 选定，要求单行、对齐、第一眼知道点哪里 |
| 选区加入侧聊 | 只能加入主对话 | 另有「加入侧聊」与 `⇧⌘S` | 按 Cursor 的入口 |
| Windows Agent 会话回收 | 通过 `taskkill /T /F` 回收进程树 | 通过 Job Object 管理会话内的进程 | 父进程先退出时仍可回收后代 |
| OpenCode 版本 | 支持 1.x 与 2.x | 只支持 2.x 及以上 | 不维护旧 API |
| Grok Build 接入 | 2026-12-01 起经 `Cursor SDK`（Node）驱动，旧的 `grok` ACP 驱动已删除 | 直接驱动本机官方 CLI 的 `grok agent stdio`，行为对照 T3 `b8008aae` 的 ACP 驱动，并接上它没有的计划模式切换、对话回退和 2.x 接口 | 官方文档推荐工具集成走 ACP，SDK 面向脚本与 CI，无法在运行中询问审批。开发者于 2026-12-23 决定与官方推荐一致 |
| 云端 Agent | Grok Build 的文档写明不支持 | `isolation: "cloud"` 把子任务交给 Grok 的云端机器，当作子 Thread 显示，可以插话、停止和追问（§9.4） | 开发者于 2026-12-23 要求云端 Agent 与子任务同样配置和显示，2026-12-24 要求能介入运行 |
| `dsh` 权限 | 不设 `DSH_PERMISSION_MODE` | 按档位设置，换档时空闲重启并恢复会话 | 让「每次询问」名副其实 |
| pi 版本 | 跟随最新 | 保留 0.73.x 兼容 | 本机常见版本 |
| 用户附件上传 | 加入草稿即调 `attachments.createUploadUrl`，再向签名 HTTP 地址整件 `POST`，同时 3 个 | 加入草稿即申请授权，同样并行 3 个，按往返时延自动调整的小块发送并支持续传，令牌放在请求头。本机文件直接写入 Daemon 的暂存路径。旧主机继续用 `base64` 请求 | 整件发送会占满慢速上行。2 Mbit/s、150 ms 往返的实测里，上传期间置顶的 `P95` 从 755 ms 降到 280 ms，总耗时多 3%。开发者于 2026-12-15 把网络方案交给实施方按实测决定 |
| 大块下行内容 | 图片和附件经签名 HTTP 地址下载，其余整条走 WebSocket | 所有大块回复在同一条 WebSocket 内压缩、分片、限流，控制回复可以插队 | 差异、文件、历史和图片共用一条路径，不新增认证与跨域入口，原生与 Web 一致。同样条件下下载期间置顶的 `P95` 从 10.5 s 降到 390 ms。决定方式同上 |
| 建立远程连接 | 依次读取环境描述、申请票据，再新开 WebSocket | 描述与票据同时请求，原生端在票据的连接上升级，握手、快照和对话订阅接连发出 | 往返时延越大收益越大。300 ms 往返下，断线到对话恢复从 3.2 s 降到 1.5 s。决定方式同上 |
| 超限图片 | 客户端压缩到 10 MiB 以内再上传 | 超过 10 MiB 时原样作为普通文件交给 Agent | 不改动用户的原图，Agent 仍可按路径读取 |
| 单个附件上限 | 直连 2 GiB，经中继 50 MiB | 一律 10 GiB；Agent 经 MCP 上传仍是 50 MiB | 上传按小块续传，不整件读入内存，慢速链路只影响耗时。开发者于 2026-12-16 要求大幅提高上限 |
| 给 `agy` 的 PDF 与文本 | 按厂商另发 PDF 链接和内嵌文本 | 与其他 ACP Agent 一样给出路径和提取的正文 | 共用 ACP 层不按厂商分支 |
| Connect 解除关联 | 所有者解除关联时，隧道仍有连接则删除失败，要等连接记录消失后重试 | 所有者解除关联时先断开隧道连接再删除 | 关联已撤销，残留连接都已失效，解除关联一次完成（待开发者确认） |
| 无头主机加入 | 批准后授予请求中的托管隧道与活动发布等能力 | 只授予托管隧道，由现有隧道监督器准备 `cloudflared`；主机仍有待撤销的旧关联时先完成撤销 | s1code 没有活动发布与移动端通知（待开发者确认） |
| 欢迎页 | 分步向导，逐个列出每家 Agent 及其状态，未安装的也在内；含手机配对一栏；Agent 安装失败时回退到托管运行时下载；进入 `/welcome` 路由后由「Start」结束，重启后按已有数据重新判断 | 整页只有一句话（FRONTEND §2），只写本机找到的 Agent，一个都没有时只给能代装的四家；不含手机一栏；安装只用厂商官方脚本，失败时提示去官网安装；任何已有对话都会跳过首次启动，页面一旦出现就记下 `onboarding_started_at`，只有回车或「跳过」才结束，重启后仍回到该页；「跳过」不带项目也不改设置 | 开发者于 2026-12-24 选定一句话方案，并要求不再列出本机没有的 Agent。页面盖在主框架之上，没有路由留住它，途中导入的项目或连上的机器会让数据判断提前转为进入应用，所以改为记下开始时间。没有移动端应用；不维护托管运行时（后两项与开始时间的做法待开发者确认） |
| MCP 项目与环境字段 | 项目带脚本、图标、置顶、归档，可改目录，`defaultModelSelection` 含模型；环境读取带 `backgroundActivity` 与机器负载 | 只暴露 s1code 有功能的字段，逐项清单见 ORCHESTRATION §13.2 | 开发者于 2026-12-14 决定先不补，功能上线时照 T3 补齐 |
| 拉取请求时间线 | `T3` 的 `512367af` 在摘要列出当前检查，时间线没有检查与请求审阅事件 | 活动按时间合并评论、提交、审阅请求与撤销记录，连续的提交合成一行；检查只留一行当前结论，失败后重跑通过会写明 | 需要区分失败和重跑，不能从审阅人名单推断历史；开发者于 2026-12-13 同意在 T3 基础上额外优化，2026-12-22 同意把检查收成一行 |
| 议题关联来源 | `ThreadIssueLink` 区分手动和 `Agent` 关联，议题行不展示来源 | 关联清单中议题与拉取请求共用来源文案，缺少来源的旧记录按手动关联读取 | 便于从同一清单识别是谁关联了议题；开发者于 2026-12-13 同意在 T3 基础上额外优化 |
| 评审导览 | 在临时检出中读取提交，客户端轮询运行状态 | 使用 `GitHub` 差异和评审动态组装上下文，沿用标题的文本生成器，环境事件报告进度 | 按 `M19.8` 的接入要求，直接复用现有读取与文本生成接口，生成无需切换检出 |
| 跨工作区拉取请求与议题 | 支持多个托管平台与跟踪器，左栏左下角两个图标分别打开 PR 与 Issue 页，`Esc` 只离开 PR 页 | 只支持 GitHub。左栏顶部一行「审阅」打开同一页，PR 与 Issue 合在一份列表里，左列表、右详情，不用详情标签条，`Esc` 逐层返回 | 开发者于 2026-12-08 决定只做 GitHub，2026-12-13 决定入口放左栏顶部，左下角只留设置，2026-12-22 决定合并两份列表 |
| 对话框外观与按键 | 居中，有副标题、右上角关闭图标和底部灰条 | 压暗背景，去掉副标题、关闭图标和灰条；单行输入框回车提交，`⌘↵` 执行主操作、`⇧⌘↵` 执行次操作；忙碌时 `Esc` 和遮罩不关闭 | 开发者于 2026-12-08 采用键盘优先的对话框设计 |
| 发布 GitHub 仓库流程 | 提供方、仓库、摘要三步向导，可见性用两张卡片 | 一屏完成，账号显示在页脚，可见性用分段控件；未登录时主按钮改为「设置 GitHub」；成功后关闭对话框并用带「打开」按钮的提示条报告，只有需要手动推送或加远端时才留在对话框 | 同上 |
| 提交对话框 | 文件列表在前，勾选需进入编辑模式 | 提交信息框自动聚焦并排在文件列表之上，复选框常驻 | 同上 |
| 确认框焦点 | 聚焦「取消」 | 普通确认聚焦主按钮；破坏性确认仍聚焦「取消」 | 同上 |
| 关联 PR 与议题对话框 | 底部按钮为「关闭」 | 改叫「完成」，因为关联与取消关联即时生效 | 同上 |
| 新建项目 | 命令面板式流程；空白项目只填名称，建在服务端的项目目录下，位置不可改；添加流程不设附加目录，建好后在设置里管理 | 居中表单，标题旁的机器标签切换机器，三个带图标的来源页签（已有文件夹、克隆仓库、空白项目）。文件夹在各机器上都用应用内选择器，点击一行只进入，按「选择」才选定。空白项目和克隆的位置可改，创建时即可带附加目录 | 开发者于 2026-12-21 选定方案 A。原面板点击文件夹就直接创建，选不到下一层 |
| 附加目录的授予范围 | 授予项目根目录下的线程和任务文件夹 worktree | 只授予在项目根目录运行的线程 | s1code 没有任务文件夹 worktree |
| 项目与机器 | 草稿可在同一仓库组内改用另一台机器上的副本 | 项目属于它所在的机器，新对话页的项目菜单按机器分段。项目自己的设置在设置的项目页，未单独设置的项随机器更新 | 开发者于 2026-12-09 决定，2026-12-22 改为项目页 |
| 跨系统挂载的用量日志 | Windows 原生与 WSL 中指向同一目录的读取可判重 | Daemon 按宿主与文件系统的目录标识判重 | Daemon 目前运行于 macOS 和 Linux，尚无 Windows 原生的跨挂载目录标识（待开发者确认） |
| 左栏仓库组 | 支持按仓库、按仓库内路径或分开，可覆盖每份检出的规则；组上 `+` 直接使用首选检出 | 只按仓库分组；跨机器时组上 `+` 先选机器；项目操作仍按检出区分 | 机器选择按开发者批准的方案 A；分组模式与组级管理设置留待确认（待开发者确认） |
| Git 仓库标识 | 也解析 SSH 主机别名与 Git 传输助手，定期重算项目标识 | 从配置和 Git 解析后的主机远端推导标识；登记、更新、克隆、发布与环境快照触发重算 | 初期沿用已有 Git 进程出口，不运行 SSH 配置探测或新增后台巡检（待开发者确认） |
| 设置页的组合 | 设备差异偏好在设备页，项目与机器信息在不同的设置面板，少用的项收在折叠区块 | 14 页，每页只管一件事；少用的项放进下一级页面；差异偏好、对话宽度与代码字体跟着设备，其余跟着机器；项目只记录与机器不同的值 | 开发者于 2026-12-22 确认：要具体的页面和更少的行，但现在能改的都要有界面 |
| 多个账号 | 同一驱动可建多个实例，列表里彼此并列 | 同一智能体的账号归到一张卡片，各自显示额度与登录；添加账号时自动建立独立目录、登录并命名。不从别的账号继承设置，不自动切换，也不提供「换账号继续」按钮：换账号就是在模型选择器里换模型，历史随交接带过去 | 开发者于 2026-12-22 决定 |
| 工作树自动清理 | 默认关闭，由用户逐条开启 | 默认开启不会丢工作的规则（对话被删除、分支已合并、对话已完成且没有改动、空闲 8 天后清构建缓存），按天数移除的默认从不 | 工作树与构建缓存是磁盘占用的主要来源，开发者于 2026-12-22 随设置方案确认 |
| 已完成的对话 | 左栏底部的 `Settled` 分组对应 `organization.settled`，支持自动整理、整理脚本、快捷键、拖拽和「整理并前进」。归档另有入口和列表。整理时断开空闲的 `Agent` 会话并结束拉取请求监听 | 界面上叫「已完成」，与 `Agent` 的 `settle` 是同一个状态，可以手动标记或在左栏按机器开启合并和闲置规则。用户不能归档，`Agent` 归档的线程并入同一分组，放回时一并取消归档。标为完成不断开 `Agent` 会话 | 开发者于 2026-12-20 决定把归档入口改成 `Done`、只在左栏展示，并直接复用 `settle`。整理脚本、快捷键、拖拽与「整理并前进」留作后续。不支持会话恢复的 `Agent` 断开后会丢上下文，所以保留会话 |
| 设置范围选择 | 范围句放在页面内容顶部，设备页以外每页都显示，单机也显示 | 跟在页标题后，只在有可选项时出现：多台机器时出现机器选择，有项目的项目页出现项目选择；换机器回到「所有项目」 | 开发者于 2026-12-11 要求只在需要的地方显示 |
| 用量页的机器范围 | 多选，默认合并所有环境，只在用量页生效 | 与其他设置页共用单选的目标机器，另加「所有机器」看合计 | 开发者于 2026-12-15 要求与其他设置页一致 |
| 设置的机器默认与项目范围 | 可同时向多台环境写入机器默认，项目组可切换检出 | 机器默认一次只编辑一台机器，项目始终使用所属机器 | 每台机器独立保存默认值，项目归属按开发者于 2026-12-09 的决定（待开发者确认） |
| 机器页 | 环境列表只列保存的远程环境，本机只出现在本地环境开关里，共享是另一页 | 一张连接图列出本机和每台远程机器，下方是所选机器的全部信息：连接方式、谁能连接它、有权访问的设备。添加机器是图上的最后一张卡片 | 开发者于 2026-12-10 采纳方案建议，2026-12-22 合并环境与共享两页 |
| S1 Connect 账号入口 | 设置侧栏底部 | 环境页页首的卡片 | 开发者于 2026-12-08 决定把 S1 Connect 并入环境页，2026-12-10 确认保留 |
| 连接地址的展示 | Network access 描述里给出地址，路由与诊断列出地址 | 主视图不显示地址；地址只在「添加设备」对话框和连接方式的菜单里 | 开发者于 2026-12-10 要求不向用户展示用不上的地址 |
| 关闭本地环境 | 服务是应用的子进程，随应用重启停止 | Daemon 独立于应用运行，关闭前先发 `daemon.stop` 停止应用拉起的 Daemon；以后台服务运行的保留，确认框说明 | s1code 的 Daemon 独立于应用，可能在应用退出后继续运行 |
| 退出应用 | 应用退出就停止后端，任务中断 | 有任务或开着远程访问时 Daemon 留下，做完再退出；否则随应用退出 | 长任务和远程访问不该因关掉应用而中断。没有理由时不留后台进程，`macOS 27` 会把这样的应用继续显示在 `Dock`。开发者于 2026-12-25 确认 |
| Daemon 详情 | 无 | 设置页不显示 PID、路径与 Socket，About 的诊断信息和日志一行保留排障入口 | 开发者于 2026-12-10 采纳方案建议 |
| `html_render` 的预检与外网 | 先用 `html_preview` 在无头 Chromium 里截图并量出各宽度的高度（`heights`），远程 URL 照常加载，页面可请求打开链接、放大图片、转发快捷键 | 不做 `html_preview`，引用里没有 `heights`。内容安全策略禁止一切网络请求。页面可报告高度、悬停和有限的引用文本，不能发起打开链接、放大图片、发送消息或快捷键转发；工具描述与参数说明删去 `html_preview`、手机与 T3 字样 | 开发者 2026-12-11 决定（r14 `M9`、`M20.7`） |
| 密钥卡片 | 待答卡片内联在时间线里，可从 1Password 等密钥服务读取，值存进服务端密钥库 | 待答卡片停靠在输入框上方（与提问、审批同一位置），只支持手动输入，值只在 Daemon 内存里，重启后未交付的 `secretRef` 失效 | 开发者于 2026-12-14 确认 |
| 通用 ACP 的工具暴露 | 按具体 Agent 选择：有的不延迟，有的 `deferred`，有的 `deferred-proxy` | 通用 ACP 一律 `deferred-proxy`；未知的 `s1code-tool-exposure` 取值报错 | 通用 ACP 可以是任意命令，无法按 Agent 区分；开发者于 2026-12-14 确认 |
| `html_render` 的页面注入 | 发布时把主题与桥脚本写进存储的页面 | 存储 Agent 给的页面（只内联本地图片），显示时由客户端在开头加内容安全策略、主题变量与高度脚本 | 主题随外观即时生效，旧页面也拿到同一份安全策略（待开发者确认） |
| 围栏 `mermaid` 渲染器 | `pele` 按图表类型懒加载，链接与图片关闭，`DOMPurify` 清洗后直接插入页面；渲染器载入失败时显示错误与重试 | 内联 `@mermaid-js/tiny` 到沙盒页面（`securityLevel: "strict"`），不支持思维导图、架构图与 KaTeX；渲染或载入失败都回落为代码块；放大打开同一沙盒的大尺寸对话框，而不是图片 | r14 `M9.1` 指定 mermaid 运行库与沙盒；精简版让每个图表少载 2.6 MB（待开发者确认） |
| 版本号与夜间版 | `main` 保持最近发布的版本，夜间版由工作流在它上面加一个补丁号，正式版发布后由发布机器人把版本号提交回 `main` | `main` 提前一步，始终是下一个要发的正式版：发完立刻升补丁号，夜间版直接用 `main` 的版本，正式版推同名标签；夜间版不比最新正式版新时发布失败，OTA 比对原生代码时忽略只改版本号的行 | 开发者于 2026-12-11 决定；沿用现有「标签必须等于 `Cargo.toml` 版本」的发布检查，不需要能直接推 `main` 的发布机器人 |
| 统一更新 | 服务端发布索引可抬高目标版本，批量更新先确认，远端先安装，本机倒计时重启 | 左栏、设置和 `⌘K` 操作同一批更新。以本应用可安装的整包版本为准，尚无整包时只对齐到当前应用。应用和关联环境统一计划，提供方不在其中（见下一行）。需要重启时先准备，等用户明确点击后才提交远端安装，核验重连后最后重启本机。仅在会中断对话时额外确认。准备或安装阶段某台机器失败都不阻断其余项目，本机应用照常安装，失败项留待重试；只有本机应用下载失败会停下整批，已就绪的项目保留 | 开发者于 2026-12-17 确认；安装阶段的失败隔离于 2026-12-19 对齐 T3，准备阶段于 2026-12-23 对齐。避免服务端先于应用升级，也避免用户离开时自动重启。协议不兼容时仍先恢复到当前客户端能连接的版本 |
| 提供方更新的入口与检查 | 提供方并入「全部更新」，左栏胶囊计入提供方；检查只在用户点击时由客户端逐环境发起 | 提供方更新只在设置的 Agents 页：所有机器上已启用的提供方列在同一个「更新」分组，可逐个更新或「全部更新」，直接调用各环境的 `agent.update`，状态取 Daemon 推送。左栏、「关于」和 `⌘K` 不显示也不检查提供方，设置导航的 Agents 一行只带一个数量。版本检查由各 Daemon 在健康检查时完成，客户端的更新检查不再调用 `agent.refresh` | 开发者于 2026-12-21 决定。客户端每小时向所有环境发起整机重新探测并共用一个 90 秒超时，任何一台慢都会在应用更新卡片里报「无法检查提供方更新」；一台机器的提供方问题不应影响应用更新 |
| 提供方更新等待在用的提供方 | 手动更新最多等 5 秒，仍被占用就失败并提示先结束对话 | 相同：`agent.update` 等运行中的对话与探测释放提供方最多 5 秒，超时以 `busy` 失败。同一台机器有提供方正在更新时，统一更新先跳过它的 Daemon | 2026-12-21 对齐 T3。此前无限等待，排队中的更新会挡住这台机器之后的探测、`agent.refresh` 和新对话 |
| 左栏更新入口与结果 | 左栏是带文字的更新胶囊，结果用提示条 | 入口是一个不带文字的小圆形图标按钮，进行中显示转圈，详情、忽略与进度都在悬停打开的可交互卡片里，不设右键菜单；更新成功后在设置图标同一行显示「已更新到 x.y.z · 更新内容 · 关闭」小条，按钮与小条同一时刻只出现一个；失败仍用提示条 | 开发者于 2026-12-19 决定：入口要小、不带文字，成功不用黑色提示条；2026-12-20 去掉右键详情，悬停卡片改为可移入 |
| 关于页的更新入口 | 应用一行检查本应用并顺带刷新提供方 | 同一个按钮检查应用和各机器 Daemon，不刷新提供方，状态与进度在这一行原地显示；标题栏不另设按钮，`⌘K` 只留「检查更新」一条 | 开发者于 2026-12-14 决定只留一个入口，2026-12-21 把提供方移出 |
| 远端桌面应用更新的通道 | 服务端经私有控制通道请求本机桌面应用准备与提交 | 本机应用以所有者会话向随包 Daemon 登记为更新宿主，Daemon 用环境事件转发请求和进度，宿主经 `desktopUpdate.report` 回报 | 复用现有的本机所有者校验、配对权限与重连快照（待开发者确认） |
| 远端桌面应用更新的准备结果 | 准备完成即返回 | `desktopUpdate.prepare` 先返回更新 ID，发起端等「就绪」事件；就绪结果保留 5 分钟，过期时发起端重新准备一次 | 准备可能长达 20 分钟，不占住一次 RPC（待开发者确认） |
| 远端桌面应用更新的范围 | 可随通道切换一起更新 | 只更新到同通道、签名清单里的指定版本；换通道或协议主版本不兼容的那台机器仍需在本机操作 | 开发者于 2026-12-14 决定这一轮不做通道联动（待开发者确认） |
| 对话中的 `HTML` 文件 | 在文件预览中打开 | 原生端在右侧浏览器中按文件打开，地址栏显示路径，`Web` 在文件面板的沙盒中渲染。右键菜单可查看源码 | 开发者于 2026-12-21 确认，便于在对话旁直接查看页面和检查交互，2026-12-22 要求文件与需要服务器的程序分开处理，并允许文件联网 |
| 工作台浏览器 | 桌面端由 `Electron` 加载网页并转发回环流量，部分客户端可接收主机画面 | 原生端用 `NSH WebView` 在本地浏览，远端服务走回环转发。Agent 另用主机上选定的 `Chromium`。Web 端不提供浏览器面板。可以选择在哪台机器上打开 `localhost` | 开发者于 2026-12-19 确认，2026-12-22 要求加入机器选择。滚动、输入和标注无需等待主机，不共享登录状态，不引入嵌入式 `Chromium` |
| 项目管家（M14，待定） | Labs Workflows 做仓库分诊 | 规则巡检加提议卡，不搬 Workflows 引擎 | 开发者尚未拍板 |

