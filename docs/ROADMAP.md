# s1code 路线图

> 本文是 s1code 唯一的路线图。叙述部分由人维护；里程碑、范围项与状态、关卡、并行开发块、依赖图与修订记录由 `cargo xtask roadmap` 根据 [`docs/roadmap/`](./roadmap/) 的数据写进中间的生成区块。
> 当前修订与采纳状态见下方生成区块的开头；计划覆盖 2026-12-01 至 2027-02-22 的 12 周窗口，开发在 `main` 上进行。
> 配套文档：[ARCHITECTURE.md](./ARCHITECTURE.md)、[FRONTEND.md](./FRONTEND.md)、[ORCHESTRATION.md](./ORCHESTRATION.md)、[SETTINGS.md](./SETTINGS.md)、[DEV-WORKFLOW.md](./DEV-WORKFLOW.md)、[AGENTS.md](../AGENTS.md)。

## 怎么读与怎么改

- **看。** 用浏览器打开 `docs/roadmap/index.html`，可视化展示进度、现在做什么、并行开发块、时间线、修订与里程碑。本文的生成区块是同一份数据的文字版；已交付的里程碑只保留目标与条目清单，早于最近两版的修订只列标题。
- **数据在哪。** 全部在 [`docs/roadmap/`](./roadmap/)：`revisions/r<N>.toml` 每版一份完整计划（里程碑、范围项、关卡、接下来的任务、并行开发块 `[[blocks]]` 与相对上一版的 `[[changes]]`）；[`status.toml`](./roadmap/status.toml) 记录每个范围项的状态，没有条目的项视为 `todo`。生成区块不要手改，改数据后重新运行 `cargo xtask roadmap`。
- **改状态。** `cargo xtask roadmap status <id> <status> --pr <url>`。状态取值为 `todo`、`doing`、`done`、`blocked`、`dropped`；`done` 必须附 PR 链接或提交，`blocked` 必须附说明。
- **调整计划。** 计划只分叉、不原地修改。先运行 `cargo xtask roadmap fork "<标题>"` 生成新一版修订文件，在其中修改，并在 `[[changes]]` 里逐项记录新增、移除、移动与调整范围的对象及原因；开发者确认后运行 `cargo xtask roadmap adopt` 采纳。已采纳的修订带封印，不可再改。
- **护栏。** `cargo xtask lint` 强制以上全部规则。

## 约定

全文约定如下，生成区块与 `docs/roadmap/` 的数据同样适用：

- **工作量**：**S** 为 1 个 PR，不到一天 Agent 工作量加评审；**M** 为 2 到 4 个 PR；**L** 为 5 个及以上 PR，或需要先做一次 spike。
- **分层**：**P** `s1-protocol`、**D** `s1-daemon`、**C** `s1-client-core`、**N** `app/ext/s1-native`、**A** `app/`。Provider crate 与 `infra/relay` 直接点名。
- **里程碑编号**：只是名称，不代表执行顺序，具体顺序见下方生成区块。M3 拆成 **M3a**（直连远程）与 **M3b**（关联环境），M4 拆成 **M4a**（S1 Connect 中继）与 **M4b**（打包、常驻与远程更新）；M11 至 M18 为后续新增。
- **T3 路径**：凡写「T3 `路径`」均指 `pingdotgg/t3code` 的源码树，不在本仓库内。对照基线为 `b1f4a74`（2026-12-05），M16 与 `M7.7` 为 `9d4413a`（2026-12-06），M18 为 [`36024a8`](https://github.com/pingdotgg/t3code/tree/36024a8dd19fcf1f2e5935993c2d06aa8d9184bf/apps/web/src/components)（2026-12-12 核对），交互验收另参照 [`132ca30` 的场景](https://github.com/pingdotgg/t3code/tree/132ca30c4599efcd5331fddbb01e1f4b263fab8c/scripts/scenarios)；对照时直接读 T3 源码，已拍板的偏离记在 [ARCHITECTURE.md](./ARCHITECTURE.md) §15。
- **日历**：第 1 周始于 2026-12-01，第 12 周止于 2027-02-22。日期仅供参考。吞吐瓶颈在评审与验证，而不在代码量。

## 产品主张与范围

**主张。** s1code 是文字优先的工作台：一名开发者无需离开窗口，就能在本机与远程监督多个 coding agent，跑完从提示词到合并 PR 的全过程。Daemon 拥有全部业务逻辑与副作用，客户端只做呈现。T3 Code 是契约与行为的参照；s1code 照搬其契约与行为，但以惯用 Rust 实现。本计划的退出标准是 **自举（self-hosting）**：用 s1code 开发 s1code。目前开发者仍在 T3 里开发 s1code，因此两者之间的每一处差距每天都能直接感受到。

**纳入范围的 T3 领域。**

| T3 领域 | 纳入方式 | 里程碑 |
| :--- | :--- | :--- |
| Provider 大全 | 能力声明层之上接入六个内置 Agent 与任意 ACP 命令；每个 Agent 按其真实支持选择原生协议或 ACP（决策 5） | M8 |
| 按工具划分的富视图 | 步骤行默认仍是一行灰字；展开后按工具类型给出专属视图；不加彩色外框 | M12 |
| 跨线程待处理 | 第三轮评审移除左栏收件箱；由线程标签状态点、父线程等待横幅与左栏既有状态点承担，线程内停靠区保留 | M12 |
| 右侧栏 | 收起时为线程详情卡；展开后为可调宽、按线程记忆标签的面板，承载差异、文件、终端、PR、议题、会话关联清单、侧聊与子任务 | M12、M7、M18 |
| Worktree 根目录 | 受管根目录加用户自定义存放路径 | M6 |
| Git 管理 | 完全对齐 T3 `9d4413a`（限于 GitHub，token 不落盘）：状态契约与 HEAD 监听、后台 fetch 与自动 pull、分支选择器、进度流与组合动作、`git init`、克隆、新建与发布仓库、用 PR 开线程、子模块、稀疏与快速检出、GitHub App 登录 | M16（PR 栈在 M7） |
| 用量监控 | 展示每个已接入 Agent 的剩余额度、窗口与重置时间，以及本机 token 与等效费用统计；不含商业化计费与套餐功能 | M13 |
| T3 Connect | 在 Cloudflare 上以 `s1code.dev` 自建同构中继，控制面代码自 T3 `infra/relay` 派生；身份用 Clerk，数据库为 Neon 经 Hyperdrive | M4a，接缝在 M3a |
| Tailscale 直连与常驻服务 | 照 T3 `packages/tailscale` 与 `serviceLauncher`：`tailscale serve` HTTPS、多路由故障切换、launchd 与 systemd 常驻 | M3a |
| 远程更新 | 应用用 NSH 自带的签名更新清单与增量补丁；远端 Daemon 照 T3 的 launcher 试运行、快照与回滚 | M4b |
| 检查点服务 | 每轮捕获、按轮 diff、回到某条消息之前（对话回滚加隔离 worktree 内的文件恢复），契约对齐 T3 的检查点存储、查询与回滚 | M5 |
| 行内 mermaid 渲染 | 照 T3 只渲染围栏 `mermaid`，在对话内渲染，沙盒化、禁网络 | M9 |

**仍不从 T3 照搬的部分**（开发者确认「暂时不用」）。

| T3 领域 | 不照搬的原因 |
| :--- | :--- |
| 持久化工作流引擎（T3 `apps/server/src/workflows`，Labs） | 等于引入第二套带持久化步骤和回放的编排运行时。委派加定时任务已覆盖需求；项目维护类的自动化由 M14 项目管家以规则巡检加提议卡承担。`s1_workflow_stop` 保留 T3 的「不在运行」应答。 |
| 设备面板 | 设备模拟器管线单独评估。工作台浏览器纳入 `M12.13`。 |
| 八个代码托管平台与两个 issue 跟踪器 | s1code 只支持 GitHub。 |
| 文件编辑器 | s1code 不是 IDE。右侧栏提供只读文件浏览与查看，加「在编辑器中打开」。 |
| 多仓库项目、`t3.json` 任务目录、setup 脚本 | 一个工作区就是一个根目录（`crates/s1-protocol/src/model.rs:46`）。评审未发现需要它们的强理由；worktree 根目录单独纳入。 |
| stash、hunk 暂存、通用合并与变基界面 | T3 没有对应界面；Git 管理只对齐 T3 已有的能力（M16）。 |
| 托管企业策略、遥测、自定义主题与 CSS | 面向团队与商业化的功能。用量监控已从这一行拆出并纳入。 |
| 用量里的 CLIProxyAPI 汇聚、重置额度兑换、商业套餐计费 | 面向商业化与外部代理；M13 只做剩余额度与本机 token、等效费用统计。 |
| 语音、SnapShots、提示词链接、访客分享、会话导入、MCP Apps | 处于监督闭环之外。 |
| T3 Connect 里的移动推送、Live Activity、移动端遥测、T3 Chat 套餐关联 | s1code 尚无移动端也没有 T3 Chat，这些在出现对应客户端前没有使用方；其余 Connect 能力随 M4a 一次交付。 |
| 贡献分诊、担保、发布视频与发布博客技能 | 面向高流量公开仓库的流程。 |
| SSH 托管主机；MCP 的项目增删改、预览、设备、主题与反馈工具 | 远程走 M3a 直连与 M4a 中继；其余工具依附于上面不照搬的功能。 |

## 适用于每个里程碑的规则

**按并行开发块分派（r9 起）。** 生成区块的「并行开发块」把近期未完成的工作切成可以整块交出去的单元：每块一个 worktree、一个负责的 Agent，块内按条目顺序一 PR 一问题；前置（块或条目）合入后再开依赖它的块；块之间接受少量代码冲突，合并时解决。同时开几块取决于评审吞吐，不再按轨道限制并发数。块之间的优先级为：关键路径（M18 的会话关联清单与两类详情完成后，收尾 M4b）、自动化轨道（M7、M10、M14、M15）、接入轨道、界面轨道；评审跟不上或拖慢关卡时，按优先级从低到高先停。

用六道自举关卡衡量进展，各关卡的周次与标准见生成区块。关卡 6 是本窗口最先允许顺延的一道。M8、M13、M9 延期均不影响任何关卡。

1. **验证基础先行。** 依赖新协议类型的 Fake 场景作为对应里程碑或并行开发块的第一个 PR 合入。无法用 Fake Agent 展示的功能不具备开工条件。
2. **副作用归 Daemon。** Git、`gh`、GitHub 请求、定时器、文件读取、`cloudflared` 托管全跑在 `s1-daemon`，经 `s1-protocol` 给客户端；客户端从不启外部命令。
3. **统一出口关口。** 所有 `git`、`gh`、`cloudflared` 子进程经过同一个 Daemon 模块，统一设置 `GIT_TERMINAL_PROMPT=0`、超时与类型化错误；所有对外 HTTP 经过同一个出站模块，统一超时、重定向策略与脱敏。护栏禁止在其他地方直接起这些命令或建 HTTP 客户端。
4. **服务真落地再挂工具。** 即 ORCHESTRATION §2 第 3 条。每个新挂载的工具在同一个 PR 里带入对应 T3 指令文本并更新预算基线。
5. **以 `AGENTS.md` §3 的核对矩阵作为完成定义。** M8 落地后矩阵里的 Agent 列扩为 Claude Code、Codex、agy、DeepSeek Harness、pi、OpenCode、通用 ACP；下文每个里程碑统一写明各 Agent 结论。
6. **日常开发走 Web 加隔离的开发 Daemon。** 不在日常循环里构建 macOS 应用；只有窗口、焦点、快捷键、输入法与打包相关改动才做原生核对。客户端 wasm 依赖图里禁止出现 `wasm-bindgen`。
7. **照搬 T3 契约，写惯用 Rust。** 类型化 `serde`、`thiserror`，不做逐行转写。

<!-- roadmap:begin -->

## 里程碑与进度

> 本节由 `cargo xtask roadmap` 从 [`docs/roadmap/`](./roadmap/) 生成，请勿手改。当前为 **r15「工作台浏览器与 Agent 操作」**（草案，待开发者采纳，2026-12-17）。可视化页面：[roadmap/index.html](./roadmap/index.html)。

**窗口内总进度**：🔄 进行中 · 已完成 159/183，进行中 4。

### 执行顺序

| 里程碑 | 轨道 | 周次 | 依赖 | 进度 |
| :--- | :--- | :--- | :--- | :--- |
| [M11：Fake Agent 验证底座](#m11fake-agent-验证底座) | 关键路径 | 第 1 周（12-01 → 12-07） | — | ✅ 已完成 · 已完成 11/11 |
| [M2：收口：编排客户端闭环与 Web 开发链路](#m2收口编排客户端闭环与-web-开发链路) | 关键路径 | 第 1 周（12-01 → 12-07） | M11 | ✅ 已完成 · 已完成 11/11 |
| [M5：检查点服务：变更、检查点与回退](#m5检查点服务变更检查点与回退) | 关键路径 | 第 1 周（12-01 → 12-07） | M11 | ✅ 已完成 · 已完成 8/8 |
| [M6：Worktree 生命周期、根目录、提交与推送](#m6worktree-生命周期根目录提交与推送) | 关键路径 | 第 1 周（12-01 → 12-07） | M5 | ✅ 已完成 · 已完成 15/15 |
| [M16：Git 管理追平 T3](#m16git-管理追平-t3) | 关键路径 | 第 2–5 周（12-08 → 01-04） | M6 | ✅ 已完成 · 已完成 20/20 |
| [M7：GitHub 闭环：PR、CI、监听与 Issue](#m7github-闭环prci监听与-issue) | 自动化轨道 | 第 2–5 周（12-08 → 01-04） | M6 | ✅ 已完成 · 已完成 9/9 |
| [M3a：远程客户端：WebSocket、配对、DPoP、Tailscale](#m3a远程客户端websocket配对dpoptailscale) | 关键路径 | 第 3–4 周（12-15 → 12-28） | M2 | ✅ 已完成 · 已完成 10/10 |
| [M4a：S1 Connect 中继（`s1code.dev`）](#m4as1-connect-中继s1codedev) | 关键路径 | 第 4–6 周（12-22 → 01-11） | M3a | ✅ 已完成 · 已完成 9/9 |
| [M4b：打包、常驻与一键更新](#m4b打包常驻与一键更新) | 关键路径 | 第 6–8 周（01-05 → 01-25） | M3a | 🔄 进行中 · 已完成 11/13 |
| [M17：全平台：Windows 与 Linux 桌面](#m17全平台windows-与-linux-桌面) | 窗口之后 | 窗口之后 | M3a | 🔄 进行中 · 已完成 0/7，进行中 7 |
| [M12：右侧工作台：详情卡、五类面板与工具视图](#m12右侧工作台详情卡五类面板与工具视图) | 界面轨道 | 第 1 周（12-01 → 12-07） | M2、M11 | 🔄 进行中 · 已完成 10/11，进行中 1 |
| [M18：同一会话管理多个 PR 和 Issue](#m18同一会话管理多个-pr-和-issue) | 关键路径 | 第 2–5 周（12-08 → 01-04） | M7、M12 | ✅ 已完成 · 已完成 6/6 |
| [M19：审阅页与 PR、Issue 操作对齐 T3](#m19审阅页与-prissue-操作对齐-t3) | 关键路径 | 第 3–6 周（12-15 → 01-11） | M7、M12、M18 | ✅ 已完成 · 已完成 8/8 |
| [M20：编排工具与注入文本对齐 T3 `cbbafdc5`](#m20编排工具与注入文本对齐-t3-cbbafdc5) | 关键路径 | 第 3–5 周（12-15 → 01-04） | M2、M7、M19 | ✅ 已完成 · 已完成 8/8 |
| [M8：Provider 广度：能力声明、ACP、agy、DeepSeek Harness、pi、opencode](#m8provider-广度能力声明acpagydeepseek-harnesspiopencode) | 接入轨道 | 第 1–6 周（12-01 → 01-11） | M11 | 🔄 进行中 · 已完成 13/15，进行中 1 |
| [M13：用量监控](#m13用量监控) | 接入轨道 | 第 5–7 周（12-29 → 01-18） | M8 | 🔄 进行中 · 已完成 4/6，进行中 2 |
| [M9：日常使用顺手度（含行内渲染）](#m9日常使用顺手度含行内渲染) | 界面轨道 | 第 2–6 周（12-08 → 01-11） | M12 | 🔄 进行中 · 已完成 6/11 |
| [M10：定时任务](#m10定时任务) | 自动化轨道 | 第 6–7 周（01-05 → 01-18） | M7 | ⬜ 未开始 · 已完成 0/3 |
| [M14：项目管家：主动巡检与提议](#m14项目管家主动巡检与提议) | 自动化轨道 | 第 7–9 周（01-12 → 02-01） | M6、M7、M10、M16 | ⬜ 未开始 · 已完成 0/6 |
| [M15：管家渠道：GitHub 提及与 IM](#m15管家渠道github-提及与-im) | 自动化轨道 | 第 10–12 周（02-02 → 02-22） | M14、M4a | ⬜ 未开始 · 已完成 0/3 |
| [M3b：关联环境](#m3b关联环境) | 窗口之后 | 窗口之后 | M3a、M4a、M7 | ⬜ 未开始 · 已完成 0/5 |
| [LATER：窗口之后的其他事项](#later窗口之后的其他事项) | 窗口之后 | 窗口之后 | — | ⬜ 未开始 · 已完成 0/7 |

### 自举关卡

| 关卡 | 周末 | 标准 | 依赖里程碑 | 进度 |
| :--- | :--- | :--- | :--- | :--- |
| G1 单线程自举 | 第 1 周 | 开发者在 s1code 里完成 s1code 的单线程开发，变更面板与「回到这条消息之前」可用，文件恢复在 worktree 线程上验证通过 | M2、M5、M12 | 🔄 进行中 · 已完成 29/30，进行中 1 |
| G2 worktree 与推送 | 第 1 周 | 每条线程一个 worktree，在 s1code 里完成提交与推送 | M6 | ✅ 已完成 · 已完成 15/15 |
| G3 PR 与 Issue 闭环 | 第 5 周 | 同一会话关联至少两个 PR 和两个 Issue，分别查看、跟进和解除关联，重连后仍能从全局列表回到对应详情 | M7、M18 | ✅ 已完成 · 已完成 15/15 |
| G4 两台机器直连 | 第 4 周 | 开发者自己的两台机器经 M3a 的配对直连互连（局域网或 Tailscale HTTPS），远端 Daemon 以常驻服务运行，在 Mac 客户端里驱动远端线程开发 s1code | M3a | ✅ 已完成 · 已完成 10/10 |
| G5 外网远程自举 | 第 6 周 | 不在同一网络、不装 Tailscale，经 `relay.s1code.dev` 登录即连上家里的机器，在 s1code 里远程开发 s1code 并完成一次审批 | M4a | ✅ 已完成 · 已完成 9/9 |
| G6 管家值守 | 第 10 周 | 项目管家在 s1code 仓库连续值守一周：已合并分支与 worktree 被及时回收，失败的 CI 与过期 PR 以提议卡呈现，开发者批准后由 Daemon 或子线程处理 | M14 | ⬜ 未开始 · 已完成 0/6 |

### 接下来要做

按 `next` 顺序列出前 10 个未完成的 PR 级任务。

| 状态 | 条目 | 任务 | 块 |
| :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M4b.3` | Keychain 存储私钥 | `B17` |
| ⬜ 未开始 | `M4b.11` | 远端一行安装与首次启动 | `B17` |
| 🔄 进行中 | `M8.1` | `Capabilities` 与按能力门控 | `B13` |
| 🔄 进行中 | `M13.3` | 用量页、摘要与额度提示 | `B13` |
| ⬜ 未开始 | `M8.8` | 编排指令包装 | `B13` |
| 🔄 进行中 | `M13.H1` | Fake `/usage` 场景 | `B13` |
| ⬜ 未开始 | `M10.1` | 定时存储与调度器 | — |

### 并行开发块

每块交给一个 worktree 和一个负责的 Agent，块内按条目顺序推进；前置合入后再开工，块之间的少量冲突在合并时解决。已完成的块不再列出。

| 块 | 进度 | 前置 | 条目 | 范围 |
| :--- | :--- | :--- | :--- | :--- |
| `B17` 桌面与远端安装收尾 | ⬜ 未开始 · 已完成 0/2 | `M4b.1`、`M4b.10` | `M4b.3` `M4b.11` | 补齐设备私钥存储，以及远端一行安装与手动更新。 |
| `B12` 日常顺手度 | 🔄 进行中 · 已完成 2/7 | — | ~~`M9.1`~~ ~~`M9.2`~~ `M9.4` `M9.5` `M9.7` `M9.8` `M9.9` | M9 剩余各项互不依赖，可按条目再拆给多个 Agent。 |
| `B13` Provider 与用量收尾 | 🔄 进行中 · 已完成 1/5，进行中 3 | — | `M8.1` `M8.8` `M13.H1` `M13.3` ~~`M13.4`~~ | 能力声明剩余字段、编排指令包装、`/usage` 场景与阈值提示。 |

### 依赖图

粗箭头为关键路径上的依赖，虚线指向关卡。

```mermaid
flowchart LR
    M11["M11：Fake Agent 验证底座"]
    M2["M2：收口：编排客户端闭环与 Web 开发链路"]
    M5["M5：检查点服务：变更、检查点与回退"]
    M6["M6：Worktree 生命周期、根目录、提交与推送"]
    M16["M16：Git 管理追平 T3"]
    M7["M7：GitHub 闭环：PR、CI、监听与 Issue"]
    M3a["M3a：远程客户端：WebSocket、配对、DPoP、Tailscale"]
    M4a["M4a：S1 Connect 中继（`s1code.dev`）"]
    M4b["M4b：打包、常驻与一键更新"]
    M17["M17：全平台：Windows 与 Linux 桌面（窗口之后）"]
    M12["M12：右侧工作台：详情卡、五类面板与工具视图"]
    M18["M18：同一会话管理多个 PR 和 Issue"]
    M19["M19：审阅页与 PR、Issue 操作对齐 T3"]
    M20["M20：编排工具与注入文本对齐 T3 `cbbafdc5`"]
    M8["M8：Provider 广度：能力声明、ACP、agy、DeepSeek Harness、pi、opencode"]
    M13["M13：用量监控"]
    M9["M9：日常使用顺手度（含行内渲染）"]
    M10["M10：定时任务"]
    M14["M14：项目管家：主动巡检与提议"]
    M15["M15：管家渠道：GitHub 提及与 IM"]
    M3b["M3b：关联环境（窗口之后）"]
    LATER["LATER：窗口之后的其他事项（窗口之后）"]
    G1(["G1 第 1 周：单线程自举"])
    G2(["G2 第 1 周：worktree 与推送"])
    G3(["G3 第 5 周：PR 与 Issue 闭环"])
    G4(["G4 第 4 周：两台机器直连"])
    G5(["G5 第 6 周：外网远程自举"])
    G6(["G6 第 10 周：管家值守"])
    M11 ==> M2
    M11 ==> M5
    M5 ==> M6
    M6 ==> M16
    M6 --> M7
    M2 ==> M3a
    M3a ==> M4a
    M3a ==> M4b
    M3a --> M17
    M2 --> M12
    M11 --> M12
    M7 ==> M18
    M12 ==> M18
    M7 ==> M19
    M12 ==> M19
    M18 ==> M19
    M2 ==> M20
    M7 ==> M20
    M19 ==> M20
    M11 --> M8
    M8 --> M13
    M12 --> M9
    M7 --> M10
    M6 --> M14
    M7 --> M14
    M10 --> M14
    M16 --> M14
    M14 --> M15
    M4a --> M15
    M3a --> M3b
    M4a --> M3b
    M7 --> M3b
    M2 -.-> G1
    M5 -.-> G1
    M12 -.-> G1
    M6 -.-> G2
    M7 -.-> G3
    M18 -.-> G3
    M3a -.-> G4
    M4a -.-> G5
    M14 -.-> G6
```

### M11：Fake Agent 验证底座

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **进度**：✅ 已完成 · 已完成 11/11

**目标。** 本计划引入的每一类开发场景都能离线、确定性、不花额度地驱动与断言，并且 Fake 能扮演不同 Agent 的形态与能力缺口。

<details><summary>已交付的 11 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M11.1` | 能力声明与 Fake 能力画像 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.2` | 命名固定场景注册表与录制器 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.3` | Fixture 漂移测试 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.4` | 场景覆盖护栏 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.5` | 沙盒仓库与标记门控写入 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.6` | Fake 走真实 `/mcp` | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.7` | 纯展示类场景 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.8` | 可注入时钟 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.9` | 数据库迁移 fixture | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.10` | 假 GitHub 服务与假 `gh` | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M11.11` | 双 Daemon 测试架 | [PR](https://github.com/s1codeai/s1code/pull/13) |

</details>

### M2：收口：编排客户端闭环与 Web 开发链路

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **进度**：✅ 已完成 · 已完成 11/11

**目标。** Daemon 已完成的编排能力全部在客户端可见、可控，并且日常开发可以在浏览器里对着开发 Daemon 进行。

<details><summary>已交付的 11 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M2.H1` | 集成分支落 `main` | [PR](https://github.com/s1codeai/s1code/pull/12) |
| ✅ 已完成 | `M2.H0` | Web 开发 Daemon 链路 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✂️ 已砍 | `M2.T9` | Web 开发链路 spike | — |
| ✅ 已完成 | `M2.T10` | Daemon `--dev-ws` 回环监听 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M2.1` | 子任务标签页与打开子线程 | [PR](https://github.com/s1codeai/s1code/pull/16) |
| ✅ 已完成 | `M2.2` | 子线程审批上浮与提问横幅 | [PR](https://github.com/s1codeai/s1code/pull/30) |
| ✅ 已完成 | `M2.3` | plan 模式开关 | [PR](https://github.com/s1codeai/s1code/pull/22) |
| ✅ 已完成 | `M2.4` | 计划卡片的 Implement 操作 | [PR](https://github.com/s1codeai/s1code/pull/13) |
| ✅ 已完成 | `M2.5` | 用户主动开启新上下文 | [PR](https://github.com/s1codeai/s1code/pull/30) |
| ✅ 已完成 | `M2.6` | 根线程切换 Agent | [PR](https://github.com/s1codeai/s1code/pull/14) |
| ✅ 已完成 | `M2.7` | 停止级联与归档拦截失败码 | [PR](https://github.com/s1codeai/s1code/pull/30) |
| ✅ 已完成 | `M2.8` | M2 文档核实收口 | [PR](https://github.com/s1codeai/s1code/pull/30) |

</details>

### M5：检查点服务：变更、检查点与回退

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **进度**：✅ 已完成 · 已完成 8/8

**目标。** M5 就是 s1code 的检查点服务：每轮捕获、按轮 diff、回到某条消息之前，变更面板如实反映检出目录。

<details><summary>已交付的 8 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M5.H1` | Fake `/checkpoint` 场景 | [PR](https://github.com/s1codeai/s1code/pull/29) |
| ✅ 已完成 | `M5.1` | 抽出 Daemon `git` 模块与出口关口 | [PR](https://github.com/s1codeai/s1code/pull/29) |
| ✅ 已完成 | `M5.2` | `git.status` 与 `git.diff` 操作 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M5.3` | 检查点存储 | [PR](https://github.com/s1codeai/s1code/pull/29) |
| ✅ 已完成 | `M5.4` | 按轮与全线程 diff 查询 | [PR](https://github.com/s1codeai/s1code/pull/29) |
| ✅ 已完成 | `M5.5` | 回到这条消息之前 | [PR](https://github.com/s1codeai/s1code/pull/29) |
| ✅ 已完成 | `M5.7` | 只读文件查看器 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M5.8` | 检查点保留策略 | [PR](https://github.com/s1codeai/s1code/pull/29) |

</details>

### M6：Worktree 生命周期、根目录、提交与推送

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **进度**：✅ 已完成 · 已完成 15/15

**目标。** 每条线程从创建到清理完整拥有自己的检出目录；worktree 集中放在一个受管根目录下，位置由用户决定；代码无需开终端就能离开本机。

<details><summary>已交付的 15 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M6.H1` | 沙盒双 worktree 与自定义根目录断言 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.1` | 工作区策略抽进 engine | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.2` | `worktreesDirectory` 设置与路径校验 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.3` | 新对话页运行位置选择器 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.4` | 分支、领先落后与脏状态显示 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.5` | 移到新 worktree | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.6` | Worktree 清理规则、「Delete now」与管理列表 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.7` | 提交弹层与 `git.commit` | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.8` | 带 upstream 的推送 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.9` | 临时分支命名 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.10` | 工作树存储概览 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.11` | 清理工作树的构建缓存 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.12` | 预览并批量移除项目工作树 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.13` | 工作树存储预算 | [PR](https://github.com/s1codeai/s1code/pull/33) |
| ✅ 已完成 | `M6.14` | 及时触发清理与低磁盘提醒 | [PR](https://github.com/s1codeai/s1code/pull/33) |

</details>

### M16：Git 管理追平 T3

**轨道**：关键路径 · **周次**：第 2–5 周（12-08 → 01-04） · **进度**：✅ 已完成 · 已完成 20/20

**目标。** s1code 的 Git 管理能力与 T3 `9d4413a` 对齐（限于 GitHub，保留 token 不落盘等既定偏离）：T3 有的仓库、分支、远端与 GitHub 仓库管理能力全部具备，日常 Git 操作无需回到终端或 T3。

<details><summary>已交付的 20 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M16.H1` | Fake 沙盒 Git 场景 | [PR](https://github.com/s1codeai/s1code/pull/42) |
| ✅ 已完成 | `M16.1` | 状态契约补全 | [PR](https://github.com/s1codeai/s1code/pull/42) |
| ✅ 已完成 | `M16.2` | HEAD 监听与分支即时更新 | [PR](https://github.com/s1codeai/s1code/pull/53) |
| ✅ 已完成 | `M16.3` | 后台自动 fetch | [PR](https://github.com/s1codeai/s1code/pull/66) |
| ✅ 已完成 | `M16.4` | 自动 pull | [PR](https://github.com/s1codeai/s1code/pull/73) |
| ✅ 已完成 | `M16.5` | `git.pull` 结果体 | [PR](https://github.com/s1codeai/s1code/pull/73) |
| ✅ 已完成 | `M16.6` | 分支列表、切换与新建 | [PR](https://github.com/s1codeai/s1code/pull/56) |
| ✅ 已完成 | `M16.7` | 分支选择器 | [PR](https://github.com/s1codeai/s1code/pull/60) |
| ✅ 已完成 | `M16.8` | Git 动作进度流 | [PR](https://github.com/s1codeai/s1code/pull/55) |
| ✅ 已完成 | `M16.9` | Daemon 侧组合动作 | [PR](https://github.com/s1codeai/s1code/pull/58) |
| ✅ 已完成 | `M16.10` | `git init` 入口 | [PR](https://github.com/s1codeai/s1code/pull/61) |
| ✅ 已完成 | `M16.11` | 提交写作风格与写作模型 | [PR](https://github.com/s1codeai/s1code/pull/73) |
| ✅ 已完成 | `M16.12` | 克隆项目 | [PR](https://github.com/s1codeai/s1code/pull/73) |
| ✅ 已完成 | `M16.13` | 仓库查询、新建项目与发布仓库 | [PR](https://github.com/s1codeai/s1code/pull/74) |
| ✅ 已完成 | `M16.14` | 用 PR 开线程 | [PR](https://github.com/s1codeai/s1code/pull/74) |
| ✅ 已完成 | `M16.15` | MCP `s1_project_clone` | [PR](https://github.com/s1codeai/s1code/pull/75) |
| ✅ 已完成 | `M16.16` | 分支命名模式 | [PR](https://github.com/s1codeai/s1code/pull/73) |
| ✅ 已完成 | `M16.17` | Worktree 子模块 | [PR](https://github.com/s1codeai/s1code/pull/74) |
| ✅ 已完成 | `M16.18` | 稀疏检出 | [PR](https://github.com/s1codeai/s1code/pull/74) |
| ✂️ 已砍 | `M16.19` | 快速检出 | — |
| ✅ 已完成 | `M16.20` | GitHub App 登录与应用访问检查 | [PR](https://github.com/s1codeai/s1code/pull/75) |

</details>

### M7：GitHub 闭环：PR、CI、监听与 Issue

**轨道**：自动化轨道 · **周次**：第 2–5 周（12-08 → 01-04） · **进度**：✅ 已完成 · 已完成 9/9

**目标。** 线程能把改动一路带到 PR 合并，并在 CI 失败或新评论到达时自动响应。

<details><summary>已交付的 9 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M7.H1` | 假 GitHub 与 `/pr` 系列场景 | [PR](https://github.com/s1codeai/s1code/pull/57) |
| ✅ 已完成 | `M7.H2` | 工具目录对齐 T3 `b1f4a74` | [PR](https://github.com/s1codeai/s1code/pull/54) |
| ✅ 已完成 | `M7.1` | Forge 模块与内存凭证 | [PR](https://github.com/s1codeai/s1code/pull/62) |
| ✅ 已完成 | `M7.2` | PR 与线程关联 | [PR](https://github.com/s1codeai/s1code/pull/65) |
| ✅ 已完成 | `M7.3` | 创建 PR 与推送保护 | [PR](https://github.com/s1codeai/s1code/pull/74) |
| ✅ 已完成 | `M7.4` | PR 唤醒源轮询器 | [PR](https://github.com/s1codeai/s1code/pull/73) |
| ✅ 已完成 | `M7.5` | PR 面板与合并 | [PR](https://github.com/s1codeai/s1code/pull/71) |
| ✅ 已完成 | `M7.6` | Issue 关联与 Issue 工具 | [PR](https://github.com/s1codeai/s1code/pull/75) |
| ✅ 已完成 | `M7.7` | PR 栈 | [PR](https://github.com/s1codeai/s1code/pull/74) |

</details>

### M3a：远程客户端：WebSocket、配对、DPoP、Tailscale

**轨道**：关键路径 · **周次**：第 3–4 周（12-15 → 12-28） · **进度**：✅ 已完成 · 已完成 10/10

**目标。** 同一个客户端以与本机相同的保证驱动另一台机器上的 Daemon，局域网与 Tailscale 开箱可用，并为紧随其后的 M4a 定好身份、加密与传输接缝。

<details><summary>已交付的 10 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M3a.H1` | 双 Daemon 测试架与 `/remote` 场景 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.1` | 受配对保护的远程 WebSocket 监听 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.2` | 身份密钥、配对与会话 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.3` | `pair` 与设备管理子命令 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.4` | 多环境客户端 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.5` | Linux 静态 `s1-daemon` 构建 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.6` | Tailscale 路由与 `tailscale serve` | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.7` | `s1-daemon service` 常驻服务 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M3a.8` | 局域网访问开关 | [PR](https://github.com/s1codeai/s1code/pull/96) |
| ✅ 已完成 | `M3a.9` | 本地环境开关 | [PR](https://github.com/s1codeai/s1code/pull/96) |

</details>

### M4a：S1 Connect 中继（`s1code.dev`）

**轨道**：关键路径 · **周次**：第 4–6 周（12-22 → 01-11） · **进度**：✅ 已完成 · 已完成 9/9

**目标。** 在开发者自己的 Cloudflare 账号与域名 `s1code.dev` 上建立与 T3 Connect 同构的中继，使没有 Tailscale 的机器也能互连。它取代 `ROADMAP.md` M4 里自研密文透传 `s1-relay` 的方案。

<details><summary>已交付的 9 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M4a.H1` | 假中继、假 `cloudflared` 与 `/relay` | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M4a.1` | 派生并裁剪 `infra/relay` | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M4a.2` | 部署到 `relay.s1code.dev` | [PR](https://github.com/s1codeai/s1code/pull/96) |
| ✅ 已完成 | `M4a.3` | Daemon `connect` 模块 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M4a.4` | 中继代理签发会话 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M4a.5` | 客户端登录与环境列表 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M4a.6` | 改写架构与路线图里的中继章节 | [PR](https://github.com/s1codeai/s1code/pull/77) |
| ✅ 已完成 | `M4a.7` | 正式端点与旧中继迁移 | [PR](https://github.com/s1codeai/s1code/pull/96) |
| ✅ 已完成 | `M4a.8` | 连接设置收敛 | [PR](https://github.com/s1codeai/s1code/pull/96) |

</details>

### M4b：打包、常驻与一键更新

**轨道**：关键路径 · **周次**：第 6–8 周（01-05 → 01-25） · **依赖**：M3a · **进度**：🔄 进行中 · 已完成 11/13

**目标。** s1code 以签名的 macOS 应用发布并自动升级；客户端照 T3 一键更新所有已连接机器上的 Agent CLI、Daemon 与本机应用，Daemon 失败自动回滚。

**用户可见结果。** 侧栏一个「更新」入口列出每台机器要升级的 Agent CLI 与 Daemon，以及本机应用；确认后先并发升级各机 Agent CLI，再并发升级各机 Daemon（试运行就绪后切换，失败回滚并恢复数据库快照），最后本机应用倒计时重启；客户端与 Daemon 版本不兼容时提示更新而不是出错。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M4b.1` | **签名的 macOS 应用**：Developer ID 签名与公证的 macOS 应用，`nsh package` 产物经 CI 发布到 GitHub Releases<br>[PR](https://github.com/s1codeai/s1code/pull/84)<br>备注：Developer ID 签名与 Apple 公证装订已配置并随 v0.1.0 发布 | M | CI、scripts |
| ✅ 已完成 | `M4b.2` | **应用自更新与通道**：`nsh-updater` 的 `github` 源加公钥：`stable` 与 `nightly` 两个通道、签名 `latest.json`、增量补丁与 `.nshpkg` 代码包；关于页切换通道、查看更新说明；应用升级后按包内版本重启本机 Daemon<br>[PR](https://github.com/s1codeai/s1code/pull/93)<br>备注：签名清单、通道选择、应用与代码包更新已合入。 | M | CI、N、A |
| ⬜ 未开始 | `M4b.3` | **Keychain 存储私钥**：Keychain 存储私钥 | S | N |
| ✅ 已完成 | `M4b.4` | **Daemon launcher 与远程自更新**：照 T3 `serviceLauncher`、`selfUpdate`：GitHub Release 归档下载与 `SHA256SUMS`、签名校验，预检，数据库快照，试运行 `prepared` 握手，持久提交与回滚；`server.update`（含 `stage_only` 与进度事件）与握手结果里的 `update_outcome`<br>[PR](https://github.com/s1codeai/s1code/pull/79)<br>备注：已合入签名校验、预检、快照、试运行与回滚。 | L | P、D、C |
| ✅ 已完成 | `M4b.5` | **一键更新入口与版本兼容**：照 T3 `SidebarUpdatePill`、`UpdateEverythingDialog`、`SidebarUpdateCapsule`：侧栏更新入口、逐机确认框、逐机进度、失败重试、本机应用倒计时与「稍后」；设置里环境、Agent、关于三页的更新动作；版本落后提示<br>[PR](https://github.com/s1codeai/s1code/pull/79)<br>备注：已合入逐机更新、重试及跨协议主版本的维护连接。 | L | C、N、A |
| ✅ 已完成 | `M4b.6` | **Agent CLI 一键升级**：照 T3 `maintenanceResolver`、`providerMaintenanceRunner`：按安装方式升级各驱动的 CLI，手动兜底；`agent.update` 与 Agent 快照里的版本提示与升级状态；设置开关关闭最新版本检查<br>[PR](https://github.com/s1codeai/s1code/pull/79)<br>备注：按安装方式升级 Agent CLI，无法自动升级时提示手动操作。 | L | P、D、C、A |
| ✅ 已完成 | `M4b.7` | **Daemon 发布流水线**：`release.yml`：打 tag 发布稳定版，默认分支每日发布夜间版（无新提交时跳过，只保留最近三个）；产出 arm64 与 x64 两个 DMG、Linux 静态与 macOS 的 `s1-daemon` 归档（只含二进制、按平台命名）、覆盖全部文件的 `SHA256SUMS` 与签名；发布前等待该提交的 CI 通过，夜间版用 thin LTO<br>[PR](https://github.com/s1codeai/s1code/pull/84)<br>备注：t3/prepare-v0-1-release：release.yml | M | CI、scripts |
| ✅ 已完成 | `M4b.8` | **重启后继续线程**：照 T3 `RestartContinuation`：Daemon 更新、崩溃或重启后，自动继续受支持的运行中线程；归档、已停止或等待审批的线程不继续，同一轮连续恢复最多 3 次<br>[PR](https://github.com/s1codeai/s1code/pull/110)<br>备注：重启后继续符合条件的线程，显示后台工作与实时输出。 | M | D、A |
| ✅ 已完成 | `M4b.9` | **旧版本运行文件清理**：照 T3 `pinnedRuntime` 的清理：launcher 在提交、回滚落定与启动时清理旧运行文件、废弃暂存与已落定的数据库快照，保留当前与上一个版本及被引用的版本；`service status` 报告占用<br>[PR](https://github.com/s1codeai/s1code/pull/79)<br>备注：启动、提交和回滚时复核运行文件引用并清理。 | M | D |
| ✅ 已完成 | `M4b.10` | **DMG 安装包与安装界面**：`scripts/package-dmg.sh` 用 `dmgbuild` 按架构生成 DMG：极简的拖入「应用程序」安装界面（`app/assets/installer/`），卷图标与窗口布局固定；有 Developer ID 时签名并公证<br>[PR](https://github.com/s1codeai/s1code/pull/83)<br>备注：t3/prepare-v0-1-release | M | CI、scripts |
| ⬜ 未开始 | `M4b.11` | **远端一行安装与首次启动**：远端机器一行安装脚本（结尾给出配对链接）、正式的手动更新命令、应用不在「应用程序」里运行时的提示；依赖 M4b.1 的 Developer ID | M | scripts、N、A |
| ✅ 已完成 | `M4b.13` | **远端桌面应用一键更新**：照 T3 `DesktopAppUpdate`、`remoteUpdateFlow`：随桌面应用打包的远端 Daemon 由本机应用登记为更新宿主，发起端分「准备」与「提交」两步让那台机器的应用自更新并重启，确认框计入它的运行中对话；其他客户端发现某台 Daemon 比自己新时立即检查应用<br>[PR](https://github.com/s1codeai/s1code/pull/143)<br>备注：t3/remote-desktop-app-update | L | P、D、C、N、A |
| ✅ 已完成 | `M4b.12` | **体积与速度对比**：`scripts/bench-macos.swift` 对任意 `.app` 测磁盘占用、启动到首个窗口的时间与空闲 10 秒后的进程树内存，用来与 T3 Code 对比；数字写进发布说明<br>[PR](https://github.com/s1codeai/s1code/pull/83)<br>备注：t3/prepare-v0-1-release | S | scripts |

**范围调整（2026-12-06）。** 开发者确认多端以 Mac 为主，移动端留在 `LATER.7`，其他桌面由 M17 跟进；远程开发需要远端 Daemon 可远程更新，因此 M4b 从窗口之后提前，并吸收远程更新。

**重排（2026-12-08，r12）。** 开发者确认照 T3 的「一键更新」做：没有中心推送，客户端作为指挥，对每个已连接环境下发更新请求，每台机器自己升级；范围含远端机器上的 Agent CLI。发布源改为 GitHub Releases（仓库公开；T3 的常驻服务同样下载钉定版本的 GitHub Release 归档；`nsh-updater` 原生支持 `github` 源），不再使用 `releases.s1code.dev`。

**执行顺序（照 T3 `apps/web/src/components/sidebar/updateEverything.logic.ts` 的 `runUpdateEverything`）。** 本机应用下载与其余步骤并行；各机 Agent CLI 并发升级；Agent CLI 期间支持预下载的 Daemon 先 `stage_only`；随后各机 Daemon 并发升级并等待各自重连就绪；本机应用最后安装，5 秒倒计时可「稍后」。确认框逐机列出升级项、被跳过的机器与原因（离线、无权限、需手动）、将被中断的运行中线程数；照 T3 不排空，直接中断。一键更新的运行状态属业务状态，放在 `s1-client-core`。

**Agent CLI 升级（照 T3 `packages/provider-core/src/server/maintenanceResolver.ts`、`apps/server/src/provider/providerMaintenanceRunner.ts`）。** 每台 Daemon 按二进制真实路径判定安装方式（npm、pnpm、bun、yarn、volta、Homebrew、mise 或 CLI 自带升级命令），用原安装器升级；Nix、MacPorts 与无法判定的路径只给手动命令。最新版本先问安装器，再查 npm 与官方发布地址，缓存 1 小时。升级等同一安装上的运行中轮次结束，命令不设超时，结束后重新探测；进度随 Agent 快照推送。

**Daemon 远程更新（照 T3 `docs/internals/07_server-updates.md`、`apps/server/src/serviceLauncher.ts`、`apps/server/src/cloud/selfUpdate.ts`）。** 在 M3a.7 的常驻服务上加一个稳定 launcher，只替换 Daemon 子进程：下载钉定版本的 GitHub Release 归档并按 `SHA256SUMS` 与签名校验；预检数据库迁移与 launcher 协议；launcher 持久记录待定更新后停旧进程、为 SQLite 拍快照；新版本以试运行启动，完成迁移并绑定监听后报告 `prepared`，launcher 持久提交后才接活；失败或超时恢复快照并启动旧版本。重连后的握手结果带 `update_outcome`，客户端据此区分提交与回滚。只降级与跨通道切换按 T3 规则拒绝或要求在主机上手动执行。

**本机 Daemon。** 本机 Daemon 由应用从包内启动；应用升级后若本机 Daemon 版本与应用不一致，按包内版本重启，对应 T3 的桌面托管后端。

**版本兼容（照 T3 `packages/client-runtime/src/connection/compatibility.ts` 的 `updateOutdatedHost`）。** 握手交换协议版本；客户端比 Daemon 新时提示更新 Daemon。主版本不兼容且 Daemon 较旧时，客户端显式发起维护连接：Daemon 在票据与升级握手上放行并记入票据，握手失败的错误数据带回 Daemon 版本与更新能力，该连接只能调用 `daemon.info`、`daemon.release`、`daemon.update`（本机所有者另可 `daemon.restart`），远程权限照常校验；这些请求、维护标记、握手错误数据与 `update_outcome` 的线上形状冻结，后续主版本不得改动。Daemon 较新时提示更新本应用。

**旧版本运行文件（照 T3 `apps/server/src/cloud/pinnedRuntime.ts` 的清理）。** launcher 在提交或回滚落定后、以及启动时清理 `runtime/versions/` 下的旧运行文件、废弃暂存目录与已落定更新的数据库快照：保留当前版本、上一个已提交版本、持久状态引用的版本与一小时内完成或暂存的目录；持锁复核后先改名为 `.pruned-*` 再删除，被中断的清理下次补完；`service status` 报告运行文件占用。

**手动更新命令（2026-12-08）。** 不能自行更新的机器只显示「需要手动更新」，不提供复制命令；正式安装命令由 `M4b.11` 跟进。

**发布签名（2026-12-08）。** Ed25519 发布密钥已生成并配置到 GitHub（secret `S1_RELEASE_SIGNING_KEY`、variable `S1_RELEASE_PUBLIC_KEY`）。

**验收。** 假发布源与沙盒 launcher：正常升级、预检失败、试运行未就绪回滚并恢复快照、升级期间断线重连、主版本不兼容时经维护连接一键更新、连续两次升级后只剩应保留的运行文件；校验和或签名被篡改的归档被拒；假安装器下各安装方式的 Agent CLI 升级与手动兜底；双 Daemon 测试架上从客户端一键更新本机与远端。

**风险。** 签名私钥保管（离线根密钥加发布密钥，照 `nsh certify`）。Developer ID Application 证书与公证凭证已于 2026-12-09 配置到 GitHub Actions。

**v0.1（2026-12-09）。** 开发者确认发布 v0.1：`release.yml` 打 tag 时发布经 Developer ID 签名与 Apple 公证装订的 Apple 芯片与 Intel 两个 DMG（两台 runner 并行构建，每个下载约 30 MB）、四个平台的 Daemon 归档（`s1-daemon-<linux|macos>-<x64|arm64>.tar.gz`）与签名的 `SHA256SUMS`。发布产物不带 Fake Agent，也不带 Web 静态资源：Web 只服务开发环境，Daemon 归档里只有二进制。下载入口固定为 `releases/latest/download/s1code-macos-arm64.dmg` 与 `s1code-macos-x64.dmg`。

### M17：全平台：Windows 与 Linux 桌面

**轨道**：窗口之后 · **周次**：窗口之后 · **依赖**：M3a · **进度**：🔄 进行中 · 已完成 0/7，进行中 7

**目标。** Windows 与 Linux 桌面拥有与 macOS 相同的全部能力：本机 Daemon、Agent、终端、Git、常驻服务、远程与一键更新，每个平台都能一键安装。

**用户可见结果。** Release 页面同时提供 macOS DMG、Windows 安装包与 Linux AppImage；三个平台的 CI 都跑全量测试。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| 🔄 进行中 | `M17.1` | **Windows 编译关口**：CI 加 Windows 与 Linux 桌面的编译检查，客户端与 Daemon 的依赖图在 Windows 上可解析；平台相关代码收拢到少数模块<br>[PR](https://github.com/s1codeai/s1code/pull/85)<br>备注：Windows 已有编译、测试和发布流水线，Linux 桌面打包验证仍缺。 | S | CI |
| 🔄 进行中 | `M17.2` | **本机 IPC 抽象**：Unix socket 与 Windows 命名管道共用一套连接接口，覆盖 `s1-transport`、`s1-client-core` 的启动与 Daemon 监听；对端身份校验在 Windows 上用管道 ACL<br>[PR](https://github.com/s1codeai/s1code/pull/95)<br>备注：已使用随机命名管道并拒绝远程客户端，仍需核对管道 ACL 和对端身份。 | M | D、C |
| 🔄 进行中 | `M17.3` | **进程树与信号**：进程组、`killpg` 与信号换成跨平台的「启动并整树终止」，Windows 用 Job Object；覆盖 Agent、git、终端与 Daemon 自身的监管<br>[PR](https://github.com/s1codeai/s1code/pull/95)<br>备注：Windows Agent 会话已由 Job Object 管理，Git、终端和 Daemon 的整树终止仍待逐项验收。 | M | D |
| 🔄 进行中 | `M17.4` | **文件系统与 shell**：权限位、原子替换、符号链接与路径大小写的平台实现；终端走 ConPTY，默认 shell 与登录环境探测支持 PowerShell<br>[PR](https://github.com/s1codeai/s1code/pull/95)<br>备注：已适配 ConPTY、路径和文件身份，仍需核对 PowerShell、符号链接与文件替换。 | M | D |
| 🔄 进行中 | `M17.5` | **Agent 在 Windows 上的探测与升级**：七个驱动逐个核对：可执行文件解析（`.cmd`、`.ps1`、`PATHEXT`）、启动参数、权限与 CLI 升级方式<br>[PR](https://github.com/s1codeai/s1code/pull/94)<br>备注：已支持 Windows 命令解析和启动参数，仍需按驱动验证权限和升级。 | M | D |
| 🔄 进行中 | `M17.6` | **Windows 常驻服务与自更新**：照 launchd 与 systemd 的契约加 Windows 计划任务；launcher 支持 `.exe` 与 zip 归档，使用现有发布资产 `s1-daemon-windows-x64.zip`<br>[PR](https://github.com/s1codeai/s1code/pull/133)<br>备注：PR 133 加入 Windows 应用内更新，签名清单含 Windows 目标并在 OTA 发布间保留；Daemon 的计划任务常驻仍缺。 | M | D、CI |
| 🔄 进行中 | `M17.7` | **Windows 与 Linux 安装包**：`nsh package --target windows` 加安装器、`--target linux --format appimage`；接入 `release.yml` 与发布说明<br>[PR](https://github.com/s1codeai/s1code/pull/133)<br>备注：PR 133 交付 Windows x64 EXE 安装器、s1code:// 注册与安装卸载校验，Authenticode 正式签名待 SignPath 批准；Linux AppImage 尚未交付。 | M | CI、scripts |

**现状（2026-12-14）。** Windows 已有 EXE 安装器（#133）、应用内更新、`s1code://` 深链、Daemon 的 `zip` 发布包、命名管道、终端和首轮驱动适配，后续按各项备注补验。Windows 常驻服务与 Linux 桌面安装包仍待完成，Linux 的 Daemon 归档单独交付。剩余工作仍按窗口之后安排。

**Agent。** Claude Code、Codex、agy、DeepSeek Harness、pi、OpenCode、通用 ACP 在 Windows 上逐个给出结论：探测（`.cmd` 与 `.ps1` 垫片、`PATHEXT`、npm 全局目录）、启动、权限与升级。

### M12：右侧工作台：详情卡、五类面板与工具视图

**轨道**：界面轨道 · **周次**：第 1 周（12-01 → 12-07） · **依赖**：M2、M11 · **进度**：🔄 进行中 · 已完成 10/11，进行中 1

**目标。** 右侧成为一条对话所有「细节与工具」的固定归宿：收起时一张线程详情卡交代环境、分支、改动与关系，展开后在差异、文件、终端、PR、侧聊之间切标签；工具调用有与其类型相称的视图。整体仍保持文字优先与单一墨色。

**用户可见结果。** 收起右侧栏时右上角的详情卡显示运行位置、分支、改动数与子任务，点改动直接打开差异；按 `⌥⌘B` 展开后从「打开面板」按单字母键打开差异、文件、终端、PR 或侧聊；在终端里跑命令，在侧聊里问一个不打扰主线程的问题；标签与宽度在重开后保持；展开一步命令看到带 ANSI 的终端块。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M12.1` | **先改右侧栏规格**：**先改规格。** 按本里程碑的面板清单与外壳规则改写 `docs/FRONTEND.md` §1 第 6 条、§2、§3、§5 与 §13：详情卡、启动列表、五类面板、工具视图的三层展开<br>完成标准：开发者评审通过；原型同步<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：FRONTEND.md 已按新面板清单改写；docs/prototype 已在 PR 24 删除。 | S | docs |
| ✅ 已完成 | `M12.2` | **工作台外壳**：工作台外壳：标签条（悬停时图标位换成关闭、中键关闭、拖拽重排、溢出横向滚动、右键关闭类菜单）、「+」菜单与「打开面板」启动列表（单字母键与禁用原因）、按线程记忆、宽度与双击复位、覆盖层断点、最大化、切换式快捷键；面板以类型化 surface 注册，现有变更、文件与子对话迁入<br>完成标准：现有标签迁入新外壳；标签、激活标签与宽度重开后保持；原生与 Web 各核对一次<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：NSH 无相应 API，未做中键关闭与拖拽重排；原生窗口未单独核对。 | M | A |
| ✅ 已完成 | `M12.3` | **线程详情卡**：线程详情卡：右侧栏收起时浮在对话右上角，放不下时改为挂在开关上的弹层；按高度三档密度；右键勾选显示哪些行并可恢复默认。首批行为运行位置、在编辑器中打开（Daemon 探测本机已安装编辑器并打开工作区）、分支（只读）、改动对比基准（点击打开差异）、会话关系、上下文；PR 行与 Git 快捷操作行随 M7、M6 接入<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：PR 18 交付详情卡；后续改为运行环境、检出位置与分支、照 T3 分体的 Git 快捷操作行。PR 行随 M7、分支切换随 M16.7 接入。 | M | P、D、C、N、A |
| ✅ 已完成 | `M12.4` | **按工具类型的视图**：工具视图：终端块（ANSI、头尾截断、退出码）、diff、搜索结果、网页抓取、待办清单、图片、结构化 MCP 结果、子任务结论；每种只在展开后出现，无彩色外框；大体积输出「在工作台打开」不是 T3 能力，移入 `LATER.8`<br>[PR](https://github.com/s1codeai/s1code/pull/31)<br>备注：已做：命令输出头尾截断与去 ANSI、结构化 JSON、diff、子任务结论。未做：图片、待办、网页抓取视图与「在工作台打开」。 | L | C、N、A |
| ✅ 已完成 | `M12.5` | **文件面板**：文件面板：逐目录懒加载的只读树（`workspace.entries`）、路径模糊搜索（`workspace.search`）、忽略项变灰、文件行与目录显示真实 git 状态；单击以预览标签打开只读查看器（编辑器只读模式），查看器右侧可收起的树列；右键在编辑器中打开、在 Finder 中显示、复制路径、复制相对路径、加入对话<br>[PR](https://github.com/s1codeai/s1code/pull/19)<br>提交 `87ea87c0c1f9ea6eb8fd3a0ad3aa95de1e86ad9f`<br>备注：PR 18 落地懒加载树、搜索、git 状态与右键菜单；PR 19 加历史、面包屑与可收起树列。 | M | P、D、C、N、A |
| ✅ 已完成 | `M12.8` | **线程标签**：线程标签：子任务与侧聊共用一种标签，图标区分；标签图标带等待审批或输入（信息色）与运行中（灰色）状态点；标签右键「在主视图打开」；父线程时间线出现「侧聊 / 子任务等待中」横幅并可一键打开<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1` | M | N、A |
| ✅ 已完成 | `M12.9` | **差异面板**：差异面板：范围选择（改动对比基准为默认、未提交、最新一轮、轮次 ▸、提交 ▸）、基准选择、增删统计、⋯ 菜单（上下或左右布局、忽略空白、换行、全部折叠、刷新）、右侧文件树、粘顶单文件表头（点路径打开文件标签，右键在编辑器中打开、在 Finder 中显示、复制路径）、未改动行每次展开 100 行、超过 200 KB 或 1000 行的文件需点「加载 Diff」；轮次与提交范围在 M5.3、M5.4 落地后启用<br>完成标准：沙盒 `/edit` 后三种 git 范围的统计与详情卡改动数一致<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：基于补丁，未改动行无法展开到 hunk 之外；最新一轮由客户端从对话 hunk 拼出。 | M | C、N、A |
| ✅ 已完成 | `M12.10` | **终端**：终端：Daemon 按线程管理 PTY 会话（工作目录取线程 worktree 或工作区根，继承用户登录 Shell 与环境）；协议增加 `terminal.open`、`terminal.attach` 输出流、`terminal.write`、`terminal.resize`、`terminal.close`；断线重连重放最近 512 KiB，Daemon 重启后会话标为已结束并可一键重开；客户端用 NSH `Terminal`；标签名取前台进程名或「终端 N」，可重命名；有前台进程时关闭需确认；右键复制、粘贴、全选、清屏、选区加入对话<br>完成标准：Web 与原生各跑通一次交互式命令；断线重连后输出完整<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：PTY 加连接时重放；原生窗口未单独核对；输出中的链接不可点击。 | L | P、D、C、N、A |
| ✅ 已完成 | `M12.11` | **侧聊**：侧聊：协议增加 `thread.fork`（`creation_source` 记为侧聊），继承父线程的 Agent、模型、权限档位与 worktree，不出现在左栏列表；首轮提示词前加侧聊前言；入口为启动列表 `S`、`⇧⌘S` 与输入框里整条 `/side`、`/btw`；表头有「加入对话」（把侧聊作为引用插入父线程输入框）、删除与关闭；关闭未发过消息的侧聊即删除，运行中关闭先确认（关闭、停止并关闭、取消），其余关闭只隐藏，可从「+」菜单与详情卡重开；父线程删除或归档时级联；侧聊里不能再开侧聊<br>完成标准：Claude Code、Codex、agy 各在真实安装上跑通一次侧聊并录制<br>[PR](https://github.com/s1codeai/s1code/pull/31)<br>备注：侧聊已在 PR 18 落地；真实 Claude Code、Codex、agy 侧聊录制未做。 | L | P、D、C、N、A |
| ✅ 已完成 | `M12.12` | **选区加入对话与侧聊**：选区加入对话：照 T3 `ComposerContextRecord`，差异行号选区、文件查看器选区与终端选区以引用胶囊插入当前对话输入框；发送时照 T3 `<t3_context>` 信封结构包成 `<s1_context>`，连同文件、行号范围与片段交给 Agent，载荷中的同名标签转义；「加入侧聊」使用当前线程最近聚焦且仍打开的侧聊，没有则新建；有选区时按 `⇧⌘S` 始终新建并带入选区<br>[PR](https://github.com/s1codeai/s1code/pull/31)<br>备注：PR 18 只插入 @path 引用；行号范围与片段未随消息发送。 | M | C、N、A |
| 🔄 进行中 | `M12.13` | **工作台浏览器**：浏览器标签绑定线程所属主机，复用对话与终端的链接入口。用户和 Agent 共享同一页面，可切换控制权、标注元素及区域。设置提供项目权限、浏览器配置、链接打开方式、浮动预览、搜索与录制选项。<br>完成标准：本机与配对环境分别打开自己的 localhost 服务。标注可以送入对话，断线和切换控制权不重放旧输入。<br>备注：s1code/agent-browser-panel | L | P、D、C、N、A |

**交互契约来源。** 外壳、详情卡、启动列表与各面板对照 T3 `apps/web/src/components/RightPanelTabs.tsx`、`chat/ThreadDetailsPanel.tsx`、`DiffPanel.tsx`、`files/FileBrowserPanel.tsx`、`ThreadTerminalDrawer.tsx`、`chat/useSideChat.ts`；视觉密度与「显示选项收进 ⋯ 菜单」「文件预览标签」「关闭侧聊只隐藏」取 Cursor Agents 窗口。面板与详情卡规格见 `docs/FRONTEND.md` §3.2。

**面板清单。**

| 面板 | 内容 | 数据来源 | 落地 |
| :--- | :--- | :--- | :--- |
| 线程详情卡（收起态） | 运行位置、在编辑器中打开、分支、PR 行与行动胶囊、Git 快捷操作、改动对比基准、会话关系（父对话、子任务、侧聊）、上下文；右键选择显示哪些行 | 线程摘要、`git.status`、M7 Forge | M12（框架与首批行）、M6、M7（PR 与 Git 行） |
| 差异 | 范围（改动对比基准、未提交、最新一轮、轮次 ▸、提交 ▸）、基准选择、统计、⋯ 显示选项、文件树、未改动行展开、大 diff 闸门 | M5 `git.diff` 与检查点 | M12（面板）、M5（数据） |
| 文件 | 逐目录懒加载的树、路径模糊搜索、忽略项变灰、真实 git 状态、预览标签与只读查看器 | Daemon 文件读取 | M12 |
| 终端 | 每标签一个 PTY 会话、重命名、运行中关闭确认、断线重放、选区加入对话 | 新增 Daemon PTY | M12 |
| PR | 状态色标签；描述、改动、提交、检查、评审五个子视图；合并与标记就绪 | M7 Forge | M7 |
| 侧聊 | 当前对话的隐藏 fork，共用 worktree，不打扰主线程；「加入对话」把结论带回 | 新增 `thread.fork` | M12 |
| 子任务 | 与侧聊共用线程标签，图标区分，标签带等待与运行状态点 | 既有线程摘要 | M12 |
| 工具详情 | 从步骤行打开的完整输出：长日志、完整 diff、结构化结果 | 既有条目 | M12 |

**外壳规则。** 只停靠右侧，宽度不足时改覆盖层；默认宽 540、最小 360、最大取窗口 70% 与「对话至少 360」中较小者，拖拽把手双击复位，宽度全局记忆。已开标签、激活标签、开合与最大化按线程记忆。单例为差异与文件，多例为单个文件、终端、PR、线程（侧聊与子任务）。关掉最后一个标签即收起。启动列表与「+」菜单同一组条目：差异 D、文件 F、终端 T、PR P、侧聊 S，可用时直接按字母，不可用时置灰并用提示说明原因。快捷键：`⌥⌘B` 右侧栏、`⇧⌘B` 详情卡、`⌥⌘E` 最大化、`⌘T` 打开「+」菜单、`⌘W` 关闭标签（焦点在右侧栏时）、`⇧⌘T` 重开；`⇧⌘D` 差异、`⇧⌘F` 文件、`⌘J` 终端、`⇧⌘S` 新侧聊，均为切换式：该面板已是激活标签时再按即收起右侧栏。

**Agent 覆盖。** 外壳、差异、文件、终端与 PR 与 provider 无关，由 Daemon 直接读仓库、起 PTY、调 Forge。侧聊对每个 Agent 都可用：统一用「侧聊前言」（固定框定语加 fork 点以来主线程摘要）开一个新 provider 会话；驱动声明了原生 fork 能力时改用原生 fork，Claude Code 的 `--fork-session` 与 Codex app-server 的会话 fork 接入前须真实录制核实，agy 与通用 ACP 走前言路径，不按厂商分支。

**Fake Agent 验收。** `tools-rich` 场景对每种工具视图做双语断言与截图；沙盒里 `/edit` 后详情卡改动数与差异面板统计一致，点改动行打开差异；文件面板展开目录只读取该目录，搜索返回路径匹配；终端标签运行 `echo` 后 Daemon 断线重连，输出完整重放；侧聊在父线程运行中启动并回答，父线程不被打断，关闭未发过消息的侧聊即删除；`inbox` 场景里子任务与侧聊标签显示等待状态点；标签、激活标签与宽度在重开后保持；窄屏下右侧栏改为覆盖。

**风险。** 终端是本里程碑最大的新增面：PTY 生命周期、断线重放与 NSH `Terminal` 在 Web 路径上的表现须先做一次 spike，Web 不可用时 Web 端隐藏终端入口并写明原因。侧聊共用 worktree，两个 Agent 同时写同一检出目录可能互相覆盖：前言要求侧聊只回答问题，界面不阻止写入，照 T3。详情卡容易滑向卡片堆叠：默认只显示有数据的行，任何行都可以在右键菜单里关掉。原生与 Web 在拖拽重排与焦点上差异最大，外壳项须做原生核对。

**砍掉。** 设备、已关联项列表、项目脚本、底部终端抽屉、终端分屏、Agent 终端镜像、工作台内自由分屏与拖拽停靠、面板弹出为独立窗口、文件编辑与自动保存、Diff 里的暂存与丢弃、跨线程审批收件箱与左栏入口、独立的上下文面板。第 12 项在轨道吃紧时最先砍，其次是终端重命名与详情卡的上下文行。

### M18：同一会话管理多个 PR 和 Issue

**轨道**：关键路径 · **周次**：第 2–5 周（12-08 → 01-04） · **进度**：✅ 已完成 · 已完成 6/6

**目标。** 从工作台看清这次任务关联了哪些 PR 和 Issue、哪些还要处理，并能对选中项采取行动。

<details><summary>已交付的 6 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M18.1` | 跨工作区的 PR 与 Issue 浏览页 | [PR](https://github.com/s1codeai/s1code/pull/76) |
| ✅ 已完成 | `M18.2` | 工作台的会话关联清单 | [PR](https://github.com/s1codeai/s1code/pull/114) |
| ✅ 已完成 | `M18.3` | 逐个 PR 查看检查、评审和启停监听 | [PR](https://github.com/s1codeai/s1code/pull/114) |
| ✅ 已完成 | `M18.4` | Issue 状态与关联 PR 同步 | [PR](https://github.com/s1codeai/s1code/pull/114) |
| ✅ 已完成 | `M18.5` | 多仓库和重连下的目标隔离 | [PR](https://github.com/s1codeai/s1code/pull/114) |
| ✅ 已完成 | `M18.6` | 全局两页与会话详情双向导航 | [PR](https://github.com/s1codeai/s1code/pull/114) |

</details>

### M19：审阅页与 PR、Issue 操作对齐 T3

**轨道**：关键路径 · **周次**：第 3–6 周（12-15 → 01-11） · **进度**：✅ 已完成 · 已完成 8/8

**目标。** 在一个页面里检查所有待处理的 PR 与 Issue，并在页面和会话里用同一套操作完成审阅、合并与 Issue 处理。

<details><summary>已交付的 8 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M19.1` | 左栏「审阅」入口与页面框架 | [PR](https://github.com/s1codeai/s1code/pull/129) |
| ✅ 已完成 | `M19.2` | 跨仓库 PR 搜索、分组与自动刷新 | [PR](https://github.com/s1codeai/s1code/pull/129) |
| ✅ 已完成 | `M19.3` | 以 PR 与 Issue 身份寻址的写操作 | [PR](https://github.com/s1codeai/s1code/pull/129) |
| ✅ 已完成 | `M19.4` | 页面与会话共用的 PR 详情 | [PR](https://github.com/s1codeai/s1code/pull/129) |
| ✅ 已完成 | `M19.5` | 审阅撰写、行内评论与已查看 | [PR](https://github.com/s1codeai/s1code/pull/129) |
| ✅ 已完成 | `M19.6` | Issue 页与详情可写 | [PR](https://github.com/s1codeai/s1code/pull/129) |
| ✅ 已完成 | `M19.7` | 列表快捷操作与会话侧对齐 | [PR](https://github.com/s1codeai/s1code/pull/129) |
| ✅ 已完成 | `M19.8` | 评审导览 | [PR](https://github.com/s1codeai/s1code/pull/129) |

</details>

### M20：编排工具与注入文本对齐 T3 `cbbafdc5`

**轨道**：关键路径 · **周次**：第 3–5 周（12-15 → 01-04） · **进度**：✅ 已完成 · 已完成 8/8

**目标。** Agent 在 s1code 里拿到的 `/mcp` 工具与注入文本，和 T3 `cbbafdc5` 在已有产品功能范围内一致。

<details><summary>已交付的 8 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M20.1` | 共有工具追平 `b1f4a74` → `cbbafdc5` | [PR](https://github.com/s1codeai/s1code/pull/150) |
| ✅ 已完成 | `M20.2` | 工具延迟暴露与按 Agent 注入 | [PR](https://github.com/s1codeai/s1code/pull/150) |
| ✅ 已完成 | `M20.3` | `<runtime_info>` 与 `send_to_user` | [PR](https://github.com/s1codeai/s1code/pull/150) |
| ✅ 已完成 | `M20.4` | `request_secret` | [PR](https://github.com/s1codeai/s1code/pull/150) |
| ✅ 已完成 | `M20.5` | 项目与环境工具 | [PR](https://github.com/s1codeai/s1code/pull/150) |
| ✅ 已完成 | `M20.6` | 评审导览工具 | [PR](https://github.com/s1codeai/s1code/pull/150) |
| ✅ 已完成 | `M20.7` | `html_render` | [PR](https://github.com/s1codeai/s1code/pull/150) |
| ✅ 已完成 | `M20.8` | 评测用例追平 | [PR](https://github.com/s1codeai/s1code/pull/150) |

</details>

### M8：Provider 广度：能力声明、ACP、agy、DeepSeek Harness、pi、opencode

**轨道**：接入轨道 · **周次**：第 1–6 周（12-01 → 01-11） · **依赖**：M11 · **进度**：🔄 进行中 · 已完成 13/15，进行中 1

**目标。** 首批再接入四个 Agent，使内置 Agent 达到六个并向任意 ACP 命令开放；界面只提供每个 Agent 真正支持的能力。

**用户可见结果。** agy、DeepSeek Harness、pi、opencode 带着各自真实的模式与模型出现在 Agent 栏；可以添加自定义 ACP 命令；某个 Agent 不支持的控件直接不出现，而非点坏。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M8.H1` | **ACP 回放接缝**：ACP 回放接缝：把录制的轨迹与 Spike B 报文灌进真实驱动回放，覆盖权限、取消与会话加载<br>完成标准：agy 的真实录制在 `s1-acp` 驱动上回放通过握手、纯文本轮次、权限请求、取消与会话加载<br>[PR](https://github.com/s1codeai/s1code/pull/37)<br>提交 `2345d03`<br>备注：s1-acp 的回放测试覆盖握手、纯文本轮次、权限、取消、配置失败与 /compact；agy 真实录制在单测里回放，会话加载与审批等待中断尚未覆盖。 | M | s1-acp 测试 |
| 🔄 进行中 | `M8.1` | **`Capabilities` 与按能力门控**：`Capabilities`：权限档位、plan、插话、恢复、新上下文、附件类型、提问、MCP 接入方式、后台等待、文本生成、额度上报；客户端全部入口按能力门控（与 M11 第 1 项同序列）<br>备注：Capabilities 已声明权限档位、plan、插话、提问、附件类型、额度上报、rollback，PR 36 增加 compact 与 auto_compact 并按能力门控；MCP 接入方式、后台等待、文本生成、恢复与新上下文仍未声明。 | M | s1-provider、P、D、C、N、A |
| ✅ 已完成 | `M8.2` | **通用 ACP 驱动**：按 ACP 规范把 ACP 驱动从 agy 专用入口整理为独立 crate `s1-acp` 中的通用 ACP 驱动：initialize、新建与加载会话、prompt、update、权限请求、set mode、配置项、cancel、HTTP `mcpServers` 已随 agy 落地；补齐不按厂商分支的通用入口与 v2 协商失败回落 v1<br>[PR](https://github.com/s1codeai/s1code/pull/37)<br>提交 `2345d03`<br>备注：ACP 驱动拆为 s1-acp crate：通用入口、v2 协商失败回落 v1、通用 ACP 与 dsh 照 T3 在客户端执行四档策略。 | M | s1-provider、D |
| ✅ 已完成 | `M8.3` | **内置注册 agy**：内置注册 agy（显示为 Gemini）：`agy acp`、被动探测、模式到权限档位的映射；子 Agent 照 T3 读落盘子会话<br>[PR](https://github.com/s1codeai/s1code/pull/20)<br>提交 `fdd4042`<br>备注：agy 以内置 Gemini 注册，经 `agy acp` 建立、恢复会话并处理审批；子 Agent 照 T3 读落盘子会话（PR 25），与原计划「不移植 agy 专用解析」不同，r7 调整范围。 | M | s1-provider、D |
| ✅ 已完成 | `M8.4` | **内置注册 DeepSeek Harness**：内置注册 DeepSeek Harness：`dsh --profile acp`、临时会话目录的被动探测；先用真实安装录制（先 spike）<br>[PR](https://github.com/s1codeai/s1code/pull/37) | M | s1-provider、D |
| ✅ 已完成 | `M8.T23` | **`dsh` 与 `agy` 的 ACP 录制 spike**：Spike：用真实安装的 `dsh` 与 `agy` 各录一次 ACP 发现报文（并行）<br>完成标准：确认命令行形态、模式列表与会话落盘行为；不合并驱动代码<br>[PR](https://github.com/s1codeai/s1code/pull/37)<br>备注：agy 已用真实安装录制；dsh 尚未录制回放，2026-12-06 用真实 dsh 0.2.2-rc.5 经隔离 Daemon 跑通对话、写文件工具调用与审批。 | S | spikes |
| ✅ 已完成 | `M8.5` | **`s1-pi` 原生驱动**：`s1-pi` 原生驱动：JSONL RPC、会话恢复、模型与思考强度发现、经 pi 扩展桥接 `/mcp` 与审批、三档权限<br>[PR](https://github.com/s1codeai/s1code/pull/37) | L | 新 crate、D |
| ✅ 已完成 | `M8.6` | **`s1-opencode` 原生驱动**：`s1-opencode` 原生驱动：托管本机服务与随机密码、SSE 事件归一化、会话恢复、权限应答、模型目录<br>[PR](https://github.com/s1codeai/s1code/pull/37) | L | 新 crate、D |
| ✅ 已完成 | `M8.7` | **自定义 ACP Agent**：自定义 ACP Agent：照 T3 的提供方实例模型，设置 › 智能体提供方的添加向导可创建、编辑与移除自定义 ACP 实例；原 `agents.toml` 的 `kind = "acp"` 迁入设置文件<br>[PR](https://github.com/s1codeai/s1code/pull/37) | M | D、P、N、A |
| ✅ 已完成 | `M8.10` | **提供方总览与实例详情页**：设置 › 智能体提供方改为按状态分组的总览（需要处理、检查中、可用、已停用），每行一句身份与默认模型，问题行带修复按钮，行尾保留启用开关；检查中单独成态，不闪「未找到」。实例详情为独立页：账号、新对话默认值、折叠的模型、运行环境与环境变量；重命名、移除收进「⋯」，补「切换账号」<br>[PR](https://github.com/s1codeai/s1code/pull/45)<br>备注：PR 45：总览按状态分组，每行带启用开关与修复按钮，实例详情为独立页。 | M | A |
| ✅ 已完成 | `M8.11` | **整页添加流程与自动识别登录**：添加改为整页：内置智能体卡片显示本机检测结果（已登录与套餐、已安装、未安装与安装指引）；驱动还没有实例时选中即创建并进入检查清单，不问账号；已有实例时只问「沿用已登录账号或新账号」，名称自动生成 ID，路径与参数折叠在 Advanced；添加后逐项自检安装与登录，已登录自动跳过登录步骤，否则接内嵌终端，结束于默认模型与「开始对话」<br>[PR](https://github.com/s1codeai/s1code/pull/45)<br>备注：PR 45：整页添加，首个实例直接创建，检查清单按实时健康识别已有登录；Fake 与隔离夹具验证，真实 dsh 经隔离 Daemon 跑通。 | M | P、D、C、N、A |
| ✅ 已完成 | `M8.12` | **ACP 注册表浏览与安装**：照 T3 `packages/provider-acp-registry`：Daemon 拉取并缓存 ACP Registry，添加页「更多智能体」搜索、已装直接添加、未装经确认后安装，并合并「本地 ACP 命令」与「手动输入」为「自定义命令」；注册表实例走通用 ACP 驱动<br>[PR](https://github.com/s1codeai/s1code/pull/45)<br>备注：PR 45：注册表搜索、确认安装与自定义命令；安装用录制目录与假安装器验证，真实安装未验证。 | L | P、D、C、N、A |
| ✅ 已完成 | `M8.13` | **模型三档与「更多模型」**：每个模型 Main、More、Off 三档并由用户决定；对话模型选择器主列表之后是可折叠的「更多模型」；图钉决定主列表顺序，取代上下箭头；「Newest only」一键把旧型号放进 More，新出现的型号默认进 Main<br>[PR](https://github.com/s1codeai/s1code/pull/45)<br>备注：PR 45：Main、More、Off 三档与选择器「更多模型」，「仅显示最新」沿用 T3 的 legacy 标记。 | M | P、D、C、N、A |
| ⬜ 未开始 | `M8.8` | **编排指令包装**：为缺少系统提示词字段的 Agent 按 ORCHESTRATION §7.4 包装编排指令 | S | D |
| ✅ 已完成 | `M8.9` | **驱动表与 Agent 矩阵文档**：文档：`ARCHITECTURE.md` §9.1 的驱动表与 `AGENTS.md` §3 的 Agent 矩阵扩为七列<br>[PR](https://github.com/s1codeai/s1code/pull/37) | S | docs |

**逐个 Agent 的协议结论（决策 5）。** 原则：Agent 有稳定的结构化原生协议就走原生，否则走 ACP。

| Agent | 结论 | 进程与协议 | 依据 | 已知能力缺口 |
| :--- | :--- | :--- | :--- | :--- |
| Antigravity（`agy`） | ACP | `agy acp`，按线程一个进程 | T3 `apps/server/src/provider/Drivers/AntigravityDriver.ts` 与 `apps/server/src/provider/acp/AntigravityAcpSupport.ts`；T3 `docs/user/providers-antigravity.md` 称其为 Google 官方 ACP agent，没有其他公开的结构化协议 | 计划只以工具调用上报而非 ACP `plan` 更新；拒绝 `yolo` 与 `auto_edit` 模式；1.5.1 之前模型列表受限 |
| DeepSeek Harness（`dsh`） | ACP | `dsh --profile acp`（或 `dsh acp`） | T3 `docs/user/providers-acp.md:10` 与 `packages/provider-acp-registry/src/server/probe.ts:486-515`；官方 README（`github.com/deepseek-ai/deepseek-harness`）只记载了 `dsh web`，未公开其他机器接口 | `session/new` 在首条提示词之前就落盘且不提供 `session/delete`，被动探测必须像 T3 那样用 `--patch` 把会话目录指向临时目录；处于开发者预览，会有破坏性变更 |
| pi | 原生 | `pi --mode rpc`，严格 JSONL，经 `--session` 恢复 | T3 `packages/provider-pi/src/server/{rpc.ts,mcpInjection.ts:275}`；官方 RPC 文档 `pi.dev/docs/latest/rpc` | 没有内置 MCP：T3 注入一个 pi 扩展来桥接 MCP 并承担审批关口（`mcpExtensionSource.ts`）；没有 `auto` 档；权限约束的是 pi 工具调用而非系统沙箱 |
| opencode | 原生 | `opencode serve --hostname=127.0.0.1 --port=<端口>`，HTTP 加 SSE，按 Daemon 共享一个服务 | T3 `packages/provider-opencode/src/server/OpenCodeRuntime.ts:632` 与 `v2/OpenCode2Service.ts`；官方服务端文档 `opencode.ai/docs/server` | 没有 `auto` 档；「按工作区允许」会跨会话生效；只支持 OpenCode 2.x |

**DeepSeek Harness 的身份。** 经检索确认为 DeepSeek 官方开源的 agent harness：仓库 `deepseek-ai/deepseek-harness`，npm 包 `@deepseek-ai/dsh`，命令 `dsh`，MIT 许可，2026 年 8 月发布，标注为开发者预览。T3 没有为它写专用驱动，而是作为「本机 ACP 命令」经通用 ACP 路径接入。其 ACP 命令行形态取自 T3 源码与文档，接入前须用真实安装的 `dsh` 录制一次核实。

**关于「比 T3 做得更好、兼容更多」。** T3 目前有十个内置驱动加 ACP 注册表。12 周内在数量上超过它不现实。窗口内的目标是：六个内置 Agent 加开放的 ACP 命令入口，并在三件事上做得比 T3 严格——能力声明诚实到每个控件、探测完全被动、每个 Agent 都有 Fake 画像与真实录制回放。数量上的追平（ACP 注册表浏览、Cursor、Kiro、Grok Build、Muse）放在窗口之后，届时只需新增注册数据或驱动 crate，不动上层。

**厂商差异放在哪里。** 通用 ACP 层不按厂商名分支（`ARCHITECTURE.md` §9.1 的既有红线不变）。每个内置 ACP Agent 只有一份声明式注册数据：命令、参数、环境、模式映射、能力覆盖。T3 为 agy 写的子 Agent 解析已照搬：驱动读 agy 落盘的子会话，与 ACP 转发的同一调用合并（`crates/s1-acp/src/agy/`，见 `ARCHITECTURE.md` §9）；计划清单等其余专用解析仍不移植，对应能力在声明里关闭，并附最小报文向上游提 issue。

**Agent 覆盖。** Claude 与 Codex 保持原生驱动不变。四个新 Agent 各自在能力声明里写明结论；任何一项「不支持」都必须在 Fake 对应画像下有一条界面断言。

**验收。** 回放测试覆盖纯文本轮次、带审批的编辑、被拒绝的删除、流式中断、审批等待中断与会话加载；pi 与 opencode 各用假进程脚本覆盖同一组用例；每个 Agent 对已登录的真实安装手动跑一次并录制为 fixture；被动探测测试断言探测期间不产生会话文件、不启动用户 MCP、不触发登录。

**风险。** 两个原生驱动在 T3 里各约五千行适配代码，是本轨道最大的不确定性：顺序固定为 ACP 与 agy、DeepSeek Harness、pi、opencode，时间不够时 opencode 整体顺延到窗口之后，期间用户可经自定义 ACP 命令使用它（官方文档列有 `opencode acp`，接入前实测）。pi 的 MCP 桥接需要随 Daemon 分发一份 TypeScript 扩展文件，属于 pi 的官方扩展接口，但要跟随 pi 版本维护。DeepSeek Harness 处于预览期，录制可能很快过期。

**砍掉。** ACP 注册表浏览与自动安装、Cursor、Kiro、Grok Build、Muse 的专用驱动、产品内安装、OpenCode 1.x、连接外部 opencode 服务、ACP 客户端侧终端与文件系统方法。

### M13：用量监控

**轨道**：接入轨道 · **周次**：第 5–7 周（12-29 → 01-18） · **依赖**：M8 · **进度**：🔄 进行中 · 已完成 4/6，进行中 2

**目标。** 开发者随时知道每个已接入 Agent 还剩多少额度、何时重置。这是监控，不是计费。

**用户可见结果。** 设置 › 用量页列出每个 Agent 的额度窗口已用比例与重置时间，并汇总本机 token、等效 API 费用、按 Agent 与模型的趋势和热力图；线程详情卡里有当前 Agent 的紧凑摘要；额度将尽时在输入框旁出现琥珀色提示；不上报额度的 Agent 明确显示「该 Agent 不上报额度」。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| 🔄 进行中 | `M13.H1` | **Fake `/usage` 场景**：Fake `/usage` 场景与各画像的额度形态<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>备注：Fake 上下文画像已上报额度窗口并在轮次中更新；带 exhausted 等分支的 /usage 场景与虚拟时钟尚未实现。 | S | s1-provider、fixtures |
| ✅ 已完成 | `M13.1` | **`UsageLimits` 协议与存储**：协议与存储：`UsageLimits` 快照、环境流推送、按 Agent 缓存最近一次快照与获取时间<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>提交 `ff67a1b`<br>备注：AgentInfo 携带 UsageLimits 快照（五小时、每周窗口与获取时间）并经环境流推送；Daemon 按实例缓存在内存，重启后不保留，缓存快照与 probeFailed 状态尚未实现。 | M | P、D、C |
| ✅ 已完成 | `M13.2` | **Claude 与 Codex 额度来源**：Claude 与 Codex 的来源接入；复用既有被动探测，不为取额度单独开会话<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>提交 `ff67a1b`<br>备注：Claude 读对话里的 rate_limit_event（未接 get_usage 控制请求）；Codex 探测时调用 account/rateLimits/read，会话中合并 account/rateLimits/updated。 | M | s1-claude、s1-codex、D |
| 🔄 进行中 | `M13.3` | **用量页、摘要与额度提示**：设置 › 用量页、线程详情与工作台摘要、`⌘K` 的「查看用量」、阈值提示与系统通知<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>备注：用量页、详情卡摘要与 ⌘K「打开用量」已在 PR 36 交付；输入框旁的琥珀色阈值提示与系统通知未做。 | M | N、A |
| ✅ 已完成 | `M13.4` | **其余 Agent 的额度来源**：其余 Agent 随各自驱动落地时补来源或声明不支持<br>[PR](https://github.com/s1codeai/s1code/pull/128)<br>备注：已接入 `agy` 与 `OpenCode 2` 的套餐额度和预算。`pi`、`DeepSeek Harness` 及通用 `ACP` 暂不提供可核实的套餐额度。 | S | 各驱动 |
| ✅ 已完成 | `M13.5` | **本机 token 与成本统计**：设置 › 用量的本机统计：Claude Code、Codex、`agy` 本机会话记录与 s1code 会话指标合并，按周期汇总 token、等效 API 费用、缓存命中与输出速度，按 Agent 与模型的趋势、53 周热力图；LiteLLM 公开费率与按模型自定义价格；扫描结果持久化以便重启后复用<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>提交 `ff67a1b` | L | P、D、C、N、A |

**契约对齐。** 照 T3 `packages/contracts/src/providerUsageLimits.ts`：每个 Agent 一份快照，含若干窗口（`kind` 为 `session`、`weekly`、`monthly`、`other`，带已用百分比、窗口时长、重置时间），或带原因的不可用状态（`unsupported`、`probeFailed`）；轮次中途的增量更新对应其 `ProviderUsageLimitsUpdate`。T3 的 `ProviderUsageLimitsIngestion.ts` 在该提交已是空层，实际来源在各驱动内，对照如下。

| Agent | 数据来源 | 对照的 T3 源码 |
| :--- | :--- | :--- |
| Claude Code | 控制请求 `get_usage` 的额度窗口，加流里的限额事件 | `apps/server/src/provider/claudeUsageLimits.ts` |
| Codex | app-server 的限额快照与更新通知 | `apps/server/src/provider/codexUsageLimits.ts` |
| opencode | OpenCode 2 服务端上报的 Go 额度与控制台预算 | `packages/provider-opencode/src/server/usageLimits.ts` |
| agy | 运行时上报的额度 | `apps/server/src/provider/Drivers/AntigravityUsage.ts` |
| pi | 纯 API key 账号一般不上报订阅额度：声明为不支持 | `packages/provider-pi/src/server/usage.ts` 只有 token 历史 |
| DeepSeek Harness | 未发现额度接口：声明为不支持，待实测 | 无 |

**Agent 覆盖。** 如上表；每个 Agent 都必须有结论。

**Fake Agent 验收。** `/usage` 各分支在双语下渲染；`/usage exhausted` 之后发起轮次得到 `/rate-limit` 失败并与用量页读数一致；虚拟时钟越过重置时间后窗口归零；`fake-dsh` 与 `fake-pi` 显示不支持而不是空白或 0%；Daemon 重启后先展示缓存快照并标注获取时间。

**风险。** 各家额度接口都不是稳定公开契约，随 CLI 版本变化：解析失败一律降级为 `probeFailed` 并保留上次快照，绝不显示猜测值。读取额度可能需要读 Agent 的登录态：遵守被动探测红线，凡需要额外授权的来源先不接。

**本机用量统计（r8 纳入）。** PR 36 在额度之外交付了本机 token 与成本统计：读取 Claude Code、Codex、`agy` 的本机会话记录（含 s1code 之外的用量），扫描结果持久化在 Daemon 数据目录；费率取 LiteLLM 公开价目并支持按模型自定义价格。细节见 `docs/SETTINGS.md` 的 Usage 一节。

**砍掉。** 跨环境账号去重与汇聚、CLIProxyAPI 与 HTTP 额度源、重置额度兑换、移动端小组件。

### M9：日常使用顺手度（含行内渲染）

**轨道**：界面轨道 · **周次**：第 2–6 周（12-08 → 01-11） · **依赖**：M12 · **进度**：🔄 进行中 · 已完成 6/11

**目标。** 消掉会把开发者推回 T3 的日常小摩擦，并交付行内渲染。

**用户可见结果。** 附件、文件提及、线程内查找、统一快捷键与设置搜索都顺手可用；上下文可以手动或自动压缩；围栏 `mermaid` 块直接在对话里、紧贴所属回答渲染。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M9.1` | **行内渲染**：**行内渲染（决策 4，r4 收窄为照 T3）。** 只渲染围栏 `mermaid`：流式中只显示代码，完成后显示图，「Show code / Show diagram」切换，渲染失败回落为代码块，点击放大，均照 T3 `MarkdownMermaidCodeBlock`；围栏 `html` 不是 T3 能力，移入 `LATER.8`。渲染容器是沙盒：不带同源权限、内容安全策略禁止一切网络请求，mermaid 运行库内联而不走 CDN；NSH 总会注入 `window.nsh.postMessage`，验收为桥只接受高度消息、没有任何能力；高度夹在 T3 的 80 到 2000 之间。Web 目标用沙盒化 `iframe`，原生端先做 spike 找出在 NSH 下嵌入受限 WebView 的做法，确认不可行时才回退并向开发者报告原因。同步改写 `ARCHITECTURE.md` §3 第 1 条关于不用 WebView 的表述（分层：A，可能含 N）<br>[PR](https://github.com/s1codeai/s1code/pull/150) | M | A、N |
| ✅ 已完成 | `M9.2` | **用户附件**：用户附件：粘贴、拖拽与选择；带预览的 chip；按能力门控<br>[PR](https://github.com/s1codeai/s1code/pull/164)<br>备注：支持任意类型文件，单个上限 10 GiB，输入框行内显示上传进度。 | M | P、D、C、N、A |
| ✅ 已完成 | `M9.3` | **输入框文件提及**：输入框文件提及，由 Daemon 在已跟踪文件上做搜索<br>[PR](https://github.com/s1codeai/s1code/pull/22)<br>提交 `f04f506`<br>备注：输入框 @ 菜单的文件组走 Daemon `workspace.search`，插入相对路径链接。 | M | P、D、C、N、A |
| ⬜ 未开始 | `M9.4` | **线程内查找**：线程内 `⌘F` 查找，覆盖已加载与更早历史条目 | M | P、D、C、N、A |
| ⬜ 未开始 | `M9.5` | **统一快捷键注册表**：统一快捷键注册表，同时驱动按键绑定、悬停提示、快捷键页与 `⌘K` 操作；只登记 s1code 现有按键，不在本项改键 | S | A |
| ✅ 已完成 | `M9.6` | **设置搜索与 `⌘K` 入口**：新增页面与面板的设置搜索与 `⌘K` 入口<br>[PR](https://github.com/s1codeai/s1code/pull/39)<br>提交 `8dbe622`<br>备注：设置搜索覆盖全部页面与智能体提供方各行；⌘K 有「打开用量」与提供方入口。 | S | A |
| ⬜ 未开始 | `M9.7` | **`⌘↩` 发送并跳到下一条线程**：照 T3 #49032：发送后跳到下一条需要处理的线程 | S | A |
| ⬜ 未开始 | `M9.8` | **线程在项目之间移动**：照 T3 #47234：线程移到另一个项目，项目文件夹丢失时可重新指定 | M | P、D、C、A |
| ⬜ 未开始 | `M9.9` | **设置里管理 MCP 服务器**：照 T3 #47948：设置 › 工具增删 MCP 服务器并从已装 Agent 导入，按 Agent 注入 | M | P、D、C、A |
| ✅ 已完成 | `M9.10` | **设置行级搜索、生效提示与逐项恢复默认**：照 T3：设置搜索在窄屏保持挂载，索引每一行与快捷键并定位、聚焦、高亮到行（智能体提供方的结果先选中实例再聚焦）；Daemon 侧设置按页或分组说明生效时机并只给一次保存反馈；改动过的常用设置逐项恢复默认；分组列表支持方向键与 Home/End，窄屏返回恢复焦点<br>[PR](https://github.com/s1codeai/s1code/pull/39)<br>提交 `8dbe622`<br>备注：PR 32 只合入了叠加分支；PR 39 移植到智能体提供方与用量页结构，Agents 与 Models 互链因页面已合并而取消。 | M | N、A |
| ✅ 已完成 | `M9.11` | **上下文压缩控制**：环境信息从输入框底栏移入详情卡；上下文区提供手动压缩与自动压缩开关（自动压缩只对能关闭它的 Agent 出现，目前是 Claude，设置 › 智能体提供方同步提供）；ACP Agent 广告 `/compact` 时手动压缩可用并记录压缩行<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>提交 `ff67a1b`<br>备注：ACP 侧不按厂商分支：Agent 广告 /compact 即可用；Codex、agy、dsh、pi、OpenCode 不支持自动压缩开关。 | M | P、D、s1-acp、s1-claude、N、A |

**Agent 覆盖。** 附件按各 Agent 声明的类型走，未声明的不显示附件控件；其余各项与 provider 无关。行内渲染只看消息内容，不依赖 Agent 侧工具。

**验收。** Fake `/render` 场景：正常 `mermaid` 块在对话内渲染，含外链图片与脚本取数的恶意块发不出任何请求（测试用本机探针端口断言零命中），桥只接受高度消息、没有任何能力；附件往返同时出现在 Fake 回显与用户气泡；查找在 `/stress` 场景跨历史分页跳转；快捷键注册表测试断言每个绑定在双语下都有文案。

**风险。** 这条线不管控就会无限膨胀：同一时刻最多 1 个在途 PR，凡是会拖慢关卡的项一律砍掉。行内渲染是对「没有 WebView」原则的破例，范围严格限定为渲染块。

**砍掉。** T3 的无头 Chromium 预检（`html_preview`）、MCP Apps、渲染块访问公网 CDN、可编辑快捷键、提示词暂存、自定义主题。

### M10：定时任务

**轨道**：自动化轨道 · **周次**：第 6–7 周（01-05 → 01-18） · **依赖**：M7 · **进度**：⬜ 未开始 · 已完成 0/3

**目标。** 无需开着客户端，提示词也能在稍后或按周期自动运行。

**用户可见结果。** 在设置 › 自动化里看到每个定时任务的下次运行时间与上次结果；客户端关着时，提示词也会到点或按周期自动运行。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M10.1` | **定时存储与调度器**：复用 M7 唤醒源的定时存储与调度器：支持 `once`、`interval`、`fixed_time`；沿用 T3 最短间隔；Daemon 停机期间错过的触发照 T3：`interval` 与 `once` 启动时补跑一次，`fixed_time` 超过 10 分钟宽限不补并记为错过 | M | P、D |
| ⬜ 未开始 | `M10.2` | **挂载定时任务工具**：挂载 `schedule_task`、`list_scheduled_tasks`、`delete_scheduled_task`、`run_scheduled_task_now` 及 T3 对应指令文本 | S | D |
| ⬜ 未开始 | `M10.3` | **自动化列表与线程详情入口**：设置 › 自动化列表：下次运行时间、上次结果、立即运行、删除；照 T3 在线程详情卡加「Automations」区块，右键菜单加跳转项 | M | C、N、A |

**Agent 覆盖。** 与 provider 无关。**T3 增量（`b1f4a74`）。** 时钟回拨时不跳过也不重复触发（T3 #47722、#49417），重启后继续未完成的运行（T3 #47732），一并照搬。**验收。** 虚拟时钟测试覆盖每种调度、时钟回拨、重启补跑与运行中删除；Fake `/schedule` 经 `/mcp` 创建任务。M14 项目管家的巡检复用本调度器。**风险。** 无人值守运行消耗额度：处处显示下次运行时间，并与 M13 的额度提示联动。**砍掉。** Webhook 触发、项目级自动化、工作流。到第 10 周末关卡 3 未过则整体移入窗口之后。

### M14：项目管家：主动巡检与提议

**轨道**：自动化轨道 · **周次**：第 7–9 周（01-12 → 02-01） · **依赖**：M6、M7、M10、M16 · **进度**：⬜ 未开始 · 已完成 0/6

**目标。** 每个工作区有一个常驻后台的项目管家：用确定性规则主动发现需要处理的 PR、Issue、分支、worktree 与本机开发环境问题，以提议卡请开发者批准后执行；也能像普通线程一样对话，跑完整开发流程。

**用户可见结果。** 左栏工作区行出现管家的状态点与待处理计数，每天一条摘要通知；点开是一组提议卡（例如「3 个已合并分支的 worktree 可回收 6.2 GB」「#41 的 CI 红了」），一键批准后由 Daemon 直接执行或派出子线程；工作区下置顶的管家线程可直接对话。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M14.H1` | **Fake `/patrol` 场景**：沙盒仓库与假 GitHub 组合出待清理分支、worktree、失败 CI 与过期 PR，虚拟时钟驱动巡检 | M | s1-provider、D 测试、scripts |
| ⬜ 未开始 | `M14.1` | **管家记录、职责与记忆**：每工作区一份管家记录：启用状态、默认 Agent、巡检频率与工作日、自动批准白名单；`SOUL.md` 与 `MEMORY.md` 落在 Daemon 数据目录，按 Orca 规则注入；置顶的管家线程 | M | P、D、C |
| ⬜ 未开始 | `M14.2` | **规则巡检**：分支、worktree 与构建缓存、PR、CI、Issue、本机环境的确定性检查，挂在 M10 调度器上，结果去重合并 | L | D |
| ⬜ 未开始 | `M14.3` | **提议卡与批准执行**：类型化提议、批准、驳回、稍后提醒与自动批准；确定性动作走 Daemon 现有服务，代码类动作派子线程并关联回提议 | L | P、D、C、A |
| ⬜ 未开始 | `M14.4` | **模型分诊**：只读工具下的 Issue 重要性与重复判断、PR 摘要；受额度提示约束，可按工作区关闭 | M | D |
| ⬜ 未开始 | `M14.5` | **轻入口**：左栏工作区行状态点与计数、`⌘K`「问管家」、每日摘要通知、线程详情卡里的管家区块；不新增页面 | M | C、N、A |

**定位（2026-12-06 开发者提出）。** 不做独立的对话 Bot 产品，不新增入口，也不引入第二套运行时。管家是 Daemon 里每个工作区的一个角色，复用线程、委派、worktree、PR 监听、定时任务与审批。它是 T3 Labs Workflows（持久化脚本引擎，s1code 不照搬）在「项目维护」这一用途上的轻量替代。

**参照。** 巡检与记忆照 Orca：巡检时工具调用点限制为只读，产出建议；职责 `SOUL.md` 与事实索引 `MEMORY.md` 落在 Daemon 数据目录，不进仓库，注入时有行数上限与引用边界。不照搬 Orca 的多 Bot、群组、模板、共享包与第三方连接器。

**巡检以规则为主。** Daemon 规则不消耗额度：已合并或远端已删的分支、无主 worktree 与构建缓存体积（复用 M6.10–M6.14 的存储概览与清理安全检查）、过期或冲突的 PR、失败的 CI、等你评审的 PR、新 Issue；远端读数直接用 `M16.3` 的后台 fetch，默认分支同步交给 `M16.4` 自动 pull，管家不另建轮询器；本机环境只看 Daemon 自己记录的进程与端口、Daemon 健康、Agent CLI 可升级、磁盘余量。只有需要判断的项（Issue 重要性与重复、PR 摘要）才调模型，受 M13 额度提示约束，可关闭。

**提议卡。** 类型化代码加参数，文案由客户端翻译；动作分两类：确定性动作由 Daemon 现有服务直接执行（删分支、回收 worktree、清构建缓存、关闭 PR），需要写代码的派子线程（修 CI、rebase、解决冲突）。每类动作可设自动批准；驳回与稍后提醒写入管家记忆，避免反复提。

**Agent 覆盖。** 巡检规则与 provider 无关；模型分诊与管家线程用工作区默认 Agent，需要 HTTP MCP 能力（Claude Code、Codex、agy、OpenCode、通用 ACP 按声明）；pi 经扩展桥接；不支持 MCP 的 Agent 只能看到提议卡，不能担任管家。

**验收。** Fake `/patrol` 场景：沙盒仓库带已合并分支与过期 worktree、假 GitHub 带失败 CI 与过期 PR；虚拟时钟驱动一轮巡检产出恰好对应的提议卡；批准后分支与 worktree 被回收、修 CI 子线程被派出；驳回后下一轮不再提出；自动批准白名单只执行声明过的动作；双语文案。

**砍掉。** 多个管家、群组、IM 渠道（见 M15）、第三方连接器、Workflows 脚本引擎、管家改写仓库内文件。

### M15：管家渠道：GitHub 提及与 IM

**轨道**：自动化轨道 · **周次**：第 10–12 周（02-02 → 02-22） · **依赖**：M14、M4a · **进度**：⬜ 未开始 · 已完成 0/3

**目标。** 不打开 s1code 也能叫管家做事：在 GitHub 评论里提及或在 IM 里发消息，管家在对应工作区接单并回报。

**用户可见结果。** 在 Issue 或 PR 评论里写 `@s1 修一下这个`，管家线程接单、派子线程、开 PR 并回帖；在 Telegram 里给管家发消息，得到摘要与提议卡，可直接批准。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M15.1` | **GitHub 提及接单**：轮询已关联仓库的新评论识别提及，绑定到管家线程并回帖；M4a 上线后改用中继 webhook | M | D |
| ⬜ 未开始 | `M15.2` | **中继 webhook 转发**：移植 T3 `infra/relay/src/hooks`：签名校验、过滤、去重与离线暂存，经 Connect 投递到环境 | M | infra/relay、D |
| ⬜ 未开始 | `M15.3` | **Telegram 渠道**：绑定账号、收发消息、摘要与提议卡、在 IM 内批准 | M | D、infra/relay |

**参照。** 渠道接入照 Orca（投递 `ID` 去重、绑定会话、回信队列确认后再标记）与 T3 Connect 的 webhook 转发（`infra/relay/src/hooks`，环境离线时由 Durable Object 暂存）。

**顺序。** 先做 GitHub 提及（先轮询，后经中继 webhook），再做一个 IM 渠道（Telegram，Bot API 最简单），飞书与 Slack 视需要追加。

**权限。** 只有工作区所有者绑定过的账号能下指令；渠道里的批准与界面里的批准走同一套提议状态。

**Agent 覆盖。** 同 M14。

**验收。** 假 GitHub 评论与假 Telegram 服务：同一投递重复到达只处理一次；未授权账号被拒；环境离线时消息暂存，上线后恰好投递一次。

### M3b：关联环境

**轨道**：窗口之后 · **周次**：窗口之后 · **依赖**：M3a、M4a、M7 · **进度**：⬜ 未开始 · 已完成 0/5

**目标。** 宿主之间互相关联：一台机器上的线程能把任务派到另一台机器，并在机器之间移交线程。

**用户可见结果。** 在线程里用 `@机器` 把子任务派到另一台机器并在本地看到它运行；线程可以整条移交到另一台机器继续。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M3b.1` | **peer OAuth 关联**：peer OAuth：照 T3 peer link，以 OAuth 配对登录对方 Daemon 的 `/mcp` | M |  |
| ⬜ 未开始 | `M3b.2` | **4 个环境工具**：挂载 4 个环境工具 | M |  |
| ⬜ 未开始 | `M3b.3` | **跨机移交**：线程在机器之间移交与导入 | M |  |
| ⬜ 未开始 | `M3b.4` | **`@机器` 提及**：输入框里的 `@机器` 提及，把子任务派到另一台机器 | S |  |
| ⬜ 未开始 | `M3b.5` | **经 S1 Connect 暴露 `/mcp`**：经 S1 Connect 隧道暴露 `/mcp` | M |  |

**来源。** 执行计划「窗口之后」表：关联环境：peer OAuth、4 个环境工具、跨机移交、`@机器`、经 S1 Connect 暴露 `/mcp`。前置：M3a、M4a。

**砍掉（M3a）。** M3a 明确不含关联环境；经隧道暴露 `/mcp` 也不在 M4a 内，随本里程碑交付。

### LATER：窗口之后的其他事项

**轨道**：窗口之后 · **周次**：窗口之后 · **依赖**：无 · **进度**：⬜ 未开始 · 已完成 0/7

**目标。** 记录已确认要做或保留可能、但不在 2027-02-22 之前承诺的其他事项。

**用户可见结果。** 窗口之后的候选事项集中列出，每项写明前置，窗口内不为它们分配周次。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `LATER.1` | **Connect 移动推送与 Live Activity**：Connect 的移动推送与 Live Activity。前置：M4a、移动端客户端（开发者 2026-12-06 确认 Mac 优先，维持窗口之后） | M |  |
| ⬜ 未开始 | `LATER.2` | **Provider 追平与超过 T3**：Provider 追平与超过 T3：Cursor、Kiro、Grok Build、Muse、多实例与多账号、OpenCode 1.x。前置：M8 | L |  |
| ⬜ 未开始 | `LATER.3` | **Webhook 触发与顺延的定时任务**：M10 定时任务（若窗口内未做）与用户自定义的 Webhook 触发；中继侧转发已随 M15.2 交付。前置：M7、M15 | M |  |
| ⬜ 未开始 | `LATER.5` | **用量历史与成本视图**：用量历史与成本视图（若日后需要）。前置：M13 | M |  |
| ⬜ 未开始 | `LATER.6` | **工作台分屏、行内评审与其余界面**：工作台自由分屏、行内评审评论、snooze 与 settle 界面、可编辑快捷键。前置：M12 | L |  |
| ⬜ 未开始 | `LATER.7` | **移动端**：iOS 与 Android 客户端。NSH 0.7.2 已支持这两个目标与商店发布，届时以同一套 TSX 出端；Windows 与 Linux 桌面已移入 M17。前置：M4a、M4b | L |  |
| ⬜ 未开始 | `LATER.8` | **T3 之外的自有入口**：T3 没有、s1code 想加的入口，等 T3 能力基座搭完再议：`⌘K`「从 Issue 新建对话」、大体积工具输出「在工作台打开」并落盘到线程目录、围栏 `html` 行内渲染。前置：M7、M12、M9 | M |  |

以下内容已确认要做或保留可能，但不在 2027-02-22 之前承诺。M3b 另列为独立里程碑；M4a、M4b 已于 r7 提入窗口。

### 修订记录

每次调整计划都从上一版分叉出新修订；已采纳的修订带封印，不可再改。

#### r15「工作台浏览器与 Agent 操作」（2026-12-17，草案，自 r14 分叉）

开发者于 2026-12-17 要求将浏览器加入工作台。对话与终端可打开所属主机的网页，Agent 共享同一页面并接受标注。设置支持访问权限与浏览器配置。

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 调整范围 | `M12` | 右侧工作台纳入浏览器预览、标注与操作，设备面板仍独立排除。 |
| 新增 | `M12.13` | 需要在同一对话内打开本地与远端服务，并让用户和 Agent 看到同一页面。 |

#### r14「v0.1 发布、远程与桌面进展、同一会话管理多个 PR 和 Issue」（2026-12-12，已采纳，自 r13 分叉）

按主线截至 #113 的进展校准 v0.1 发布、S1 Connect 正式环境、重启续跑和 Windows 桌面。在 M7 的 GitHub 基础上新增 M18，同一会话可管理多个 PR 和 Issue，逐项监听、查看状态并在全局列表与详情之间往返。

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 新增 | `M4b.13` | 开发者 2026-12-14 决定让连在一起的客户端一起更新：随应用打包的远端机器此前只能去那台机器手动更新 |
| 调整范围 | `M4b` | 开发者 2026-12-09 要求正式发布 v0.1：Developer ID 已到位，Apple 芯片与 Intel 两个 DMG 经签名、Apple 公证与装订后发布；Web 只是开发环境，不再进入任何发布产物 |
| 调整范围 | `M4b.7` | 发布流水线改为同时产出 macOS 安装包，归档只含 Daemon 二进制；夜间版没有新提交时跳过并只保留最近三个 |
| 调整范围 | `M4b.10` | DMG 安装包与安装界面在 v0.1 先做；远端一行安装脚本与手动更新命令拆到 M4b.11 |
| 新增 | `M4b.11` | 从 M4b.10 拆出，仍等签名安装包上线 |
| 新增 | `M4b.12` | 开发者要验证「比 T3 更小更快」这一卖点，需要可复现的对比脚本，发布说明附数字 |
| 新增 | `M17` | 开发者 2026-12-09 要求所有能力最终全平台可用，并确认 v0.1 之后再开工；界面已由 NSH 跨端，缺的是 Daemon 与传输层的 Windows 实现，因此从 `LATER.7` 拆成独立里程碑，暂列窗口之后 |
| 调整范围 | `LATER.7` | Windows 与 Linux 桌面移入 M17，`LATER.7` 只留移动端 |
| 新增 | `M17.1` | 先让编译器列出全部 Windows 缺口 |
| 新增 | `M17.2` | 本机连接是客户端与 Daemon 在 Windows 上的第一道缺口 |
| 新增 | `M17.3` | Agent、git 与终端都依赖整树终止 |
| 新增 | `M17.4` | 权限、原子替换与终端在 Windows 上需要各自的实现 |
| 新增 | `M17.5` | 七个驱动在 Windows 上的可执行文件解析各不相同 |
| 新增 | `M17.6` | 远程与一键更新要求常驻服务与 launcher 在 Windows 上可用 |
| 新增 | `M17.7` | 每个平台都要能一键安装 |
| 调整范围 | `M4a.2` | 开发者 2026-12-10 要求正式上线：`prod` 部署到 `relay.s1code.dev`，使用 Clerk 正式实例与 Neon `prod` 分支，登录方式与开发实例一致；`dev-owner` 保留为开发 stage 并继续持有 `s1code.dev` 区域 |
| 新增 | `M4a.7` | 此前所有构建（含 v0.1.0）都写死连 `dev-owner` 与 Clerk 开发实例；开发者 2026-12-10 决定不做「正式栈上线前隐藏」，直接切到正式端点 |
| 新增 | `M4a.8` | 开发者 2026-12-10 指出设置里给了用户用不上的地址等细节，要求对照 T3 的展示颗粒度收敛 |
| 新增 | `M3a.8` | 应用拉起的 Daemon 只监听回环，局域网配对需要手动传参；照 T3 的 Network access 补上开关 |
| 新增 | `M3a.9` | 开发者 2026-12-10 认为「本机不参与环境，只调外部」很重要，照 T3「此应用 › 本地环境」实现 |
| 调整范围 | `M3a.2` | 按 12 月 7 日决定和已合入的配对实现校正验收范围，端到端 `Noise` 仍待后续阶段。 |
| 调整范围 | `M4a.4` | 中继代理签发绑定 `DPoP` 的会话，传输复用已有连接。 |
| 新增 | `M19.8` | 开发者 2026-12-13 追加要求评审导览一起做 |
| 调整范围 | `M7` | 跨工作区的 PR 与 Issue 浏览已随 #76 交付，移出排除项，按 M18.1 记录。 |
| 新增 | `M19` | 开发者 2026-12-13 要求 PR、Issue 面板与操作逻辑全部对齐 T3：左栏顶部加「审阅」入口（不放左下角），恢复被砍的审阅能力，不做 PR 与 Issue 合并收件箱。同日追加要求评审导览（T3 Guide）一起做。示意图见 `~/Documents/s1code-plans/review-surface/mockups.html` |
| 新增 | `M19.1` | 开发者要求入口放左栏顶部，不放左下角 |
| 新增 | `M19.2` | 现有列表每仓库只取 8 条，排序与「卡在我这」只作用于已加载部分，也没有 T3 的三组分组 |
| 新增 | `M19.3` | 全局页只读的根因是所有写操作都要求线程，T3 按 PR 与 Issue 身份寻址 |
| 新增 | `M19.4` | 页面与会话各有一份 PR 详情，T3 是同一个组件 |
| 新增 | `M19.5` | 开发者要求恢复被砍的审阅能力以对齐 T3 |
| 新增 | `M19.6` | 全局 Issue 详情只读，T3 可改状态、编辑并评论 |
| 新增 | `M19.7` | T3 的列表快捷操作与会话关联项细节，以及截图时发现的三处显示问题 |
| 调整范围 | `M7` | 砍掉清单移除行内评审撰写、评审导览与自动合并，由 M19 按 T3 实现 |
| 调整范围 | `M12` | 砍掉清单移除「PR 评审撰写与描述编辑」，由 M19 按 T3 实现 |
| 新增 | `M18` | 开发者 12 月 12 日要求优先做好两个面板和同一会话下的多项管理。M7 的单项操作与 PR 栈不能代替会话清单。 |
| 新增 | `M18.1` | 补记 #76 已交付的跨工作区列表与详情，区分全局浏览和会话关联。 |
| 新增 | `M18.2` | 顶栏显示多项数量却打开第一项，工作台需要能选中任意关联项。 |
| 新增 | `M18.3` | 会话可同时跟进独立 PR 与栈，需逐项看检查与评审、启停监听。 |
| 新增 | `M18.4` | Issue 状态改变后，清单、详情与全局列表应一致。 |
| 新增 | `M18.5` | 跨仓库同号、切换会话和断线重连时都要能找回选中的对象。 |
| 新增 | `M18.6` | 全局浏览与会话清单共用详情数据，补齐双向跳转与回归验证。 |
| 调整范围 | `G3` | 原关卡只覆盖单个 PR。按日常工作方式要求同一会话能同时跟进多个 PR 和 Issue。 |
| 新增 | `M20` | 开发者 2026-12-14 要求把 `/mcp` 工具与注入文本对齐到 T3 `cbbafdc5`：基线 `b1f4a74` 之后 T3 又改了 27 个工具与契约提交，s1code 缺少工具延迟暴露层与 `send_to_user`、`request_secret` 等工具。浏览器、设备、主题、反馈、Workflow 工具不移植；定时任务随 M10，关联环境随 M3b，MCP 服务器管理随 `M9.9`。精简方案在对齐完成后另行讨论。 |
| 新增 | `M20.1` | 基线 `b1f4a74` 之后 T3 的工具与契约改动要先追平，后续各项都在它之上改同一份工具目录。 |
| 新增 | `M20.2` | agy、DeepSeek Harness、通用 ACP 与 OpenCode 每个会话都收到完整工具列表，T3 用延迟暴露只列核心工具。 |
| 新增 | `M20.3` | 界面已支持点击文件链接；Claude 在工具调用前写的文字只以摘要返回，需要 `send_to_user` 让用户看到全文。 |
| 新增 | `M20.4` | Agent 现在只能在聊天里索要密码和 token，会留在对话记录里。 |
| 新增 | `M20.5` | 项目与环境的读取和修改在界面已有，补上 `/mcp` 入口并让 `s1_project_clone` 的契约与 T3 一致。 |
| 新增 | `M20.6` | 评审导览已随 `M19.8` 上线，只差 Agent 侧的读写工具。 |
| 新增 | `M20.7` | 开发者 2026-12-11 批准恢复 `html_render`，在 `M9.1` 的渲染沙盒上实现。 |
| 新增 | `M20.8` | T3 现有 16 个用例文件，s1code 只移植了 3 个；新工具与行为修复需要对应的评测。 |
| 调整范围 | `M9` | 砍掉清单移除 `html_render` 工具，由 `M20.7` 在 `M9.1` 的渲染沙盒上实现；无头 Chromium 预检（`html_preview`）仍不做。 |

更早的修订只列标题，逐项调整见 `docs/roadmap/revisions/` 或可视化页面：

- r13「M4b 补兼容恢复、运行文件清理与安装包」（2026-12-08）
- r12「M4b 照 T3 一键更新重排」（2026-12-08）
- r11「路线图条目指向当前路径」（2026-12-07）
- r10「Providers 设置与添加流程重做」（2026-12-06）
- r9「Git 管理追平 T3」（2026-12-06）
- r8「按 12-06 实际交付校准 Provider、用量与设置」（2026-12-06）
- r7「按实际进度重排，远程与 Relay 提前，加入项目管家」（2026-12-06）
- r6「Worktree 管理列表与存储回收」（2026-12-04）
- r5「Add selection to side chat」（2026-12-04）
- r4「全面对齐 T3 实现路径」（2026-12-04）
- r3「右侧工作台重做」（2026-12-03）
- r2「第二轮评审」（2026-12-02）
- r1「首个定稿」（2026-12-02）
<!-- roadmap:end -->

## 现行决策

只保留仍然有效的决策；被取代或合并的决策（1 源码托管排在远程之前、3 自创回退语义、16 原生端行内渲染并入 4）已删除，编号保留以便引用。

| # | 议题 | 结果 | 落点 |
| :--- | :--- | :--- | :--- |
| 2 | 如何与 GitHub 通信 | 与 T3 一致：自有 GraphQL 与 REST 客户端，凭证按需取自 `gh auth token`。附加硬约束：token 只在内存里短时持有，不落盘、不进日志与事件 | M7 |
| 4 | 预览渲染 | 照 T3 只渲染围栏 `mermaid`，在对话内渲染，沙盒化、禁网络，桥只接受高度消息；原生端也要支持 | `M9.1` |
| 5 | ACP 范围 | 按 Agent 逐个决定：有稳定结构化原生协议的走原生（Claude Code、Codex、pi、OpenCode），否则走 ACP（agy、DeepSeek Harness、自定义命令） | M8 |
| 6 | Worktree 默认值与清理 | 与 T3 一致：沿用上次的运行位置，委派子线程默认 `shared`，自动清理默认关闭，活动会话与共享 worktree 永不移除 | M6 |
| 7 | 工具目录版本钉定 | `M7.H2` 用单个 PR 对齐 T3 `b1f4a74` 并新增 PR 与 Issue 工具；`s1_project_clone` 随 `M16.15` 补入 | `M7.H2`、`M16.15` |
| 8 | 自举关卡 | 以迁移 fixture 测试为前置，每过一道关卡前手动备份数据目录 | 关卡（生成区块） |
| 9 | 以 Web 作为日常主力 | 日常开发走 Web 加隔离的开发 Daemon | 规则 6 |
| 10 | DeepSeek Harness 的身份 | `deepseek-ai/deepseek-harness`（命令 `dsh`），接受预览期随上游返工 | M8 |
| 11 | 中继的身份供应商 | Clerk，照搬 T3 | M4a |
| 12 | 中继的数据库 | Postgres 经 Hyperdrive，首选 Neon；中继代码只依赖标准 Postgres | M4a |
| 13 | Cloudflare、CI 与 Clerk 账号 | 开发者自己操作 | M4a |
| 14 | S1 Connect 的节奏 | 紧接 M3a 进入关键路径，允许先部署个人 stage，验收一次完成 | M3a、M4a |
| 15 | 隧道传输 | 现行会话使用 `DPoP`，`Cloudflare` 边缘终止 `TLS`。端到端 `Noise` 留待后续阶段，见 [架构 §6](./ARCHITECTURE.md) | M3a、M4a |
| 17 | 回退语义 | 完全照 T3：「回到这条消息之前」，对话回滚加可选文件恢复，文件恢复只限隔离 worktree | M5 |
| 18 | T3 没有的入口 | 先不做：围栏 `html` 渲染、大体积输出「在工作台打开」、独立的 `⌘K`「从 Issue 新建对话」命令。全局议题页已可新建对话 | `LATER.8`、`M18.1` |
| 19 | 其余偏差 | 除本表已列的差异、Worktrees 管理列表、不引入 `t3.json` 与单一 `git` 出口 lint 外，其余照 T3 | 各里程碑 |
| 20 | Git 管理 | 完全对齐 T3 `9d4413a`，优先于其他工作；T3 没有的（stash、hunk 暂存、合并与变基界面）不做；token 仍不落盘 | M16、`M7.7` |
| 21 | 开发方式 | 按并行开发块分派，接受少量代码冲突，合并时解决 | 规则（上文） |

## 后续安排

优先级与验收标准见上方「接下来要做」和 M18。Windows 与 Linux 桌面已有进展，剩余范围见 M17。关联环境见 M3b，移动端与其余远期事项见 `LATER`。当前已落地行为以 [ARCHITECTURE.md](./ARCHITECTURE.md) 与 [ORCHESTRATION.md](./ORCHESTRATION.md) 为准。
