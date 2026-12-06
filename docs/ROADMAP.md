# s1code 路线图

> 本文是 s1code 唯一的路线图。叙述部分由人维护；里程碑、范围项与状态、关卡、关键路径依赖图与修订记录由 `cargo xtask roadmap` 根据 [`docs/roadmap/`](./roadmap/) 的数据写进中间的生成区块。
> 当前修订与采纳状态见下方生成区块的开头；计划覆盖 2026-12-01 至 2027-02-22 的 12 周窗口，开发在 `main` 上进行。
> 配套文档：[ARCHITECTURE.md](./ARCHITECTURE.md)、[FRONTEND.md](./FRONTEND.md)、[ORCHESTRATION.md](./ORCHESTRATION.md)、[SETTINGS.md](./SETTINGS.md)、[AGENTS.md](../AGENTS.md)。

已交付的 `M11` 后续改为在模型框选择 Fake 场景。第 2 版中的录制与回放描述记录了当时的验收方式。当前开发和测试命令见 [DEV-WORKFLOW.md](./DEV-WORKFLOW.md)。

## 怎么读与怎么改

- **看。** 用浏览器打开 `docs/roadmap/index.html`，可视化展示里程碑、进度、关卡与依赖图。本文的生成区块是同一份数据的文字版。
- **数据在哪。** 全部在 [`docs/roadmap/`](./roadmap/)：`revisions/r<N>.toml` 每版一份完整计划（里程碑、范围项、关卡、接下来的任务与相对上一版的 `[[changes]]`）；[`status.toml`](./roadmap/status.toml) 记录每个范围项的状态，没有条目的项视为 `todo`。生成区块不要手改，改数据后重新运行 `cargo xtask roadmap`。
- **改状态。** `cargo xtask roadmap status <id> <status> --pr <url>`。状态取值为 `todo`、`doing`、`done`、`blocked`、`dropped`；`done` 必须附 PR 链接或提交，`blocked` 必须附说明。
- **调整计划。** 计划只分叉、不原地修改。先运行 `cargo xtask roadmap fork "<标题>"` 生成新一版修订文件，在其中修改，并在 `[[changes]]` 里逐项记录新增、移除、移动与调整范围的对象及原因；开发者确认后运行 `cargo xtask roadmap adopt` 采纳。已采纳的修订会被封存，不能再改。
- **护栏。** `cargo xtask lint` 强制以上全部规则。

## 约定

全文约定如下，生成区块与 `docs/roadmap/` 的数据同样适用：

- **工作量**：**S** 为 1 个 PR，不到一天 Agent 工作量加评审；**M** 为 2 到 4 个 PR；**L** 为 5 个及以上 PR，或需要先做一次 spike。
- **分层**：**P** `s1-protocol`、**D** `s1-daemon`、**C** `s1-client-core`、**N** `app/ext/s1-native`、**A** `app/`。Provider crate 与 `infra/relay` 直接点名。
- **里程碑编号只是名称，不代表执行顺序。** M2 至 M10 保留草案含义；本次新增 **M11**（Fake Agent 验证底座）、**M12**（右侧工作台与工具视图）、**M13**（用量监控），并把旧路线图的 M4 拆成 **M4a**（S1 Connect 中继）与 **M4b**（打包、常驻与远程更新）；r7 新增 **M14**（项目管家）与 **M15**（管家渠道）；r9 新增 **M16**（Git 管理追平 T3）。执行顺序见下方生成区块。
- **T3 路径**：凡写「T3 `路径`」均指 `pingdotgg/t3code` 在 `b1f4a74`（2026-12-05，r7 起的对照基线）的源码树，不在本仓库内；已交付里程碑的研究文档仍以 `89ba0007` 为准，两者之间影响路线图的增量记在 [`research/t3-reference.md`](./research/t3-reference.md)。
- **日历**：第 1 周始于 2026-12-01，第 12 周止于 2027-02-22。日期仅供参考。吞吐瓶颈在评审与验证，而不在代码量。

## 产品主张与范围

**主张。** s1code 是文字优先的工作台：一名开发者无需离开窗口，就能在本机与远程监督多个 coding agent，跑完从提示词到合并 PR 的全过程。Daemon 拥有全部业务逻辑与副作用，客户端只做呈现。T3 Code 是契约与行为的参照；s1code 照搬其契约与行为，但以惯用 Rust 实现。本计划的退出标准是 **自举（self-hosting）**：用 s1code 开发 s1code。目前开发者仍在 T3 里开发 s1code，因此两者之间的每一处差距每天都能直接感受到。

**本次评审后纳入范围的 T3 领域。**

| T3 领域 | 纳入方式 | 里程碑 |
| :--- | :--- | :--- |
| Provider 大全 | 能力声明层之上接入六个内置 Agent 与任意 ACP 命令；每个 Agent 按其真实支持选择原生协议或 ACP（决策 5） | M8 |
| 按工具划分的富视图 | 步骤行默认仍是一行灰字；展开后按工具类型给出专属视图；不加彩色外框 | M12 |
| 跨线程待处理 | 第三轮评审移除左栏收件箱；由线程标签状态点、父线程等待横幅与左栏既有状态点承担，线程内停靠区保留 | M12 |
| 右侧栏 | 收起时为线程详情卡；展开后为可调宽、按线程记忆标签的面板，承载差异、文件、终端、PR、侧聊与子任务 | M12、M7（PR） |
| Worktree 根目录 | 受管根目录加用户自定义存放路径 | M6 |
| Git 管理 | 开发者 2026-12-06 决定完全对齐 T3 `9d4413a`：状态流与 HEAD 监听、后台 fetch 与自动 pull、分支选择器、进度流与组合动作、init、克隆、新建与发布仓库、用 PR 开线程、子模块、稀疏与快速检出、GitHub App 登录 | M16（PR 栈在 M7） |
| 用量监控 | 展示每个已接入 Agent 的剩余额度、窗口与重置时间；不含计费、定价与商业化功能 | M13 |
| T3 Connect | 在 Cloudflare 上以 `s1code.dev` 自建同构中继，控制面代码自 T3 `infra/relay` 派生；身份用 Clerk，数据库为 Neon 经 Hyperdrive | M4a（第 3–5 周），接缝在 M3a |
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
| 交互式 PTY 终端 | 留在开发者的 Phase 2。 |
| stash、hunk 暂存、通用合并与变基界面 | T3 没有对应界面；Git 管理只对齐 T3 已有的能力（M16）。 |
| 托管企业策略、遥测、自定义主题与 CSS | 面向团队与商业化的功能。用量监控已从这一行拆出并纳入。 |
| 用量里的成本估算、定价表、历史聚合、CLIProxyAPI 汇聚、重置额度兑换 | 属于计费视角，M13 只做「还剩多少」。 |
| 语音、SnapShots、提示词链接、访客分享、会话导入、MCP Apps | 处于监督闭环之外。 |
| T3 Connect 里的移动推送、Live Activity、移动端遥测、T3 Chat 套餐关联 | s1code 尚无移动端也没有 T3 Chat，这些在出现对应客户端前没有使用方；其余 Connect 能力随 M4a 一次交付。 |
| 贡献分诊、担保、发布视频与发布博客技能 | 面向高流量公开仓库的流程。 |

## 适用于每个里程碑的规则

同一时刻最多四条在途轨道，优先级依次为：关键路径（Git 追平 M16 在前，远程 M3a、M4a、M4b 随后）、自动化轨道（M7、M10、M14、M15）、接入轨道、界面轨道。界面轨道内 M12 先于 M9，接入轨道内 M8 先于 M13；任何一条并行轨道拖慢关卡时，按优先级从低到高先停。

用六道自举关卡衡量进展，各关卡的周次与标准见生成区块。关卡 6 是本窗口最先允许顺延的一道。M8、M13、M9 延期均不影响任何关卡；M12 只有外壳与差异面板在关卡 1 的路径上。接下来两周的 PR 级任务按顺序列在生成区块里：一 PR 一问题，Fake 扩展排在最前。

1. **验证基础先行。** M11 把大部分 Fake 场景、沙盒与命名固定场景提前到第 1–2 周；依赖新协议类型的场景作为对应里程碑的第一个 PR 合入。无法用 Fake Agent 展示的功能不具备开工条件。
2. **副作用归 Daemon。** Git、`gh`、GitHub 请求、定时器、文件读取、`cloudflared` 托管全跑在 `s1-daemon`，经 `s1-protocol` 给客户端；客户端从不启外部命令。
3. **统一出口关口。** 所有 `git`、`gh`、`cloudflared` 子进程经过同一个 Daemon 模块，统一设置 `GIT_TERMINAL_PROMPT=0`、超时与类型化错误；所有对外 HTTP 经过同一个出站模块，统一超时、重定向策略与脱敏。护栏禁止在其他地方直接起这些命令或建 HTTP 客户端。
4. **服务真落地再挂工具。** 即 ORCHESTRATION §2 第 3 条。每个新挂载的工具在同一个 PR 里带入对应 T3 指令文本并更新预算基线。
5. **以 `AGENTS.md` §3 的核对矩阵作为完成定义。** M8 落地后矩阵里的 Agent 列扩为 Claude Code、Codex、agy、DeepSeek Harness、pi、opencode、通用 ACP；下文每个里程碑统一写明各 Agent 结论。
6. **日常开发走 Web 加隔离的开发 Daemon。** 不在日常循环里构建 macOS 应用；只有窗口、焦点、快捷键、输入法与打包相关改动才做原生核对。客户端 wasm 依赖图里禁止出现 `wasm-bindgen`。
7. **照搬 T3 契约，写惯用 Rust。** 类型化 `serde`、`thiserror`，不做逐行转写。

<!-- roadmap:begin -->

## 里程碑与进度

> 本节由 `cargo xtask roadmap` 从 [`docs/roadmap/`](./roadmap/) 生成，请勿手改。当前为 **r9「Git 管理追平 T3」**（草案，待开发者采纳，2026-12-06）。可视化页面：[roadmap/index.html](./roadmap/index.html)。

**窗口内总进度**：🔄 进行中 · 已完成 71/145，进行中 3。

### 执行顺序

| 里程碑 | 轨道 | 周次 | 依赖 | 进度 |
| :--- | :--- | :--- | :--- | :--- |
| [M11：Fake Agent 验证底座](#m11fake-agent-验证底座) | 关键路径 | 第 1 周（12-01 → 12-07） | — | ✅ 已完成 · 已完成 11/11 |
| [M2：收口：编排客户端闭环与 Web 开发链路](#m2收口编排客户端闭环与-web-开发链路) | 关键路径 | 第 1 周（12-01 → 12-07） | M11 | ✅ 已完成 · 已完成 11/11 |
| [M5：检查点服务：变更、检查点与回退](#m5检查点服务变更检查点与回退) | 关键路径 | 第 1 周（12-01 → 12-07） | M11 | ✅ 已完成 · 已完成 8/8 |
| [M6：Worktree 生命周期、根目录、提交与推送](#m6worktree-生命周期根目录提交与推送) | 关键路径 | 第 1 周（12-01 → 12-07） | M5 | ✅ 已完成 · 已完成 15/15 |
| [M16：Git 管理追平 T3](#m16git-管理追平-t3) | 关键路径 | 第 2–5 周（12-08 → 01-04） | M6 | ⬜ 未开始 · 已完成 0/21 |
| [M7：GitHub 闭环：PR、CI、监听与 Issue](#m7github-闭环prci监听与-issue) | 自动化轨道 | 第 2–5 周（12-08 → 01-04） | M6 | ⬜ 未开始 · 已完成 0/9 |
| [M3a：远程客户端：WebSocket、配对、Noise、Tailscale](#m3a远程客户端websocket配对noisetailscale) | 关键路径 | 第 3–4 周（12-15 → 12-28） | M2 | ⬜ 未开始 · 已完成 0/8 |
| [M4a：S1 Connect 中继（`s1code.dev`）](#m4as1-connect-中继s1codedev) | 关键路径 | 第 4–6 周（12-22 → 01-11） | M3a | ⬜ 未开始 · 已完成 0/7 |
| [M4b：打包、常驻与远程更新](#m4b打包常驻与远程更新) | 关键路径 | 第 6–8 周（01-05 → 01-25） | M3a | ⬜ 未开始 · 已完成 0/5 |
| [M12：右侧工作台：详情卡、五类面板与工具视图](#m12右侧工作台详情卡五类面板与工具视图) | 界面轨道 | 第 1 周（12-01 → 12-07） | M2、M11 | ✅ 已完成 · 已完成 10/10 |
| [M8：Provider 广度：能力声明、ACP、agy、DeepSeek Harness、pi、opencode](#m8provider-广度能力声明acpagydeepseek-harnesspiopencode) | 接入轨道 | 第 1–6 周（12-01 → 01-11） | M11 | 🔄 进行中 · 已完成 9/11，进行中 1 |
| [M13：用量监控](#m13用量监控) | 接入轨道 | 第 5–7 周（12-29 → 01-18） | M8 | 🔄 进行中 · 已完成 3/6，进行中 2 |
| [M9：日常使用顺手度（含行内渲染）](#m9日常使用顺手度含行内渲染) | 界面轨道 | 第 2–6 周（12-08 → 01-11） | M12 | 🔄 进行中 · 已完成 4/11 |
| [M10：定时任务](#m10定时任务) | 自动化轨道 | 第 6–7 周（01-05 → 01-18） | M7 | ⬜ 未开始 · 已完成 0/3 |
| [M14：项目管家：主动巡检与提议](#m14项目管家主动巡检与提议) | 自动化轨道 | 第 7–9 周（01-12 → 02-01） | M6、M7、M10 | ⬜ 未开始 · 已完成 0/6 |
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

| 状态 | 条目 | 任务 | 完成标准 |
| :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M16.H1` | Fake 沙盒 Git 场景 | — |
| ⬜ 未开始 | `M16.1` | 状态契约补全 | — |
| ⬜ 未开始 | `M16.2` | HEAD 监听与分支即时更新 | — |
| ⬜ 未开始 | `M7.H1` | 假 GitHub 与 `/pr` 系列场景 | — |
| ⬜ 未开始 | `M16.6` | 分支列表、切换与新建 | — |
| ⬜ 未开始 | `M16.7` | 分支选择器 | — |
| ⬜ 未开始 | `M16.3` | 后台自动 fetch | — |
| ⬜ 未开始 | `M7.1` | Forge 模块与内存凭证 | — |
| ⬜ 未开始 | `M16.8` | Git 动作进度流 | — |
| ⬜ 未开始 | `M16.9` | Daemon 侧组合动作 | — |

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

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **依赖**：无 · **进度**：✅ 已完成 · 已完成 11/11

**目标。** 本计划引入的每一类开发场景都能离线、确定性、不花额度地驱动与断言，并且 Fake 能扮演不同 Agent 的形态与能力缺口。

**用户可见结果。** 开发者在浏览器里对着隔离的开发 Daemon 发一条斜杠命令，就能看到任意功能的真实界面状态；`/help` 按分组列出全部场景与它们需要的前置条件。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M11.1` | **能力声明与 Fake 能力画像**：`Provider` trait 与 `AgentInfo` 加入 `Capabilities`；Fake 能力画像与 `/profile`（与 M8 第 1 项为同一个 PR 序列）<br>完成标准：八个画像可在 Agent 栏选择；关闭能力的画像隐藏 plan 开关、插话占位与对应权限档<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `9466e61043e1be1f0548c440a0f72482694d3862` | M | s1-provider、P、D、C、N、A |
| ✅ 已完成 | `M11.2` | **命名固定场景注册表与录制器**：命名固定场景注册表与录制器，取代单个 `approval` 场景；Web 目标更多菜单可切换<br>完成标准：现有 21 个场景均可在测试与 Web 目标里按名打开<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | M | D 测试、C、N、A |
| ✅ 已完成 | `M11.3` | **Fixture 漂移测试**：Fixture 漂移测试：每份 fixture 可解析、可折叠、以落定轮次收尾；重录后在归一化 id 与时间后与入库一致<br>完成标准：改场景不重录、或新增场景无 fixture 无测试，均失败<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | S | C、D 测试 |
| ✅ 已完成 | `M11.4` | **场景覆盖护栏**：场景覆盖护栏：`cargo xtask lint` 检查每个场景都有 fixture 且至少被一个测试引用，`/help` 目录与注册表一致<br>完成标准：改场景不重录、或新增场景无 fixture 无测试，均失败<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | S | xtask |
| ✅ 已完成 | `M11.5` | **沙盒仓库与标记门控写入**：沙盒仓库辅助与标记门控写入；`/edit`、`/commit`、`/push`<br>完成标准：沙盒内真实改动并推到裸远端；非沙盒零写入<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | M | s1-provider、D 测试、scripts |
| ✅ 已完成 | `M11.6` | **Fake 走真实 `/mcp`**：Fake 走真实 `/mcp`：`/delegate`、`/worktree`、`/inbox`<br>完成标准：Daemon 测试看到 2 个子线程、1 次唤醒、3 条跨线程待处理<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | M | s1-provider、D 测试 |
| ✅ 已完成 | `M11.7` | **纯展示类场景**：纯展示类场景：`/tools-rich`、`/render`、`/context`、`/attach`、`/plan` 扩展<br>完成标准：各有 fixture 与一条双语断言<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | M | s1-provider、fixtures |
| ✅ 已完成 | `M11.8` | **可注入时钟**：可注入时钟贯穿 Daemon 的定时与退避路径<br>完成标准：升 schema 不写迁移会失败；退避测试不用真实等待<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | S | D |
| ✅ 已完成 | `M11.9` | **数据库迁移 fixture**：数据库迁移 fixture：入库一份当前 schema 的数据库，测试必须能迁移到最新<br>完成标准：升 schema 不写迁移会失败；退避测试不用真实等待<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | S | D 测试 |
| ✅ 已完成 | `M11.10` | **假 GitHub 服务与假 `gh`**：假 GitHub 服务与假 `gh`（第二波，M7 开工前）<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | M | D 测试 |
| ✅ 已完成 | `M11.11` | **双 Daemon 测试架**：双 Daemon 测试架（第二波，M3a 开工前）<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | M | 测试、scripts |

**驱动方式。**

| 机制 | 说明 |
| :--- | :--- |
| 提示词命令 | 沿用现有 `/名称 [参数]` 约定；参数选择分支，例如 `/usage exhausted`、`/ci fail`。未知命令仍回退到默认场景 |
| 能力画像 | `S1_FAKE_AGENT=1` 时注册一组 Fake Agent：`fake`（全能力）、`fake-claude`、`fake-codex`、`fake-acp`、`fake-agy`、`fake-dsh`、`fake-pi`、`fake-opencode`。每个画像是一份 `Capabilities` 声明加事件形态差异（例如 `fake-pi` 没有 `auto` 档，`fake-acp` 没有插话与提问，`fake-dsh` 不上报额度）。画像数据与真实驱动的声明同源，真实驱动改声明时画像测试同步失败 |
| 沙盒仓库 | 测试辅助与 `scripts/sandbox-repo.sh` 创建带裸远端、两条分支与标记文件 `.s1-fake-sandbox` 的临时 git 仓库；仅当工作区存在标记文件时 Fake 才真实写文件或执行 `git` |
| 真实 `/mcp` | Fake 持会话凭证调用 Daemon 的真实 `/mcp`，与真实 Agent 走同一条工具派发路径 |
| 假 GitHub | 本机 HTTP 假服务按脚本应答 GraphQL 与 REST 并维护可变状态文件；`PATH` 上的假 `gh` 只应答 `auth token` 与 `auth status`。API 基址仅在 debug 构建可被覆盖 |
| 录制 fixture | 每个场景录成 `crates/s1-client-core/fixtures/<场景>.jsonl`，由命名场景注册表加载，供 App 测试与 Web 目标的更多菜单切换 |
| 虚拟时钟 | 定时任务、额度重置、PR 轮询与退避全部读可注入时钟，测试里不用真实 `sleep` |
| 故障注入 | 轮次中途强杀 Daemon、`/exit`、双 Daemon 测试架的断链开关 |

**场景目录。** 「波次」一栏：**一**为第 1–2 周随 M11 合入；**二**为依赖新协议类型，作为对应里程碑的第一个 PR 合入。

| 场景 | 覆盖 | 驱动 | 验证 | 波次 |
| :--- | :--- | :--- | :--- | :--- |
| `/profile` | 打印当前能力画像；各画像下控件的出现与隐藏 | 能力画像 | App 测试断言 plan 开关、插话占位、权限菜单、附件按钮按画像出现 | 一 |
| `/delegate` | 委派两个子线程，各跑 `/approvals` 与 `/question`，父线程唤醒一次 | 真实 `/mcp` | Daemon 测试加 `delegate-running`、`delegate-done` 场景 | 一 |
| `/edit` | 新增、修改、删除、重命名、二进制与超大文件；可多轮叠加 | 沙盒仓库 | 沙盒内按字节断言；非沙盒工作区断言零写入 | 一 |
| `/tools-rich` | 每种工具类型的完整负载：长命令输出、ANSI、搜索结果、网页抓取、待办、图片、结构化 MCP 结果、失败 | 提示词命令 | `tools-rich` 场景供 M12 工具视图逐一截图比对 | 一 |
| `/inbox` | 三条线程同时挂起审批与提问，其中一条在子线程 | 真实 `/mcp` 加多线程 | Daemon 测试断言环境流；`inbox` 场景供 M12 使用 | 一 |
| `/worktree` | 经 `/mcp` 启动 worktree 子线程并各自写文件 | 真实 `/mcp` 加沙盒 | 两个 worktree 互不影响；路径落在受管根目录下 | 一 |
| `/commit`、`/push` | Fake 在沙盒内提交并推送；`/push rejected` 模拟被拒 | 沙盒仓库加裸远端 | 裸远端包含提交；状态行的分支与脏计数随之变化 | 一 |
| `/plan` 扩展 | 计划捕获后接受 Implement 续跑 | 提示词命令 | `interaction_mode` 翻转断言 | 一 |
| `/render` | 围栏 `html` 与 `mermaid` 块、超大块、含脚本与外链的恶意块 | 提示词命令 | `render` 场景；M9 断言外链与桥接被拦 | 一 |
| `/context` | 上下文占用逐轮增长、压缩、新上下文分隔 | 提示词命令 | 上下文环与 M12 详情卡上下文行读数一致 | 一 |
| `/attach` | 回显收到的附件与文件提及 | 提示词命令 | 往返同时出现在 Fake 回显与用户气泡 | 一 |
| `/checkpoint` | 连续三轮 `/edit` 后回退中间一轮，再恢复；轮次中途崩溃 | 沙盒加故障注入 | M5 验收全部用它 | 二（M5） |
| `/usage` | 上报会话、每周、每月窗口；`low`、`exhausted`、`unsupported`、`probe-failed` 分支；重置时间到点 | 能力画像加虚拟时钟 | `usage-*` 场景；M13 断言各画像的呈现 | 二（M13） |
| `/pr`、`/ci`、`/review`、`/issue`、`/merge` | 建 PR、检查失败与转绿、评审评论到达、从 Issue 开线程、合并 | 真实 `/mcp` 加假 GitHub | 恰好一次唤醒；`pr-open`、`pr-failed`、`pr-merged` 场景 | 二（M7） |
| `/schedule` | 经 `/mcp` 创建三种调度；立即运行；错过补跑 | 真实 `/mcp` 加虚拟时钟 | M10 验收 | 二（M10） |
| `/remote` | 第二个 Daemon 上跑 `/approvals`，轮次中途断链再重连 | 双 Daemon 测试架 | 条目、待审批、子任务完成恰好到达一次；`reconnecting`、`offline` 场景 | 二（M3a） |

**Agent 覆盖。** 仅 Fake。真实 Agent 的行为仍靠各驱动的录制回放验证；画像只保证界面与编排在每种能力组合下不出错。

**验收。** 第 2 周末，第一波每个场景都能在 `scripts/web.sh --daemon` 的浏览器里手动跑通，并各有一份 fixture 与一条双语 App 断言；删掉任一 fixture 或在不重录的情况下改场景会让 `cargo xtask lint` 或漂移测试失败。

**风险。** 场景数量翻倍后 fixture 维护成本上升：漂移测试给出重录命令，录制必须一条命令完成。画像与真实驱动脱节：声明同源并有一致性测试。Fake 误写真实仓库：标记文件门控，且测试断言非沙盒零写入。

**砍掉。** 模拟各 Agent 的原始线格式（那是驱动回放测试的职责）、随机化与模糊测试、可视化场景编辑器。

### M2：收口：编排客户端闭环与 Web 开发链路

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **依赖**：M11 · **进度**：✅ 已完成 · 已完成 11/11

**目标。** Daemon 已完成的编排能力全部在客户端可见、可控，并且日常开发可以在浏览器里对着开发 Daemon 进行。

**用户可见结果。** 同时委派两个子任务，在父线程批准子任务的审批，看到子任务提问的横幅并跳过去回答，在子任务标签页观察它们，只被唤醒一次，先出计划再实现，不离开当前线程即可开启新上下文。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M2.H1` | **集成分支落 `main`**：集成分支 `t3/harness-upgrade` 落 `main`（已含 lint 护栏、Fake 场景、文档与技能、中文化）<br>完成标准：`main` 上 `cargo xtask lint` 与 `cargo xtask test-app app/App.test.tsx` 通过<br>[PR](https://github.com/s1codeai/s1code/pull/12)<br>备注：已合入 main，提交 42b4f8d 的 CI 已通过。 | S | repo |
| ✅ 已完成 | `M2.H0` | **Web 开发 Daemon 链路**：**Web 开发 Daemon 链路。** 参照 T3 `apps/web/vite.config.ts` 的同源开发代理：浏览器向 NSH 页面同源地址建立 WebSocket，代理到绑定回环地址的 Daemon `--dev-ws` 监听，校验一次性 token 与 `Origin`（ARCHITECTURE §6.1，仅 debug 构建）。先做 spike 决定 socket 放在 TSX 侧把帧交给 `s1-native` 还是由 NSH 暴露，前提是不引入 `wasm-bindgen`；`scripts/web.sh --daemon` 启动全新 `S1_HOME` 且带 `S1_FAKE_AGENT=1` 的 Daemon（先 spike）<br>完成标准：浏览器里对着 Fake 端到端跑通 `/tour` 与第一波全部场景<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | M | s1-transport、D、N、scripts |
| ✂️ 已砍 | `M2.T9` | **Web 开发链路 spike**：Spike：NSH Web 同源开发代理与不引入 `wasm-bindgen` 的浏览器 WebSocket（并行）<br>完成标准：书面给出可行与否及所用 API；不合并代码<br>备注：未单独写 spike 报告；M2.H0 与 M2.T10 已直接落地 Web 开发链路（PR 13）。 | S | N |
| ✅ 已完成 | `M2.T10` | **Daemon `--dev-ws` 回环监听**：Daemon `--dev-ws` 回环监听，带 token 与 `Origin` 校验，仅 debug 构建<br>完成标准：错误 token 与异源 `Origin` 被拒，补齐正常<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f` | S | s1-transport、D |
| ✅ 已完成 | `M2.1` | **子任务标签页与打开子线程**：子任务标签页：列出子线程及状态、Agent、模型与用时；点击打开。委派行增加同样的打开操作<br>完成标准：`delegate-running` 场景列出子线程；点击跳转；双语通过<br>[PR](https://github.com/s1codeai/s1code/pull/16)<br>提交 `a53675163056a4833b550e38718b0026b4e7004c`<br>备注：对话内子任务行可点击打开子线程；PR 18 加详情卡子任务行与左栏子线程折叠，PR 25 补齐三家原生子任务对话。 | S | A |
| ✅ 已完成 | `M2.2` | **子线程审批上浮与提问横幅**：照 T3：环境流推送全部后代线程的待审批项，在父线程内联批准；子线程提问不在父线程回答，父线程只显示「Subagent needs input · Open question」横幅并跳到子线程，协调 Agent 经 `s1_pending_request` 回答<br>完成标准：Daemon 测试与 App 测试覆盖父线程批准孙线程审批、子提问横幅跳转与协调 Agent 回答<br>[PR](https://github.com/s1codeai/s1code/pull/30)<br>备注：全后代审批内联、子提问横幅与 s1_pending_request 代答、答复后撤回父队列唤醒；Fake 场景 delegate-nested。 | M | P、D、C、N、A |
| ✅ 已完成 | `M2.3` | **plan 模式开关**：在输入框、`⌘K` 与新对话页增加 plan 模式开关<br>完成标准：`/plan` 后点 Implement 以默认模式开启下一轮<br>[PR](https://github.com/s1codeai/s1code/pull/22)<br>提交 `2f02efa97749ac57491c50a61f51d4732c2cc8ad`<br>备注：输入框与新对话页的 plan 胶囊及 /plan、/default 命令；不支持 plan 的 Agent 隐藏。 | S | N、A |
| ✅ 已完成 | `M2.4` | **计划卡片的 Implement 操作**：计划卡片的 Implement 操作，照搬 T3 `ProposedPlanCard` 行为<br>完成标准：`/plan` 后点 Implement 以默认模式开启下一轮<br>[PR](https://github.com/s1codeai/s1code/pull/13)<br>提交 `2742927f3012fe251860e4d1c05bcbea4b8c9c8f`<br>备注：fake_plan_then_implement_restores_default_mode_and_runs_the_turn 覆盖。 | S | N、A |
| ✅ 已完成 | `M2.5` | **用户主动开启新上下文**：用户主动发起新上下文（对应 T3 `/clear`）；照 T3 不区分根线程与子线程，父线程开新上下文不影响子线程<br>完成标准：出现分隔线；Fake 上报新会话；子线程也可开新上下文；父线程开新上下文后子线程会话不变<br>[PR](https://github.com/s1codeai/s1code/pull/30)<br>备注：message.send 加 fresh_context，输入框 /clear 上膛；根与子线程均可用，Fake 每次新会话上报新 id。 | M | P、D、C、N、A |
| ✅ 已完成 | `M2.6` | **根线程切换 Agent**：根线程切换 Agent 并触发新上下文；子线程保持锁定<br>完成标准：出现分隔线；Fake 上报新会话；子线程保持锁定<br>[PR](https://github.com/s1codeai/s1code/pull/14)<br>提交 `a26a1fa110513e78cd593c69074f22297d668dd3`<br>备注：空闲且非委派的线程可切换 Agent，下一条消息开启新上下文并出现分隔线。 | S | N、A |
| ✅ 已完成 | `M2.7` | **停止级联与归档拦截失败码**：停止级联与归档拦截暴露为类型化失败码，配齐中英文文案<br>完成标准：类型化失败在双语下正确呈现<br>[PR](https://github.com/s1codeai/s1code/pull/30)<br>备注：has_running_children、child_stop_failed、context_transfer_pending 类型化失败码与双语文案；child_stop_failed 暂无测试。 | S | D、N、A |
| ✅ 已完成 | `M2.8` | **M2 文档核实收口**：文档核实收口：勾选或改写 `docs/ROADMAP.md` 的 M2 项，标注 `docs/ARCHITECTURE.md` 中仅设计的部分<br>完成标准：ROADMAP 与 ARCHITECTURE 标注与代码一致<br>[PR](https://github.com/s1codeai/s1code/pull/30)<br>备注：FRONTEND 与 ORCHESTRATION 已与代码对齐。 | S | docs |

**Agent 覆盖。** Claude 与 Codex：全部项。Fake：全部项，也是主要验收路径。其余 Agent 在 M8 接入时按能力声明自动获得或隐藏。

**Fake Agent 验收。** `/delegate` 看到两个子线程，经父线程环境流内联批准一个子审批，子提问在父线程显示横幅、由协调 Agent 经 `s1_pending_request` 回答，父线程恰好收到一次唤醒；`delegate-running` 与 `delegate-done` 场景在双语下渲染子任务标签页；`/plan` 后点 Implement 以默认模式开启下一轮；新上下文拉起新的 Fake 会话且分隔线出现；子线程等待审批时强杀 Daemon，重启后审批过期、任务恢复、父线程恰好被唤醒一次。

**风险。** 提问事件涉及协议线格式变更，协议版本与 fixture 须同步推进。H0 的 spike 若结论为否，保留 `--dev-ws` 给测试用并立即升级给开发者决策，不退回日常构建 macOS 应用。

**砍掉。** 「全部取消」按钮、原生子 Agent 树的额外展示、snooze 与 settle 界面。

### M5：检查点服务：变更、检查点与回退

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **依赖**：M11 · **进度**：✅ 已完成 · 已完成 8/8

**目标。** M5 就是 s1code 的检查点服务：每轮捕获、按轮 diff、回到某条消息之前，变更面板如实反映检出目录。

**用户可见结果。** 打开变更面板，在「本轮」「未提交」「分支」之间切换；阅读完整文件 diff 或文件正文；在某条用户消息上选「回到这条消息之前」，对话回到那一轮之前，提示词回到输入框，worktree 线程还能一并恢复文件。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M5.H1` | **Fake `/checkpoint` 场景**：Fake `/checkpoint` 场景与对应 fixture<br>[PR](https://github.com/s1codeai/s1code/pull/29)<br>提交 `133908d`<br>备注：Fake /checkpoint 沙盒场景（crates/s1-provider/src/fake/sandbox.rs），fake_live 检查点与回退测试都用它。 | S | s1-provider、D 测试 |
| ✅ 已完成 | `M5.1` | **抽出 Daemon `git` 模块与出口关口**：把 `mcp/worktree.rs` 里的 git 底层调用抽成 Daemon 的 `git` 模块并立起统一出口关口与护栏，不改行为；环境策略照 T3（清除 `GIT_DIR` 等仓库选择变量，经 `GIT_CONFIG_COUNT` 注入 `safe.bareRepository=explicit`、`gc.auto=0`、`maintenance.auto=false`，并发 8、超时 30 秒、输出上限 1 MB）；lint 比 T3 更严，禁止关口外直接起 `git`<br>完成标准：模块外无 `git` 调用；lint 强制<br>[PR](https://github.com/s1codeai/s1code/pull/29)<br>提交 `780bf80`<br>备注：Daemon 的 git 进程全部经 git/process.rs 的 GitCommand 出口，cargo xtask check-deps 拦截出口外的 git。 | S | D、xtask |
| ✅ 已完成 | `M5.2` | **`git.status` 与 `git.diff` 操作**：`git.status` 与 `git.diff` 操作，支持 `uncommitted` 与 `branch` 两种范围，带体积上限<br>完成标准：沙盒测试覆盖两种范围与体积上限<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：git.rs 提供摘要与 diff（基准、未提交、单个提交），带补丁与文件体积上限；tests/workbench.rs 覆盖。 | M | P、D、C、N |
| ✅ 已完成 | `M5.3` | **检查点存储**：检查点存储：照 T3 `CheckpointStore.ts`，每线程按序号写隐藏 ref `refs/s1/checkpoints/<thread>/ordinal/<n>`，第 0 个为基线且只在缺失时捕获；以用户索引为种子的临时索引建整树快照，不碰用户的暂存区、stash 与 hooks；非 git 工作区报告该能力关闭<br>[PR](https://github.com/s1codeai/s1code/pull/29)<br>提交 `27643a0`<br>备注：每轮写 refs/s1/checkpoints/<thread>/ordinal/<n>，基线只在缺失时补；带 s1-turn 归属核对、索引标记重读、崩溃后补捕获。 | L | P、D |
| ✅ 已完成 | `M5.4` | **按轮与全线程 diff 查询**：按轮 diff 查询（第 N-1 到第 N 个检查点）与全线程 diff 查询（第 0 到第 N 个），`ignoreWhitespace` 默认开启、10 MB 截断；轮次末尾文件列表优先使用它，无检查点时回退到 provider 上报的改动块<br>[PR](https://github.com/s1codeai/s1code/pull/29)<br>提交 `8a5cb85`<br>备注：git.diff 的 turn 与 thread 范围读检查点 ref，缺检查点返回 not_found；变更面板与文件列表已接入。 | M | D、C、N、A |
| ✅ 已完成 | `M5.5` | **回到这条消息之前**：照 T3 `CheckpointRollbackService.ts`：`checkpoint.rollback { thread_id, turn_id, restore_files }`；Claude Code 用 `resumeSessionAt`、Codex 用线程回滚、Fake 回滚场景，能力声明 `rollback`；文件恢复只在隔离 worktree 允许，依次 `git restore --source --worktree --staged`、`git clean -fd`、`git reset`；失败码照 T3（回滚目标无效、Agent 已切换、provider 轮次不可用、共享工作区、意外失败）；确认弹窗文案照搬；被回滚的提示词回到输入框<br>完成标准：Fake 场景与 Claude Code、Codex 录制回放各跑通一次回滚；共享检出目录勾选文件恢复返回类型化失败<br>[PR](https://github.com/s1codeai/s1code/pull/29)<br>提交 `216967b`<br>备注：照 T3 CheckpointRollbackService：checkpoint.rollback、Claude resume-session-at、Codex thread/revert、每次尝试独立备份 ref；界面「从这里编辑」。用 Fake CLI 与 Fake app-server 验证，未跑真实 Agent。 | L | P、D、C、N、A |
| ✅ 已完成 | `M5.7` | **只读文件查看器**：只读文件查看器，从文件链接与文件列表打开<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：文件链接与文件面板以预览标签打开只读查看器；PR 19 改为 IDE 式视图。 | S | P、D、C、N、A |
| ✅ 已完成 | `M5.8` | **检查点保留策略**：检查点保留策略：删除线程时清理对应 ref<br>[PR](https://github.com/s1codeai/s1code/pull/29)<br>提交 `801cced`<br>备注：删除线程或项目时同事务写清理记录，后台删 ordinal ref，失败留到下次启动重试；backup ref 保留。 | S | D |

**契约对齐。** 存储操作对照 T3 `apps/server/src/checkpointing/CheckpointStore.ts`（`captureCheckpoint`、`hasCheckpointRef`、`restoreCheckpoint`、`diffCheckpoints`、`deleteCheckpointRefs`），查询对照 T3 `packages/contracts/src/checkpointDiff.ts` 的按轮 diff 与全线程 diff，捕获时机对照 T3 `apps/server/src/orchestration-v2/CheckpointCaptureService.ts`，回退对照 `CheckpointRollbackService.ts`（决策 3 在 r4 撤销）。细节见 `docs/research/t3-checkpoints.md`：基线只在缺失时捕获；按轮 diff 为第 N-1 到第 N 个检查点，全线程 diff 为第 0 到第 N 个；`ignoreWhitespace` 默认开启，超过 10 MB 截断。

**Agent 覆盖。** 捕获、diff 与文件恢复与 provider 无关，由 Daemon 直接读取仓库。对话回滚：Claude Code 用 `resumeSessionAt`，Codex 用线程回滚，Fake 有回滚场景；agy 与通用 ACP 声明 `rollback` 为否，隐藏入口。诚实边界是工作区根目录之外的改动不会被捕获，变更面板空态中写明这一点。

**Fake Agent 验收。** 沙盒里 `/edit` 的改动在三种范围下均能由 `git.diff` 返回；`/checkpoint` 回到第 2 条用户消息之前后，对话只剩此前的轮次、Fake 上报回滚、提示词回到输入框，worktree 线程的文件按字节恢复到那一轮之前；共享检出目录的线程勾选文件恢复返回 `shared-workspace` 失败；Agent 不支持时返回类型化失败；非 git 工作区隐藏文件恢复；轮次中途强杀 Daemon，重启后该轮仍补上结束检查点且 diff 正确。

**风险。** 大仓库建树开销：用真实索引做临时索引种子，使开销只与改动文件数成正比。子模块与 LFS 指针跳过并标注。隐藏 ref 统一放进单一命名空间并写进文档。

**砍掉。** r3 的单轮反向补丁、冲突码与 Restore，共享检出目录上的文件恢复，hunk 级回退、行内评审评论、提交历史浏览、文件编辑。

### M6：Worktree 生命周期、根目录、提交与推送

**轨道**：关键路径 · **周次**：第 1 周（12-01 → 12-07） · **依赖**：M5 · **进度**：✅ 已完成 · 已完成 15/15

**目标。** 每条线程从创建到清理完整拥有自己的检出目录；worktree 集中放在一个受管根目录下，位置由用户决定；代码无需开终端就能离开本机。

**用户可见结果。** 在设置里看到 worktree 存放位置并改到自己的路径；从选定基准分支在新 worktree 里开线程；在输入框下方看到分支与未提交计数；用生成的提交信息提交并推送；把本机检出上的线程移到新 worktree；用清理规则或「Delete now」清理。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M6.H1` | **沙盒双 worktree 与自定义根目录断言**：沙盒增加双 worktree 与自定义根目录断言<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | S | s1-provider、D 测试 |
| ✅ 已完成 | `M6.1` | **工作区策略抽进 engine**：把工作区策略从 `mcp/tools/launch.rs` 抽进 engine，使 `thread.create` 与 MCP launch 共用一条路径<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | D |
| ✅ 已完成 | `M6.2` | **`worktreesDirectory` 设置与路径校验**：`worktreesDirectory` 与 `previousWorktreesDirectories` 设置、受管路径校验、设置 › 工作区里的存放位置项<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.3` | **新对话页运行位置选择器**：新对话页运行位置选择器：本机检出或新建 worktree，配基准 ref 选择器；默认值与记忆规则照 T3（决策 6）<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.4` | **分支、领先落后与脏状态显示**：桥接 `worktree_path` 与 `branch`；状态行与线程详情显示分支、领先落后数与脏文件数；每轮结束与窗口聚焦时刷新<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | C、N、A |
| ✅ 已完成 | `M6.5` | **移到新 worktree**：照 T3：线程菜单与 `⌘K` 增加「移到新 worktree」，复用现有 `handoff` 核心；只有本机检出到 worktree 的单向移交，不搬运未提交改动；运行中线程禁用；切换与建分支前照 T3 `assertCheckoutIdle` 做共享检出保护<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、N、A |
| ✅ 已完成 | `M6.6` | **Worktree 清理规则、「Delete now」与管理列表**：照 T3 `StorageSettings` 与 `storageCleanup.ts`：设置里的自动清理规则（默认全部关闭）、保留条件、「Delete now」手动清理与上次清理报告；另加设置 › 工作区里的 Worktrees 管理列表（T3 没有，开发者 2026-12-04 要求）：按项目分组列出新旧根目录下的全部受管 worktree，显示分支、关联对话、改动与未合入状态和保护原因，可在 Finder 中显示，可从 `⌘K` 进入，逐个移除走与清理相同的安全检查。移除前的安全检查照 T3：符号链接、受管目录之外、外部注册、非链接 worktree、嵌套仓库、未提交改动、运行中或会话及终端未关、独立线程共享、进行中的 rebase 或 merge、`locked`。同一脉络的所有线程空闲后才可清理。报告记录验证过的默认 ref，未变更和分离 HEAD 按可达性判定；移除前二次检查注册身份与提交 OID；孤儿只报告；清理不删分支；项目级规则覆盖延后<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.7` | **提交弹层与 `git.commit`**：提交弹层：从详情卡 Git 快捷操作进入，主按钮文案随仓库状态变化（提交、提交并推送、推送、拉取等，照 T3）；按文件勾选、提交信息输入与生成、`git.commit`；在默认分支上操作先确认<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.8` | **带 upstream 的推送**：带 upstream 设置的推送，覆盖无远端、被拒绝、鉴权失败等类型化错误<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | S | P、D、N、A |
| ✅ 已完成 | `M6.9` | **临时分支命名**：照 T3：开线程时用临时分支 `s1code/<8hex>`，首条消息到达后由文本模型生成分支名并改名，20 秒超时则保留临时名并告知线程；共享该 worktree 的线程一并更新；只做 `static` 模式，移植 T3 分支名函数与测试<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | S | D |
| ✅ 已完成 | `M6.10` | **工作树存储概览**：按保护原因汇总工作树磁盘占用，按占用排序。每个工作树显示总占用与可释放的构建缓存。<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.11` | **清理工作树的构建缓存**：逐个工作树、按项目或按空闲天数清理固定名单中的 Git 忽略目录。复用工作区预留，保护主检出、外部工作树、嵌套仓库、索引及活跃会话和终端。<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.12` | **预览并批量移除项目工作树**：确认前列出会移除和会保留的工作树及原因，每项执行普通非强制移除和完整安全检查。<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.13` | **工作树存储预算**：超过预算时先移除空闲工作树的构建缓存，再按最近使用顺序清理可安全移除的工作树。报告预算状态和无法达标的原因。<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |
| ✅ 已完成 | `M6.14` | **及时触发清理与低磁盘提醒**：归档、结算、删除、会话结束、启动、设置变化与定期检查唤醒同一清理 worker。轮次结束使测量缓存失效。侧栏按 T3 阈值提醒磁盘不足，可打开工作树管理。<br>[PR](https://github.com/s1codeai/s1code/pull/33)<br>提交 `596b807`<br>备注：PR 33 合入；Fake 场景、沙盒与真实 Claude Code、Codex、agy 验证。 | M | P、D、C、N、A |

**根目录规则。** 照 T3 `apps/server/src/worktreesDirectory.ts` 与 `apps/server/src/config.ts:166`：默认根目录是数据目录下的 `worktrees/`（s1code 为 `~/.s1code/worktrees`），其下按 `仓库名/分支名加哈希` 存放（已由 `crates/s1-daemon/src/mcp/worktree.rs:199` 实现）。新增设置 `worktreesDirectory`：必须是本机绝对路径或以 `~/` 开头，拒绝文件系统根；改路径只影响新建的 worktree，旧路径记入 `previousWorktreesDirectories`，清理与孤儿检测同时覆盖新旧目录；只有落在受管目录内且形如「根 / 仓库 / 分支」的路径才允许被 s1code 重建或删除。

**Agent 覆盖。** 与 provider 无关。提交信息生成使用各 provider 的文本模型，能力声明里没有文本生成时隐藏生成按钮。

**Fake Agent 验收。** 在沙盒创建 worktree 线程，`/edit` 后提交并推送，裸远端包含该提交；把根目录改到自定义路径后新 worktree 落在新路径，旧 worktree 仍可用且仍在清理范围内；两个 worktree 线程改同一文件互不影响；本机线程移到新 worktree 后在新分支继续，源检出不被改动；「Delete now」保留脏、有未合入提交与运行中的 worktree，并在清理报告里写明原因；受管目录之外的路径拒绝删除；首条消息后临时分支被改名，命名超时则保留临时名并告知线程；准备 worktree 期间强杀 Daemon，重启后要么可用要么标记失败。

**风险。** 磁盘占用：本仓库每个 worktree 都会构建自己的 `target`。绝不在未过脏与未推送检查时替用户删除。自定义根目录可能是符号链接或指向另一卷：校验前先解析真实路径。pre-push hook 输出须原样呈报且绝不绕过。

**砍掉。** setup 脚本与任何 `t3.json` 等价物、多仓库、合并与变基界面、stash、hunk 暂存。r9 起 clone、init、publish、子模块、稀疏检出与快速检出移入 M16（T3 均有），分支栈按 T3 PR 栈移入 `M7.7`。

### M16：Git 管理追平 T3

**轨道**：关键路径 · **周次**：第 2–5 周（12-08 → 01-04） · **依赖**：M6 · **进度**：⬜ 未开始 · 已完成 0/21

**目标。** s1code 的 Git 管理能力与 T3 Code 当前版本完全对齐：T3 有的仓库、分支、远端与源码托管能力全部具备，开发者不必为任何 Git 操作回到终端或 T3。

**用户可见结果。** 终端里切换分支后界面立即更新；后台 fetch 让落后数与 Pull 按钮始终可信，默认分支可自动快进；在详情卡或 `⌘K` 搜索、切换、新建分支；提交与推送的 hook 输出逐行出现；在非仓库目录一键 `git init`；从 URL 克隆项目、新建项目并发布到 GitHub；粘贴 PR 链接即在本机或新 worktree 里开线程；worktree 支持子模块、稀疏检出与快速检出。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M16.H1` | **Fake 沙盒 Git 场景**：沙盒增加 `/git switch <ref>`、`/git remote-advance`（往裸远端推一个提交）、`/git init-plain`（非仓库目录）与可克隆的 `file://` 裸远端；失败注入 fetch 鉴权失败与克隆中途停顿；各场景在 `/help` 可见 | S | s1-provider、D 测试 |
| ⬜ 未开始 | `M16.1` | **状态契约补全**：`GitStatus` 扩为 T3 `VcsStatusLocalShape` 与 `VcsStatusRemoteShape` 的 GitHub 子集：`is_repo`、`has_primary_remote`、`is_default_ref`、`ahead_of_default`、工作区增删行数、`branch_changes`、`refs_revision`；`GitActionInfo` 改由同一份状态派生，去掉两套来源；`pr` 字段留给 `M7.2` | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.2` | **HEAD 监听与分支即时更新**：照 T3 `VcsStatusBroadcaster`：监听有订阅者的检出的 `.git/HEAD`（监听目录以应对改名替换，reftable 仓库监听 `tables.list`），事件后先发布分支再排队完整状态；非仓库目录等待 `.git` 出现；复用 `ThreadUpserted` 下发，不新增流；新增依赖 `notify` | M | D |
| ⬜ 未开始 | `M16.3` | **后台自动 fetch**：照 T3 `automaticGitFetchInterval`：每个 git common dir 与远端一个轮询器，只在有可见订阅时运行；默认 30 秒，失败按 30 秒到 15 分钟指数退避，0 为关闭；轮次结束的刷新不受暂停影响；同一检出的远端读写串行；设置页可调间隔，`⌘K` 可搜到 | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.4` | **自动 pull**：照 T3 `maybeAutoPull` 与 `defaultAutoPull`：有 upstream、领先为 0、落后大于 0、在默认分支、无工作区改动时 `--ff-only` 快进；全局默认加项目级覆盖，入口在设置 › 工作区与项目右键菜单 | S | P、D、A |
| ⬜ 未开始 | `M16.5` | **`git.pull` 结果体**：照 T3 `vcs.pull`：返回 `{ status: pulled \| skipped_up_to_date, ref_name, upstream_ref }`，toast 文案照 T3「Pulled / Already up to date / Updated X from Y」 | S | P、D、N、A |
| ⬜ 未开始 | `M16.6` | **分支列表、切换与新建**：照 T3 `vcs.listRefs`、`vcs.switchRef`、`vcs.createRef`：列表支持搜索、游标分页（上限 200）、`ref_kind` 与刷新，每个 ref 带 `current`、`is_default`、`worktree_path`、`upstream_ref`；切远端 ref 时复用已有跟踪分支，否则新建并设 upstream；拒绝以 `-` 开头的名字；checkout 不设超时；按线程或项目寻址，客户端不传路径 | M | P、D |
| ⬜ 未开始 | `M16.7` | **分支选择器**：照 T3 `BranchToolbarBranchSelector` 与 `BranchToolbar.logic.ts`：搜索、分页、「新建并切换」、复制分支名、选到其他 worktree 上的分支时复用该 worktree、运行中禁用、本机检出漂移横幅；逻辑与测试移植到 `s1-client-core`；入口为详情卡分支行、输入框下方状态行、`⌘K`「切换分支」与线程右键菜单；需前后对比截图 | M | C、N、A |
| ⬜ 未开始 | `M16.8` | **Git 动作进度流**：照 T3 `GitActionProgressEvent`：线程级事件按阶段、hook 开始、逐行输出、hook 结束、完成与失败下发；`git.commit` 与 `git.push` 接受 `action_id`，提交弹层实时显示 hook 输出与退出码 | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.9` | **Daemon 侧组合动作**：照 T3 `git.runStackedAction`：一次调用完成 `commit`、`push` 或 `commit_push`，结果按 `branch`、`commit`、`push` 三段返回，客户端断线时动作仍由 Daemon 走完；枚举预留 `create_pr` 与 `commit_push_pr` 供 `M7.3` 实现；旧的分立调用在同一 PR 删除 | M | P、D、C、A |
| ⬜ 未开始 | `M16.10` | **`git init` 入口**：照 T3 `vcs.init`：非仓库项目的快捷操作变为「Initialize」，入口在详情卡 Git 行、`⌘K` 与新对话页的非仓库提示处 | S | P、D、C、A |
| ⬜ 未开始 | `M16.11` | **提交写作风格与写作模型**：照 T3 `sourceControlWritingStyle` 与 `sourceControlWriterModelSelection`：`repo_conventions`、`conventional_commits`、`custom` 三种模式加自定义指令，并可单独选择生成提交信息的模型；本项只作用于提交信息，PR 模板与评审导览归 M7 | S | P、D、A |
| ⬜ 未开始 | `M16.12` | **克隆项目**：照 T3 `projectClone.*` 与 `ProjectCloneTracker`：开始、取消、重试与带快照的进度事件（阶段、百分比、20 秒无输出标 `stalled`）；目标目录须不存在或为空；取消或失败只删含 `.git` 的残留；URL 凭证脱敏；自动选择的 SSH 被拒时回退 HTTPS；默认目录与 ghq 布局照 T3 `addProjectBaseDirectory`、`ghqCloneLayout`；入口为左栏「添加项目」、`⌘K`、新对话页项目选择器与空状态页；`owner/repo` 简写随 `M16.13` | L | P、D、C、N、A |
| ⬜ 未开始 | `M16.13` | **仓库查询、新建项目与发布仓库**：照 T3 `sourceControl.lookupRepository`、`projects.createNew` 与 `sourceControl.publishRepository`：新建项目建目录、`git init` 与首个提交；发布在 GitHub 建仓库、添加远端并推送，空仓库返回 `remote_added`；快捷操作 `NoRemote` 改为可点的「Publish repository」；依赖 `M7.1` | L | P、D、C、N、A |
| ⬜ 未开始 | `M16.14` | **用 PR 开线程**：照 T3 `git.resolvePullRequest`、`git.preparePullRequestThread` 与 `PullRequestThreadDialog`：接受 PR 链接、`gh pr checkout` 命令与 `#N`，在本机或新 worktree 检出 PR 分支；本机模式先过共享检出保护并拒绝有已跟踪改动的检出；入口为分支选择器里的 PR 引用条目与 `⌘K`；依赖 `M7.1`、`M7.2` | M | P、D、C、N、A |
| ⬜ 未开始 | `M16.15` | **MCP `s1_project_clone`**：照 T3 `t3_project_clone` 挂载克隆工具并带入 T3 指令文本，更新预算基线（规则 4）；与 `M7.H2` 的工具目录对齐同批或紧随其后 | S | D、evals |
| ⬜ 未开始 | `M16.16` | **分支命名模式**：照 T3 `branchNamingMode`、`branchNamePrefix` 与 `branchNameInstructions`：补齐 `semantic`、`custom`、可配前缀与命名指令；入口在设置 › 工作区 | S | P、D、A |
| ⬜ 未开始 | `M16.17` | **Worktree 子模块**：照 T3 `worktreeSubmodules`：全局设置 `recursive`、`top-level`、`none`，worktree 准备流程增加 `submodules` 阶段，移除与清理的安全检查覆盖子模块；`t3.json` 覆盖不做 | M | P、D、C、A |
| ⬜ 未开始 | `M16.18` | **稀疏检出**：照 T3 的 worktree 稀疏检出与稀疏仓库的评审 diff 处理；T3 的模式文件路径来自 `t3.json`，s1code 改为项目设置里的一个路径字段，不引入 `t3.json` | M | P、D、C、A |
| ⬜ 未开始 | `M16.19` | **快速检出**：照 T3 `fastWorktreeCheckout` 与 `worktreeCheckoutCache`（macOS，T3 标为 Labs beta）：从缓存检出克隆新 worktree 而不是逐个写文件；先做一次 spike，评估与 M6.10–M6.14 存储概览、构建缓存清理的交互后再实现 | L | D、P、A |
| ⬜ 未开始 | `M16.20` | **GitHub App 登录与应用覆盖**：照 T3 `sourceControl.signInStart`、`signInWait`、`signInCancel` 与 `sourceControl.appAccess`：设备码登录，仅在配置了 `github_app_client_id` 时出现入口；会话与刷新令牌只在 Daemon 内存，重启后重新登录；需开发者注册 GitHub App；依赖 `M7.1` | L | P、D、C、N、A |

**来由（2026-12-06 开发者决定）。** 「缺少 Git 就做不了真正的项目」：Git 管理必须完全对齐 T3，并优先于其他路线图工作。对照基线为 T3 `9d4413a`（2026-12-06）。范围规则：T3 有的 Git、仓库与源码托管能力全部纳入，包括 M6 曾砍掉的部分；T3 没有的不做。托管 PR、CI 与 Issue 闭环仍归 M7。

**保留的既定偏离。** Git 统一出口由 lint 强制（`crates/s1-daemon/src/git/process.rs`）；token 只在内存，不落盘（M7 决策 2），因此 GitHub App 会话在 Daemon 重启后需重新登录；设置里的 Worktrees 列表与存储管理（M6.6、M6.10–M6.14）。

**与 M7 的分工。** Forge 模块、GitHub 客户端与内存凭证由 `M7.1` 落地；状态里的 `pr` 字段由 `M7.2` 落地；`create_pr` 与 `commit_push_pr` 由 `M7.3` 建在 `M16.9` 的组合动作与 `M16.8` 的进度流之上。`M16.13`、`M16.14`、`M16.20` 依赖 `M7.1`（`M16.14` 另依赖 `M7.2`），排在第 4–5 周。

**安全规则。** 所有子进程走统一出口；联网命令一律带 `GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`、空 `GIT_ASKPASS` 与 `SSH_ASKPASS`、`SSH_ASKPASS_REQUIRE=never`；绝不加 `--no-verify`，hook 输出原样呈报；切换、新建分支与检出 PR 前复用 `assert_checkout_idle`；脏树由 Git 自己拒绝并映射为类型化错误，不自动 stash；stderr 只用于分类，不进日志与事件。文案照 T3 原文。

**Agent 覆盖。** 与 provider 无关，Claude Code、Codex、agy、DeepSeek Harness、pi、opencode、通用 ACP 行为一致。例外：`M16.11` 写作风格与 `M16.16` 语义命名依赖文本生成，未声明该能力的 Agent 隐藏对应入口；`M16.15` 的 MCP 工具只对声明 HTTP MCP 的 Agent 可见，pi 经扩展桥接。

**Fake Agent 验收。** `M16.H1` 的沙盒场景覆盖本里程碑每一项：`/git switch` 后不经 RPC 分支即更新；`/git remote-advance` 后一个 fetch 间隔内落后数变 1，鉴权失败时退避且不弹凭证提示；切换分支在另一线程运行时被拒并点名该线程；慢 pre-commit hook 输出逐行出现；克隆 `file://` 裸远端成功，停顿显示 `stalled`，取消后目录为空；用假 GitHub 发布沙盒仓库，空仓库得到 `remote_added`，流程后扫描数据目录与日志不出现 token；PR 引用在本机与 worktree 两种模式下开线程。

**风险。** 新增依赖 `notify` 用于监听 HEAD；后台 fetch 跑网络，只在有可见订阅时运行并按 T3 退避；克隆与发布涉及删除与远端写入，残留清理只删含 `.git` 的目录。

**T3 无，不做。** stash 界面、hunk 暂存、通用合并、变基、cherry-pick 与 revert 界面、tag、blame、bisect、reflog、Jujutsu、本机检出与 worktree 往返搬运未提交改动、GitHub 以外的平台。另不做：T3 推广自身仓库的星标提示；后台活动档位与电源感知（不属于 Git，另议）；`sourceControlHosts` 里保存 token 的路径。

### M7：GitHub 闭环：PR、CI、监听与 Issue

**轨道**：自动化轨道 · **周次**：第 2–5 周（12-08 → 01-04） · **依赖**：M6 · **进度**：⬜ 未开始 · 已完成 0/9

**目标。** 线程能把改动一路带到 PR 合并，并在 CI 失败或新评论到达时自动响应。

**用户可见结果。** 顶栏 PR 标签显示编号、状态与检查结果；一键生成标题与正文创建 PR；检查失败或新评审评论唤醒线程；在 PR 面板合并；线程关联与读取 Issue。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ⬜ 未开始 | `M7.H1` | **假 GitHub 与 `/pr` 系列场景**：假 GitHub 服务、假 `gh` 与 `/pr` 系列场景（M11 第 10 项） | M | D 测试 |
| ⬜ 未开始 | `M7.H2` | **工具目录对齐 T3 `b1f4a74`**：用单个 PR 让 `docs/orchestration-tools.json` 对齐 T3 `b1f4a74`（2026-12-05）：现有 33 个工具按 `89ba0007` → `b1f4a74` 的增量更新描述与字段（`wait_for_background_tasks` 改收 `taskIds` 并带 `anthropic/alwaysLoad`；PR 工具的 `url` 与 `repository`、`number` 关系、可空 `state`、`alreadyDelivered` 与按 `SourceControlFailureReason` 区分的失败码；`link_pull_request` 不再在合并时自动 settle），新增 16 个 PR 工具与 8 个 Issue 工具，贴预算标签并跑定向评测（决策 7 按 r4 调整，r7 基线更新） | M | D、evals |
| ⬜ 未开始 | `M7.1` | **Forge 模块与内存凭证**：Forge 模块：内存凭证、GraphQL 与 REST 客户端、限速与二级限流退避、被动状态探测；设置 › 源码托管页照 T3 发现页展示 git 与 `gh` 的安装、版本与登录账号，支持重新扫描；是 `M16.13`、`M16.14`、`M16.20` 的前置 | L | P、D、C、N、A |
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

**与 M16 的分工（r9）。** `M7.1` 的 Forge 模块是 `M16.13` 发布仓库、`M16.14` 用 PR 开线程与 `M16.20` GitHub App 登录的前置，按 `next` 提前；`M7.3` 的 `create_pr` 与 `commit_push_pr` 建在 `M16.9` 组合动作与 `M16.8` 进度流之上。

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

**节奏（2026-12-06 开发者调整）。** 开发者希望尽早在远程用 s1code 开发 s1code，M3a 提到关键路径前列，M4a 紧随其后。r9 起 Git 管理追平 T3（M16）排在最前，M3a 顺延到第 3–4 周。M3a 不依赖任何外部账号，是最快能用上的远程路径。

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

**轨道**：界面轨道 · **周次**：第 1 周（12-01 → 12-07） · **依赖**：M2、M11 · **进度**：✅ 已完成 · 已完成 10/10

**目标。** 右侧成为一条对话所有「细节与工具」的固定归宿：收起时一张线程详情卡交代环境、分支、改动与关系，展开后在差异、文件、终端、PR、侧聊之间切标签；工具调用有与其类型相称的视图。整体仍保持文字优先与单一墨色。

**用户可见结果。** 收起右侧栏时右上角的详情卡显示运行位置、分支、改动数与子任务，点改动直接打开差异；按 `⌥⌘B` 展开后从「打开面板」按单字母键打开差异、文件、终端、PR 或侧聊；在终端里跑命令，在侧聊里问一个不打扰主线程的问题；标签与宽度在重开后保持；展开一步命令看到带 ANSI 的终端块。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M12.1` | **先改右侧栏规格**：**先改规格。** 按本里程碑的面板清单与外壳规则改写 `docs/FRONTEND.md` §1 第 6 条、§2、§3、§5 与 §13：详情卡、启动列表、五类面板、工具视图的三层展开；同步 `docs/prototype/`<br>完成标准：开发者评审通过；原型同步<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：FRONTEND.md 已按新面板清单改写；docs/prototype 已在 PR 24 删除。 | S | docs |
| ✅ 已完成 | `M12.2` | **工作台外壳**：工作台外壳：标签条（悬停时图标位换成关闭、中键关闭、拖拽重排、溢出横向滚动、右键关闭类菜单）、「+」菜单与「打开面板」启动列表（单字母键与禁用原因）、按线程记忆、宽度与双击复位、覆盖层断点、最大化、切换式快捷键；面板以类型化 surface 注册，现有变更、文件与子对话迁入<br>完成标准：现有标签迁入新外壳；标签、激活标签与宽度重开后保持；原生与 Web 各核对一次<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：NSH 无相应 API，未做中键关闭与拖拽重排；原生窗口未单独核对。 | M | A |
| ✅ 已完成 | `M12.3` | **线程详情卡**：线程详情卡：右侧栏收起时浮在对话右上角，放不下时改为挂在开关上的弹层；按高度三档密度；右键勾选显示哪些行并可恢复默认。首批行为运行位置、在编辑器中打开（Daemon 探测本机已安装编辑器并打开工作区）、分支（只读）、改动对比基准（点击打开差异）、会话关系、上下文；PR 行与 Git 快捷操作行随 M7、M6 接入<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：PR 行与 Git 快捷操作行按计划随 M7、M6 接入。 | M | P、D、C、N、A |
| ✅ 已完成 | `M12.4` | **按工具类型的视图**：工具视图：终端块（ANSI、头尾截断、退出码）、diff、搜索结果、网页抓取、待办清单、图片、结构化 MCP 结果、子任务结论；每种只在展开后出现，无彩色外框；大体积输出「在工作台打开」不是 T3 能力，移入 `LATER.8`<br>[PR](https://github.com/s1codeai/s1code/pull/31)<br>备注：已做：命令输出头尾截断与去 ANSI、结构化 JSON、diff、子任务结论。未做：图片、待办、网页抓取视图与「在工作台打开」。 | L | C、N、A |
| ✅ 已完成 | `M12.5` | **文件面板**：文件面板：逐目录懒加载的只读树（`workspace.entries`）、路径模糊搜索（`workspace.search`）、忽略项变灰、文件行与目录显示真实 git 状态；单击以预览标签打开只读查看器（编辑器只读模式），查看器右侧可收起的树列；右键在编辑器中打开、在 Finder 中显示、复制路径、复制相对路径、加入对话<br>[PR](https://github.com/s1codeai/s1code/pull/19)<br>提交 `87ea87c0c1f9ea6eb8fd3a0ad3aa95de1e86ad9f`<br>备注：PR 18 落地懒加载树、搜索、git 状态与右键菜单；PR 19 加历史、面包屑与可收起树列。 | M | P、D、C、N、A |
| ✅ 已完成 | `M12.8` | **线程标签**：线程标签：子任务与侧聊共用一种标签，图标区分；标签图标带等待审批或输入（信息色）与运行中（灰色）状态点；标签右键「在主视图打开」；父线程时间线出现「侧聊 / 子任务等待中」横幅并可一键打开<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1` | M | N、A |
| ✅ 已完成 | `M12.9` | **差异面板**：差异面板：范围选择（改动对比基准为默认、未提交、最新一轮、轮次 ▸、提交 ▸）、基准选择、增删统计、⋯ 菜单（上下或左右布局、忽略空白、换行、全部折叠、刷新）、右侧文件树、粘顶单文件表头（点路径打开文件标签，右键在编辑器中打开、在 Finder 中显示、复制路径）、未改动行每次展开 100 行、超过 200 KB 或 1000 行的文件需点「加载 Diff」；轮次与提交范围在 M5.3、M5.4 落地后启用<br>完成标准：沙盒 `/edit` 后三种 git 范围的统计与详情卡改动数一致<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：基于补丁，未改动行无法展开到 hunk 之外；最新一轮由客户端从对话 hunk 拼出。 | M | C、N、A |
| ✅ 已完成 | `M12.10` | **终端**：终端：Daemon 按线程管理 PTY 会话（工作目录取线程 worktree 或工作区根，继承用户登录 Shell 与环境）；协议增加 `terminal.open`、`terminal.attach` 输出流、`terminal.write`、`terminal.resize`、`terminal.close`；断线重连重放最近 512 KiB，Daemon 重启后会话标为已结束并可一键重开；客户端用 NSH `Terminal`；标签名取前台进程名或「终端 N」，可重命名；有前台进程时关闭需确认；右键复制、粘贴、全选、清屏、选区加入对话<br>完成标准：Web 与原生各跑通一次交互式命令；断线重连后输出完整<br>[PR](https://github.com/s1codeai/s1code/pull/18)<br>提交 `a5ec55d521e2f03cdd68f9bf0caf7ed16c0122a1`<br>备注：PTY 加连接时重放；原生窗口未单独核对；输出中的链接不可点击。 | L | P、D、C、N、A |
| ✅ 已完成 | `M12.11` | **侧聊**：侧聊：协议增加 `thread.fork`（`creation_source` 记为侧聊），继承父线程的 Agent、模型、权限档位与 worktree，不出现在左栏列表；首轮提示词前加侧聊前言；入口为启动列表 `S`、`⇧⌘S` 与输入框里整条 `/side`、`/btw`；表头有「加入对话」（把侧聊作为引用插入父线程输入框）、删除与关闭；关闭未发过消息的侧聊即删除，运行中关闭先确认（关闭、停止并关闭、取消），其余关闭只隐藏，可从「+」菜单与详情卡重开；父线程删除或归档时级联；侧聊里不能再开侧聊<br>完成标准：Claude Code、Codex、agy 各在真实安装上跑通一次侧聊并录制<br>[PR](https://github.com/s1codeai/s1code/pull/31)<br>备注：侧聊已在 PR 18 落地；真实 Claude Code、Codex、agy 侧聊录制未做。 | L | P、D、C、N、A |
| ✅ 已完成 | `M12.12` | **选区加入对话与侧聊**：选区加入对话：照 T3 `ComposerContextRecord`，差异行号选区、文件查看器选区与终端选区以引用胶囊插入当前对话输入框；发送时照 T3 `<t3_context>` 信封结构包成 `<s1_context>`，连同文件、行号范围与片段交给 Agent，载荷中的同名标签转义；「加入侧聊」使用当前线程最近聚焦且仍打开的侧聊，没有则新建；有选区时按 `⇧⌘S` 始终新建并带入选区<br>[PR](https://github.com/s1codeai/s1code/pull/31)<br>备注：PR 18 只插入 @path 引用；行号范围与片段未随消息发送。 | M | C、N、A |

**交互契约来源。** 外壳、详情卡、启动列表与各面板对照 T3 `apps/web/src/components/RightPanelTabs.tsx`、`chat/ThreadDetailsPanel.tsx`、`DiffPanel.tsx`、`files/FileBrowserPanel.tsx`、`ThreadTerminalDrawer.tsx`、`chat/useSideChat.ts`；视觉密度与「显示选项收进 ⋯ 菜单」「文件预览标签」「关闭侧聊只隐藏」取 Cursor Agents 窗口。逐项证据见 `docs/research/workbench-panels.md`。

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

**砍掉。** 浏览器预览、设备、已关联项列表、项目脚本、底部终端抽屉、终端分屏、Agent 终端镜像、工作台内自由分屏与拖拽停靠、面板弹出为独立窗口、文件编辑与自动保存、Diff 里的暂存与丢弃、PR 评审撰写与描述编辑、跨线程审批收件箱与左栏入口、独立的上下文面板。第 12 项在轨道吃紧时最先砍，其次是终端重命名与详情卡的上下文行。

### M8：Provider 广度：能力声明、ACP、agy、DeepSeek Harness、pi、opencode

**轨道**：接入轨道 · **周次**：第 1–6 周（12-01 → 01-11） · **依赖**：M11 · **进度**：🔄 进行中 · 已完成 9/11，进行中 1

**目标。** 首批再接入四个 Agent，使内置 Agent 达到六个并向任意 ACP 命令开放；界面只提供每个 Agent 真正支持的能力。

**用户可见结果。** agy、DeepSeek Harness、pi、opencode 带着各自真实的模式与模型出现在 Agent 栏；可以添加自定义 ACP 命令；某个 Agent 不支持的控件直接不出现，而非点坏。

| 状态 | 条目 | 范围项 | 工作量 | 分层 |
| :--- | :--- | :--- | :--- | :--- |
| ✅ 已完成 | `M8.H1` | **ACP 回放接缝**：ACP 回放接缝：把录制的轨迹与 Spike B 报文灌进真实驱动回放，覆盖权限、取消与会话加载<br>完成标准：agy 的真实录制在 `s1-acp` 驱动上回放通过握手、纯文本轮次、权限请求、取消与会话加载<br>[PR](https://github.com/s1codeai/s1code/pull/37)<br>提交 `2345d03`<br>备注：s1-acp 的回放测试覆盖握手、纯文本轮次、权限、取消、配置失败与 /compact；agy 真实录制在单测里回放，会话加载与审批等待中断尚未覆盖。 | M | s1-acp 测试 |
| 🔄 进行中 | `M8.1` | **`Capabilities` 与按能力门控**：`Capabilities`：权限档位、plan、插话、恢复、新上下文、附件类型、提问、MCP 接入方式、后台等待、文本生成、额度上报；客户端全部入口按能力门控（与 M11 第 1 项同序列）<br>备注：Capabilities 已声明权限档位、plan、插话、提问、附件类型、额度上报、rollback，PR 36 增加 compact 与 auto_compact 并按能力门控；MCP 接入方式、后台等待、文本生成、恢复与新上下文仍未声明。 | M | s1-provider、P、D、C、N、A |
| ✅ 已完成 | `M8.2` | **通用 ACP 驱动**：按 ACP 规范把 ACP 驱动从 agy 专用入口整理为独立 crate `s1-acp` 中的通用 ACP 驱动：initialize、新建与加载会话、prompt、update、权限请求、set mode、配置项、cancel、HTTP `mcpServers` 已随 agy 落地；补齐不按厂商分支的通用入口与 v2 协商失败回落 v1<br>[PR](https://github.com/s1codeai/s1code/pull/37)<br>提交 `2345d03`<br>备注：ACP 驱动拆为 s1-acp crate：通用入口、v2 协商失败回落 v1、通用 ACP 与 dsh 照 T3 在客户端执行四档策略。 | M | s1-provider、D |
| ✅ 已完成 | `M8.3` | **内置注册 agy**：内置注册 agy（显示为 Gemini）：`agy acp`、被动探测、模式到权限档位的映射；子 Agent 照 T3 读落盘子会话<br>[PR](https://github.com/s1codeai/s1code/pull/20)<br>提交 `fdd4042`<br>备注：agy 以内置 Gemini 注册，经 `agy acp` 建立、恢复会话并处理审批；子 Agent 照 T3 读落盘子会话（PR 25），与原计划「不移植 agy 专用解析」不同，r7 调整范围。 | M | s1-provider、D |
| ✅ 已完成 | `M8.4` | **内置注册 DeepSeek Harness**：内置注册 DeepSeek Harness：`dsh --profile acp`、临时会话目录的被动探测；先用真实安装录制（先 spike）<br>[PR](https://github.com/s1codeai/s1code/pull/37) | M | s1-provider、D |
| ✅ 已完成 | `M8.T23` | **`dsh` 与 `agy` 的 ACP 录制 spike**：Spike：用真实安装的 `dsh` 与 `agy` 各录一次 ACP 发现报文（并行）<br>完成标准：确认命令行形态、模式列表与会话落盘行为；不合并驱动代码<br>[PR](https://github.com/s1codeai/s1code/pull/37)<br>备注：agy 已用真实安装录制；dsh 尚未录制。 | S | spikes |
| ✅ 已完成 | `M8.5` | **`s1-pi` 原生驱动**：`s1-pi` 原生驱动：JSONL RPC、会话恢复、模型与思考强度发现、经 pi 扩展桥接 `/mcp` 与审批、三档权限<br>[PR](https://github.com/s1codeai/s1code/pull/37) | L | 新 crate、D |
| ✅ 已完成 | `M8.6` | **`s1-opencode` 原生驱动**：`s1-opencode` 原生驱动：托管本机服务与随机密码、SSE 事件归一化、会话恢复、权限应答、模型目录<br>[PR](https://github.com/s1codeai/s1code/pull/37) | L | 新 crate、D |
| ✅ 已完成 | `M8.7` | **自定义 ACP Agent**：自定义 ACP Agent：照 T3 的提供方实例模型，设置 › 智能体提供方的添加向导可创建、编辑与移除自定义 ACP 实例；原 `agents.toml` 的 `kind = "acp"` 迁入设置文件<br>[PR](https://github.com/s1codeai/s1code/pull/37) | M | D、P、N、A |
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

**轨道**：自动化轨道 · **周次**：第 7–9 周（01-12 → 02-01） · **依赖**：M6、M7、M10 · **进度**：⬜ 未开始 · 已完成 0/6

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

**巡检以规则为主。** Daemon 规则不消耗额度：已合并或远端已删的分支、无主 worktree 与构建缓存体积（复用 M6.10–M6.14 的存储概览与清理安全检查）；远端读数直接用 `M16.3` 的后台 fetch，默认分支同步交给 `M16.4` 自动 pull，管家不另建轮询器、过期或冲突的 PR、失败的 CI、等你评审的 PR、新 Issue；本机环境只看 Daemon 自己记录的进程与端口、Daemon 健康、Agent CLI 可升级、磁盘余量。只有需要判断的项（Issue 重要性与重复、PR 摘要）才调模型，受 M13 额度提示约束，可关闭。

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
| ⬜ 未开始 | `LATER.2` | **Provider 追平与超过 T3**：Provider 追平与超过 T3：ACP 注册表浏览与安装、Cursor、Kiro、Grok Build、Muse、多实例与多账号、OpenCode 1.x。前置：M8 | L |  |
| ⬜ 未开始 | `LATER.3` | **Webhook 触发与顺延的定时任务**：M10 定时任务（若窗口内未做）与用户自定义的 Webhook 触发；中继侧转发已随 M15.2 交付。前置：M7、M15 | M |  |
| ⬜ 未开始 | `LATER.5` | **用量历史与成本视图**：用量历史与成本视图（若日后需要）。前置：M13 | M |  |
| ⬜ 未开始 | `LATER.6` | **工作台分屏、行内评审与其余界面**：工作台自由分屏、行内评审评论、snooze 与 settle 界面、可编辑快捷键。前置：M12 | L |  |
| ⬜ 未开始 | `LATER.7` | **移动端与其他桌面**：移动端客户端、Windows 与 Linux 桌面。NSH 0.7.2 已支持 iOS、Android、Linux、Windows 目标与商店发布，届时以同一套 TSX 出端；开发者 2026-12-06 确认 Mac 优先。前置：M4a、M4b | L |  |
| ⬜ 未开始 | `LATER.8` | **T3 之外的自有入口**：T3 没有、s1code 想加的入口，等 T3 能力基座搭完再议：`⌘K`「从 Issue 新建对话」、大体积工具输出「在工作台打开」并落盘到线程目录、围栏 `html` 行内渲染。前置：M7、M12、M9 | M |  |

以下内容已确认要做或保留可能，但不在 2027-02-22 之前承诺。M3b 另列为独立里程碑；M4a、M4b 已于 r7 提入窗口。

### 修订记录

每次调整计划都从上一版分叉出新修订；已采纳的修订带封印，不可再改。

#### r9「Git 管理追平 T3」（2026-12-06，草案，自 r8 分叉）

开发者 2026-12-06 决定 Git 管理完全对齐 T3 `9d4413a` 并优先于其他路线图工作：新增关键路径里程碑 M16「Git 管理追平 T3」（第 2–5 周），覆盖状态流、HEAD 监听、后台 fetch 与自动 pull、分支选择器、进度流、组合动作、init、克隆、新建与发布仓库、用 PR 开线程、子模块、稀疏与快速检出、GitHub App 登录；M6 砍掉清单中 T3 有的项移入 M16，T3 没有的（stash、hunk 暂存、合并与变基界面）继续不做。M7 加回 PR 栈并顺延一周，`M7.1` 作为 M16 的前置提前；M3a、M4a、M4b、M10 各顺延一周，G3、G4、G5 随之顺延。

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 新增 | `M16` | 开发者 2026-12-06 决定 Git 管理完全对齐 T3 `9d4413a` 并优先于其他路线图工作：状态流、HEAD 监听、后台 fetch、分支选择器、克隆、发布、用 PR 开线程等此前未规划或被 M6 砍掉 |
| 新增 | `M16.H1` | 随 M16 新增：Git 场景的 Fake 验证先行 |
| 新增 | `M16.1` | T3 状态契约有默认分支、主远端、领先默认分支数与增删行数，s1code 缺 |
| 新增 | `M16.2` | T3 监听 HEAD，终端里切分支界面立即更新，s1code 只在轮次结束刷新 |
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
| 新增 | `M16.13` | T3 支持新建项目与发布仓库到源码托管平台，M6 曾砍掉 publish |
| 新增 | `M16.14` | T3 可粘贴 PR 引用在本机或 worktree 开线程，M7 原有条目未覆盖 |
| 新增 | `M16.15` | T3 有 `t3_project_clone` MCP 工具 |
| 新增 | `M16.16` | T3 有语义与自定义分支命名、可配前缀与指令，s1code 只有固定前缀 |
| 新增 | `M16.17` | T3 有 worktree 子模块选项，M6 曾砍掉 |
| 新增 | `M16.18` | T3 支持稀疏检出，M6 曾砍掉；配置入口不引入 `t3.json` |
| 新增 | `M16.19` | T3 有 macOS 快速检出（Labs beta），M6 曾砍掉；也直接缓解 worktree 磁盘占用 |
| 新增 | `M16.20` | T3 有 GitHub App 设备码登录与应用覆盖检查，M7 曾砍掉；会话只放内存 |
| 调整范围 | `M6` | 砍掉清单移除 clone、init、publish、子模块、稀疏检出与 APFS 快速检出：T3 均有，移入 M16；合并与变基界面、stash、hunk 暂存仍不做（T3 无对应界面），分支栈改由 `M7.7` 按 T3 PR 栈交付 |
| 调整范围 | `M7` | 砍掉清单移除 GitHub App 登录（移入 `M16.20`）与 PR 栈（新增 `M7.7`），以完全对齐 T3；token 不落盘的约束不变 |
| 移动 | `M7` | 新增 L 级 `M7.7`，且 M16 占用关键路径，周次由第 2–4 周改为第 2–5 周 |
| 新增 | `M7.7` | T3 有 PR 栈（`githubStackActions.ts`、`usePullRequestStack.ts`），Git 管理完全对齐 T3 后纳入 |
| 调整范围 | `M7.1` | 设置 › 源码托管页扩为 T3 发现页全集；本项是 `M16.13`、`M16.14`、`M16.20` 的前置，在 `next` 中提前到第 2–3 周 |
| 调整范围 | `M7.3` | `create_pr` 与 `commit_push_pr` 建在 `M16.9` 的 Daemon 侧组合动作与 `M16.8` 的进度流之上 |
| 移动 | `G3` | 随 M7 顺延到第 5 周 |
| 移动 | `M3a` | M16 进入关键路径并排在最前，M3a 由第 2–3 周顺延到第 3–4 周 |
| 移动 | `G4` | 随 M3a 顺延到第 4 周 |
| 移动 | `M4a` | 随 M3a 由第 3–5 周顺延到第 4–6 周 |
| 移动 | `G5` | 随 M4a 顺延到第 6 周 |
| 移动 | `M4b` | 随 M3a 由第 5–7 周顺延到第 6–8 周 |
| 移动 | `M10` | 前置 M7 顺延到第 5 周，M10 由第 5–6 周改为第 6–7 周 |
| 调整范围 | `M14` | 巡检复用 `M16.3` 的后台 fetch 与 `M16.4` 的自动 pull，不另建轮询器 |

#### r8「按 12-06 实际交付校准 Provider、用量与设置」（2026-12-06，已采纳，自 r7 分叉）

按 2026-12-06 的实际交付校准，不调整周次与关卡。PR 37 把 ACP 拆为 `s1-acp` crate，并照 T3 做了提供方实例模型、添加向导与内嵌登录，纠正 r7「不再新建 `s1-acp`」与 M8 砍掉清单里的实例与登录。PR 36 交付了 M13 的额度协议、Claude 与 Codex 来源和用量页，以及本机 token 与成本统计（原列为砍掉，改为纳入 M13）；手动与自动压缩记为 M9 新项。PR 32 合入叠加分支后从未进入 `main`，由 PR 39 移植到新设置结构，记为 M9 新项，M9.6 随之完成。

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 调整范围 | `M8` | PR 37 把 ACP 拆为 `s1-acp` crate，并照 T3 交付提供方实例、添加向导与内嵌登录：纠正 r7 关于不拆 crate 的表述，从砍掉清单移除实例与登录 |
| 调整范围 | `M8.2` | 通用 ACP 驱动落在独立 crate `s1-acp` |
| 调整范围 | `M8.7` | 自定义 ACP 改由设置里的提供方添加向导创建，不再写 `agents.toml` |
| 调整范围 | `M13` | PR 36 交付了本机 token 与成本统计，从砍掉清单移入范围 |
| 新增 | `M13.5` | 记录 PR 36 已交付的本机 token 与成本统计 |
| 新增 | `M9.10` | PR 32 合入叠加分支后从未进入 `main`，由 PR 39 移植到新设置结构 |
| 新增 | `M9.11` | 记录 PR 36 已交付的上下文压缩控制 |

#### r7「按实际进度重排，远程与 Relay 提前，加入项目管家」（2026-12-06，已采纳，自 r6 分叉）

按 2026-12-05 的实际进度校准：M11、M2、M5、M6、M12 已在第 1 周全部交付，G1、G2 提前达成；M8 的 ACP 驱动与 agy 已在 `s1-provider` 内落地，不再新建 `s1-acp` crate。2026-12-06 开发者把远程放到最前：M3a 提到第 2–3 周并纳入照 T3 的 Tailscale 与常驻服务，M4a S1 Connect 从窗口之后提到第 3–5 周、允许先部署个人 stage，身份与数据库维持 Clerk 加 Neon（经 Hyperdrive）；M4b 提到第 5–7 周并吸收照 T3 的 Daemon 远程更新与 NSH 自带的应用更新通道；多端以 Mac 为主，移动端与其他桌面留在 `LATER.7`。新增自动化轨道承载 M7、M10，以及新里程碑 M14 项目管家（规则巡检加提议卡，轻入口）与 M15 管家渠道（GitHub 提及、中继 webhook、Telegram）。T3 对照基线从 `89ba0007` 更新到 `b1f4a74`（2026-12-05），M7.H2、M10 吸收其增量，M9 增加 T3 新近的三个小项。新增关卡 G5 外网远程自举（第 5 周）与 G6 管家值守（第 10 周），G4 前移到第 3 周

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 移动 | `M11` | 按实际进度：第 1 周已全部交付，周次改为实际值 |
| 移动 | `M2` | 按实际进度：第 1 周已全部交付（PR 30），周次改为实际值 |
| 移动 | `M5` | 按实际进度：第 1 周已全部交付，周次改为实际值 |
| 移动 | `M6` | 按实际进度：第 1 周已全部交付（PR 33），周次改为实际值 |
| 移动 | `M12` | 按实际进度：第 1 周已全部交付（PR 18、31），周次改为实际值 |
| 移动 | `G1` | M2、M5、M12 已在第 1 周交付，关卡提前达成 |
| 移动 | `G2` | M6 已在第 1 周交付，关卡提前达成 |
| 移动 | `M7` | 前置 M6 已交付，按当前吞吐从第 7–10 周前移到第 2–4 周 |
| 移动 | `G3` | 随 M7 前移到第 4 周 |
| 移动 | `M3a` | 前置 M2 已交付，排在 M7 之后，从第 9–10 周前移到第 4–6 周 |
| 移动 | `G4` | 随 M3a 前移到第 6 周，仍是本窗口最先允许顺延的关卡 |
| 移动 | `M8` | agy 已在第 1 周接入，起点改为第 1 周；按当前吞吐把结束从第 10 周前移到第 6 周 |
| 移动 | `M13` | 跟随 M8 前移，从第 6–8 周改为第 5–7 周 |
| 移动 | `M9` | 前置 M12 已交付，从第 4–12 周改为第 2–6 周 |
| 移动 | `M10` | 跟随 M7 前移，从第 11–12 周改为第 5–6 周 |
| 调整范围 | `M8.2` | ACP 驱动已随 agy 在 `s1-provider::acp` 落地（PR 14、20），不再新建 `s1-acp` crate；剩余工作是通用入口与 v2 协商回落，工作量由 L 改为 M |
| 调整范围 | `M8.3` | agy 已作为内置 Gemini 交付（PR 20）；子 Agent 照 T3 读落盘子会话（PR 25），改写原计划中「不移植 agy 专用解析」的约定 |
| 调整范围 | `M8.H1` | 回放测试放在 `s1-provider` 内，不再依赖新 crate；完成标准改为用 agy 真实录制覆盖权限、取消与会话加载 |
| 调整范围 | `M8.4` | 注册数据落在 `s1-provider`，不再依赖新 crate |
| 移动 | `M3a` | 开发者 2026-12-06 要求尽早在远程用 s1code 开发 s1code：从第 4–6 周提到第 2–3 周，作为关键路径首项 |
| 调整范围 | `M3a` | 照 T3 `packages/tailscale` 纳入 Tailscale 路由与 `tailscale serve`，照 T3 `serviceLauncher` 纳入常驻服务安装；去掉「Connect 放到最后整块做」的表述 |
| 新增 | `M3a.6` | Tailscale 路由与 `tailscale serve`，照 T3 `b1f4a74` |
| 新增 | `M3a.7` | 远端 Daemon 需要不依赖终端会话常驻，也是 M4b 远程更新 launcher 的前置 |
| 移动 | `G4` | 随 M3a 前移到第 3 周，标准加上远端常驻与 Tailscale HTTPS |
| 移动 | `M4a` | 开发者 2026-12-06 要求 Relay 尽早可用：从窗口之后提到第 3–5 周，进入关键路径 |
| 调整范围 | `M4a` | 允许先部署个人 stage；吸收 T3 `cloudflared` 的 HTTP/2 回落与后量子隧道。曾评估 Supabase Auth 与 Postgres 取代 Clerk 与 Neon，开发者 2026-12-06 出于稳定性考虑维持原方案 |
| 新增 | `G5` | M4a 提入窗口后给出可验证的外网远程自举标准 |
| 移动 | `M4b` | 远程开发需要远端 Daemon 可远程更新：从窗口之后提到第 5–7 周，依赖改为 M3a |
| 调整范围 | `M4b` | 更名为「打包、常驻与远程更新」：吸收照 T3 的 Daemon launcher 自更新、协议版本协商与统一更新入口；应用更新改用 NSH 自带的签名清单、增量补丁与 `.nshpkg` |
| 新增 | `M4b.4` | 照 T3 `selfUpdate`、`updateHandoff` 的试运行、快照与回滚 |
| 新增 | `M4b.5` | 避免客户端与远端 Daemon 版本不一致时静默出错 |
| 移动 | `M7` | 新增自动化轨道，M7 从关键路径移到自动化轨道，周次不变 |
| 调整范围 | `M7.H2` | T3 对照基线更新到 `b1f4a74`，工具目录吸收 `89ba0007` 之后的字段与描述增量 |
| 移动 | `M10` | 移到自动化轨道，周次不变 |
| 调整范围 | `M10` | 吸收 T3 `b1f4a74` 的时钟回拨与重启续跑修复；作为 M14 巡检的调度器 |
| 新增 | `M14` | 开发者 2026-12-06 提出：轻量的项目管理自动化，不做独立对话 Bot；规则巡检加提议卡，参照 Orca 的巡检与记忆，替代 T3 Workflows 在项目维护上的用途 |
| 新增 | `M15` | 开发者希望能像 grokbot 一样对话驱动：GitHub 提及与 IM 渠道，依赖 M4a 的 webhook 转发 |
| 新增 | `G6` | 给项目管家一个可验证的值守标准 |
| 新增 | `M9.7` | T3 #49032，小而高频 |
| 新增 | `M9.8` | T3 #47234 |
| 新增 | `M9.9` | T3 #47948，设置里管理 MCP 服务器 |
| 调整范围 | `LATER.3` | 中继侧 webhook 转发随 M15.2 交付，本项只剩用户自定义触发 |
| 调整范围 | `LATER.7` | 开发者 2026-12-06 确认 Mac 优先；记录 NSH 已具备多端目标，前置改为 M4a、M4b |
| 新增 | `M14.H1` | 随 M14 新增：管家巡检的 Fake 验证先行 |
| 新增 | `M14.1` | 随 M14 新增：管家的记录、职责与记忆 |
| 新增 | `M14.2` | 随 M14 新增：零额度的规则巡检 |
| 新增 | `M14.3` | 随 M14 新增：提议卡与批准执行 |
| 新增 | `M14.4` | 随 M14 新增：需要判断的项才调模型 |
| 新增 | `M14.5` | 随 M14 新增：不新增页面的轻入口 |
| 新增 | `M15.1` | 随 M15 新增：GitHub 提及接单 |
| 新增 | `M15.2` | 随 M15 新增：自 T3 移植中继 webhook 转发 |
| 新增 | `M15.3` | 随 M15 新增：第一个 IM 渠道 |

#### r6「Worktree 管理列表与存储回收」（2026-12-04，已采纳，自 r5 分叉）

开发者 2026-12-04 要求在设置里管理多个 worktree，并解决多 worktree 带来的编译产物与磁盘膨胀：M6.6 在照 T3 的清理规则、「Delete now」与清理报告之外增加 Worktrees 管理列表与逐个移除，清理资格对齐 T3 `45e875be` 的脉络分组与默认分支可达性；新增 M6.10–M6.14（存储概览、构建缓存清理、批量移除预览、存储预算、及时触发清理与低磁盘提醒），全部默认关闭，移除走与清理相同的安全检查；其中构建缓存清理、存储预算与事件触发偏离 T3

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 调整范围 | `M6.6` | 开发者 2026-12-04 要求在设置里管理多个 worktree：在 T3 的清理规则与「Delete now」之外增加 Worktrees 管理列表与逐个移除，安全检查与清理共用；偏离 T3 |
| 调整范围 | `M6.6` | 开发者 2026-12-04 要求对齐 T3 清理中的脉络分组、默认分支可达性与分离 HEAD 检查，逐条汇报参考分支 |
| 新增 | `M6.10` | 开发者 2026-12-04 要求展示总占用、保护原因分组和可释放空间。参考 T3 #14761，按 s1code 管理列表扩展。 |
| 新增 | `M6.11` | 开发者 2026-12-04 要求在保留工作树的同时释放重复构建产物，偏离 T3。 |
| 新增 | `M6.12` | 开发者 2026-12-04 要求项目级批量清理。参考 T3 #684，单项非强制检查是 s1code 的约束。 |
| 新增 | `M6.13` | 开发者 2026-12-04 要求主动执行存储预算，偏离 T3。 |
| 新增 | `M6.14` | 开发者 2026-12-04 要求及时回收并显示低磁盘提醒。事件触发扩展 T3 行为，阈值跟随 T3。 |

#### r5「Add selection to side chat」（2026-12-04，已采纳，自 r4 分叉）

增加从工作台选区加入侧聊的入口，支持继续已有侧聊或新开侧聊。

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 调整范围 | `M12.12` | 开发者 2026-12-04 决定补充 Cursor 式的选区加入侧聊入口；菜单继续最近聚焦且仍打开的侧聊，快捷键始终新开。 |

#### r4「全面对齐 T3 实现路径」（2026-12-04，已采纳，自 r3 分叉）

开发者 2026-12-04 要求先照 T3 搭好能力基座、不自创方案：M5.5 改为 T3 的「回到这条消息之前」（对话回滚加隔离 worktree 内的文件恢复），撤销决策 3；M2.2、M2.5、M6.5、M6.6、M6.9、M7、M9.1、M10 按 T3 已验证的行为改写；T3 没有的自有入口集中移入 `LATER.8`

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 调整范围 | `M5` | 开发者 2026-12-04 决定完全照 T3 的回退语义：目标、结果、契约对齐、Agent 覆盖、Fake 验收与砍掉清单改为「回到这条消息之前」，撤销决策 3 |
| 调整范围 | `M5.5` | r3 的单轮反向补丁、冲突码与 Restore 是自创方案；改为 T3 `CheckpointRollbackService` 的对话回滚加可选文件恢复，文件恢复照 T3 只限隔离 worktree，工作量升为 L |
| 移除 | `LATER.4` | 对话回溯与 provider 回滚随决策 3 撤销并入 M5.5 |
| 调整范围 | `G1` | 回退语义改变后，关卡标准写明「回到这条消息之前」与 worktree 线程上的文件恢复 |
| 调整范围 | `M5.1` | 写明照 T3 的 git 环境策略与资源上限；lint 比 T3 严，开发者确认保留 |
| 调整范围 | `M5.3` | 写明 T3 的序号 ref 与基线只在缺失时捕获 |
| 调整范围 | `M5.4` | 写明 T3 的按轮与全线程 diff 范围、默认忽略空白与 10 MB 截断 |
| 调整范围 | `M2` | 子提问照 T3 由协调 Agent 回答，结果与 Fake 验收随之改写 |
| 调整范围 | `M2.2` | 照 T3：父线程内联的只有全后代审批，子提问只显示横幅并由协调 Agent 经 `s1_pending_request` 回答 |
| 调整范围 | `M2.5` | 照 T3 `/clear` 不区分子线程；父线程开新上下文不影响子线程 |
| 调整范围 | `M6` | 移交、清理与分支命名照 T3 后，结果与 Fake 验收随之改写 |
| 调整范围 | `M6.5` | 照 T3 只做本机检出到 worktree 的单向移交，不搬运未提交改动 |
| 调整范围 | `M6.6` | T3 没有 Worktrees 列表；改为照 T3 的清理规则（默认关）、「Delete now」、清理报告与安全检查 |
| 调整范围 | `M6.9` | 照 T3 在首条消息后由文本模型改名，超时 20 秒，而不是首次提交时 |
| 调整范围 | `M7` | 照 T3 只在远端不是 GitHub 时隐藏工具，`gh` 缺失或未登录时返回类型化错误；「从 Issue 新建」移出 |
| 调整范围 | `M7.H2` | 现有工具来自比 `v0.1.13` 更新的 T3 提交，刷新会丢字段；改为对齐 `89ba0007` 并只新增 PR 与 Issue 工具（决策 7 调整） |
| 调整范围 | `M7.6` | 「从 Issue 新建对话」不是 T3 能力，移入 `LATER.8`；本项只留 T3 的 Issue 工具 |
| 调整范围 | `M9` | 围栏 `html` 不是 T3 能力，结果与验收只保留 `mermaid`，桥的验收按 NSH 实际改写 |
| 调整范围 | `M9.1` | 照 T3 只渲染围栏 `mermaid`，围栏 `html` 移入 `LATER.8`；NSH 必注入桥，验收改为桥只接受高度消息 |
| 调整范围 | `M9.5` | 注册表只登记现有按键，不照 T3 改默认键，也不在本项新增按键 |
| 调整范围 | `M10.1` | 错过的触发照 T3：`fixed_time` 超过 10 分钟宽限不补并记为错过 |
| 调整范围 | `M10.3` | 入口照 T3 放在线程详情卡的「Automations」区块，右键菜单只做跳转 |
| 调整范围 | `M12.4` | 「在工作台打开」不是 T3 能力，移入 `LATER.8` |
| 调整范围 | `M12.12` | 发送格式照 T3 `<t3_context>` 信封，标签名改为 `s1_context` |
| 新增 | `LATER.8` | T3 没有的自有入口集中到窗口之后，先把 T3 能力基座搭完 |

#### r3「右侧工作台重做」（2026-12-03，已采纳，自 r2 分叉）

M12 按 T3 Code 与 Cursor 的右侧栏重做：收起态改为线程详情卡，展开态为差异、文件、终端、PR、侧聊五类面板；终端与侧聊提前进窗口，审批收件箱与独立上下文面板移除，M12 延长一周

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 调整范围 | `M12` | 开发者要求对照 T3 Code 与 Cursor 重做右侧栏，收起态、展开态与每个标签的交互都要完整，并把侧聊、终端、PR 一起放进来；目标、结果、面板清单、外壳规则、验收与砍掉清单整体改写 |
| 移动 | `M12` | 新增终端与侧聊两个 L 级条目，结束周从第 9 周延到第 10 周 |
| 调整范围 | `M12.1` | 规格改写范围随新面板清单调整，去掉收件箱 |
| 调整范围 | `M12.2` | 外壳按 T3 标签条与启动列表契约细化，宽度改为 540 / 360 / 70% |
| 调整范围 | `M12.3` | 布局预设并入外壳的最大化与切换式快捷键；本项改为收起态的线程详情卡 |
| 调整范围 | `M12.5` | 文件面板改为逐目录懒加载、路径搜索、真实 git 状态、预览标签与右键菜单 |
| 移除 | `M12.6` | 上下文不再单开面板：详情卡上下文行加输入框上下文环，两个参考产品都没有独立上下文面板 |
| 移除 | `M12.7` | 开发者要求移除左栏审批入口；跨线程待处理改由线程标签状态点、父线程横幅与左栏既有状态点承担 |
| 调整范围 | `M12.8` | 子线程钉为标签扩展为子任务与侧聊共用的线程标签，带状态点与等待横幅 |
| 新增 | `M12.9` | 差异面板从 M5.6 移入界面轨道，按 T3 范围契约与 Cursor 的 ⋯ 菜单细化 |
| 新增 | `M12.10` | 开发者要求终端进入右侧栏；原属 LATER.7 |
| 新增 | `M12.11` | 开发者要求侧聊进入右侧栏，契约照 T3 的隐藏 fork |
| 新增 | `M12.12` | 两个参考产品都支持把差异、文件与终端选区带进对话；轨道吃紧时最先砍 |
| 移除 | `M5.6` | 变更面板移到 M12.9，M5 只交付数据 |
| 调整范围 | `M6.7` | 提交入口改为详情卡的 Git 快捷操作，文案随状态变化 |
| 调整范围 | `M7.5` | PR 面板按 Cursor 的五个子视图与 T3 的详情卡行动胶囊细化 |
| 调整范围 | `LATER.7` | 交互式终端提前到 M12.10 |
| 调整范围 | `M11` | 场景目录里 `/context` 的对照对象从上下文面板改为详情卡上下文行 |

#### r2「第二轮评审」（2026-12-02，已采纳，自 r1 分叉）

S1 Connect（M4a）整块移到窗口之后，M3a 只预留接缝，关卡 4 改为经 M3a 配对直连

| 类型 | 对象 | 原因 |
| :--- | :--- | :--- |
| 移动 | `M4a` | 开发者要求 Connect 放到最后整块交付，不提前部署控制面，从关键路径第 10–12 周移到窗口之后 |
| 调整范围 | `G4` | M4a 移出窗口后，关卡 4 改为两台机器经 M3a 的配对直连（局域网或 Tailscale），不再经 `s1code.dev` |
| 调整范围 | `M3a` | 目标改为一次定对 S1 Connect 所需的路由、监听、配对码、身份、托管子进程与协议接缝，验收增加接缝形状的单元测试 |
| 调整范围 | `M11` | 场景目录去掉 `/relay`，故障注入去掉假中继与假 `cloudflared`，随 M4a 移出窗口 |
| 调整范围 | `M11.11` | 假中继与假 `cloudflared` 随 M4a 移出窗口，本项只剩双 Daemon 测试架 |
| 调整范围 | `M4a.H1` | Fake `/relay` 场景从 M11 第二波移入 M4a，作为其第一个 PR |
| 调整范围 | `M4a.2` | 数据库定为 Neon 加 Hyperdrive（决策 12），账号由开发者操作（决策 13） |
| 调整范围 | `M9.1` | 原生端行内渲染改为必须尝试支持，spike 目标是找到做法（决策 16） |
| 调整范围 | `LATER.1` | 注册限额、滥用处置与账号删除并入 M4a 一次移植，webhook 转发随 Webhook 触发，本项只剩移动推送与 Live Activity |

#### r1「首个定稿」（2026-12-02，已采纳，基线）

2026-12 至 2027-02 执行计划的首个定稿版，吸收开发者对草案的第一轮评审意见
<!-- roadmap:end -->

## T3 功能到里程碑的映射

| T3 功能 | s1code |
| :--- | :--- |
| 打开本机文件夹作为项目 | 已完成 |
| Clone、init、新建项目、publish | M16 |
| 分支选择与通用 checkout | M16（分支列表、切换、新建与分支选择器） |
| Worktree 隔离、生命周期、本机到 worktree 的移交 | M6 |
| Worktree 根目录与自定义存放位置（`worktreesDirectory`） | M6 |
| Worktree 清理规则、「Delete now」与清理报告 | M6，照 T3，规则默认关闭；项目级规则覆盖在窗口之后 |
| Worktree setup 脚本、多仓库、`t3.json` | 不做 |
| Worktree 子模块、稀疏检出、快速检出 | M16（稀疏检出不引入 `t3.json`） |
| 后台 fetch、自动 pull、HEAD 监听 | M16 |
| 用 PR 开线程 | M16 |
| 检查点服务：捕获、按轮 diff | M5 |
| 回到某条消息之前：对话回滚与文件恢复 | M5（决策 3 在 r4 撤销） |
| 提交与推送 | M6；进度流、组合动作、写作风格在 M16 |
| 分支栈 | `M7.7`（照 T3 PR 栈） |
| PR 创建、读取、评审、合并 | M7，绑定线程 |
| GitHub 凭证取自 `gh` 并只存内存 | M7（决策 2） |
| 在设置里保存 GitHub token | 不做 |
| GitHub App 登录 | `M16.20`，会话只在内存 |
| 仓库级 PR 浏览器、PR 评审导览 | 不做 |
| PR 监听、CI 日志与重跑 | M7 |
| GitHub Issues | M7 |
| GitLab、Bitbucket、Azure DevOps、Forgejo、Linear、Jira | 不做 |
| 按轮次、worktree、分支查看 Diff | M5 |
| 行内评审评论 | 窗口之后 |
| 右侧面板与多种面板类型（`RightPanelSurface`） | M12 |
| 右侧面板可调宽、标签与布局记忆 | M12 |
| 文件查看器与只读文件树 | M5 与 M12 |
| 文件编辑器 | 不做 |
| 按工具类型的富视图 | M12，三层展开的最后一层 |
| 跨线程的待处理汇总 | M12 审批收件箱 |
| 上下文占用详情 | M12 上下文面板 |
| 左栏、置顶、归档、恢复、`⌘K` 命令面板 | 已完成 |
| Snooze 与 settle 界面 | 窗口之后；Daemon 状态已存在 |
| 线程内查找 | M9 |
| 侧边子线程分栏 | M12 第 8 项，最先可砍 |
| 新上下文与切换 Agent | M2 |
| 跨机器移交与导入 | M3b |
| 输入框排队、插话、线程与模型提及 | 已完成 |
| 文件提及、用户附件 | M9 |
| PR 提及、暂存、目标模式、技能菜单 | 本窗口不做 |
| 从其他 CLI 导入会话 | 不做 |
| 定时任务 | M10，有余量才做 |
| Webhook 触发 | 中继侧转发随 M15.2；用户自定义触发在窗口之后 |
| 持久化工作流 | 不做；项目维护自动化由 M14 项目管家承担 |
| 委派与子审批 | Daemon 已完成；客户端闭环在 M2 |
| Claude Code 与 Codex 原生驱动 | 已完成 |
| Provider 能力声明与按能力门控 | M8 第 1 项，第 1 周 |
| 通用 ACP 与本机 ACP 命令 | M8 |
| Antigravity | M8，经 ACP |
| DeepSeek Harness | M8，经 ACP（T3 也是经本机 ACP 命令） |
| Pi | M8，原生 RPC |
| OpenCode | M8，原生服务端；仅 2.x |
| Cursor、Kiro、Grok Build、Muse 专用驱动 | 窗口之后 |
| ACP 注册表浏览与安装 | 窗口之后 |
| Provider 多实例、产品内登录与安装 | 窗口之后 |
| 模型选择、推理强度、服务层级 | 已完成；新 Agent 的选项在 M8 |
| 权限档位与审批 | 已完成；M8 按能力门控 |
| 推送保护确认 | M7 |
| Plan 模式 | M2 |
| 标题生成 | 已完成 |
| 提交与 PR 文案生成 | M6 与 M7 |
| 订阅额度与限额视图（Usage 的 Limits） | M13 |
| 用量的成本、token 历史、定价、汇聚源、重置额度 | 不做 |
| 终端 | 开发者 Phase 2，不在本窗口 |
| 浏览器预览、录制、自动化 | 不做 |
| 行内 HTML 渲染（visual replies） | T3 靠 `html_render` 工具实现，不渲染围栏 `html`；M9 只照 T3 渲染围栏 `mermaid`，围栏 `html` 在窗口之后（`LATER.8`） |
| `html_render` 工具与无头 Chromium 预检 | 不做 |
| MCP Apps、设备面板 | 不做 |
| 文档文本侧车 | 窗口之后 |
| 快捷键与命令面板操作 | M9 注册表 |
| 设置与本地化 | 已完成；每里程碑新增对应页 |
| 自定义主题、托管策略、遥测 | 不做 |
| 桌面通知 | 已完成；额度提示在 M13 |
| 移动端推送与小组件 | 开发者 Phase 2 |
| 密钥请求、`send_to_user` | 随 M3b |
| 语音、SnapShots、提示词链接、访客分享 | 不做 |
| 诊断信息、重启 Daemon | 已完成 |
| 客户端到宿主配对、Tailscale | M3a |
| T3 Connect：账号登录、环境关联、受管隧道、一键连接 | M4a（第 3–5 周），部署于 `s1code.dev`；接缝在 M3a |
| T3 Connect：移动推送、webhook 转发、T3 Chat 关联 | 移动推送等移动端；webhook 转发随 M15.2；T3 Chat 不适用 |
| 新设备须批准（`requireConnectDeviceApproval`） | M4a |
| SSH 托管主机 | 不做 |
| 宿主到宿主关联环境 | M3b |
| 更新通道、签名发布、远端服务器更新 | M4b |
| Windows 与 Linux 桌面、托管 Web、移动客户端 | 开发者 Phase 2 与 Phase 3 |
| MCP：编排、线程、worktree、附件工具 | 已完成 |
| MCP：PR 与 Issue 工具 | M7 |
| MCP：定时工具 | M10 |
| MCP：环境工具 | M3b |
| MCP：项目增删改、预览、设备、主题、反馈工具 | 不做 |
| 确定性回放 provider 与场景 | M11 大幅扩展，之后每个里程碑补第二波 |
| 验证技能 | 已有；随 M11 更新 |
| 面向模型的评测 | 保留，改注入文本时按需运行 |

## 已拍板的决策

| # | 议题 | 结果 | 落点 |
| :--- | :--- | :--- | :--- |
| 1 | 源码托管排在远程之前 | **同意。** 先跑 M5、M6、M7，再做 M3a；M4a 放在窗口之后 | 执行顺序（生成区块） |
| 2 | 如何与 GitHub 通信 | **与 T3 一致**：自有 GraphQL 与 REST 客户端，凭证按需取自 `gh auth token`。**附加硬约束：不保存用户 token**，只在内存里短时持有，不落盘、不进日志与事件；不提供「在设置里保存 token」 | M7 |
| 3 | 检查点与回退语义 | **按草案建议。** 隐藏 ref 存于单一命名空间，删线程时清理；只做代码回退且回退可撤销；不做 provider 回滚。M5 即检查点服务。**r4 撤销**：回退语义改为照 T3，见决策 17 | M5 |
| 4 | 预览渲染 | **允许渲染，且优先在对话界面内渲染。** 沙盒化、禁网络、禁桥接（r4 收窄为照 T3 只渲染 `mermaid`，桥只接受高度消息，见决策 18）；原生端也要支持（第二轮确认），确认不可行才回退到工作台预览。`ARCHITECTURE.md` §3 的「没有 WebView」相应加上这条例外 | M9 第 1 项 |
| 5 | ACP 范围 | **按 Agent 逐个决定，由执行方定。** 有稳定结构化原生协议的走原生（pi、opencode，以及既有的 Claude Code、Codex），否则走 ACP（agy、DeepSeek Harness、自定义命令） | M8 |
| 6 | Worktree 默认值与清理 | **与 T3 保持一致。** 新线程沿用上次的运行位置；委派子线程默认 `shared`；自动清理默认关闭；活动会话与共享 worktree 永不移除；默认保护有未提交改动的 worktree；孤儿目录只列出不自动删 | M6 |
| 7 | 工具目录版本钉定 | **同意。** M7 开头用单个 PR 把整份快照刷新到 T3 v0.1.13。**r4 调整**：改为对齐 `89ba0007`，只新增 PR 与 Issue 工具 | M7 H2 |
| 8 | 采纳自举关卡 | **同意。** 以迁移 fixture 测试为前置，每过一道关卡前手动备份数据目录；本次增加关卡 4（M3a 直连） | 关卡（生成区块） |
| 9 | 以 Web 作为日常主力 | **同意。** 回环开发 WebSocket 提前到第 1 周 | M2 H0 |

评审中新增并已定的方向：Provider 做全（M8）、右侧工作台与工具视图及审批收件箱（M12）、受管 worktree 根目录可自定义（M6）、用量监控（M13）、在 `s1code.dev` 复刻 T3 Connect（M4a，r7 提到第 3–5 周）、Fake Agent 大扩展前置（M11）。

### 第二轮评审已定

| # | 议题 | 结果 | 落点 |
| :--- | :--- | :--- | :--- |
| 10 | DeepSeek Harness 的身份 | **确认**为 `deepseek-ai/deepseek-harness`（命令 `dsh`），接受开发者预览期随上游返工 | M8 |
| 11 | 中继的身份供应商 | **Clerk**，照搬 T3 | M4a |
| 12 | 中继的数据库 | **Postgres 经 Hyperdrive**，不用 PlanetScale：Cloudflare 不提供托管 Postgres，首选 Neon 免费档，备选自托管；中继代码只依赖标准 Postgres，换供应商只改栈配置。账号资料留在 Clerk，中继库只存中继表，与 T3 的拆分一致 | M4a |
| 13 | Cloudflare、CI 与 Clerk 账号 | **开发者自己操作** | M4a 第 2 项 |
| 14 | S1 Connect 的节奏 | **放到最后，整块一次交付**。**r7 调整**：开发者要求尽早可用，M4a 紧接 M3a 进入关键路径，允许先部署个人 stage，验收仍一次完成 | M3a、M4a |
| 15 | 隧道之上保留 Noise | **同意**，与 T3 的有意差异，维持端到端加密承诺 | M4a |
| 16 | 原生端行内渲染 | **要支持**；M9 的 spike 目标是找到做法，确认不可行才回退 | M9 第 1 项 |

### 第四轮（2026-12-04）已定

开发者要求先照 T3 搭好能力基座，只把语言换成 Rust，不自创方案。逐项对照见 `docs/research/t3-reference.md`，路线图改动见 r4 的 `[[changes]]`。

| # | 议题 | 结果 | 落点 |
| :--- | :--- | :--- | :--- |
| 17 | 回退语义 | **完全照 T3**：在用户消息上「回到这条消息之前」，对话回滚加可选文件恢复，文件恢复只限隔离 worktree；撤销决策 3 | M5 第 5 项 |
| 18 | T3 没有的入口 | **先不做**：围栏 `html` 渲染、大体积输出「在工作台打开」、「从 Issue 新建对话」移到窗口之后 | `LATER.8` |
| 19 | 其余偏差 | **照 T3**：子提问由协调 Agent 回答、`/clear` 不区分子线程、单向移交、清理规则与「Delete now」、首条消息后改分支名、`gh` 缺失时返回类型化错误、`fixed_time` 10 分钟宽限、`s1_context` 信封；只保留比 T3 更严的单一 git 出口 lint | M2、M5、M6、M7、M10、M12 |

## 仍待开发者拍板

1. **隧道主机名所在的域。** `s1code.dev` 一级子域，或为隧道单独准备一个域名。M4a 开工时再定，不影响窗口内工作。

---

## 附录：远期阶段

旧路线图的 M2、M3、M4 章节已由上方计划取代（M2 收口、M3 拆为 M3a 与 M3b、M4 拆为 M4a 与 M4b），不再保留。当前已落地行为以 [ARCHITECTURE.md](./ARCHITECTURE.md) 与 [ORCHESTRATION.md](./ORCHESTRATION.md) 为准，开发与运行方式见 [DEV-WORKFLOW.md](./DEV-WORKFLOW.md)。

### Phase 2：多端与深度工作流

1. **iOS / Android**：复用同一套 TSX 与 `s1-native`（移动端不托管本机 Daemon，只走 Tailscale 与中继）；扫码配对；触控目标不小于 44pt。
2. **完整 Worktree 工作流**：合并、冲突提示、清理的界面。
3. **交互式终端与项目 Scripts**：接入 PTY，为项目配置 Dev / Test 脚本。
4. **更多传输**：直连 HTTPS（证书指纹校验）与局域网发现。
5. **工作台扩展**：文件浏览、完整 Diff 审阅、提交与推送。

### Phase 3：生态与自动化

- TUI 目标，以及 Linux / Windows 桌面打包。
- PR / Issue 关联，CI 失败与评审评论唤醒对应 Thread。
- 定时任务与 Webhook 触发。
- Agent 动态界面：利用 NSH 沙盒加载 TSX 模块，让 Agent 渲染受控的交互卡片。
