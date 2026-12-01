# s1code 方案审查

> **历史快照（2026-11-30）**：实现前的 v1 评审；其中最初的假设（ACP、3 工具编排、缺失同步组件、未实测 NSH）均已过时——当前架构与命令以 [ARCHITECTURE.md](./ARCHITECTURE.md) 和 [DEVELOPMENT.md](./DEVELOPMENT.md) 为准。
> 审查对象：v1 版的 ARCHITECTURE.md 与 ROADMAP.md　·　日期：2026-11-30
> NSH 相关结论来自官方文档 v0.7.2 与仓库内的技能文档，**未在本机实测**（本机尚未安装 `nsh`）。
> 本文是评审记录。结论已全部写入 v2 定稿，以 [ARCHITECTURE.md](./ARCHITECTURE.md)、[ROADMAP.md](./ROADMAP.md)、[FRONTEND.md](./FRONTEND.md) 为准。

## 决议（2026-11-30）

| 议题 | 决定 | 落在 |
| :--- | :--- | :--- |
| 1.1 纯 Rust 还是 TSX | **TSX + Rust**（NSH mixed）。业务状态全部在 Rust，视图只读 | ARCHITECTURE §1、§13 |
| 1.2 是否 Web 先行 | 用 NSH 的 Web 目标做开发内环，配固定场景数据；macOS 原生每日回归 | ARCHITECTURE §13.5 |
| 组件库 | 不用 `nsh-longbridge`；在 `nsh/base` 之上自建样式层 | ARCHITECTURE §13.6、FRONTEND §8 |
| 国际化 | 默认内置 i18n，默认语言英文，随附简体中文 | ARCHITECTURE §13.7、FRONTEND §9 |
| 工程约定 | 文档与协作用中文；代码不写注释 | ARCHITECTURE §2 |
| P0-1 客户端章节 | 按 NSH 真实 API 重写：工程结构、桥接契约、线程模型 | ARCHITECTURE §5、§13 |
| P0-2 事件流 | 增量合并落盘、物化条目、快照加尾随、历史分页 | ARCHITECTURE §7、§11 |
| P0-3 环境级事件流 | 新增 `env.subscribe` | ARCHITECTURE §7.2 |
| P0-4 权限表述 | 改为「在 Agent 询问的范围内一致」；终端关口；会话放行按范围键 | ARCHITECTURE §10 |
| P0-5 并行写入 | 共享工作区内可写子任务串行；最小 Worktree 提前到 M2 | ARCHITECTURE §8.2、ROADMAP M2 |
| P0-6 崩溃恢复 | 启动对账；新增 `interrupted` 等状态 | ARCHITECTURE §12 |
| P1-1 认证 | 统一 Noise_IK，去掉 Ed25519 | ARCHITECTURE §6.1 |
| P1-2 中继与配对 | 注册握手鉴权；配对码作为预共享密钥并限速 | ARCHITECTURE §6.2、§6.3 |
| P1-3 bridge token | 改走环境变量 | ARCHITECTURE §8.1 |
| P1-4 唤醒语义 | 全部结束或首个失败才唤醒；`wait` 有上限；轮询由 Daemon 限流 | ARCHITECTURE §8.3 |
| P1-5 RPC 细节 | 信封、错误码、幂等、持久化队列、多客户端先到先得 | ARCHITECTURE §7 |
| P1-6 切换 Agent | 等同新上下文；模型列表取自 Agent 声明 | ARCHITECTURE §8.3、§9.1 |
| P1-7 Spike 与 M1 | Spike A 改为带通过标准的清单；前端从 M0 并行 | ROADMAP |
| P1-8 测试 | 假 ACP Agent 提前到 M0 | ROADMAP M0 |
| P1-9 界面缺口 | 计划、思考、历史分页、通知、错误态都有了位置 | FRONTEND §4、§6 |
| P2 各项 | 帧定义拆为 `s1-wire`；Keychain 排入 M4；数据模型补全 | ARCHITECTURE §5、§6.4、§11 |

1.1 一节里我原本倾向纯 Rust，判定依据是「改一行界面到看见结果」的时间。最终选定 TSX + Rust，该时间仍在 Spike A 里记录，备用。

## 总评

大方向是对的：无头 Daemon 与客户端分离、协议收敛到 ACP、`seq` 事件流、3 工具编排、Noise 端到端加密，这几个决策互相支撑，不需要推翻。

风险集中在三处，都在「写得很确定、但还没有被验证或定义」的部分：

1. **客户端章节与 NSH 的真实 API 对不上**（工程结构、桥接原语、线程模型）。
2. **同步协议只定义了一半**：有 `after_seq` 补帧，没有快照、没有环境级事件流、没有幂等。
3. **权限「100% 一致」的承诺超出了 ACP 能保证的范围**。

---

## 1. 两个待决策的问题

### 1.1 前端用纯 Rust，还是 TSX

NSH 三种模板都是一等公民（`ts` / `mixed` / `rust`），两条路都走得通。差别如下：

| 维度 | TSX（`mixed` 模板，当前方案） | 纯 Rust（`rust` 模板） |
| :--- | :--- | :--- |
| 改动生效 | 热更新约 120 ms，未改动的组件保留状态 | 重新编译并重启应用，状态丢失；Rust 没有热更新 |
| 界面写法 | JSX + Tailwind v4 类名 | 普通函数 + 链式类型化样式（`.px_5()`、`.rounded(px(10.0))`），没有宏；`Signal` 是 `Copy` |
| 与核心的边界 | 经 nshm：`#[module]` 函数、`Callback`、只读 `Accessor`；`.d.ts` 自动生成 | 没有边界，协议类型直接进视图，`match` 不全会编译失败 |
| 运行时 | 原生端自带 QuickJS | 不带 JS VM |
| 内存（macOS，官方数据） | 约 20 MB | 约 19 MB |
| 包体（macOS 可执行 / zip） | 19.8 / 9.5 MB | 12.4 / 6.0 MB |
| Web 目标 | TSX 跑在浏览器 JS 引擎上，有热更新 | 整个应用编成 wasm，每次改动重编 |
| 测试 | `nsh test`（无头跑 `*.test.tsx`） | `cargo test` + `nsh_testing::Headless` |
| 官方定位 | 「TSX suits most apps」 | 「business logic is large and demanding: trading, editors, data-heavy tools」 |
| Phase 3 动态卡片 | 天然支持 | 仍可在 Rust 应用上叠加 TSX 屏，届时带上 QuickJS |

**结论：纯 Rust 可行，我倾向它，但理由是「统一」，不是「性能」。**

- 性能与体积的差距很小（1 MB 内存、7 MB 包体），不构成理由。
- 真正的收益是删掉一整层：§9.2 的桥接契约、JSON 往返、两套构建全部消失；新增一种卡片时，协议枚举、归一化、视图在同一种语言里由编译器逐处提醒。对本项目最热的路径（流式文本、终端输出）也是直接把信号接到视图上，不用设计跨边界的增量协议。
- 代价只有一个，但很实在：**没有热更新**。调间距、调卡片样式这类工作，从 120 ms 变成「编译 + 重启 + 重新点到那个页面」。
- 「界面不涉及复杂交互」基本成立：重交互（流式 Markdown、Diff、虚拟列表、输入法）都由 NSH 组件承担，应用层主要是组合。但视觉打磨的面并不小，这部分要靠下面两条来补偿。

**用一个数字来定**：在 Spike A 里量「改一行界面到看见结果」的时间。5 秒以内选纯 Rust；明显更慢就选 `mixed`。官方没有给出这个数字。

**无论选哪条，下面两件事都成立**：

- **状态全部放在 Rust**（线程列表、时间线条目、审批队列都是 Rust 侧的 Signal），视图只做渲染。这样两条路之间的切换成本只是重写十几个视图，而不是重写状态机；方案里的 `app/src/stores/` 可以不要。
- `nsh_base` 只提供行为、不带任何外观，自有的样式层省不掉。可以评估 `nsh-longbridge` 组件库（一份 Rust 实现同时供 TSX 与 Rust 使用，要求 NSH 0.7，目前「web 与桌面优先」）。

### 1.2 是否「先用 Web 开发，之后再编译其他版本」

取决于 1.1 的选择。

**选 TSX：可以，用 NSH 自己的 Web 目标。**

- `nsh run App.tsx --target web` 会起开发服务器，Rust 引擎编成 wasm，界面渲染为 HTML / CSS，TSX 改动热更新。同一份代码之后直接出 macOS / iOS / Android 包。
- **不要另起一套 React / Vue 的 Web 前端再「移植」**。NSH 的 TSX 不是 DOM：没有 `window` / `document`，不能用 npm 上的 UI 库，响应式是 Solid 式信号。那套代码带不走。
- Web 是 NSH 里与原生差异最大的目标（Taffy 算布局后绝对定位、文字由浏览器量、原生组件在 Web 上为空）。所以应当是「Web 做内环 + macOS 每天回归」，而不是「以后再编」。
- 客户端核心不能原样跑在浏览器里：wasm 单线程，没有 `background` / `blocking`，不能用 tokio 网络、Unix Socket、子进程。Web 阶段只能接固定场景数据；若要连真实 Daemon，需要给它开一个仅开发用的 loopback WebSocket，**且必须校验 `Origin` 与 token**，否则任何网页都能驱动本机 Agent。

**选纯 Rust：不要 Web 先行，改为 macOS 原生先行。**

- Web 目标的优势（热更新）在纯 Rust 下不存在，反而多一份 wasm 兼容约束。
- 「在浏览器里快速定稿」这一步由 [HTML 原型](./prototype/index.html) 承担：视觉与交互在原型里定下来，Rust 实现阶段只做转写，把没有热更新的代价压到最低。
- iOS / Android 在 Phase 2 直接编译同一份 Rust；Web / TUI 不承诺，需要时再给网络层加 `cfg`。

---

## 2. 必须修正（P0）

### P0-1　客户端章节与 NSH 的真实 API 不符

涉及 ARCHITECTURE §2、§3、§9.2。

- **工程结构**：真实的 `mixed` 模板是 `App.tsx` 在工程根目录、Rust 在 `ext/<name>-native/`，且该 crate 带一个空的 `[workspace]` 独立构建。方案写的是 `crates/s1-client-nshm` + `app/src/App.tsx`。`nsh.json` 的依赖路径可以指到工程外，入口也可以改，但「能否作为父 Cargo workspace 的成员」文档没有说明。
- **桥接**：没有「批量 Signal 推送」这种原语。实际只有三样：`#[module]` 函数（同步，或返回 Promise）、`Callback<T>` 参数、返回 `Signal` / `Memo` 得到的只读 `Accessor`。
- **线程**：`Signal` 不是 `Send`。文档给出的路径是用 `background(fut)` 在引擎自带的 tokio 线程上取值，再回到引擎线程的 `spawn` 任务里写 `Signal`。方案里的「自建 Tokio 池 + 16 ms 批推」要按这个模型改写；从自有线程主动推回界面是否支持，文档没写，这是 Spike A 的第一个验证项。

**建议**：§9.2 整节重写；若选纯 Rust，这一层直接删除。

### P0-2　事件流缺少「快照 + 尾随」和压缩

涉及 §4.3、§8。

- 所有事件（含 `agent_delta`）逐条落盘，订阅靠 `after_seq` 全量补发。逐 token 写库是写放大，长 Thread 第一次打开要重放几万条 delta。
- `tool_card` 的「原地更新」在追加日志里没有定义如何折叠。
- 终端输出的 64 KB 环形缓冲只在内存里，断线期间的输出怎么补没有定义。

**建议**：

1. Daemon 侧按 50–100 ms 合并 delta 再落盘；一条消息结束时写入完整的 `agent_msg`，其 delta 可清理。
2. 增加物化表 `thread_items(item_id, kind, payload, first_seq, last_seq)`。
3. `thread.subscribe` 先返回「最近 N 个条目的快照 + `snapshot_seq`」，之后按 `seq` 尾随；更早的历史向上分页。
4. 终端输出同样合并后进事件流。

### P0-3　缺少环境级事件流

侧栏的状态灯、全局审批浮层、子任务完成提示，依赖的都是「没有被订阅的 Thread」的变化，但协议里只有 `thread.subscribe`。§7.2 提到「附带全局事件广播」，没有定义。

**建议**：增加 `env.subscribe`。连接后先给环境快照（项目与 Thread 列表及状态、全部待审批），再推增量，使用独立游标。

### P0-4　权限「100% 行为一致」说过头

涉及 §7.1。

- `session/request_permission` 只在 Agent **决定询问**时才触发。`fs` 能力声明为 `false`，文件读写由 Agent 自己的工具完成，Daemon 既看不到也拦不住不询问的调用。
- Daemon 真正能强制的是它自己接管的 `terminal/create`。应当在这里再设一道门，而不是只依赖 Agent 询问。
- 「Allow for Session」的白名单按什么匹配没有定义。按「工具类型」匹配的话，放行一次 `cargo test` 等于放行所有 Shell。

**建议**：

1. 表述改为「在 Agent 发起询问的范围内一致」，并由 Spike B 产出每个 Agent 的兼容矩阵（哪些操作会询问、命令是否走客户端 terminal、是否支持 `set_mode`）。
2. 会话级放行的键定为「工具类型 + 可执行名或命令前缀」；删除类操作不提供会话级放行。原型里已按此设计。
3. 保存 ACP 请求里 Agent 给出的 `options`，按其 `optionId` 回应。

### P0-5　并行子 Agent 共用同一个工作目录

M2 允许 4 个子 Agent 并发，Worktree 隔离却排在 Phase 2。两个有写权限的子 Agent 同时改同一棵树会互相覆盖，这是编排功能一上线就会遇到的问题。

**建议**二选一：把最小 Worktree（创建、结束后合并或丢弃）提前到 M2；或者 M2 规定并行子任务默认只读、写任务串行。

### P0-6　Daemon 重启与崩溃后的恢复没有定义

ACP 子进程随 Daemon 一起结束。运行中的 Thread、运行中的委派、正在等待子任务的父 Thread 各自如何收尾，方案只写了待审批请求标记为 `expired`。

**建议**：启动时对账：运行中的 Thread 标记为 `interrupted`，对应委派标记失败并唤醒父 Thread；支持 `session/load` 的 Agent 可尝试恢复。`threads.status` 目前也缺 `completed` / `cancelled` / `interrupted`。

---

## 3. 应当修正（P1）

| # | 问题 | 建议 |
| :--- | :--- | :--- |
| P1-1 | 两套认证并存：Tailscale 用 Ed25519 挑战，Relay 用 Noise_IK | 所有远程传输统一 Noise_IK，设备身份取 X25519 静态公钥指纹。可删掉 `ed25519-dalek` 和一条握手路径；Noise 提前到 M3 实现，M4 只加中继 |
| P1-2 | Relay 的 `daemon_id` 注册没有鉴权，任何人可抢注造成拒绝服务 | 注册时让 Daemon 证明持有对应密钥；配对码作为 PSK 混入握手并限速，防在线猜测 |
| P1-3 | `mcp-bridge --token` 走命令行参数，同机其他用户可从进程列表读到 | 改用环境变量或继承的文件描述符 |
| P1-4 | 每个子任务结束都会唤醒空闲的父 Thread，两个子任务相隔几分钟完成就多唤醒一轮 | 默认「全部结束或首个失败」再唤醒；`wait` 模式要有超时后转异步；`s1_task status` 的「禁止轮询」在 Daemon 侧限流 |
| P1-5 | RPC 细节缺失 | 补请求 id、错误模型、版本协商；`sendMessage` 带 `client_msg_id` 做幂等；多客户端同时在线时审批「先到先得并广播结果」；消息队列在 Daemon 侧持久化，并定义它与自动唤醒的先后顺序 |
| P1-6 | 切换 Agent 实际等于换 ACP 会话，上下文清空，但协议和界面都没有表达 | 协议与界面都明确为「新上下文」；模型列表取自 Agent 握手时声明的能力，不用 `agents.toml` 里的静态字符串 |
| P1-7 | M1 过载；Spike A 只给 1–2 天，没有通过标准，也没有失败后的备选 | 见第 5 节 |
| P1-8 | 集成测试排到 M4 | M0 就做一个脚本化的假 ACP Agent，回放 Spike B 录下的报文；同时服务单测、界面固定场景和演示 |
| P1-9 | MVP 缺若干界面能力 | Agent 的 plan 与 thought 没有展示位；缺历史分页、审批系统通知、Agent 未安装 / 需登录 / 崩溃的错误态、Thread 重命名与归档。详见 [FRONTEND.md](./FRONTEND.md) |

---

## 4. 可以稍后（P2）

- `s1-relay` 依赖 `s1-protocol`：中继只该认识帧头，依赖业务协议会让它跟着业务版本变。拆出一个极小的帧定义。
- 私钥存放：NSH 只有明文的 `Storage`，没有 Keychain 接口。Keychain 需要自己在 Rust 里接，计划里要留工时。
- 数据模型：缺 schema 版本号、`pending_permissions` 的 `options` 字段、`delegations` 的权限与深度字段、token 用量；`thread_events` 没有保留策略。
- NSH 现成的系统能力可以直接用：注册 `s1://` 协议（点链接直接拉起配对）、系统通知、托盘、关窗不退出（`quitMode: "explicit"`）、开机启动。

---

## 5. 路线图调整建议

1. **Spike A 改成「同一屏做两遍」**：流式 Markdown + 一张 Diff 卡 + 输入框 + 500 条变高列表，分别用 `rust` 和 `mixed` 模板各做半天。记录改动生效时间、代码量、流式是否掉帧、中文输入法、内存。写明通过标准，以及不通过时的备选（GPUI）。
2. **前后端并行**：M0 期间前端就用假 Agent 的固定场景开发，不必等 M1。
3. **M1 拆成两段**：M1a 做外壳、时间线、5 类卡片（固定场景数据）；M1b 接真实 Daemon 与权限。
4. **提前的项**：假 ACP Agent、快照订阅、崩溃恢复到 M0–M1；最小 Worktree 到 M2；Noise 到 M3。

---

## 6. 尚未验证的事项

- 本机没有安装 `nsh`，NSH 的结论均未实测。
- Rust 改动后的重编时间，官方没有给出数字。
- `Callback` 能否从其他线程调用、nshm crate 能否作为父 workspace 成员，文档没有说明。
- 各 ACP CLI 的实际行为没有实测。本机装有 `claude` 与 `codex`，没有 `claude-code-acp` / `codex-acp` 适配器，也没有 `gemini` / `opencode`。

## 参考

- NSH 文档：<https://nsh.dev/docs>（平台、Web、nshm、Rust、性能报告、对比）
- NSH 仓库与技能文档：<https://github.com/longbridge/nsh>（`skills/nsh/references/` 下的 `mixed.md`、`rust.md`、`rust-ui.md`、`tsx.md`、`tooling.md`）
- 组件库：<https://github.com/longbridge/nsh-longbridge>
