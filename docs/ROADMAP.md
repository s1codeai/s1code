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
- **里程碑编号**：只是名称，不代表执行顺序，具体顺序见下方生成区块。M3 拆成 **M3a**（直连远程）与 **M3b**（关联环境），M4 拆成 **M4a**（S1 Connect 中继）与 **M4b**（打包、常驻与远程更新）；M11 至 M16 为后续新增。
- **T3 路径**：凡写「T3 `路径`」均指 `pingdotgg/t3code` 的源码树，不在本仓库内。对照基线为 `b1f4a74`（2026-12-05），M16 与 `M7.7` 为 `9d4413a`（2026-12-06）；已交付里程碑的研究文档以 `89ba0007` 为准，影响路线图的增量记在 [`research/t3-reference.md`](./research/t3-reference.md)。
- **日历**：第 1 周始于 2026-12-01，第 12 周止于 2027-02-22。日期仅供参考。吞吐瓶颈在评审与验证，而不在代码量。

## 产品主张与范围

**主张。** s1code 是文字优先的工作台：一名开发者无需离开窗口，就能在本机与远程监督多个 coding agent，跑完从提示词到合并 PR 的全过程。Daemon 拥有全部业务逻辑与副作用，客户端只做呈现。T3 Code 是契约与行为的参照；s1code 照搬其契约与行为，但以惯用 Rust 实现。本计划的退出标准是 **自举（self-hosting）**：用 s1code 开发 s1code。目前开发者仍在 T3 里开发 s1code，因此两者之间的每一处差距每天都能直接感受到。

**纳入范围的 T3 领域。**

| T3 领域 | 纳入方式 | 里程碑 |
| :--- | :--- | :--- |
| Provider 大全 | 能力声明层之上接入六个内置 Agent 与任意 ACP 命令；每个 Agent 按其真实支持选择原生协议或 ACP（决策 5） | M8 |
| 按工具划分的富视图 | 步骤行默认仍是一行灰字；展开后按工具类型给出专属视图；不加彩色外框 | M12 |
| 跨线程待处理 | 第三轮评审移除左栏收件箱；由线程标签状态点、父线程等待横幅与左栏既有状态点承担，线程内停靠区保留 | M12 |
| 右侧栏 | 收起时为线程详情卡；展开后为可调宽、按线程记忆标签的面板，承载差异、文件、终端、PR、侧聊与子任务 | M12、M7（PR） |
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
| 浏览器预览、录制、自动化、设备面板 | 面积庞大，需要内嵌浏览器与模拟器管线。Agent 自己已有浏览器工具。 |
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

**按并行开发块分派（r9 起）。** 生成区块的「并行开发块」把近期未完成的工作切成可以整块交出去的单元：每块一个 worktree、一个负责的 Agent，块内按条目顺序一 PR 一问题；前置（块或条目）合入后再开依赖它的块；块之间接受少量代码冲突，合并时解决。同时开几块取决于评审吞吐，不再按轨道限制并发数。块之间的优先级为：关键路径（Git 追平 M16 在前，远程 M3a、M4a、M4b 随后）、自动化轨道（M7、M10、M14、M15）、接入轨道、界面轨道；评审跟不上或拖慢关卡时，按优先级从低到高先停。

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

> 本节由 `cargo xtask roadmap` 从 [`docs/roadmap/`](./roadmap/) 生成，请勿手改。当前为 **r10「Providers 设置与添加流程重做」**（已采纳，2026-12-06）。可视化页面：[roadmap/index.html](./roadmap/index.html)。

**窗口内总进度**：🔄 进行中 · 已完成 73/149，进行中 7。

### 执行顺序

| 里程碑 | 轨道 | 周次 | 依赖 | 进度 |
| :--- | :--- | :--- | :--- | :--- |
| [M11：Fake Agent 验证底座](#m11fake-agent-验证底座) | 关键路径 | 第 1 周（12-01 → 12-07） | — | ✅ 已完成 · 已完成 11/11 |
| [M2：收口：编排客户端闭环与 Web 开发链路](#m2收口编排客户端闭环与-web-开发链路) | 关键路径 | 第 1 周（12-01 → 12-07） | M11 | ✅ 已完成 · 已完成 11/11 |
| [M5：检查点服务：变更、检查点与回退](#m5检查点服务变更检查点与回退) | 关键路径 | 第 1 周（12-01 → 12-07） | M11 | ✅ 已完成 · 已完成 8/8 |
| [M6：Worktree 生命周期、根目录、提交与推送](#m6worktree-生命周期根目录提交与推送) | 关键路径 | 第 1 周（12-01 → 12-07） | M5 | ✅ 已完成 · 已完成 15/15 |
| [M16：Git 管理追平 T3](#m16git-管理追平-t3) | 关键路径 | 第 2–5 周（12-08 → 01-04） | M6 | 🔄 进行中 · 已完成 2/21 |
| [M7：GitHub 闭环：PR、CI、监听与 Issue](#m7github-闭环prci监听与-issue) | 自动化轨道 | 第 2–5 周（12-08 → 01-04） | M6 | ⬜ 未开始 · 已完成 0/9 |
| [M3a：远程客户端：WebSocket、配对、Noise、Tailscale](#m3a远程客户端websocket配对noisetailscale) | 关键路径 | 第 3–4 周（12-15 → 12-28） | M2 | ⬜ 未开始 · 已完成 0/8 |
| [M4a：S1 Connect 中继（`s1code.dev`）](#m4as1-connect-中继s1codedev) | 关键路径 | 第 4–6 周（12-22 → 01-11） | M3a | ⬜ 未开始 · 已完成 0/7 |
| [M4b：打包、常驻与远程更新](#m4b打包常驻与远程更新) | 关键路径 | 第 6–8 周（01-05 → 01-25） | M3a | ⬜ 未开始 · 已完成 0/5 |
| [M12：右侧工作台：详情卡、五类面板与工具视图](#m12右侧工作台详情卡五类面板与工具视图) | 界面轨道 | 第 1 周（12-01 → 12-07） | M2、M11 | ✅ 已完成 · 已完成 10/10 |
| [M8：Provider 广度：能力声明、ACP、agy、DeepSeek Harness、pi、opencode](#m8provider-广度能力声明acpagydeepseek-harnesspiopencode) | 接入轨道 | 第 1–6 周（12-01 → 01-11） | M11 | 🔄 进行中 · 已完成 9/15，进行中 5 |
| [M13：用量监控](#m13用量监控) | 接入轨道 | 第 5–7 周（12-29 → 01-18） | M8 | 🔄 进行中 · 已完成 3/6，进行中 2 |
| [M9：日常使用顺手度（含行内渲染）](#m9日常使用顺手度含行内渲染) | 界面轨道 | 第 2–6 周（12-08 → 01-11） | M12 | 🔄 进行中 · 已完成 4/11 |
| [M10：定时任务](#m10定时任务) | 自动化轨道 | 第 6–7 周（01-05 → 01-18） | M7 | ⬜ 未开始 · 已完成 0/3 |
| [M14：项目管家：主动巡检与提议](#m14项目管家主动巡检与提议) | 自动化轨道 | 第 7–9 周（01-12 → 02-01） | M6、M7、M10、M16 | ⬜ 未开始 · 已完成 0/6 |
| [M15：管家渠道：GitHub 提及与 IM](#m15管家渠道github-提及与-im) | 自动化轨道 | 第 10–12 周（02-02 → 02-22） | M14、M4a | ⬜ 未开始 · 已完成 0/3 |
| [M3b：关联环境](#m3b关联环境) | 窗口之后 | 窗口之后 | M3a、M4a、M7 | ⬜ 未开始 · 已完成 0/5 |
| [LATER：窗口之后的其他事项](#later窗口之后的其他事项) | 窗口之后 | 窗口之后 | — | ⬜ 未开始 · 已完成 0/7 |

### 自举关卡

| 关卡 | 周末 | 标准 | 依赖里程碑 | 进度 |
| :--- | :--- | :--- | :--- | :--- |
| G1 单线程自举 | 第 1 周 | 开发者在 s1code 里完成 s1code 的单线程开发，变更面板与「回到这条消息之前」可用，文件恢复在 worktree 线程上验证通过 | M2、M5、M12 | ✅ 已完成 · 已完成 29/29 |
| G2 worktree 与推送 | 第 1 周 | 每条线程一个 worktree，在 s1code 里完成提交与推送 | M6 | ✅ 已完成 · 已完成 15/15 |
| G3 PR 闭环 | 第 5 周 | 跑通 PR 闭环，T3 只留作对照参考 | M7 | ⬜ 未开始 · 已完成 0/9 |
| G4 两台机器直连 | 第 4 周 | 开发者自己的两台机器经 M3a 的配对直连互连（局域网或 Tailscale HTTPS），远端 Daemon 以常驻服务运行，在 Mac 客户端里驱动远端线程开发 s1code | M3a | ⬜ 未开始 · 已完成 0/8 |
| G5 外网远程自举 | 第 6 周 | 不在同一网络、不装 Tailscale，经 `relay.s1code.dev` 登录即连上家里的机器，在 s1code 里远程开发 s1code 并完成一次审批 | M4a | ⬜ 未开始 · 已完成 0/7 |
| G6 管家值守 | 第 10 周 | 项目管家在 s1code 仓库连续值守一周：已合并分支与 worktree 被及时回收，失败的 CI 与过期 PR 以提议卡呈现，开发者批准后由 Daemon 或子线程处理 | M14 | ⬜ 未开始 · 已完成 0/6 |

### 接下来要做

按 `next` 顺序列出前 10 个未完成的 PR 级任务。

| 状态 | 条目 | 任务 | 块 |
| :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M16.2` | HEAD 监听与分支即时更新 | `B1` |
| ⬜ 未开始 | `M7.H1` | 假 GitHub 与 `/pr` 系列场景 | `B6` |
| ⬜ 未开始 | `M16.6` | 分支列表、切换与新建 | `B2` |
| ⬜ 未开始 | `M16.7` | 分支选择器 | `B2` |
| ⬜ 未开始 | `M16.3` | 后台自动 fetch | `B1` |
| ⬜ 未开始 | `M7.1` | Forge 模块与内存凭证 | `B6` |
| ⬜ 未开始 | `M16.8` | Git 动作进度流 | `B3` |
| ⬜ 未开始 | `M16.9` | Daemon 侧组合动作 | `B3` |
| ⬜ 未开始 | `M3a.H1` | 双 Daemon 测试架与 `/remote` 场景 | `B9` |
| ⬜ 未开始 | `M16.5` | `git.pull` 结果体 | `B1` |

### 并行开发块

每块交给一个 worktree 和一个负责的 Agent，块内按条目顺序推进；前置合入后再开工，块之间的少量冲突在合并时解决。已完成的块不再列出。

| 块 | 进度 | 前置 | 条目 | 范围 |
| :--- | :--- | :--- | :--- | :--- |
| `B1` 状态与远端同步 | ⬜ 未开始 · 已完成 0/4 | `B0` | `M16.2` `M16.3` `M16.5` `M16.4` | HEAD 监听、后台 fetch、自动 pull 与 `git.pull` 结果体，含对应设置与提示；Daemon 侧集中在 `git/status.rs` 与新的 fetch 模块。 |
| `B2` 分支管理 | ⬜ 未开始 · 已完成 0/3 | `B0` | `M16.6` `M16.7` `M16.16` | 分支列表、切换、新建与分支选择器，以及分支命名模式。 |
| `B3` 提交动作管线 | ⬜ 未开始 · 已完成 0/4 | `B0` | `M16.8` `M16.9` `M16.10` `M16.11` | Daemon 侧组合动作、hook 输出进度流、`git init` 与提交写作风格，集中在 `git/actions.rs` 与提交弹层。 |
| `B4` Worktree 检出选项 | ⬜ 未开始 · 已完成 0/3 | `M16.H1` | `M16.17` `M16.18` `M16.19` | 子模块、稀疏检出与快速检出，集中在 worktree 准备流程；快速检出先做评估。 |
| `B5` 克隆与新项目 | ⬜ 未开始 · 已完成 0/3 | `M16.H1` | `M16.12` `M16.15` `M16.13` | 克隆、克隆 MCP 工具、仓库查询、新建项目与发布仓库；`M16.13` 等 `M7.1` 合入后再做。 |
| `B6` GitHub 接入与 PR 关联 | ⬜ 未开始 · 已完成 0/5 | — | `M7.H1` `M7.1` `M7.2` `M16.14` `M16.20` | 假 GitHub、Forge 模块与内存凭证、PR 关联，以及建在其上的用 PR 开线程与 GitHub App 登录。 |
| `B7` PR 创建、唤醒与面板 | ⬜ 未开始 · 已完成 0/4 | `M7.2`、`M16.9` | `M7.3` `M7.4` `M7.5` `M7.7` | 创建 PR、PR 唤醒轮询、PR 面板与合并、PR 栈。 |
| `B8` 工具目录与 Issue | ⬜ 未开始 · 已完成 0/2 | — | `M7.H2` `M7.6` | 编排工具目录对齐 T3，以及 Issue 关联与工具；`M7.H2` 可直接开工，`M7.6` 涉及全栈，需等 `M7.1` 合入。 |
| `B9` 远程传输与配对 | ⬜ 未开始 · 已完成 0/4 | — | `M3a.H1` `M3a.1` `M3a.2` `M3a.3` | 双 Daemon 测试架、远程 WebSocket 监听、身份、配对与 Noise、设备管理子命令；密码学部分须开发者亲自评审。 |
| `B10` 远端常驻与 Tailscale | ⬜ 未开始 · 已完成 0/3 | — | `M3a.7` `M3a.6` `M3a.5` | 常驻服务、Tailscale 路由与 Linux 静态构建；`M3a.7` 与 `M3a.5` 集中在 Daemon 子命令、脚本与 CI，`M3a.6` 另涉及传输层与环境路由展示。 |
| `B11` 多环境客户端 | ⬜ 未开始 · 已完成 0/1 | `M3a.1` | `M3a.4` | 环境列表、分环境会话、退避重连、配对弹窗与环境选择器。 |
| `B12` 日常顺手度 | ⬜ 未开始 · 已完成 0/7 | — | `M9.1` `M9.2` `M9.4` `M9.5` `M9.7` `M9.8` `M9.9` | M9 剩余各项互不依赖，可按条目再拆给多个 Agent。 |
| `B13` Provider 与用量收尾 | 🔄 进行中 · 已完成 0/4，进行中 3 | — | `M8.1` `M8.8` `M13.H1` `M13.3` | 能力声明剩余字段、编排指令包装、`/usage` 场景与阈值提示。 |
| `B14` 提供方设置与添加流程 | 🔄 进行中 · 已完成 0/3，进行中 3 | — | `M8.10` `M8.11` `M8.13` | 总览、详情页、整页添加流程、自动识别登录与模型三档；协议只加模型三档字段，集中在 `app/src/features/settings/` 与模型选择器。 |
| `B15` ACP 注册表 | 🔄 进行中 · 已完成 0/1，进行中 1 | — | `M8.12` | Daemon 拉取与缓存注册表、安装、协议与客户端，加添加页的「更多智能体」与「自定义命令」；与 B14 只在添加页的挂载点上冲突，合并时解决。 |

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
    M3a["M3a：远程客户端：WebSocket、配对、Noise、Tailscale"]
    M4a["M4a：S1 Connect 中继（`s1code.dev`）"]
    M4b["M4b：打包、常驻与远程更新"]
    M12["M12：右侧工作台：详情卡、五类面板与工具视图"]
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
    G3(["G3 第 5 周：PR 闭环"])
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
    M2 --> M12
    M11 --> M12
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

**轨道**：关键路径 · **周次**：第 2–5 周（12-08 → 01-04） · **依赖**：M6 · **进度**：🔄 进行中 · 已完成 2/21

**目标。** s1code 的 Git 管理能力与 T3 `9d4413a` 对齐（限于 GitHub，保留 token 不落盘等既定偏离）：T3 有的仓库、分支、远端与 GitHub 仓库管理能力全部具备，日常 Git 操作无需回到终端或 T3。

**用户可见结果。** 终端里切换分支后界面立即更新；后台 fetch 让落后数与 Pull 按钮始终可信，默认分支可自动快进；在详情卡或 `⌘K` 搜索、切换、新建分支；提交与推送的 hook 输出逐行出现；在非仓库目录一键 `git init`；从 URL 克隆项目、新建项目并发布到 GitHub；粘贴 PR 链接即在本机或新 worktree 里开线程；worktree 支持子模块、稀疏检出与快速检出。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M16.H1` | **Fake 沙盒 Git 场景**：沙盒增加 `git-switch`（在 main 与 alternate 间切换）、`git-remote-advance`（从另一个克隆往裸远端推一个提交）与 `git-init-plain`（沙盒旁的非仓库目录）三个场景，各场景在 `/help` 可见；fetch 鉴权失败与克隆停顿的故障注入随 `M16.3`、`M16.12` 加入<br>[PR](https://github.com/s1codeai/s1code/pull/42) | S | s1-provider、D 测试 |
| ✅ 已完成 | `M16.1` | **状态契约补全**：照 T3 `readStatusPoll`：`GitStatus` 增加 `has_primary_remote`、`is_default_ref`、`ahead_of_default`，无 upstream 时 `ahead` 按默认分支基准计数；`git.action.info` 改由同一份状态派生，去掉两套来源。工作区增删行数与 `branch_changes` 随 `M16.8`，`refs_revision` 随 `M16.3`，`pr` 字段随 `M7.2`<br>[PR](https://github.com/s1codeai/s1code/pull/42) | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.2` | **HEAD 监听与分支即时更新**：照 T3 `VcsStatusBroadcaster`：监听有订阅者的检出目录里的 `.git/HEAD`（监听目录以应对改名替换，reftable 仓库监听 `tables.list`），事件后先发布分支再排队完整状态；非仓库目录等待 `.git` 出现；复用 `ThreadUpserted` 下发，不新增流；新增依赖 `notify` | M | D |
| ⬜ 未开始 | `M16.3` | **后台自动 fetch**：照 T3 `automaticGitFetchInterval`：每个 git common dir 与远端一个轮询器，只在有可见订阅时运行；默认 30 秒，失败按 30 秒到 15 分钟指数退避，0 为关闭；轮次结束的刷新不受后台 fetch 关闭或退避影响；同一检出的远端读写串行；设置页可调间隔，`⌘K` 可搜到 | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.4` | **自动 pull**：照 T3 `maybeAutoPull` 与 `defaultAutoPull`：有 upstream、领先为 0、落后大于 0、在默认分支、无工作区改动时 `--ff-only` 快进；全局默认加项目级覆盖，入口在设置 › 工作区与项目右键菜单 | S | P、D、A |
| ⬜ 未开始 | `M16.5` | **`git.pull` 结果体**：照 T3 `vcs.pull`：返回 `{ status: pulled \| skipped_up_to_date, ref_name, upstream_ref }`，提示文案照 T3「Pulled / Already up to date / Updated X from Y」 | S | P、D、N、A |
| ⬜ 未开始 | `M16.6` | **分支列表、切换与新建**：照 T3 `vcs.listRefs`、`vcs.switchRef`、`vcs.createRef`：列表支持搜索、游标分页（上限 200）、`ref_kind` 与刷新，每个 ref 带 `current`、`is_default`、`worktree_path`、`upstream_ref`；切远端 ref 时复用已有跟踪分支，否则新建并设 upstream；拒绝以 `-` 开头的名字；切换分支不设超时；按线程或项目寻址，客户端不传路径 | M | P、D |
| ⬜ 未开始 | `M16.7` | **分支选择器**：照 T3 `BranchToolbarBranchSelector` 与 `BranchToolbar.logic.ts`：搜索、分页、「新建并切换」、复制分支名、选到其他 worktree 上的分支时复用该 worktree、运行中禁用、本机检出漂移横幅；逻辑与测试移植到 `s1-client-core`；入口为详情卡分支行、输入框下方状态行、`⌘K`「切换分支」与线程右键菜单；需前后对比截图 | M | C、N、A |
| ⬜ 未开始 | `M16.8` | **Git 动作进度流**：照 T3 `GitActionProgressEvent`：线程级事件按阶段、hook 开始、逐行输出、hook 结束、完成与失败下发；`git.commit` 与 `git.push` 接受 `action_id`，提交弹层实时显示 hook 输出与退出码 | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.9` | **Daemon 侧组合动作**：照 T3 `git.runStackedAction`：一次调用完成 `commit`、`push` 或 `commit_push`，结果按 `branch`、`commit`、`push` 三段返回，客户端断线时动作仍由 Daemon 走完；枚举预留 `create_pr` 与 `commit_push_pr` 供 `M7.3` 实现；旧的分立调用在同一 PR 删除 | M | P、D、C、A |
| ⬜ 未开始 | `M16.10` | **`git init` 入口**：照 T3 `vcs.init`：非仓库项目的快捷操作变为「Initialize」，入口在详情卡 Git 行、`⌘K` 与新对话页的非仓库提示处 | S | P、D、C、A |
| ⬜ 未开始 | `M16.11` | **提交写作风格与写作模型**：照 T3 `sourceControlWritingStyle` 与 `sourceControlWriterModelSelection`：`repo_conventions`、`conventional_commits`、`custom` 三种模式加自定义指令，并可单独选择生成提交信息的模型；本项只作用于提交信息；PR 模板归 `M7.3`，评审导览不在范围内（见 M7 砍掉清单） | S | P、D、A |
| ⬜ 未开始 | `M16.12` | **克隆项目**：照 T3 `projectClone.*` 与 `ProjectCloneTracker`：开始、取消、重试与带快照的进度事件（阶段、百分比、20 秒无输出标 `stalled`）；目标目录须不存在或为空；取消或失败只删含 `.git` 的残留；URL 凭证脱敏；自动选择的 SSH 被拒时回退 HTTPS；默认目录与 ghq 布局照 T3 `addProjectBaseDirectory`、`ghqCloneLayout`；入口为左栏「添加项目」、`⌘K`、新对话页项目选择器与空状态页；`owner/repo` 简写随 `M16.13` | L | P、D、C、N、A |
| ⬜ 未开始 | `M16.13` | **仓库查询、新建项目与发布仓库**：照 T3 `sourceControl.lookupRepository`、`projects.createNew` 与 `sourceControl.publishRepository`：新建项目建目录、`git init` 与首个提交；发布在 GitHub 建仓库、添加远端并推送，空仓库返回 `remote_added`；快捷操作 `NoRemote` 改为可点的「Publish repository」；依赖 `M7.1` | L | P、D、C、N、A |
| ⬜ 未开始 | `M16.14` | **用 PR 开线程**：照 T3 `git.resolvePullRequest`、`git.preparePullRequestThread` 与 `PullRequestThreadDialog`：接受 PR 链接、`gh pr checkout` 命令与 `#N`，在本机或新 worktree 检出 PR 分支；本机模式先过共享检出保护并拒绝有已跟踪改动的检出；入口为分支选择器里的 PR 引用条目（需 `M16.7`）与 `⌘K`；依赖 `M7.1`、`M7.2` | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.15` | **MCP `s1_project_clone`**：照 T3 `t3_project_clone` 挂载克隆工具并带入 T3 指令文本，更新预算基线（规则 4）；与 `M7.H2` 的工具目录对齐同批或紧随其后 | S | D、evals |
| ⬜ 未开始 | `M16.16` | **分支命名模式**：照 T3 `branchNamingMode`、`branchNamePrefix` 与 `branchNameInstructions`：补齐 `semantic`、`custom`、可配前缀与命名指令；入口在设置 › 工作区 | S | P、D、A |
| ⬜ 未开始 | `M16.17` | **Worktree 子模块**：照 T3 `worktreeSubmodules`：全局设置 `recursive`、`top-level`、`none`，worktree 准备流程增加 `submodules` 阶段，移除与清理的安全检查覆盖子模块；`t3.json` 覆盖不做 | M | P、D、C、A |
| ⬜ 未开始 | `M16.18` | **稀疏检出**：照 T3 的 worktree 稀疏检出与稀疏仓库的评审 diff 处理；T3 的模式文件路径来自 `t3.json`，s1code 改为项目设置里的一个路径字段，不引入 `t3.json` | M | P、D、C、A |
| ⬜ 未开始 | `M16.19` | **快速检出**：照 T3 `fastWorktreeCheckout` 与 `worktreeCheckoutCache`（macOS，T3 标为 Labs beta）：从缓存目录克隆新 worktree，避免逐文件写入；先做一次 spike，评估与 M6.10–M6.14 存储概览、构建缓存清理的交互后再实现 | L | D、P、A |
| ⬜ 未开始 | `M16.20` | **GitHub App 登录与应用访问检查**：照 T3 `sourceControl.signInStart`、`signInWait`、`signInCancel` 与 `sourceControl.appAccess`：设备码登录，仅在配置了 `github_app_client_id` 时出现入口；会话与刷新令牌只在 Daemon 内存，重启后重新登录；需开发者注册 GitHub App；依赖 `M7.1` | L | P、D、C、N、A |

**来由（2026-12-06 开发者决定）。** 「缺少 Git 就做不了真正的项目」：Git 管理必须完全对齐 T3，并优先于其他路线图工作。对照基线为 T3 `9d4413a`（2026-12-06）。范围规则：T3 有的 Git、仓库与源码托管能力全部纳入，包括 M6 曾砍掉的部分；T3 没有的不做。托管 PR、CI 与 Issue 闭环仍归 M7。

**保留的既定偏离。** Git 统一出口由 lint 强制（`crates/s1-daemon/src/git/process.rs`）；token 只在内存，不落盘（M7 决策 2），因此 GitHub App 会话在 Daemon 重启后需重新登录；设置里的 Worktrees 列表与存储管理（M6.6、M6.10–M6.14，T3 没有）；不引入 `t3.json`，稀疏检出改放项目设置（`M16.18`）。

**与 M7 的分工。** Forge 模块、GitHub 客户端与内存凭证由 `M7.1` 落地；状态里的 `pr` 字段由 `M7.2` 落地；`create_pr` 与 `commit_push_pr` 由 `M7.3` 建在 `M16.9` 的组合动作与 `M16.8` 的进度流之上。`M16.13`、`M16.14`、`M16.20` 依赖 `M7.1`（`M16.14` 另依赖 `M7.2`），排在第 4–5 周。

**安全规则。** 所有子进程走统一出口；联网命令一律带 `GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`、空 `GIT_ASKPASS` 与 `SSH_ASKPASS`、`SSH_ASKPASS_REQUIRE=never`；绝不加 `--no-verify`，hook 输出经凭证脱敏后呈报；切换、新建分支与检出 PR 前复用 `assert_checkout_idle`；脏树由 Git 自己拒绝并映射为类型化错误，不自动 stash；不属于进度流的原始 stderr 只用于错误分类，不进日志与事件。

**文案。** 用户可见文案照 T3 原文，`en` 与 `zh-CN` 同步。

**Agent 覆盖。** 与 provider 无关，Claude Code、Codex、agy、DeepSeek Harness、pi、OpenCode、通用 ACP 行为一致。例外：`M16.11` 写作风格与 `M16.16` 语义命名依赖文本生成，未声明该能力的 Agent 隐藏对应入口；`M16.15` 的 MCP 工具只对声明 HTTP MCP 的 Agent 可见，pi 经扩展桥接。

**Fake Agent 验收。** `M16.H1` 沙盒（发布仓库与用 PR 开线程另需 `M7.H1` 的假 GitHub）覆盖核心链路：`git-switch` 后不经 RPC 分支即更新；`git-remote-advance` 后一个 fetch 间隔内落后数变 1，鉴权失败时退避且不弹凭证提示；切换分支在另一线程运行时被拒并点名该线程；慢 pre-commit hook 输出逐行出现；克隆 `file://` 裸远端成功，停顿显示 `stalled`，取消后目录为空；用假 GitHub 发布沙盒仓库，空仓库得到 `remote_added`，流程后扫描数据目录与日志不出现 token；PR 引用在本机与 worktree 两种模式下开线程。

**风险。** 新增依赖 `notify` 用于监听 HEAD；后台 fetch 跑网络，只在有可见订阅时运行并按 T3 退避；克隆与发布涉及删除与远端写入，残留清理只删含 `.git` 的目录。

**砍掉。** T3 没有对应能力，不做：stash 界面、hunk 暂存、通用合并、变基、cherry-pick 与 revert 界面、tag、blame、bisect、reflog、Jujutsu、本机检出与 worktree 往返搬运未提交改动。T3 有但不做：GitHub 以外的平台、`sourceControlHosts` 里保存 token 的路径、T3 推广自身仓库的星标提示、后台活动档位与电源感知（不属于 Git，另议）。

### M7：GitHub 闭环：PR、CI、监听与 Issue

**轨道**：自动化轨道 · **周次**：第 2–5 周（12-08 → 01-04） · **依赖**：M6 · **进度**：⬜ 未开始 · 已完成 0/9

**目标。** 线程能把改动一路带到 PR 合并，并在 CI 失败或新评论到达时自动响应。

**用户可见结果。** 顶栏 PR 标签显示编号、状态与检查结果；一键生成标题与正文创建 PR；检查失败或新评审评论唤醒线程；在 PR 面板合并；线程关联与读取 Issue。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M7.H1` | **假 GitHub 与 `/pr` 系列场景**：假 GitHub 服务、假 `gh` 与 `/pr` 系列场景（M11 第 10 项） | M | D 测试 |
| ⬜ 未开始 | `M7.H2` | **工具目录对齐 T3 `b1f4a74`**：用单个 PR 让 `docs/orchestration-tools.json` 对齐 T3 `b1f4a74`（2026-12-05）：现有 33 个工具按 `89ba0007` → `b1f4a74` 的增量更新描述与字段（`wait_for_background_tasks` 改收 `taskIds` 并带 `anthropic/alwaysLoad`；PR 工具的 `url` 与 `repository`、`number` 关系、可空 `state`、`alreadyDelivered` 与按 `SourceControlFailureReason` 区分的失败码；`link_pull_request` 不再在合并时自动 settle），新增 16 个 PR 工具与 8 个 Issue 工具，贴预算标签并跑定向评测（决策 7 按 r4 调整，r7 基线更新） | M | D、evals |
| ⬜ 未开始 | `M7.1` | **Forge 模块与内存凭证**：Forge 模块：内存凭证、GraphQL 与 REST 客户端、限速与二级限流退避、被动状态探测；设置 › 源码托管页照 T3 发现页展示 `git` 与 `gh` 的安装、版本与登录账号，支持重新扫描；是 `M16.13`、`M16.14`、`M16.20` 的前置 | L | P、D、C、N、A |
| ⬜ 未开始 | `M7.2` | **PR 与线程关联**：PR 与线程关联：按线程分支自动识别、PR 标签、关联与取消关联。挂载 `link_pull_request`、`unlink_pull_request`、`list_thread_pull_requests`、`pull_request_read` 及其批量版本 | M | P、D、C、N、A |
| ⬜ 未开始 | `M7.3` | **创建 PR 与推送保护**：在变更面板用生成文案创建 PR；快捷操作补齐 `commit_push_pr` 与 `create_pr`，建在 `M16.9` 组合动作与 `M16.8` 进度流之上；挂载 `pull_request_create` 与 `pull_request_update`；低于完全放行档位时照 T3 弹推送保护确认 | M | P、D、N、A |
| ⬜ 未开始 | `M7.4` | **PR 唤醒源轮询器**：唤醒源：Daemon 侧带退避的轮询器，监控已关联且处于监听中的打开 PR，按变更合并一条通知写入 `thread_queue`。挂载 `watch_pull_request`、`unwatch_pull_request`、`ci_logs`、`ci_rerun` | L | D、P |
| ⬜ 未开始 | `M7.5` | **PR 面板与合并**：PR 标签与详情卡 PR 行：标签图标按状态着色，表头为分支、标题与 `#N`、加入对话、复制链接、刷新与 ⋯ 菜单；子视图描述、改动、提交、检查、评审（只读）；主按钮合并（合并方式单选，两次点击确认）或标记就绪；详情卡 PR 行至多一个行动胶囊（解决冲突、标记就绪、修复检查、合并），「修复」与「解决」把提示词写入当前对话输入框；检查仅在标签可见或 PR 处于监听时轮询。挂载 `pull_request_merge`、`pull_request_respond`、`pull_request_review` | M | P、D、C、N、A |
| ⬜ 未开始 | `M7.6` | **Issue 关联与 Issue 工具**：Issue：关联、读取、创建与状态变更，挂载 T3 的 8 个 Issue 工具及指令文本；`⌘K`「从 Issue 新建对话」不是 T3 能力，移入 `LATER.8` | M | P、D、C、N、A |
| ⬜ 未开始 | `M7.7` | **PR 栈**：照 T3 `githubStackActions.ts`、`githubStackRebase.ts` 与 `usePullRequestStack.ts`：识别以另一 PR 分支为基准的 PR 栈，在 PR 面板展示栈并按 T3 规则变基与更新上层 PR | L | P、D、C、N、A |

**与 GitHub 的通信方式（决策 2）。** 照 T3 `packages/source-control-github`：Daemon 用自己的 GraphQL 与 REST 客户端直连 GitHub API，凭证按需向 `gh auth token --hostname <host>` 索取（T3 `GitHubCredentials.ts`）。s1code 的硬约束是**不落盘**：token 只保存在 Daemon 内存里，带 5 分钟过期（同 T3 的 `TOKEN_TTL`），鉴权失败即作废重取；不写入设置、数据库、日志与事件；取 token 的子进程清空 `GH_DEBUG`。只读地尊重环境变量 `GH_TOKEN` 与 `GITHUB_TOKEN`。T3 的「在设置里保存 token」这条路径不移植。API 主机名只接受裸主机名，不跟随重定向。

**Agent 覆盖。** 凡声明了 HTTP MCP 能力的 Agent 经同一 `/mcp` 自动获得工具并带入 T3 的 PR 关联指令；pi 经其扩展桥接获得（见 M8）；不支持 MCP 的画像只有界面入口，没有 Agent 侧工具。

**Fake Agent 验收。** 假 GitHub 在线时 `/pr` 为沙盒分支建 PR，顶栏出现标签；`/ci fail` 把检查翻为失败，线程恰好被唤醒一次并点名失败任务，`ci_logs` 返回脚本日志；两条变更同时到达合并为一次唤醒，Daemon 停机期间的变更在重启后恰好投递一次；仓库远端不在 GitHub 上时不列出工具；`gh` 缺失或未登录时照 T3 照常列出，调用返回 `cli-missing` 或 `cli-unauthenticated`，设置页明确提示且不启动登录流程；测试在一次完整流程后扫描数据目录、日志与事件流，断言其中不出现 token；`pr-open`、`pr-failed`、`pr-merged` 双语场景。

**风险。** 自建 GraphQL 客户端比调 `gh --json` 工作量大一档，换来的是与 T3 一致的批量读取与限流控制。轮询开销：只监听未归档线程上的打开 PR。新增 24 个工具定义会推高上下文预算：分片挂载并实测。

**与 M16 的分工（r9）。** `M7.1` 的 Forge 模块是 `M16.13` 发布仓库、`M16.14` 用 PR 开线程与 `M16.20` GitHub App 登录的前置；`M7.2` 补齐状态里的 `pr` 字段，是 `M16.14` 的前置；两者按 `next` 提前；`M7.3` 的 `create_pr` 与 `commit_push_pr` 建在 `M16.9` 组合动作与 `M16.8` 进度流之上。

**砍掉。** GitHub 以外的所有平台、在设置里保存 token、Linear 与 Jira、仓库级 PR 浏览器、行内评审撰写、评审导览、自动合并。GitHub App 登录移入 `M16.20`，PR 栈纳入 `M7.7`。

### M3a：远程客户端：WebSocket、配对、Noise、Tailscale

**轨道**：关键路径 · **周次**：第 3–4 周（12-15 → 12-28） · **依赖**：M2 · **进度**：⬜ 未开始 · 已完成 0/8

**目标。** 同一个客户端以与本机相同的保证驱动另一台机器上的 Daemon，局域网与 Tailscale 开箱可用，并为紧随其后的 M4a 定好身份、加密与传输接缝。

**用户可见结果。** 在远端机器上跑 `s1-daemon service install` 与 `s1-daemon pair --tailscale`，粘贴链接，其线程即作为第二个环境出现；客户端自动学到局域网与 Tailscale 路由并在断开时切换；断网 30 秒后全部事件自动补齐。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M3a.H1` | **双 Daemon 测试架与 `/remote` 场景**：双 Daemon 回环测试架与 `/remote` 场景（M11 第 11 项） | M | 测试、scripts |
| ⬜ 未开始 | `M3a.1` | **受配对保护的远程 WebSocket 监听**：将 M2 的回环 `--dev-ws` 传输提升为受配对保护的远程 WebSocket 监听 | M | s1-transport、D |
| ⬜ 未开始 | `M3a.2` | **身份密钥、配对与 Noise**：身份密钥、`s1://pair` 链接、带限速的 `Noise_IKpsk2` 配对、`Noise_IK` 重连、`trusted_devices` | L | s1-transport、D、C |
| ⬜ 未开始 | `M3a.3` | **`pair` 与设备管理子命令**：`pair`、`devices list`、`devices revoke` 子命令 | S | D |
| ⬜ 未开始 | `M3a.4` | **多环境客户端**：多环境客户端：环境列表、分环境会话、退避重连、配对弹窗、运行位置里的环境选择器 | L | C、N、A |
| ⬜ 未开始 | `M3a.5` | **Linux 静态 `s1-daemon` 构建**：CI 中的 Linux 静态 `s1-daemon` 构建 | S | CI |
| ⬜ 未开始 | `M3a.6` | **Tailscale 路由与 `tailscale serve`**：照 T3 `packages/tailscale`：探测 MagicDNS 名与 HTTPS 能力，`pair --tailscale` 托管 `tailscale serve`，配对链接携带局域网与 tailnet 两条路由，客户端按路由列表故障切换；设置 › 环境显示当前路由 | M | D、s1-transport、C、A |
| ⬜ 未开始 | `M3a.7` | **`s1-daemon service` 常驻服务**：`service install\|uninstall\|status`：launchd 与 systemd 用户单元，开机与登录后自动运行、崩溃退避重启；照 T3 避开 Linux 单元的 `uresourced` 循环（T3 #25185） | S | D、scripts |

**节奏（2026-12-06 开发者调整）。** 开发者希望尽早在远程用 s1code 开发 s1code，r7 将 M3a 提前到关键路径前列，M4a 紧随其后。r9 起 Git 管理追平 T3（M16）排在最前，M3a 顺延到第 3–4 周。M3a 不依赖任何外部账号，是最快能用上的远程路径。

**Tailscale（照 T3 `packages/tailscale/src/tailscale.ts`、`apps/server/src/environment/DirectEndpoints.ts`、`apps/server/src/cli/pair.ts`）。** 读 `tailscale status --json` 得到 MagicDNS 名与 HTTPS 能力；`pair --tailscale` 时经统一子进程出口执行 `tailscale serve`（默认 443）把专用回环监听暴露为 tailnet 内 HTTPS，配对链接同时带局域网与 tailnet 路由；未装 Tailscale 或无 HTTPS 能力时如实提示并回落到局域网路由。Tailscale 之上仍跑 `Noise_IK`。

**常驻服务（照 T3 `apps/server/src/serviceLauncher.ts` 的安装部分）。** `s1-daemon service install|uninstall|status` 写入 launchd（macOS）或 systemd 用户单元（Linux），远端 Daemon 不依赖终端会话存活；M4b 的远程更新在同一个 launcher 上扩展。

**为 S1 Connect 预留。** 以下各点都是 M3a 本身就要定的结构，按 T3 Connect 的需要一次定对，M4a 直接接入：

- **路由。** 客户端连接按「路由」抽象：目标地址加传输类型。每个环境保存路由列表并支持故障切换，结构照 T3 的多路由。M3a 只实现直连 WebSocket 一种，Connect 届时新增 `ConnectTransport` 一种路由。
- **监听。** 远程 WebSocket 监听放在专用的回环 HTTP 源上，只承载会话路由，并留出中继回调路由的位置；`/mcp` 不挂在这个源上。Cloudflare Tunnel 日后只指向它。
- **配对码签发。** 一次性配对 `code` 的签发是 Daemon 内的一个接口，现在由 `pair` 子命令调用；M4a 的中继签发直接复用，`Noise_IKpsk2` 握手不变。
- **身份。** 环境 id 与身份密钥一次定好存储布局，并能对任意挑战产出签名应答（T3 环境向中继证明身份所需）。
- **托管子进程。** 规则 3 的统一子进程出口支持长驻进程的启动、健康检查、退避重启与二进制版本校验，供日后托管 `cloudflared`。
- **协议与设置。** 环境连接状态枚举一次覆盖 T3 中继相关状态（未关联、隧道恢复中等），未启用时不出现；设置结构为 `connect` 段落留位置，不暴露界面。

**Agent 覆盖。** 取决于远端机器安装了什么，探测在远端运行；客户端侧没有需要移植的 Agent 逻辑。

**验收。** 预留接缝各有一条单元测试锁定其形状（路由列表的故障切换、配对码接口被两处调用方共用、签名应答可校验、托管子进程的重启与版本校验）。在回环测试架上：配对、远程跑 Fake `/approvals`、轮次中途断链、重连，断言条目、待审批与子任务完成均恰好到达一次；错误配对码与未知公钥返回相同错误；吊销立即断连；`reconnecting` 与 `offline` 场景。

**风险。** 密码学评审必须由开发者亲自把关。M2 H0 的回环链路已经验证了 WebSocket 会话路径，因此本里程碑重点在身份与配对。

**砍掉。** M3b 关联环境、Keychain 存储、移动端客户端、局域网发现、Tailscale SSH 与出口节点探测。

### M4a：S1 Connect 中继（`s1code.dev`）

**轨道**：关键路径 · **周次**：第 4–6 周（12-22 → 01-11） · **依赖**：M3a · **进度**：⬜ 未开始 · 已完成 0/7

**目标。** 在开发者自己的 Cloudflare 账号与域名 `s1code.dev` 上建立与 T3 Connect 同构的中继，使没有 Tailscale 的机器也能互连。它取代 `ROADMAP.md` M4 里自研密文透传 `s1-relay` 的方案。

**用户可见结果。** 在远端跑 `s1-daemon connect login` 并关联；在任意客户端登录同一账号，该环境自动出现在环境列表里，点一下即连接，无需粘贴配对链接。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M4a.H1` | **假中继、假 `cloudflared` 与 `/relay`**：假中继、假 `cloudflared` 与 Fake `/relay` 场景（登录、关联、取隧道、连接、隧道掉线与恢复、吊销），作为本里程碑第一个 PR | M | s1-provider、测试、scripts |
| ⬜ 未开始 | `M4a.1` | **派生并裁剪 `infra/relay`**：自 T3 `b1f4a74` 派生并裁剪 `infra/relay`，本地测试通过（T3 的测试用 pglite 与 alchemy 测试工具） | L | infra/relay |
| ⬜ 未开始 | `M4a.2` | **部署到 `relay.s1code.dev`**：部署到 `relay.s1code.dev`：alchemy 栈、Clerk、Neon 与 Hyperdrive、密钥与 CI 工作流（账号由开发者操作）；允许先部署个人 stage | M | infra/relay、CI |
| ⬜ 未开始 | `M4a.3` | **Daemon `connect` 模块**：Daemon `connect` 模块 | L | D |
| ⬜ 未开始 | `M4a.4` | **`ConnectTransport` 与中继签发配对码**：`ConnectTransport` 与经中继签发配对码的握手路径 | M | s1-transport、D、C |
| ⬜ 未开始 | `M4a.5` | **客户端登录与环境列表**：客户端登录与环境列表界面 | L | C、N、A |
| ⬜ 未开始 | `M4a.6` | **改写架构与路线图里的中继章节**：改写 `ARCHITECTURE.md` §6.1、§6.3、§6.4 与 `ROADMAP.md` 的 M4 | S | docs |

**节奏（2026-12-06 开发者调整，取代第二轮评审的「放到最后整块做」）。** 开发者希望尽早在外网用 s1code 开发 s1code。M4a 紧接 M3a 进入关键路径；允许先把控制面部署到个人 stage 以尽早暴露账号与配额问题，验收仍按下方标准一次完成。

**T3 Connect 的真实形态**（据 T3 `infra/relay` 与 `docs/internals/06_t3-connect.md`）。

- **中继只是控制面，不在数据路径上。** 连接建立后，HTTP 与 WebSocket 流量从客户端直达环境的隧道主机名。
- **数据路径是 Cloudflare Tunnel。** 中继用 Cloudflare API 为每个环境创建隧道、写入口规则（只指向环境自己的回环 HTTP 源）、建 DNS 记录并取连接器 token；环境侧由服务端托管一个固定版本的 `cloudflared`（T3 `apps/server/src/cloud/ManagedEndpointRuntime.ts`）。
- **部署栈。** 一个 Cloudflare Worker（T3 `infra/relay/src/worker.ts`），用 alchemy 声明（`alchemy.run.ts`），状态存 Postgres（PlanetScale，经 Hyperdrive，drizzle 迁移），Queues 用于移动推送，一个 Durable Object 用于 webhook 暂存，Cron 每 5 分钟清理过期状态，Axiom 做追踪。它**没有**使用 D1。
- **身份与信任。** 云端身份用 Clerk（交互式客户端用会话模板 JWT，无头 CLI 用公开 PKCE 客户端或设备授权）。连接时中继请环境签发一枚绑定到客户端 DPoP 证明密钥的一次性引导凭证，客户端直接向环境兑换成环境会话；中继看不到会话 token。环境只接受有界、防重放的中继证明，中继校验环境的签名应答。

**s1code 的实现路径。**

| 层 | 做法 |
| :--- | :--- |
| 控制面代码 | 在本仓库新建 `infra/relay`，自 T3 `infra/relay`（MIT）派生并保留署名，按 1 比 1 移植：`src/auth`（`RelayTokens`、`DpopProofs`、`CloudMintSigner`）、`src/environments`（`EnvironmentLinker`、`EnvironmentLinks`、`EnvironmentCredentials`、`EnvironmentConnector`、`ManagedEndpoint*`、`ManagedTunnelLimits`）、`src/accounts`（账号删除与邮件）、`src/persistence`、`src/http/Api.ts` 的对应路由、Cron 清理与预览 stage 清扫。只有没有使用方的模块不移植：`agentActivity` 与 `mobileTelemetry`（无移动端）、`t3chat`（不适用）；`hooks` 的 webhook 转发随 Webhook 触发一起做 |
| 契约 | 路由与请求应答结构照 T3 `packages/contracts/src/relay.ts` 的环境部分：`/v1/environments`、`/v1/client/environment-links`、连接、状态、隧道恢复、DPoP 换取访问令牌 |
| 部署 | 沿用 alchemy，不改成 Wrangler：栈里的 DNS 读写绑定、Hyperdrive 与多 stage 域名推导都是 alchemy 资源；`s1code.dev` 托管在开发者的 Cloudflare 账号上。API 域名为 `relay.s1code.dev`，个人 stage 为 `relay-<stage>.s1code.dev`；隧道主机名形如 `prod-<摘要>.<隧道区>`。GitHub Actions 在推送 `main` 时部署 `prod` |
| 数据库 | **Postgres 经 Hyperdrive（已定，决策 12）。** T3 中继只用标准 Postgres：drizzle 迁移、`@effect/sql-pg`、隧道限额里的 `pg_advisory_xact_lock`，测试用 pglite。PlanetScale 只是供应商，换供应商只改 alchemy 栈里的数据库资源，业务代码不动。Cloudflare 本身不提供托管 Postgres，Hyperdrive 只是连接池与查询缓存，需要接一个外部 Postgres；Hyperdrive 已对 Workers 免费计划开放（有每日限额）。首选 Neon 免费档（Hyperdrive 官方支持，闲时缩到零，个人中继的数据量远小于免费额度）；备选自托管 Postgres；Supabase 免费项目闲置会被暂停，不适合常驻。不改 D1，因为要重写方言与并发控制 |
| 账号与数据拆分 | 与 T3 一致：用户、邮箱、会话与登录全部在 Clerk；中继数据库只存以 Clerk `user_id` 为键的中继表（环境关联、环境凭证、DPoP 证明、受管端点分配、隧道限额、账号删除记录、上游 API 暂停），不存任何账号资料 |
| Daemon 侧 | 新增 `connect` 模块，对照 T3 `apps/server/src/cloud/`：`connect login`（回环回调的 PKCE 与设备授权）、环境密钥与签名应答、关联与解除、取连接器 token、下载并校验固定版本 `cloudflared`、托管其进程与健康检查、网络变化后重拨、隧道恢复。全部经规则 3 的统一出口 |
| 传输 | `s1-transport` 新增 `ConnectTransport`：`wss://<隧道主机名>/ws`。隧道只暴露一个专用回环监听，其上只有 WebSocket 与中继回调两类路由；`/mcp` 不经隧道暴露，留到 M3b |
| 与 Noise 的结合 | 隧道在 Cloudflare 边缘终止 TLS，因此其上仍跑 `ARCHITECTURE.md` §6.1 的 `Noise_IK`，保持「中继与边缘看不到明文」。T3 的「一次性引导凭证」对应 s1code 的一次性配对 `code`：中继请 Daemon 为该设备的静态公钥签发 `code`，客户端随即经隧道完成 `Noise_IKpsk2` 配对并写入 `trusted_devices`，此后重连只用 `Noise_IK`。T3 的 DPoP 证明密钥继续用于中继的 HTTP API |
| 客户端 | 设置 › 环境里的 S1 Connect：登录、环境列表、在线状态、连接与解除关联；可选的新设备须批准（对应 T3 `requireConnectDeviceApproval`）。Web 目标与原生同一套状态机 |

开工后按表中顺序在同一里程碑内完成，不提前单独部署控制面。

**Agent 覆盖。** 与 provider 无关。

**验收。** 在假中继上：登录、关联、连接、远程跑 Fake `/approvals`、杀掉假 `cloudflared` 后自动恢复、解除关联后立即断连且旧配对码不可用；抓取隧道内的帧只见 Noise 密文；被篡改的中继应答被 Daemon 拒绝；重复关联同一环境 id 到另一把密钥被拒。完成标准另需在真实 `relay.s1code.dev` 上用两台机器手动跑通一次。

**风险。** 这是全计划里外部依赖最多的一块：Cloudflare 账号权限、Clerk、Postgres 供应商、`cloudflared` 的分发与更新，开工前须由开发者备齐 Cloudflare（Workers、DNS、Tunnel、Hyperdrive 权限的 API token 与隧道配额）、Clerk（含设备授权）与 Neon 账号，并存入 GitHub Actions 密钥。中继签名密钥被攻破时可为攻击者的公钥签发配对码，与 T3 的信任假设相同：以「新设备须批准」开关与指纹展示缓解，并写进文档。注册限额、滥用处置与账号删除照 T3 已有实现一并移植。T3 `cloudflared` 的 QUIC 失败回落 HTTP/2（T3 #48218）与后量子隧道（T3 #48046）一并照搬。

**不在本里程碑。** 移动推送、Live Activity 与移动端遥测（等移动端）、T3 Chat 关联（不适用）、webhook 转发与离线暂存（随 M15.2）、经隧道暴露 `/mcp`（随 M3b）。

**开工时再定。** 隧道主机名所在的域：`s1code.dev` 一级子域，或为隧道单独准备一个域名（二级通配证书需在 Cloudflare 控制台核实）。

### M4b：打包、常驻与远程更新

**轨道**：关键路径 · **周次**：第 6–8 周（01-05 → 01-25） · **依赖**：M3a · **进度**：⬜ 未开始 · 已完成 0/5

**目标。** s1code 以签名的 macOS 应用发布并自动升级；远端机器上的 Daemon 能从客户端一键安全更新，失败自动回滚。

**用户可见结果。** 侧栏一个「更新」入口同时更新 Mac 应用、本机与各远端 Daemon：应用经稳定版或 nightly 通道增量升级；远端 Daemon 试运行新版本，就绪后切换，失败回滚并恢复数据库快照；客户端与 Daemon 版本不兼容时提示更新而不是出错。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M4b.1` | **签名的 macOS 应用**：签名与公证的 macOS 应用，`nsh package` 产物经 CI 发布到 `releases.s1code.dev` | M | CI、scripts |
| ⬜ 未开始 | `M4b.2` | **更新通道**：`stable` 与 `nightly` 两个通道：签名 `latest.json`、增量补丁与 `.nshpkg` 代码包；设置里切换通道、查看更新说明 | M | CI、A |
| ⬜ 未开始 | `M4b.3` | **Keychain 存储私钥**：Keychain 存储私钥 | S | N |
| ⬜ 未开始 | `M4b.4` | **Daemon launcher 与远程自更新**：照 T3 `selfUpdate`、`updateHandoff`、`serviceLauncher`：签名归档下载与校验、预检、数据库快照、试运行就绪握手、持久提交与回滚；协议下发更新请求与可恢复的进度 | L | P、D、C、A |
| ⬜ 未开始 | `M4b.5` | **协议版本协商与统一更新入口**：握手携带协议版本与最低兼容版本，不兼容时只显示更新入口；侧栏「更新」统一列出应用、本机与远端 Daemon | M | P、D、C、A |

**范围调整（2026-12-06）。** 开发者确认多端以 Mac 为主，移动端与其他桌面维持在 `LATER.7`；远程开发需要远端 Daemon 可远程更新，因此 M4b 从窗口之后提前，并吸收远程更新。

**客户端更新（NSH 自带）。** NSH 0.7.2 已提供签名更新清单与增量补丁：`nsh keygen` 生成更新密钥，`nsh package` 出各平台归档，`nsh update-manifest --key … --previous …` 生成签名的 `latest.json` 与增量补丁，`.nshpkg` 代码包让只改 TSX 的版本无需新安装包。清单与归档放在 `releases.s1code.dev`（Cloudflare R2），分 `stable` 与 `nightly` 两个通道，对应 T3 `apps/desktop/src/updates/updateChannels.ts`。

**Daemon 远程更新（照 T3 `docs/internals/07_server-updates.md`、`apps/server/src/cloud/selfUpdate.ts`、`updateHandoff.ts`、`serviceLauncher.ts`）。** 在 M3a.7 的常驻服务上加一个稳定 launcher，只替换 Daemon 子进程：钉定版本并下载签名的 `s1-daemon` 归档（不走 npm），校验签名与预检；为数据库拍快照；以试运行方式启动新版本，必须报告就绪；launcher 持久提交，失败则回滚并恢复快照。更新请求经协议下发，有运行中轮次时先排空或由用户确认。更新进度在关闭界面后仍可恢复（T3 #49662）。

**版本兼容。** 握手交换协议版本与最低兼容版本；不兼容时客户端只显示「需要更新」与更新入口，不尝试驱动。

**Agent 覆盖。** 与 provider 无关；统一更新入口照 T3 `docs/user/updating.md` 同时列出可升级的 Agent CLI，作为后续项。

**验收。** 假发布源与沙盒 launcher：正常升级、预检失败、试运行未就绪回滚并恢复快照、升级期间断线重连、版本不兼容提示；签名被篡改的归档被拒；双 Daemon 测试架上从客户端触发远端升级。

**风险。** 签名私钥保管（离线根密钥加发布密钥，照 `nsh certify`）；macOS 公证需要开发者的 Apple Developer 账号。

### M12：右侧工作台：详情卡、五类面板与工具视图

**轨道**：界面轨道 · **周次**：第 1 周（12-01 → 12-07） · **进度**：✅ 已完成 · 已完成 10/10

**目标。** 右侧成为一条对话所有「细节与工具」的固定归宿：收起时一张线程详情卡交代环境、分支、改动与关系，展开后在差异、文件、终端、PR、侧聊之间切标签；工具调用有与其类型相称的视图。整体仍保持文字优先与单一墨色。

<details><summary>已交付的 10 项与 PR</summary>

| 状态 | 条目 | 范围项 | 证据 |
| :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M12.1` | 先改右侧栏规格 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M12.2` | 工作台外壳 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M12.3` | 线程详情卡 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M12.4` | 按工具类型的视图 | [PR](https://github.com/s1codeai/s1code/pull/31) |
| ✅ 已完成 | `M12.5` | 文件面板 | [PR](https://github.com/s1codeai/s1code/pull/19) |
| ✅ 已完成 | `M12.8` | 线程标签 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M12.9` | 差异面板 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M12.10` | 终端 | [PR](https://github.com/s1codeai/s1code/pull/18) |
| ✅ 已完成 | `M12.11` | 侧聊 | [PR](https://github.com/s1codeai/s1code/pull/31) |
| ✅ 已完成 | `M12.12` | 选区加入对话与侧聊 | [PR](https://github.com/s1codeai/s1code/pull/31) |

</details>

### M8：Provider 广度：能力声明、ACP、agy、DeepSeek Harness、pi、opencode

**轨道**：接入轨道 · **周次**：第 1–6 周（12-01 → 01-11） · **依赖**：M11 · **进度**：🔄 进行中 · 已完成 9/15，进行中 5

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
| 🔄 进行中 | `M8.10` | **提供方总览与实例详情页**：设置 › 智能体提供方改为按状态分组的总览（需要处理、检查中、可用、已停用），每行一句身份与默认模型，问题行带修复按钮，行尾保留启用开关；检查中单独成态，不闪「未找到」。实例详情为独立页：账号、新对话默认值、折叠的模型、运行环境与环境变量；重命名、移除收进「⋯」，补「切换账号」<br>备注：分支 feat/provider-settings-redesign 已完成实现与验证，待 PR 合入 | M | A |
| 🔄 进行中 | `M8.11` | **整页添加流程与自动识别登录**：添加改为整页：内置智能体卡片显示本机检测结果（已登录与套餐、已安装、未安装与安装指引）；驱动还没有实例时选中即创建并进入检查清单，不问账号；已有实例时只问「沿用已登录账号或新账号」，名称自动生成 ID，路径与参数折叠在 Advanced；添加后逐项自检安装与登录，已登录自动跳过登录步骤，否则接内嵌终端，结束于默认模型与「开始对话」<br>备注：分支 feat/provider-settings-redesign 已完成实现与验证，待 PR 合入 | M | P、D、C、N、A |
| 🔄 进行中 | `M8.12` | **ACP 注册表浏览与安装**：照 T3 `packages/provider-acp-registry`：Daemon 拉取并缓存 ACP Registry，添加页「更多智能体」搜索、已装直接添加、未装经确认后安装，并合并「本地 ACP 命令」与「手动输入」为「自定义命令」；注册表实例走通用 ACP 驱动<br>备注：分支 feat/provider-settings-redesign 已完成实现与验证，待 PR 合入 | L | P、D、C、N、A |
| 🔄 进行中 | `M8.13` | **模型三档与「更多模型」**：每个模型 Main、More、Off 三档并由用户决定；对话模型选择器主列表之后是可折叠的「更多模型」；图钉决定主列表顺序，取代上下箭头；「Newest only」一键把旧型号放进 More，新出现的型号默认进 Main<br>备注：分支 feat/provider-settings-redesign 已完成实现与验证，待 PR 合入 | M | P、D、C、N、A |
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

**厂商差异放在哪里。** 通用 ACP 层不按厂商名分支（`ARCHITECTURE.md` §9.1 的既有红线不变）。每个内置 ACP Agent 只有一份声明式注册数据：命令、参数、环境、模式映射、能力覆盖。T3 为 agy 写的子 Agent 解析已照搬：驱动读 agy 落盘的子会话，与 ACP 转发的同一调用合并（`crates/s1-acp/src/agy_children.rs`，见 `ARCHITECTURE.md` §9）；计划清单等其余专用解析仍不移植，对应能力在声明里关闭，并附最小报文向上游提 issue。

**Agent 覆盖。** Claude 与 Codex 保持原生驱动不变。四个新 Agent 各自在能力声明里写明结论；任何一项「不支持」都必须在 Fake 对应画像下有一条界面断言。

**验收。** 回放测试覆盖纯文本轮次、带审批的编辑、被拒绝的删除、流式中断、审批等待中断与会话加载；pi 与 opencode 各用假进程脚本覆盖同一组用例；每个 Agent 对已登录的真实安装手动跑一次并录制为 fixture；被动探测测试断言探测期间不产生会话文件、不启动用户 MCP、不触发登录。

**风险。** 两个原生驱动在 T3 里各约五千行适配代码，是本轨道最大的不确定性：顺序固定为 ACP 与 agy、DeepSeek Harness、pi、opencode，时间不够时 opencode 整体顺延到窗口之后，期间用户可经自定义 ACP 命令使用它（官方文档列有 `opencode acp`，接入前实测）。pi 的 MCP 桥接需要随 Daemon 分发一份 TypeScript 扩展文件，属于 pi 的官方扩展接口，但要跟随 pi 版本维护。DeepSeek Harness 处于预览期，录制可能很快过期。

**砍掉。** ACP 注册表浏览与自动安装、Cursor、Kiro、Grok Build、Muse 的专用驱动、产品内安装、OpenCode 1.x、连接外部 opencode 服务、ACP 客户端侧终端与文件系统方法。

### M13：用量监控

**轨道**：接入轨道 · **周次**：第 5–7 周（12-29 → 01-18） · **依赖**：M8 · **进度**：🔄 进行中 · 已完成 3/6，进行中 2

**目标。** 开发者随时知道每个已接入 Agent 还剩多少额度、何时重置。这是监控，不是计费。

**用户可见结果。** 设置 › 用量页列出每个 Agent 的额度窗口已用比例与重置时间，并汇总本机 token、等效 API 费用、按 Agent 与模型的趋势和热力图；线程详情卡里有当前 Agent 的紧凑摘要；额度将尽时在输入框旁出现琥珀色提示；不上报额度的 Agent 明确显示「该 Agent 不上报额度」。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| 🔄 进行中 | `M13.H1` | **Fake `/usage` 场景**：Fake `/usage` 场景与各画像的额度形态<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>备注：Fake 上下文画像已上报额度窗口并在轮次中更新；带 exhausted 等分支的 /usage 场景与虚拟时钟尚未实现。 | S | s1-provider、fixtures |
| ✅ 已完成 | `M13.1` | **`UsageLimits` 协议与存储**：协议与存储：`UsageLimits` 快照、环境流推送、按 Agent 缓存最近一次快照与获取时间<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>提交 `ff67a1b`<br>备注：AgentInfo 携带 UsageLimits 快照（五小时、每周窗口与获取时间）并经环境流推送；Daemon 按实例缓存在内存，重启后不保留，缓存快照与 probeFailed 状态尚未实现。 | M | P、D、C |
| ✅ 已完成 | `M13.2` | **Claude 与 Codex 额度来源**：Claude 与 Codex 的来源接入；复用既有被动探测，不为取额度单独开会话<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>提交 `ff67a1b`<br>备注：Claude 读对话里的 rate_limit_event（未接 get_usage 控制请求）；Codex 探测时调用 account/rateLimits/read，会话中合并 account/rateLimits/updated。 | M | s1-claude、s1-codex、D |
| 🔄 进行中 | `M13.3` | **用量页、摘要与额度提示**：设置 › 用量页、线程详情与工作台摘要、`⌘K` 的「查看用量」、阈值提示与系统通知<br>[PR](https://github.com/s1codeai/s1code/pull/36)<br>备注：用量页、详情卡摘要与 ⌘K「打开用量」已在 PR 36 交付；输入框旁的琥珀色阈值提示与系统通知未做。 | M | N、A |
| ⬜ 未开始 | `M13.4` | **其余 Agent 的额度来源**：其余 Agent 随各自驱动落地时补来源或声明不支持 | S | 各驱动 |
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

**轨道**：界面轨道 · **周次**：第 2–6 周（12-08 → 01-11） · **依赖**：M12 · **进度**：🔄 进行中 · 已完成 4/11

**目标。** 消掉会把开发者推回 T3 的日常小摩擦，并交付行内渲染。

**用户可见结果。** 附件、文件提及、线程内查找、统一快捷键与设置搜索都顺手可用；上下文可以手动或自动压缩；围栏 `mermaid` 块直接在对话里、紧贴所属回答渲染。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M9.1` | **行内渲染**：**行内渲染（决策 4，r4 收窄为照 T3）。** 只渲染围栏 `mermaid`：流式中只显示代码，完成后显示图，「Show code / Show diagram」切换，渲染失败回落为代码块，点击放大，均照 T3 `MarkdownMermaidCodeBlock`；围栏 `html` 不是 T3 能力，移入 `LATER.8`。渲染容器是沙盒：不带同源权限、内容安全策略禁止一切网络请求，mermaid 运行库内联而不走 CDN；NSH 总会注入 `window.nsh.postMessage`，验收为桥只接受高度消息、没有任何能力；高度夹在 T3 的 80 到 2000 之间。Web 目标用沙盒化 `iframe`，原生端先做 spike 找出在 NSH 下嵌入受限 WebView 的做法，确认不可行时才回退并向开发者报告原因。同步改写 `ARCHITECTURE.md` §3 第 1 条关于不用 WebView 的表述（分层：A，可能含 N） | M | A、N |
| ⬜ 未开始 | `M9.2` | **用户附件**：用户附件：粘贴、拖拽与选择；带预览的 chip；按能力门控 | M | P、D、C、N、A |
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

**砍掉。** T3 的 `html_render` 工具与无头 Chromium 预检、MCP Apps、渲染块访问公网 CDN、可编辑快捷键、提示词暂存、自定义主题。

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

**参照。** 巡检与记忆照 Orca（`docs/research/orca-bots.md` §5、§8）：巡检时工具调用点限制为只读，产出建议；职责 `SOUL.md` 与事实索引 `MEMORY.md` 落在 Daemon 数据目录，不进仓库，注入时有行数上限与引用边界。不照搬 Orca 的多 Bot、群组、模板、共享包与第三方连接器。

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

**参照。** 渠道接入照 Orca `docs/research/orca-bots.md` §7（投递 `ID` 去重、绑定会话、回信队列确认后再标记）与 T3 Connect 的 webhook 转发（`infra/relay/src/hooks`，环境离线时由 Durable Object 暂存）。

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
| ⬜ 未开始 | `LATER.7` | **移动端与其他桌面**：移动端客户端、Windows 与 Linux 桌面。NSH 0.7.2 已支持 iOS、Android、Linux、Windows 目标与商店发布，届时以同一套 TSX 出端；开发者 2026-12-06 确认 Mac 优先。前置：M4a、M4b | L |  |
| ⬜ 未开始 | `LATER.8` | **T3 之外的自有入口**：T3 没有、s1code 想加的入口，等 T3 能力基座搭完再议：`⌘K`「从 Issue 新建对话」、大体积工具输出「在工作台打开」并落盘到线程目录、围栏 `html` 行内渲染。前置：M7、M12、M9 | M |  |

以下内容已确认要做或保留可能，但不在 2027-02-22 之前承诺。M3b 另列为独立里程碑；M4a、M4b 已于 r7 提入窗口。

### 修订记录

每次调整计划都从上一版分叉出新修订；已采纳的修订带封印，不可再改。

#### r10「Providers 设置与添加流程重做」（2026-12-06，已采纳，自 r9 分叉）

开发者 2026-12-06 看过 T3 Code 0.1.14 的实机走查（61 张截图）后，决定重做设置 › 智能体提供方与添加流程：总览按状态分组并在每行保留启用开关、实例详情改为独立页；添加流程改为整页，内置智能体卡片直接显示本机检测结果，驱动尚无实例时直接创建，已有实例时只问「沿用已登录账号还是新账号」，添加后逐项自检并自动识别已有登录；ACP 注册表浏览与安装从 LATER.2 提前一起做；模型改为 Main、More、Off 三档并由用户决定对话选择器「更多模型」里放什么，图钉排序代替上下箭头。后三点偏离 T3，开发者逐条确认。新增 M8.10–M8.13 与块 B14、B15。

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 新增 | `M8.10` | 开发者 2026-12-06 认为现有设置页难看：状态重复三次、空路径框占据详情主体；改为按状态分组的总览与独立详情页 |
| 新增 | `M8.11` | 开发者 2026-12-06 认为添加向导丑陋；实测 T3 后保留其自动识别已有登录，合并 Codex 两条分支为账号二选一（偏离 T3，已确认），去掉摊开路径的配置步骤 |
| 移动 | `M8.12` | 开发者 2026-12-06 要求 ACP 注册表与添加流程一起做，从 LATER.2 提前到 M8 |
| 调整范围 | `LATER.2` | ACP 注册表浏览与安装提前为 M8.12 |
| 新增 | `M8.13` | 开发者 2026-12-06 要求「更多模型」由用户自己选择：模型改为 Main、More、Off 三档，图钉排序代替上下箭头（均偏离 T3，已确认） |

#### r9「Git 管理追平 T3」（2026-12-06，已采纳，自 r8 分叉）

开发者 2026-12-06 决定 Git 管理完全对齐 T3 `9d4413a` 并优先于其他路线图工作：新增关键路径里程碑 M16「Git 管理追平 T3」（第 2–5 周），覆盖状态契约、HEAD 监听、后台 fetch 与自动 pull、分支选择器、进度流、组合动作、`git init`、克隆、新建与发布仓库、用 PR 开线程、子模块、稀疏与快速检出、GitHub App 登录；M6 砍掉清单中 T3 有的项移入 M16，T3 没有的（stash、hunk 暂存、合并与变基界面）继续不做。M7 加回 PR 栈并顺延一周，`M7.1` 作为 M16 的前置提前；M3a、M4a、M4b、M10 各顺延一周，G3、G4、G5 随之顺延。新增 `[[blocks]]` 把近期未完成的工作切成 14 个可整块并行开发的单元，接受少量代码冲突，合并时解决。

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 新增 | `M16` | 开发者 2026-12-06 决定 Git 管理完全对齐 T3 `9d4413a` 并优先于其他路线图工作：状态契约、HEAD 监听、后台 fetch、分支选择器、克隆、发布、用 PR 开线程等此前未规划或被 M6 砍掉 |
| 新增 | `M16.H1` | 随 M16 新增：Git 场景的 Fake 验证先行 |
| 新增 | `M16.1` | T3 状态契约有默认分支、主远端、领先默认分支数与增删行数，s1code 缺 |
| 新增 | `M16.2` | T3 监听 HEAD，终端里切分支界面立即更新，s1code 只在轮次结束与切换线程时刷新 |
| 新增 | `M16.3` | T3 默认每 30 秒后台 fetch，s1code 从不 fetch，落后数与 Pull 按钮会过期 |
| 新增 | `M16.4` | T3 有默认分支自动快进与项目级覆盖 |
| 新增 | `M16.5` | T3 的 pull 返回结果体，界面据此提示已是最新或已更新 |
| 新增 | `M16.6` | T3 有分支搜索、分页、切换与新建，s1code 只有基准分支菜单 |
| 新增 | `M16.7` | T3 的分支选择器是本机检出线程的主要分支入口 |
| 新增 | `M16.8` | T3 逐行流式显示 hook 输出，s1code 结束后一次返回 |
| 新增 | `M16.9` | T3 由服务端一次完成组合动作，客户端断线不留半截状态 |
| 新增 | `M16.10` | T3 可在非仓库项目里初始化，M6 曾砍掉 |
| 新增 | `M16.11` | T3 有提交写作风格与单独的写作模型设置 |
| 新增 | `M16.12` | T3 支持带进度、停顿检测、取消与重试的克隆，M6 曾砍掉 |
| 新增 | `M16.13` | T3 支持新建项目与发布仓库到源码托管平台，M6 曾砍掉发布仓库 |
| 新增 | `M16.14` | T3 可粘贴 PR 引用在本机或 worktree 开线程，M7 原有条目未覆盖 |
| 新增 | `M16.15` | T3 有 `t3_project_clone` MCP 工具 |
| 新增 | `M16.16` | T3 有语义与自定义分支命名、可配前缀与指令，s1code 只有固定前缀 |
| 新增 | `M16.17` | T3 有 worktree 子模块选项，M6 曾砍掉 |
| 新增 | `M16.18` | T3 支持稀疏检出，M6 曾砍掉；配置入口不引入 `t3.json` |
| 新增 | `M16.19` | T3 有 macOS 快速检出（Labs beta），M6 曾砍掉；也直接缓解 worktree 磁盘占用 |
| 新增 | `M16.20` | T3 有 GitHub App 设备码登录与应用访问权限检查，M7 曾砍掉；会话只放内存 |
| 调整范围 | `M6` | 砍掉清单移除克隆、`git init`、发布仓库、子模块、稀疏检出与 APFS 快速检出：T3 均有，移入 M16；合并与变基界面、stash、hunk 暂存仍不做（T3 无对应界面），分支栈改由 `M7.7` 按 T3 PR 栈交付 |
| 调整范围 | `M7` | 砍掉清单移除 GitHub App 登录（移入 `M16.20`）与 PR 栈（新增 `M7.7`），以完全对齐 T3；token 不落盘的约束不变 |
| 移动 | `M7` | 新增 L 级 `M7.7`，且 M16 占用关键路径，周次由第 2–4 周改为第 2–5 周 |
| 新增 | `M7.7` | T3 有 PR 栈（`githubStackActions.ts`、`usePullRequestStack.ts`），Git 管理完全对齐 T3 后纳入 |
| 调整范围 | `M7.1` | 设置 › 源码托管页照 T3 发现页补齐安装、版本、登录状态与重新扫描；本项是 `M16.13`、`M16.14`、`M16.20` 的前置，在 `next` 中提前，以便第 2–3 周完成 |
| 调整范围 | `M7.3` | `create_pr` 与 `commit_push_pr` 建在 `M16.9` 的 Daemon 侧组合动作与 `M16.8` 的进度流之上 |
| 移动 | `G3` | 随 M7 顺延到第 5 周 |
| 移动 | `M3a` | M16 进入关键路径并排在最前，M3a 由第 2–3 周顺延到第 3–4 周 |
| 移动 | `G4` | 随 M3a 顺延到第 4 周 |
| 移动 | `M4a` | 随 M3a 由第 3–5 周顺延到第 4–6 周 |
| 移动 | `G5` | 随 M4a 顺延到第 6 周 |
| 移动 | `M4b` | 随 M3a 由第 5–7 周顺延到第 6–8 周 |
| 移动 | `M10` | 前置 M7 顺延到第 5 周，M10 由第 5–6 周改为第 6–7 周 |
| 调整范围 | `M14` | 巡检复用 `M16.3` 的后台 fetch 与 `M16.4` 的自动 pull，不另建轮询器，依赖随之加上 M16 |

更早的修订只列标题，逐项调整见 `docs/roadmap/revisions/` 或可视化页面：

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
| 15 | 隧道之上保留 Noise | 与 T3 的有意差异，维持端到端加密 | M4a |
| 17 | 回退语义 | 完全照 T3：「回到这条消息之前」，对话回滚加可选文件恢复，文件恢复只限隔离 worktree | M5 |
| 18 | T3 没有的入口 | 先不做：围栏 `html` 渲染、大体积输出「在工作台打开」、「从 Issue 新建对话」 | `LATER.8` |
| 19 | 其余偏差 | 除本表已列的差异、Worktrees 管理列表、不引入 `t3.json` 与单一 `git` 出口 lint 外，其余照 T3 | 各里程碑 |
| 20 | Git 管理 | 完全对齐 T3 `9d4413a`，优先于其他工作；T3 没有的（stash、hunk 暂存、合并与变基界面）不做；token 仍不落盘 | M16、`M7.7` |
| 21 | 开发方式 | 按并行开发块分派，接受少量代码冲突，合并时解决 | 规则（上文） |

## 仍待开发者拍板

1. **隧道主机名所在的域。** `s1code.dev` 一级子域，或为隧道单独准备一个域名。M4a 开工时再定，不影响 M4a 之前的工作。

远期工作（移动端、Windows 与 Linux 桌面、Provider 追平与超过 T3 等）见生成区块里的 `LATER`。当前已落地行为以 [ARCHITECTURE.md](./ARCHITECTURE.md) 与 [ORCHESTRATION.md](./ORCHESTRATION.md) 为准。
