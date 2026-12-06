# T3 对照索引

开发者 2026-12-04 要求：每个开发阶段先读 T3 的对应实现，照它已经验证过的路径做，不自创方案。本页按路线图里程碑列出对照文档，以及仍待开发者决定的偏差。已交付里程碑（M2、M5、M6、M12）的对照文档基于 `pingdotgg/t3code` 提交 `89ba0007`（2026-12-01）；2026-12-06 起，后续里程碑以 `b1f4a74`（2026-12-05，`v0.1.14` 之后）为基线，两者之间影响路线图的增量见下文「基线增量」。

## 使用方式

- 开工前先读本阶段的对照文档，PR 描述里写明对照了 T3 的哪些文件，以及在哪些地方偏离、为什么偏离。
- 与 T3 不一致的设计必须先列进下表并由开发者拍板；拍板后走 `cargo xtask roadmap fork` 改写路线图，不要在实现时临时决定。
- 照搬的是契约与行为（名称、字段、错误码、文案、边界规则、测试用例），代码按 Rust 惯用写法重写。

## 各阶段对照文档

| 里程碑 | 文档 |
| :--- | :--- |
| M2.2、M2.5、M2.7、M10 | [`t3-orchestration-leftovers.md`](./t3-orchestration-leftovers.md) |
| M5（含 M5.1 git 出口） | [`t3-checkpoints.md`](./t3-checkpoints.md) |
| M6 | [`t3-worktrees-git.md`](./t3-worktrees-git.md) |
| M7 | [`t3-github-loop.md`](./t3-github-loop.md) |
| M12.4、M12.12、M9 | [`t3-ui-track.md`](./t3-ui-track.md) |
| M12 外壳与面板 | [`workbench-panels.md`](./workbench-panels.md) |
| M3a | T3 `packages/tailscale/src/tailscale.ts`、`apps/server/src/environment/DirectEndpoints.ts`、`apps/server/src/cli/pair.ts`、`apps/server/src/serviceLauncher.ts`、`docs/internals/05_remote.md`、`docs/user/remote-access.md` |
| M4a | T3 `infra/relay`、`apps/server/src/cloud/`、`packages/shared/src/relayJwt.ts`、`docs/internals/06_t3-connect.md`、`docs/operations/02_connect-setup.md` |
| M4b | T3 `docs/internals/07_server-updates.md`、`apps/server/src/cloud/{selfUpdate,updateHandoff,serviceLauncherClient,pinnedRuntime}.ts`、`apps/desktop/src/updates/` |
| M14、M15 | [`orca-bots.md`](./orca-bots.md)；T3 `infra/relay/src/hooks`（webhook 转发） |

## 基线增量：`89ba0007` → `b1f4a74`

两者之间有 1252 个提交，绝大多数是修复，另有一次删除约 2.1 万个低价值测试（T3 `c4c0b716`），因此 diff 里大量删除行并不代表行为变化。文档引用的 T3 路径在 `b1f4a74` 上全部仍然存在。影响路线图的增量如下：

| 范围 | 增量 | 路线图落点 |
| :--- | :--- | :--- |
| 编排工具目录 | `wait_for_background_tasks` 改收 `taskIds` 并带 `anthropic/alwaysLoad`；PR 工具的 `url` 与 `repository`、`number` 关系调整，`state` 可空，新增 `alreadyDelivered` 与按 `SourceControlFailureReason` 区分的失败码；`link_pull_request` 不再在合并时自动 settle；环境工具新增 `McpSignIn` | M7.H2 |
| 定时任务 | 时钟回拨不跳过也不重复（#47722、#49417），重启后继续运行（#47732） | M10 |
| Connect | `cloudflared` 的 QUIC 失败回落 HTTP/2（#48218），隧道启用后量子模式（#48046），只为已确认的隧道启动（`2798e4e6`） | M4a |
| 远程与更新 | 远端服务器卡在关闭中时 SSH 重连替换它（#49678），更新进度在关闭界面后仍保留（#49662） | M4b |
| 日常界面 | `⌘↩` 发送并跳到下一条线程（#49032），线程在项目之间移动（#47234），设置里管理 MCP 服务器并从 Agent 导入（#47948） | M9.7–M9.9 |
| 不跟进 | `apps/mobile-nitro` 试验移植、Labs MCP 网关（#47943）、Workflows 工作区（#48616）、语音、Devin Desktop | 不纳入 |

## 已决定

开发者 2026-12-04 拍板：先照 T3 搭好能力基座，只把语言换成 Rust，T3 没有的能力暂不扩张。下表列出已采纳决定及后续调整。

| 事项 | 路线图 r3 | 决定 |
| :--- | :--- | :--- |
| M5.5 回退语义 | 单轮反向补丁、冲突码与 Restore | 完全照 T3：在用户消息上「回到这条消息之前」，对话回滚加可选文件恢复 |
| M5 文件恢复的隔离规则 | 同一检出目录有运行中线程时禁止 | 照 T3：只有隔离 worktree 才允许文件恢复 |
| 决策 3（对话回滚放到窗口之后） | 窗口之后 | 撤销，Claude、Codex、Fake 的对话回滚进 M5 |
| M5.1 | lint 强制单一 git 出口 | 保留 lint，比 T3 严；环境策略照 T3 |
| M2.2 | 子线程提问停靠在父输入框并在父线程回答 | 照 T3：协调 Agent 用 `s1_pending_request` 回答，父线程只显示横幅；全后代内联的只有审批 |
| M2.5 | 子线程保持锁定 | 照 T3：子线程也可 `/clear`，父线程 `/clear` 不影响子线程 |
| M6.9 | 首次提交时命名临时分支 | 照 T3：首条消息后由文本模型改名，超时 20 秒 |
| M6.5 | 往返移交并保留未提交改动 | 照 T3：只做本机到 worktree 的单向移交，不搬运改动 |
| M6.6 | Worktree 列表与移除 | 照 T3（比原推荐更严）：没有列表，做清理规则（默认关）、「Delete now」、清理报告与 T3 安全检查 |
| M6.6 管理列表（r5） | 没有列表 | 开发者 2026-12-04 要求：在 T3 清理规则之外加设置内 Worktrees 管理列表与逐个移除，安全检查与清理共用 |
| M6.6 清理资格（r5） | 早期清理仅比较提交相等，所有共享均保留 | 以 T3 `45e875bef542` 的 `storageCleanup.ts` §脉络分组与默认分支检查为准：使用已验证的默认 ref，按提交祖先关系判定，允许空闲的同一脉络共享；独立共享与无法验证的分离 HEAD 保留 |
| M6.10 工作树存储概览 | 第二轮前未纳入 | 开发者 2026-12-04 要求展示总占用、保护原因分组和可释放空间。参考 T3 #14761，按 s1code 管理列表扩展。 |
| M6.11 清理工作树的构建缓存 | 第二轮前未纳入 | 开发者 2026-12-04 要求在保留工作树的同时释放重复构建产物，偏离 T3。 |
| M6.12 预览并批量移除项目工作树 | 第二轮前未纳入 | 开发者 2026-12-04 要求项目级批量清理。参考 T3 #684，单项非强制检查是 s1code 的约束。 |
| 详情卡分组（2026-12-06） | 照 T3：环境行含机器与 worktree 选择，分支行只切换分支 | 开发者要求偏离 T3：环境行只管运行环境；分支行管检出位置（本地检出 / worktree）与分支。Git 快捷操作行照 T3 的分体行（主操作 + 箭头菜单 Commit / Push / Create PR，不可用项悬停说明原因），图标随动作变化（commit、推送、拉取）；PR 行与分支切换仍按 M7、M16.6–M16.7 接入 |
| M6.13 工作树存储预算 | 第二轮前未纳入 | 开发者 2026-12-04 要求主动执行存储预算，偏离 T3。 |
| M6.14 及时触发清理与低磁盘提醒 | 第二轮前未纳入 | 开发者 2026-12-04 要求及时回收并显示低磁盘提醒。事件触发扩展 T3 行为，阈值跟随 T3。 |
| M6.8 分离 HEAD 时的提交 | T3 允许在分离 HEAD 上从菜单提交改动 | 2026-12-05 验收决定（开发者授权评估）：s1code 要求先检出分支再提交，避免产生没有分支指向、容易被 `gc` 回收的提交；偏离 T3 |
| M7.H2 | 刷新到 T3 `v0.1.13` | 对齐 `89ba0007`，只新增 16 个 PR 工具与 8 个 Issue 工具 |
| M7 工具挂载 | `gh` 缺失或未登录时不挂载 | 照 T3：只在远端不是 GitHub 时隐藏，调用时返回 `cli-missing` 或 `cli-unauthenticated` |
| M7.6 | 从 Issue 新建对话 | T3 没有，移入 `LATER.8`（原推荐保留，按新原则收紧） |
| M10 | 错过的触发至多补跑一次 | 照 T3：`fixed_time` 超过 10 分钟宽限记为错过 |
| M10.3 | 线程菜单入口 | 照 T3 放在详情卡「Automations」区块，右键菜单只做跳转 |
| M9.1 | 围栏 `mermaid` 与 `html`，沙盒访问不到桥 | 只渲染 `mermaid`（按新原则收紧），围栏 `html` 移入 `LATER.8`；验收改为「桥只接受高度消息、没有任何能力」 |
| M12.12 | 选区随消息发送 | 结构照搬 `<t3_context>`，标签名改为 `s1_context` |
| M12.12（2026-12-04） | T3 只支持将选区加入主对话 | 开发者决定按 Cursor 的入口增加「加入侧聊」：使用当前线程最近聚焦且仍打开的侧聊，没有则新建；有选区时按 `⇧⌘S` 始终新建并带入选区 |
| M9.5 | 统一快捷键注册表 | 只登记 s1code 现有键，不改键 |
| M12.4 | 大体积输出「在工作台打开」 | T3 没有，移入 `LATER.8`（原推荐保留，按新原则收紧） |
| Provider 配置与状态（2026-12-06） | 各驱动自定探测与设置页 Agents | 开发者要求每个 provider 的配置流程、状态识别与运行行为全部照 T3：设置页改为 T3 的「智能体提供方」实例模型与添加向导，状态与认证字段照 `ServerProvider`；pi 保留 0.73.x 兼容 |
| OpenCode 1.x（2026-12-06） | T3 同时支持 1.x 与 2.x | 偏离 T3：只支持 2.x 及以上，旧版本在提供方状态里提示升级到最新版本 |
| 通用 ACP Registry 与本会话授权文案（2026-12-06） | T3 有 Registry 搜索、托管安装与按范围命名的本会话授权按钮 | 暂时搁置，不作为当前重点 |
| pi 跨目录恢复会话（2026-12-06） | T3 分叉历史继续 | 照 T3 |
| `dsh` 原生权限预设（2026-12-06） | T3 不设置 `DSH_PERMISSION_MODE`，`dsh` 默认 `workspace-write`，逐项审批档下仍会直接写入 | 偏离 T3（优化）：按档位设置 `DSH_PERMISSION_MODE`，换档时空闲重启并恢复会话，让「每次询问」名副其实；通用 ACP（如 `opencode acp`）不按厂商分支，仍取决于 Agent 自身配置 |
| 通用 ACP 与 `dsh` 权限档位（2026-12-06） | 只暴露原生档位 | 照 T3 `clientPolicy.ts` 在客户端执行四档策略，覆盖原「只暴露原生档位」规则；Agent 不发权限请求而直接写入时客户端无法拦截，与 T3 一致 |

## 待决定

| 事项 | T3 | 提议 |
| :--- | :--- | :--- |
| M14 项目管家 | T3 用 Labs Workflows 做仓库分诊 | 不搬 Workflows 引擎，以规则巡检加提议卡实现，参照 Orca |
