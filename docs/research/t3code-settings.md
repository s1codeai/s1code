# T3 Code 设置调研

取证日期为 2026-12-01。开源 main 浅克隆固定在 `f072e60e3d7313169d2ab5bafbafc06bbc0673bb`。本机 T3 Code (Beta) 的 bundle 版本为 `0.1.13`，解包了 `Contents/Resources/app.asar`，检查了 `apps/server/dist/client/assets` 及服务端包。安装包以实际 bundle 内容为准，版本号无法证明对应公开 tag。没有启动或驱动界面，也没有读取用户设置值。s1code 对照 `docs/ARCHITECTURE.md:339` 及当前驱动源码。

## 入口、顺序和数量

桌面菜单 **Settings…**，macOS 快捷键 **⌘+,**，其他桌面平台 **Ctrl+,**，也可以通过工作区设置入口进入。路由是 `/settings`，无子路由时重定向到 `/settings/general`。设置内用 **/** 或 **⌘/Ctrl+F** 搜索。桌面菜单见 `apps/desktop/src/window/DesktopApplicationMenu.ts:252`，重定向见 `apps/web/src/routes/_chat.settings.tsx:222`。

| 侧栏分组 | 顺序 |
|---|---|
| Preferences（标题隐藏） | General → Appearance → Chat → Diffs & pull requests → Keybindings → Voice → SnapShots |
| Agents | Providers → Threads → Browser → Devices → Scheduled tasks |
| Code | Projects → Source control & issues → Worktrees |
| Connections | Environments → Sharing & access → Secrets |
| More（标题隐藏） | Maintenance → Labs → About → Archive |

两版均有 **22 个侧栏入口**，Secrets 需当前连接的环境支持 secret providers，因此常态可能是 21 个。Diagnostics 与 Open source licenses 分别从 Maintenance 与 About 进入。直接数路由文件会把子页、重定向等一起计入。下方逐条对照了 **173 个固定设置搜索索引条目**，其中安装包索引匹配 **171 个**。条目包括分区锚点、只读状态和按钮。动态实例、逐命令快捷键和模型能力由数据生成，控件总数会随环境变化。固定索引对照没有发现安装版独有项。开源索引另含 `mcp-url` 和 `sidebar-row-layout`，这个差异只证明搜索入口差异。页面具体控件与索引并非一一对应。

开源入口见 `apps/web/src/components/settings/settingsSearch.ts:99`、`apps/web/src/components/settings/SettingsSidebarNav.tsx:96`。安装包证据为 `settingsSearch-x0nNMZmd.js:1`、`_chat.settings-HSK2JkV-.js:2`。公开源码可按固定提交查看。[T3 Code main 源码](https://github.com/pingdotgg/t3code/tree/f072e60e3d7313169d2ab5bafbafc06bbc0673bb)

## 持久化与作用域

| 简写 | 位置与用途 | 源码 |
|---|---|---|
| 客户端 | Electron 使用 T3 状态目录下 `client-settings.json`。Web 持久化键 `t3code:client-settings:v1`。当前客户端偏好通过设置 hook 读写。Chromium `~/Library/Application Support/t3code-v2/` 有 Preferences、Local/Session Storage 与缓存目录，它是 profile 目录 | `apps/desktop/src/app/DesktopEnvironment.ts:202`、`apps/desktop/src/settings/DesktopClientSettings.ts:77`、`apps/web/src/hooks/useSettings.ts:1` |
| 桌面 | 同目录 `desktop-settings.json`，桌面壳与更新等设置 | `apps/desktop/src/settings/DesktopAppSettings.ts:392` |
| 服务端 | 默认 `~/.t3/userdata/settings.json`，实际根随环境及运行模式变化。服务端解码、默认值回填并发布有效设置，客户端通过 `server.updateSettings` 更新，服务端持久化后通过变更流发布（`apps/server/src/ws.ts:2947`、`apps/server/src/serverSettings.ts:1622`）。项目覆盖通过 `projectSettingsOverrides[projectId]` 等字段保存 | `apps/server/src/config.ts:150`、`apps/server/src/serverSettings.ts:970`、`packages/contracts/src/settings.ts:1269` |
| 工作区 | 项目 checkout 中的 `t3.json` 可声明共享项目配置，部分设置按项目覆盖→环境默认→仓库配置或内置 fallback 求值，具体顺序看字段。例如 submodule 默认取仓库配置，再回退 recursive | `packages/shared/src/projectSettings.ts:1`、`packages/contracts/src/settings.ts:1597` |
| 快捷键 | 同环境状态目录 `keybindings.json` | `apps/server/src/config.ts:162` |
| SQLite | 状态库 `statev2.sqlite` 保存运行状态，例如项目、线程和会话状态。全局设置 schema 对应 JSON 文件 | `apps/server/src/config.ts:154` |
| 凭证 | schema 标注的密钥通过独立的服务端秘密存储。返回给客户端的是已配置状态。引用类型可由配置的 secret provider 解析 | `packages/contracts/src/settings.ts:698`、`apps/server/src/settingsSecrets.ts:1` |

## 核心设置逐项对照

安装包中 Provider 表单的附加证据见 `ProviderSettingsForm-DNiD_SbK.js:1`、`network-DUK9MIbu.js:1` 与服务端 `model-BI7kj950.mjs`。

源码列的 `S` 是 `packages/contracts/src/settings.ts`，`UI` 是 `apps/web/src/components/settings/`。本表条目开源均有。安装包固定索引对照见文末。布尔控件取值均为开/关。

| 分组 | key | 界面文案 | 控件 | 取值与默认 | 存储 | 生效 | 源码 | 开源 | s1code 现状 / 后端改动 |
|---|---|---|---|---|---|---|---|---|---|
| General | notificationMode | Thread notifications | 下拉 | off / notifications / sound / notifications-and-sound，默认 off | 客户端 | 线程状态事件触发系统通知或声音 | S:280、425，UI NotificationSettings.tsx:83 | 有 | 用已有线程事件，客户端做权限、聚焦抑制和去重 |
| General | inAppNotificationsEnabled | In-app notifications | 开关 | false | 客户端 | 应用内通知 | S:428 | 有 | 客户端订阅事件 |
| General | language | Language | 下拉 | locale 码或 system，默认 en | 客户端 | i18n | S:627 | 有 | 客户端 |
| General | timestampFormat | Time format | 下拉 | locale / 12-hour / 24-hour，默认 locale | 客户端 | 时间格式化 | S:75、597 | 有 | 客户端 |
| General | confirmThreadDelete | Delete confirmation | 开关 | true | 客户端 | 删除聊天前确认 | S:495 | 有 | 保留删除协议，增加客户端偏好 |
| General | confirmThreadArchive | Archive confirmation | 开关 | false | 客户端 | 内联归档二次确认 | S:493 | 有 | 客户端 |
| General | confirmThreadUnpin | Unpin confirmation | 开关 | false | 客户端 | 取消置顶确认 | S:496 | 有 | s1code 不做，侧边栏杂项 |
| General | confirmTerminalClose | Terminal close confirmation | 开关 | true | 客户端 | 关终端前确认 | S:494 | 有 | 客户端 |
| General | confirmQuit | Quit shortcut | 下拉 | direct / hold / double-click，默认 hold | 客户端 | 桌面壳拦截退出快捷键 | S:288、490 | 有 | 客户端 |
| Chat | sendShortcut | Send shortcut | 下拉 | enter / mod-enter-multiline / mod-enter，默认 enter | 客户端 | 多行和单行发送策略，Shift+Enter 换行 | S:544 | 有 | 客户端 |
| Chat | followUpBehavior | Follow-up behavior | 下拉 | queue / steer，默认 steer | 客户端 | 当前轮运行时，排队或发送 steering | S:547 | 有 | 需核对各驱动能力并经协议公开，支持队列和 steering 才显示对应选项 |
| Chat | composerRichTextEnabled | Rich text composer | 开关 | true | 客户端 | 编辑器渲染与交互 | S:543 | 有 | 客户端 |
| Chat | toolCallVisibility | Tool calls in chat | 下拉 | showAll / hideSuccessful / hideAll / zen，默认 showAll | 客户端 | 根据工具条目状态过滤渲染 | S:371、559 | 有 | 已有归一化工具条目，接客户端 |
| Chat | showSkillsInSlashMenu | Show skills in slash menu | 开关 | true | 客户端 | 过滤斜杠菜单 | S:554 | 有 | 依赖 provider 技能列表能力 |
| Chat | screenReaderAnnouncements / screenReaderWindowTitle | Screen reader announcements / window title | 下拉 / 开关 | status / messages / everything，默认 status；标题默认 false | 客户端 | 控制辅助技术播报和窗口标题 | S:562 | 有 | 客户端 |
| Diffs | diffLayout | Diff layout | 下拉 | stacked / split，默认 stacked | 客户端 | 更改 diff 双栏或上下布局 | S:79、499 | 有 | 已有 diff 数据，客户端 |
| Diffs | diffColorScheme | Diff colors | 下拉 | red-green / blue-orange，默认 red-green | 客户端 | 增删颜色 | S:429 | 有 | 客户端 |
| Diffs | diffIgnoreWhitespace | Hide whitespace changes | 开关 | true | 客户端 | 忽略纯空白变化 | S:498 | 有 | 客户端展示，若由 daemon 生成过滤后的 diff 则增加请求选项 |
| Diffs | diffFilesCollapsed | Default diff file state | 下拉 | true → Collapsed，false → Expanded | 客户端 | 文件初始展开状态 | S:497 | 有 | 客户端 |
| Diffs | proactivePanelsEnabled / pullRequestLinksOpenInApp | Open pull requests and changes panels proactively / Open pull requests in T3 Code | 开关 | false / true | 客户端 | 打开变化或 PR 面板、决定 PR 链接目标 | S:540、553 | 有 | 客户端 |
| Threads | defaultModelSelection / fallbackModelSelection | Model / Fallback model | 模型选择 | null / null，显式值含 instanceId、model、options | 服务端/项目 | 新线程默认选型，fallback 是另一项独立配置 | S:1501，UI ProjectDefaultsSettings.tsx:144 | 有 | 已可按轮选模型，需保存默认和覆盖并处理实例不可用 |
| Threads | defaultRuntimeMode | Permissions | 下拉 | approval-required / auto-accept-edits / auto / full-access，默认 full-access | 服务端/项目 | 新线程权限模式，由 driver 映射 | S:1506，packages/contracts/src/providerPolicy.ts:25 | 有 | 已有三档，缺 default 写入及 auto 档 |
| Threads | defaultThreadEnvMode | Workspace | 下拉 | 未设继承 t3.json，最终 local，可选 worktree | 服务端/项目 | 选择直接 checkout 或 worktree | S:1597，UI ProjectDefaultsSettings.tsx:229 | 有 | 已有工作区策略，增加项目默认 |
| Threads | responseStreamingMode | Response streaming | 下拉 | turn / paragraph，默认 paragraph | 服务端 | agent 增量输出发放策略 | S:1446 | 有 | 已有增量，需加按模式聚合 |
| Threads | sidebarAutoSettleAfterDays / sidebarAutoSettleOnMerge / sidebarAutoSettleKeepPullRequests | Auto-settle inactive threads / Auto-settle merged threads / Keep threads with a PR | 数字与开关 | 7 天 / true / false | 服务端 | 基于活动时间与 PR 状态自动归整 | S:107、1526、1565 | 有 | s1code 不做，侧边栏杂项 |
| Threads | snoozePresets / snoozeLimitedThreads / autoResumeLimitedThreads | Snooze options / Snooze until limits reset / Resume after usage limits | 列表 / 开关 | 1 小时、3 小时、今天 18:00、明天 09:00、周一 09:00 / false / false | 服务端 | 使用额度重置及延后时间恢复线程 | S:136、1533 | 有 | 若做额度恢复，增加重置事件与持久化任务；手动侧栏延后不做 |
| Threads | addProjectBaseDirectory / ghqCloneLayout | Add project starts in / Clone into host folders | 路径 / 开关 | 空 / false | 服务端 | 文件选择起点及 host/owner/repo 克隆结构 | S:1607 | 有 | 增加环境路径默认与克隆目录规则 |
| Threads | textGenerationModelSelection / threadTitleInstructions | Text generation model / Thread title instructions | 模型选择 / 文本 | Codex gpt-6-luna，low / 空 | 服务端/项目 | 独立给标题等轻量任务生成文本 | S:1610，packages/contracts/src/model.ts:140 | 有 | 建议统一文本生成配置与覆写 |
| Source control | defaultAutoPull / projectAutoPullOverrides | Automatically pull | 下拉/开关 | false / 空字典 | 服务端/项目 | 在适用工作区自动 pull | S:1491，UI ProjectDefaultsSettings.tsx:448 | 有 | Git 调度、分支状态与失败事件 |
| Source control | sourceControlWritingStyle / sourceControlWriterModelSelection | Commit and pull request writing / Source control writer model | 文本/模型选择 | 空对象 / null，未配模型继承普通生成模型 | 服务端/项目 | 将指令和实际变更送给文本生成器，产生 commit/PR 草稿 | S:1104、1631，UI SourceControlWritingSettings.tsx:1 | 有 | 增加生成接口、项目提示词与模型选择 |
| Source control | removeAgentCreditsOnMerge / pullRequestMergeMethod | Remove agent credits when merging / Default merge method | 开关/下拉 | false / null；merge、squash、rebase 受仓库能力约束 | 服务端/项目 | 合并时选策略、处理生成的署名 | S:1630、1643 | 有 | 接合并命令和项目默认 |
| Source control | reviewGuidesEnabled / reviewGuideModelSelection / reviewGuideInstructions | Review guides / Review guide model / Review guide instructions | 开关/选择/文本 | false / null / 空 | 服务端/项目 | 生成 review guide | S:1637 | 有 | P2，复用文本生成和 diff 读取 |
| Worktrees | worktreesDirectory | Worktree location | 路径 | 空表示 T3 home 下 worktrees | 服务端 | 新工作树落点，记录旧根用于识别 | S:1440，apps/server/src/config.ts:166，apps/server/src/worktreesDirectory.ts:12 | 有 | 已有 worktree，新增长期根目录设置及旧根识别 |
| Worktrees | newWorktreesStartFromOrigin | Start from remote | 开关 | true | 服务端 | 新工作树选远程基线 | S:1599，UI WorktreesSettings.tsx:52 | 有 | 已有工作区策略的远程起点能力，增加默认 |
| Worktrees | worktreeSubmodules | Submodules | 下拉 | recursive / top-level / none；未设继承项目，最终 recursive | 服务端/项目 | 创建后按模式初始化子模块 | S:1604，UI ProjectDefaultsSettings.tsx:609 | 有 | 增加策略枚举并传给 git checkout/worktree 流程 |
| Worktrees | branchNamingMode / branchNamePrefix / branchNameInstructions | Worktree branch naming | 下拉 / 文本 / 文本 | static / t3 / 空 | 服务端/项目 | static / semantic / custom 控制固定前缀或生成分支名 | S:1625，UI BranchNamingSettings.tsx:1 | 有 | 复用命名与生成服务，检查 Git ref 冲突 |
| Worktrees | worktreeCleanup / storageCleanup.worktree* | Worktree cleanup / Keep worktrees with local changes | 策略编辑器 | null 继承，off 或 custom；日期保留默认 null，合并、删除、未变化开关默认 false，本地保护默认 uncommitted-changes，可选 any-local-files、tracked-changes | 服务端/项目 | 清理任务按生命周期、Git 状态与保护选项判断 | S:1200、1395、1439 | 有 | 增加保留策略、扫描、去重与清理结果 |
| Worktrees | fastWorktreeCheckout | Fast worktree checkout | 开关 | false，macOS beta | 服务端 | 从缓存 checkout 克隆文件 | S:1442 | 有 | 可后置，需专门缓存与失效策略 |
| Maintenance | automaticGitFetchInterval | Git fetch interval | 秒数 | 30 秒 | 服务端 | 周期刷新远程分支状态 | S:1145、1572 | 有 | 增加可配置调度 |
| Maintenance | enableProviderUpdateChecks / continueThreadsAfterServerUpdate / keepAwakeWhileAgentsWork | Provider update checks / Continue threads after restarts / Keep awake while agents work | 开关 | true / true / true | 服务端 | 控制 CLI 更新检查、重启后恢复、运行期间防休眠 | S:1452 | 有 | 已可恢复原生会话；自动续跑、更新检查、电源抑制分别实现 |
| Maintenance | backgroundActivity / backgroundActivityProfile | Background activity | 策略编辑器 | 使用内置电源配置 | 服务端 | 前台状态和供电条件决定周期任务可否运行 | S:1176、1570 | 有 | 合并健康、Git 与后台调度策略 |
| Labs | promptSuggestionsEnabled | Suggest next prompt | 开关 | false | 服务端 | Codex 即时生效，Claude 下次重启生效 | S:1564，ClaudeAdapterV2.ts:2741 | 有 | 增加能力探测与建议事件 |

## Provider 设置与传输

Provider 页以环境和实例为作用域。实例信封是 `providerInstances[id]`，含 driver、displayName、accentColor、enabled、environment、usageAccess 与 driver 专属 config。两个相同 driver 的实例可以使用不同配置。模型选项在会话和新线程默认中的 `ModelSelection.options` 保存，支持项来自 catalog，和实例配置各有生命周期。

| 分组 | key | 界面文案 | 控件 | 取值与默认 | 存储 | 生效 | 源码 | 开源 | s1code 现状 / 后端改动 |
|---|---|---|---|---|---|---|---|---|---|
| 实例 | displayName / accentColor / enabled | Name / Accent color / Enable | 文本 / 颜色 / 开关 | 名称和颜色可省略，内置 driver 启用 | 服务端 | 更改实例显示及可用性 | packages/contracts/src/providerInstance.ts:79，UI ProviderInstanceCard.tsx:1 | 有 | `agents.toml` 已有 name/id；加启停 API。颜色属于外观，s1code 不做 |
| 实例 | environment | Environment variables | 键值列表 | 省略表示无覆盖；每行可标 sensitive 或引用秘密 | 服务端，敏感值独立 | 合并进实例子进程环境，探测与正式运行共用有效配置 | packages/contracts/src/providerInstance.ts:43、64、79，UI ProviderSettingsForm.tsx:1 | 有 | 已有 `agents.env`；增加覆盖顺序、脱敏读写、敏感引用与按实例重启 |
| 实例 | usageAccess | Usage access | 授权操作 | allowed / denied，未设代表尚未询问 | 服务端 | 控制读取 provider 本地使用记录及登录状态 | packages/contracts/src/providerInstance.ts:74 | 有 | 若做用量仪表板需专门权限与采集 |
| Claude / Codex | config.binaryPath | Binary path | 文本 | 裁剪空白，空回退 claude / codex | 服务端 | 同一 executable 用于 probe 与正式启动 | S:746、825 | 有 | 已有 `agents.toml` command；加编辑、验证与刷新 |
| Claude | config.homePath | CLAUDE_CONFIG_DIR path | 路径 | 空默认继承 env，最终 ~/.claude | 服务端 | 展开 ~；自定义目录给 `CLAUDE_CONFIG_DIR` | S:839，apps/server/src/provider/Drivers/ClaudeHome.ts:17 | 有 | `agents.env.CLAUDE_CONFIG_DIR` 可用，增加专门字段和优先级 |
| Codex | config.homePath / config.shadowHomePath | CODEX_HOME path / Shadow home path | 路径 | 两者默认空；普通 home 最终 ~/.codex | 服务端 | 有效 home 经 `CODEX_HOME`；shadow 分离账号 auth 并共享适用的状态，调整启动配置 | S:760，apps/server/src/provider/Drivers/CodexDriver.ts:198，CodexHomeLayout.ts | 有 | `agents.env.CODEX_HOME` 可用；多账号 home 隔离需设计 |
| Codex | config.setupMode | Use existing / managed | 引导流程 | existing / managed，未配置时可省略 | 服务端 | 现有 CLI/登录与 T3 管理安装或登录的路径不同 | S:748，UI CodexSetupSection.tsx:1 | 有 | 本机 CLI 与登录探测已有；托管安装与登录需另做 |
| Claude / Codex | config.launchArgs | Launch arguments | 参数编辑器 | 字符串，空 | 服务端 | Claude 解析到 SDK 字段与 extraArgs；Codex 解析后追加为单独 argv | S:777、850，ClaudeAdapterV2.ts:2640，apps/server/src/provider/codexLaunchArgs.ts:6 | 有 | 需 `Vec<String>` 或等价结构和两条驱动接入，探测消费相同参数 |
| Claude / Codex | config.customModels | Models / Custom models | 列表 | []，用户填写模型 ID 并可配置能力 | 服务端 | 与探测 catalog 合并，选择后进入模型字段 | S:784、846，UI ProviderModelsSection.tsx:1 | 有 | 已能选模型和探测；缺合并、能力验证与持久编辑 |
| Claude / Codex | favorites / providerModelPreferences | 模型收藏、排序、隐藏 | 交互列表 | 服务端 null 表示未迁移，客户端初始 [] / {} | 服务端 + 兼容客户端 | 模型选择器过滤排序 | S:386、531、1433 | 有 | 模型目录已有，增加设置 |
| Claude | config.autoCompactWindow | Auto-compact after | 文本 | 空使用 Claude 默认，否则 100000–1000000 token | 服务端 | SDK settings.env 的 `CLAUDE_CODE_AUTO_COMPACT_WINDOW` | S:861，ClaudeAdapterV2.ts:2717 | 有 | `agents.env` 可传变量，专门字段需合并 SDK settings |
| Claude | config.idleCompaction / idleCompaction | Compact idle threads | 下拉 | 实例 default；全局 onReturn / beforeCacheExpires / off，旧开关默认 false | 服务端 | 环境默认可被实例覆盖，长时间闲置并超过阈值后安排压缩 | S:795、874、1529、1772 | 有 | 需 idle 调度、上下文计量和压缩生命周期 |
| Claude | ModelSelection.options.effort / thinking | Effort / Thinking | 模型选择器 | 由模型声明；Default 让 Claude 选择，thinking 能力随模型变化 | 线程状态 / 环境或项目默认 | SDK effort、thinking、settings；运行中适用时更新 effort，切换 thinking 或清空 effort 重启会话 | ClaudeAdapterV2.ts:2441、2742、14238，ClaudeModelCatalog.ts:217 | 有 | 已用 adaptive summaries；缺每轮参数、动态能力和重启策略 |
| Claude | ModelSelection.options.fastMode | Fast mode | 模型选择器开关 | 由模型声明，未选沿用当前设置 | 线程状态 / 环境或项目默认 | SDK flag settings，可更新现存会话 | ClaudeAdapterV2.ts:2454、14238 | 有 | 加模型能力与 SDK 控制等价实现 |
| Codex | ModelSelection.options.reasoningEffort | Reasoning | 模型选择器 | `model/list` 的 supportedReasoningEfforts，默认 catalog defaultReasoningEffort，T3 可覆写少数模型 | 线程状态 / 环境或项目默认 | `turn/start.effort`，Plan 的 settings.reasoning_effort 与之一致 | apps/server/src/provider/CodexProvider.ts:262，CodexAdapterV2.ts:983、1045 | 有 | 当前 wire 只有少数模型的固定 effort；需接受并验证用户选择 |
| Codex | ModelSelection.options.serviceTier / 旧 fastMode | Service Tier | 模型选择器 | Standard + catalog 返回层级，兼容旧 additionalSpeedTiers；可由 config.toml 提供有效值 | 线程状态 / 环境或项目默认 | `turn/start.serviceTier`；活跃会话可 `thread/settings/update`；订阅共享路径省略 | CodexProvider.ts:277、430、823，CodexAdapterV2.ts:986、8664 | 有 | 增加能力描述、字段和兼容处理 |
| Claude / Codex | defaultRuntimeMode | Permissions | 下拉 | 四档见下表 | 服务端/项目/线程 | Claude SDK permissionMode；Codex JSON-RPC 权限字段 | packages/contracts/src/providerPolicy.ts:25，ClaudeAdapterV2.ts:3908，CodexAdapterV2.ts:868 | 有 | 已有三档，需 Auto 档与默认配置 |
| Provider 高级 | providerHealthRefreshInterval | Health check interval | 秒数 | 默认 300 秒 | 服务端 | 调度刷新 CLI、认证和可用模型；可手动刷新 | S:1146、1577，UI ProviderSettingsPanel.tsx | 有 | 已有 5 分钟探测，增加可配间隔及立即刷新 |
| Provider | 状态（派生） | Provider status / Refresh provider status | 状态及按钮 | 版本、可用性、登录状态、能力随探测变化 | 状态聚合，凭证仍在 provider 或独立秘密存储 | Claude 版本和 SDK 初始化；Codex 短命 app-server 读 account 和 model | apps/server/src/provider/ClaudeProvider.ts:696、817，CodexProvider.ts:763、990 | 有 | 已有 probe 与 `AgentInfo.status`，可补版本、错误详情及能力列表 |
| Provider | textGenerators / usageLimitSources | Text generators / Usage providers | 动态实例列表 | {} / {} | 服务端，密钥单独保存 | 独立文本生成 service、HTTP 用量来源或 CLIProxyAPI hub | S:1659，`_chat.settings.providers-CEsjrXd8.js:1` | 有 | 保留为后续范围，文本生成可先复用现有两个 driver |

### 命令与消息边界

- **Claude Code**。公开 main 由 `ClaudeAdapterV2` 调用 Claude Agent SDK。driver 解析实际 executable 和环境，adapter 编译 model 为 API 模型 ID，给 SDK 的 `pathToClaudeCodeExecutable`、`env`、`model`、`effort`、`thinking`、`permissionMode` 等。额外参数中的 `--add-dir`、`--plugin-dir`、`--settings`、`--append-system-prompt` 有专门转换，其余经 `extraArgs` 交给 SDK。T3 在初始化时给 SDK system prompt 附加片段。s1code 当前直接启动 CLI，已有 `--output-format stream-json --input-format stream-json`、`--model=…`、`--permission-mode=…`、`--resume=…`。新增选项时要复核 SDK 实际会生成的 argv 或控制消息。公开 main 的 SDK 调用与 s1code 的直接实现分别见 `ClaudeAdapterV2.ts:2638` 与 `crates/s1-claude/src/launch.rs:117`。
  安装包 SDK 中已核对实际线格式：初始 argv 包括 `--effort=<值>`、`--thinking=adaptive` 或 `--thinking=disabled`、`--thinking-display=<值>`、`--model=<ID>`、`--permission-mode=<值>` 与必要的 `--settings`。运行期 SDK 发 stream-json 控制请求，子类型 `apply_flag_settings` 携带 effortLevel / fastMode，另有 `set_model` 和 `set_permission_mode`。证据为 `apps/server/dist/sdk-DZX4LfOe.mjs:45083、45131、46157、46218、46232`。

- **Codex**。启动向量为 `<binary> app-server -c thread_unload_delay_secs=0 …`，额外参数为 tokenized argv，非空 `T3CODE_CODEX_LAUNCH_ARGS` 优先于实例文本。T3 在 strict config 且版本未知或低于 0.154.0 时省略内置 unload-delay 配置。有效实例环境提供 `CODEX_HOME`。启动后先 `initialize`，调用 `thread/start` 或 `thread/resume` 绑定原生会话，`turn/start` 发送所选模型、effort、serviceTier、approvalPolicy、approvalsReviewer、sandboxPolicy 等。检查路径用 `account/read`、`model/list` 获取账号及能力。当前 s1code 的 app-server 跨线程共享，新增多个 Codex 实例时，应按有效实例配置隔离进程池，并保持原生 thread ID 归属。见 `apps/server/src/provider/codexLaunchArgs.ts:6`、`CodexAdapterV2.ts:1035、2077`、`crates/s1-codex/src/rpc.rs:96、369`、`crates/s1-codex/src/wire.rs:147`。
- **默认模型与每轮选项**。项目或环境设置给新线程提供选择，已开始线程保留自身选择。模型能力控制 effort、thinking、Service Tier 的可见性。指定模型时 Claude 经 SDK，Codex 经 JSON-RPC 字段。实例 home 控制 provider 自己配置的默认值，与 T3 的新线程默认选择独立。
- **安装包中核实名称的其他 Provider**。Antigravity、Cursor、OpenCode、Kiro、Muse Code、Pi、Grok、fx、ACP Registry。ACP Registry 的具体名单由注册表加载。名称证据为安装包 `utils-BRWZdN09.js:1` 的驱动元数据，以及 `_chat.settings.providers-CEsjrXd8.js:1` 和其他 Provider UI chunk。s1code 保持 Claude/Codex 两家。

| T3 RuntimeMode | Claude SDK 权限路径 | Codex turn/start |
|---|---|---|
| `approval-required` | `default` | `untrusted` / `user` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `user` / `workspaceWrite` |
| `auto` | `auto` | `on-request` / `auto_review` / `workspaceWrite` |
| `full-access` | `bypassPermissions`，且 SDK 启用对应授权标志 | `granular`（保留 MCP elicitation）/ `user` / `dangerFullAccess` |

权限表来自 `ClaudeAdapterV2.ts:3872、3908` 和 `CodexAdapterV2.ts:868`。s1code 当前三档见 [架构 §9.1](../ARCHITECTURE.md#91-接入方式与注册表)。新增默认项时要区分新线程初始化、已打开线程切换与原生会话 resume。

### 提交说明与 PR 模板

`sourceControlWritingStyle.mode` 取 `repo_conventions`（默认）、`conventional_commits`、`custom`，`customInstructions` 默认空，`followChangeRequestTemplates` 默认 true，可在项目层覆盖。旧版本的纯字符串解码为自定义指令。参见 `S:1098–1134`。这些字段调节生成稿的提示内容，Git 仓库中的模板与 commit/PR 最终操作各自照常生效。

## 键盘快捷键

Settings → Keybindings 可以搜索、录入、取消绑定、恢复默认，及打开环境里的 `keybindings.json`。格式为按序 JSON 数组，每条 `{ "key": "mod+j", "command": "terminal.toggle", "when": "terminalOpen && !terminalFocus" }`，`when` 可选。条件接受 `!`、`&&`、`||` 和括号。同一按键最后一条匹配规则获胜。默认规则可随升级补入，保留用户自定义。macOS 的 mod 是 Cmd，Windows/Linux 是 Ctrl。配置修改需要时可用客户端本地文件；只有要跨客户端共享环境规则时才需 daemon 的校验、写入和变更通知。源码见 `packages/shared/src/keybindings.ts:58`、`packages/contracts/src/keybindings.ts:1`、`apps/server/src/keybindings.ts:1`、`docs/user/keybindings.md:48`。

| 分类 | 默认绑定摘要 |
|---|---|
| Workspace | mod+b 侧栏，F6 / Shift+F6（也有 mod 变体）移动焦点，mod+[ / mod+] 导航，mod+alt+b 右面板，mod+alt+e 最大化，mod+shift+b 线程面板 |
| 终端 | mod+j 显隐；聚焦 terminal 时 mod+n 新建、mod+w 关闭、mod+d / mod+shift+d 分屏；Mac cmd+shift+[ / ] 切换，非 Mac ctrl+alt+[ / ] |
| 右面板和 diff | mod+t 新页（右面板已打开时），mod+w 关闭，mod+shift+t 重开，mod+d 切换 diff（终端外） |
| 命令与查找 | mod+k 命令面板，mod+p 文件选择，mod+shift+f 项目搜索，mod+f 聊天搜索（终端和预览外），mod+o 打开常用编辑器 |
| 输入与新线程 | mod+n / mod+shift+o 新建，mod+shift+n 新建本地，mod+alt+n 无项目新建；mod+Enter 运行时相反的 queue/steer 或草稿后台发送；mod+alt+Enter 后台发送或发完新建，mod+shift+Enter 发送队首，alt+↑ 编辑队列 |
| 选择 | mod+shift+m 模型，+h 环境，+e effort，+a 权限，+x 工作区，+g Git 分支，+l 上一工作树；模型选择器内 mod+shift+↑/↓ 切换 provider |
| 线程 | mod+shift+[ / ] 上/下一条，mod+shift+c 复制引用，mod+shift+k 复制 PR 号，mod+shift+s 归整，mod+shift+p 置顶，mod+z 撤销；桌面 mod+1–9 按上下文跳线程或模型 |
| 用量 | mod+u 打开；用量页 c / t / l 切视图，mod+shift+1–4 切周期 |
| s1code 不做 | 预览 mod+shift+j、聚焦时 mod+r / l / f / = / + / - / 0；主题 mod+alt+a、mod+alt+shift+a / t；语音 mod+shift+d |

## s1code 不做的类别

- **主题 / 外观主题**。配色、主题导入与社区主题、玻璃透明度、字体主题、外观关联的微调、面板动画。
- **侧边栏杂项功能**。项目分组和顺序、Working 区、行布局、多行行、侧栏自动归整、置顶确认。
- **快照**。SnapShots、全局截图键、读取辅助功能文字、闪光、音效和动画。
- **语音**。麦克风、听写键、本地与云端转录、模型/硬件/语言、词典、降噪及清理。
- **设备**。设备来源、模拟器、EAS、Simlock、Agent 设备访问。
- **浏览器**。浏览器 profile、录制、打开方式、搜索引擎、Agent 浏览器访问。
- **预览窗口**。HTML 预览宽度、浮窗、默认 viewport/zoom/appearance、预览隧道及浏览器预览快捷键。

## s1code 当前分支已有协议骨架

`crates/s1-protocol/src/settings.rs:11` 已定义 Agent 和权限默认值，缺权限值时回退到 `approval-required`。同文件 :20 已声明实例 enabled、binary_path、home_dir、env、custom_models、hidden_models、default_model、default_effort 与 service_tier。 `crates/s1-protocol/src/ops.rs:242` 声明了 `settings.get` 和 `settings.update`，`crates/s1-protocol/src/event.rs:214` 声明了 SettingsChanged。当前 checkout 搜索这些符号只发现协议声明，尚未看到 daemon 的 handler 或实际存储。 `crates/s1-provider/src/driver.rs:101` 已有 session options 载体，Codex wire 当前仍从模型推导固定 effort。实施时优先接通这些结构并补缺字段；动态更新还需要与 `agents.toml` 的优先级和兼容规则。

## 可借鉴行为和后端优先级

- **Git 文案**。把 commit/PR 写作提示词、专用模型、仓库模板和 PR review 文案建模为可继承配置，加一个返回草稿的文本生成接口。
- **Worktree**。创建前求值分支命名、工作树根、远程起点和子模块，清理时结合 thread 状态与 Git 本地改动保护。
- **Git 后台动作**。fetch 与 pull 各自维护策略，避免后台拉取与用户操作或 agent 工作交错。
- **通知**。通过已有线程事件驱动客户端系统通知、声音及应用内提示。
- **发送键与运行中追发**。发送快捷键在客户端处理，排队和 steer 由 daemon 根据 provider 能力决定。
- **时间戳、确认和 diff**。这些偏好主要影响渲染和操作入口；复用现有事件和数据。
- **优先实现后端**。先提供有作用域的设置读写与变更事件、实例配置/probe 一致性、模型能力与参数透传，再加项目 Git/worktree 默认、独立文本生成和后台任务。多个 Codex 实例需会话和进程隔离，配置写入需原子化并保留旧格式迁移。

## 固定设置搜索索引对照

下表记录两份产物的固定搜索条目，用于定位分区、可见设置或操作。ID 是 UI 搜索锚点。上方核心表给出已追踪的持久化 key 与协议。索引中的动态快捷命令、驱动和主机表单不展开。每项位置指 `apps/web/src/components/settings/settingsSearch.ts` 中的注册行；安装证据为 `settingsSearch-x0nNMZmd.js:1`。开源独有搜寻项的可见控件差异仍需进一步确认。其余尚未逐一核实的控件默认、服务端消费和 s1code 映射以此索引保留证据，不从 ID 推断。

| 页面 | 搜索 ID | 文案 | 开源行 | 安装包索引 |
|---|---|---|---|---|
| general | `project-grouping` | Project grouping | 487 | 有 |
| general | `project-order` | Project order | 493 | 有 |
| general | `working-shelf` | Working section | 519 | 有 |
| general | `thread-notifications` | Thread notifications | 778 | 有 |
| general | `in-app-notifications` | In-app notifications | 784 | 有 |
| general | `language` | Language | 790 | 有 |
| general | `time-format` | Time format | 800 | 有 |
| general | `unpin-confirmation` | Unpin confirmation | 946 | 有 |
| general | `archive-confirmation` | Archive confirmation | 952 | 有 |
| general | `delete-confirmation` | Delete confirmation | 958 | 有 |
| general | `terminal-close-confirmation` | Terminal close confirmation | 964 | 有 |
| general | `quit-confirmation` | Quit shortcut | 970 | 有 |
| appearance | `color-scheme` | Color scheme | 347 | 有 |
| appearance | `theme` | Themes | 354 | 有 |
| appearance | `setting-appearance-contrast` | Contrast | 362 | 有 |
| appearance | `setting-glass-opacity` | Glass opacity | 369 | 有 |
| appearance | `chat-width` | Chat width | 383 | 有 |
| appearance | `html-preview-width` | HTML preview width | 389 | 有 |
| appearance | `thread-details-items` | Thread details | 395 | 有 |
| appearance | `sidebar-row-layout` | Sidebar thread rows | 405 | 无同 ID |
| appearance | `effort-display` | Effort display | 415 | 有 |
| appearance | `math-rendering` | Render math | 421 | 有 |
| appearance | `panel-animations` | Panel animations | 427 | 有 |
| appearance | `environment-identification` | Environment identification | 432 | 有 |
| appearance | `interface-font` | Interface font | 439 | 有 |
| appearance | `prompt-font` | Prompt font | 445 | 有 |
| appearance | `code-font` | Code font | 451 | 有 |
| appearance | `terminal-font` | Terminal font | 457 | 有 |
| appearance | `separate-fonts` | Separate fonts | 463 | 有 |
| appearance | `font-smoothing` | Font smoothing | 469 | 有 |
| appearance | `word-wrap` | Word wrap | 476 | 有 |
| appearance | `composer-context` | Composer context | 482 | 有 |
| chat | `tool-call-visibility` | Tool calls in chat | 540 | 有 |
| chat | `screen-reader-announcements` | Screen reader announcements | 550 | 有 |
| chat | `screen-reader-window-title` | Screen reader window title | 560 | 有 |
| chat | `skills-in-slash-menu` | Show skills in slash menu | 839 | 有 |
| chat | `composer-rich-text` | Rich text composer | 845 | 有 |
| chat | `send-shortcut` | Send shortcut | 851 | 有 |
| chat | `follow-up-behavior` | Follow-up behavior | 857 | 有 |
| chat | `side-thread-open-target` | Open subagents and side chats in | 863 | 有 |
| diffs | `diff-color-scheme` | Diff colors | 375 | 有 |
| diffs | `hide-whitespace-changes` | Hide whitespace changes | 813 | 有 |
| diffs | `default-diff-file-state` | Default diff file state | 819 | 有 |
| diffs | `diff-layout` | Diff layout | 825 | 有 |
| diffs | `proactive-panels` | Open pull requests and changes panels proactively | 831 | 有 |
| diffs | `pull-request-links-open-in-app` | Open pull requests in T3 Code | 1258 | 有 |
| keybindings | `keybindings` | Keybindings | 1067 | 有 |
| voice | `voice-transcription-destination` | Transcribe with | 624 | 有 |
| voice | `voice-microphone` | Microphone | 634 | 有 |
| voice | `dictation-shortcut-mode` | Dictation shortcut | 640 | 有 |
| voice | `speech-language` | Transcription language | 646 | 有 |
| voice | `speech-dictionary` | Dictionary | 652 | 有 |
| voice | `speech-project-dictionary` | Project dictionary | 661 | 有 |
| voice | `speech-post-processing-model` | Cleanup model | 670 | 有 |
| voice | `speech-correction-word` | Correction cue | 677 | 有 |
| voice | `speech-silence-filtering` | Silence filtering | 683 | 有 |
| voice | `remove-filler-words` | Remove filler words | 689 | 有 |
| voice | `speech-post-processing` | Clean up transcripts | 695 | 有 |
| voice | `speech-models` | Transcription models | 701 | 有 |
| voice | `speech-hardware` | Transcription hardware and model unloading | 711 | 有 |
| voice | `speech-streaming` | Streaming transcription | 717 | 有 |
| voice | `microphone-test` | Test microphone | 725 | 有 |
| voice | `transcription-test` | Test model | 731 | 有 |
| snap-shot | `snap-shot-enabled` | SnapShots | 1074 | 有 |
| snap-shot | `snap-shot-accessibility` | Include app text | 1080 | 有 |
| snap-shot | `snap-shot-shortcut` | Capture shortcut | 1089 | 有 |
| snap-shot | `snap-shot-sound` | Capture sound | 1095 | 有 |
| snap-shot | `snap-shot-flash` | Capture flash | 1101 | 有 |
| snap-shot | `snap-shot-animations` | Capture animations | 1107 | 有 |
| providers | `compact-idle-threads` | Compact idle threads | 745 | 有 |
| providers | `providers` | Providers | 1113 | 有 |
| providers | `usage-providers` | Usage providers | 1124 | 有 |
| providers | `text-generators` | Text generators | 1135 | 有 |
| providers | `provider-health-check-interval` | Health check interval | 1147 | 有 |
| threads | `project-defaults` | Project defaults and overrides | 306 | 有 |
| threads | `default-model` | Default model | 323 | 有 |
| threads | `fallback-model` | Fallback model | 330 | 有 |
| threads | `default-permissions` | Permissions | 338 | 有 |
| threads | `snooze-options` | Snooze options | 499 | 有 |
| threads | `snooze-limited-threads` | Snooze until limits reset | 507 | 有 |
| threads | `auto-resume-limited-threads` | Resume after usage limits | 513 | 有 |
| threads | `auto-settle-inactive-threads` | Auto-settle inactive threads | 737 | 有 |
| threads | `auto-settle-merged-threads` | Auto-settle merged threads | 752 | 有 |
| threads | `keep-threads-with-pull-requests` | Keep threads with a PR | 760 | 有 |
| threads | `days-before-auto-settle` | Days of inactivity before auto-settle | 769 | 有 |
| threads | `response-streaming` | Response streaming | 806 | 有 |
| threads | `new-threads` | New threads | 911 | 有 |
| threads | `add-project-starts-in` | Add project starts in | 932 | 有 |
| threads | `ghq-clone-layout` | Clone into host folders | 939 | 有 |
| threads | `text-generation-model` | Text generation model | 977 | 有 |
| threads | `thread-title-instructions` | Thread title instructions | 984 | 有 |
| browser | `agent-browser-access` | Agent browser access | 1161 | 有 |
| browser | `browser-profiles` | Browser profiles | 1199 | 有 |
| browser | `browser-default-profile` | Default browser profile | 1205 | 有 |
| browser | `browser-default-viewport` | Default browser viewport | 1211 | 有 |
| browser | `browser-default-zoom` | Default browser zoom | 1217 | 有 |
| browser | `browser-default-appearance` | Default browser appearance | 1223 | 有 |
| browser | `browser-recording-frame-rate` | Browser recording frame rate | 1229 | 有 |
| browser | `browser-recording-key-presses` | Show key presses in recordings | 1234 | 有 |
| browser | `browser-recording-mouse-presses` | Show mouse presses in recordings | 1240 | 有 |
| browser | `browser-link-target` | Open links in | 1246 | 有 |
| browser | `browser-search-engine` | Search engine | 1252 | 有 |
| browser | `browser-auto-show-floating-preview` | Auto-show floating preview | 1266 | 有 |
| devices | `device-sources` | Device sources | 1168 | 有 |
| devices | `agent-device-access` | Agents can use devices | 1178 | 有 |
| devices | `device-hub` | Use devices | 1185 | 有 |
| devices | `device-platform-support` | Local simulators | 1192 | 有 |
| scheduled-tasks | `scheduled-tasks` | Scheduled tasks | 1156 | 有 |
| projects | `project-overview` | Project overview | 313 | 有 |
| projects | `project-actions` | Actions | 1387 | 有 |
| projects | `project-repositories` | Repositories | 1394 | 有 |
| source-control | `automatic-pull` | Automatically pull | 1272 | 有 |
| source-control | `remove-agent-credits-on-merge` | Remove agent credits when merging | 1279 | 有 |
| source-control | `pull-request-merge-method` | Default merge method | 1288 | 有 |
| source-control | `issue-trackers` | Issue trackers | 1295 | 有 |
| source-control | `source-control` | Source control | 1302 | 有 |
| source-control | `source-control-writing-style` | Commit and pull request writing | 1331 | 有 |
| source-control | `follow-change-request-templates` | Follow pull request templates | 1342 | 有 |
| source-control | `source-control-writer-model` | Source control writer model | 1351 | 有 |
| source-control | `review-guides` | Review guides (beta) | 1361 | 有 |
| source-control | `review-guide-model` | Review guide model | 1368 | 有 |
| source-control | `review-guide-instructions` | Review guide instructions | 1378 | 有 |
| worktrees | `storage-worktree-keep-when` | Keep worktrees with local changes | 257 | 有 |
| worktrees | `storage-worktrees` | Worktree cleanup | 276 | 有 |
| worktrees | `storage-worktrees-location` | Worktree location | 288 | 有 |
| worktrees | `worktree-submodules` | Submodules | 918 | 有 |
| worktrees | `start-from-origin` | Start from remote | 925 | 有 |
| worktrees | `worktree-branch-naming` | Worktree branch naming | 1322 | 有 |
| connections | `local-environment` | Local environment | 1407 | 有 |
| connections | `linked-environments` | Linked environments | 1512 | 有 |
| connections | `remote-environments` | Environments | 1520 | 有 |
| connections | `load-balancing` | Load balancing | 1526 | 有 |
| connections | `pull-request-routing` | Pull request sharing | 1536 | 有 |
| access | `environment-icon` | Environment icon | 1400 | 有 |
| access | `network-access` | Network access | 1414 | 有 |
| access | `tailscale-https` | Tailscale HTTPS | 1422 | 有 |
| access | `wsl-backend` | WSL backend | 1431 | 有 |
| access | `t3-connect` | T3 Connect | 1445 | 有 |
| access | `mcp-url` | MCP URL | 1455 | 无同 ID |
| access | `connect-device-approval` | Require approval for new devices | 1463 | 有 |
| access | `hold-webhooks-while-offline` | Hold webhooks while offline | 1474 | 有 |
| access | `publish-agent-activity` | Publish agent activity | 1484 | 有 |
| access | `preview-tunnel` | Preview tunnel | 1493 | 有 |
| access | `connections-environment` | This machine | 1502 | 有 |
| secrets | `secret-providers` | Secret providers | 1544 | 有 |
| secrets | `secret-providers-add` | Add secret provider | 1551 | 有 |
| maintenance | `storage-delete-now` | Delete now | 269 | 有 |
| maintenance | `storage-artifacts` | Artifacts and logs | 295 | 有 |
| maintenance | `provider-update-checks` | Provider update checks | 873 | 有 |
| maintenance | `continue-threads-after-server-update` | Continue threads after restarts | 882 | 有 |
| maintenance | `keep-awake-while-agents-work` | Keep awake while agents work | 893 | 有 |
| maintenance | `background-activity` | Background activity | 900 | 有 |
| maintenance | `diagnostics` | Diagnostics | 1038 | 有 |
| maintenance | `git-fetch-interval` | Git fetch interval | 1311 | 有 |
| diagnostics | `telemetry-export` | OpenTelemetry export | 1030 | 有 |
| labs | `boring-sidebar` | Boring sidebar (group by project) | 525 | 有 |
| labs | `boring-sidebar-multiline` | Two-line folder rows | 531 | 有 |
| labs | `guest-links` | Guest links | 570 | 有 |
| labs | `linked-environments-beta` | Linked environments | 577 | 有 |
| labs | `workflows-beta` | Workflows | 584 | 有 |
| labs | `workflow-skipped-runs` | Skipped runs kept | 591 | 有 |
| labs | `prompt-suggestions-beta` | Suggest next prompt | 600 | 有 |
| labs | `simlock-hosts` | Simlock device hosts (alpha) | 607 | 有 |
| labs | `worktree-fast-checkout` | Fast worktree checkout | 616 | 有 |
| labs | `agent-feedback` | Agent feedback | 1051 | 有 |
| about | `app-version` | Version | 991 | 有 |
| about | `update-track` | Update track | 997 | 有 |
| about | `cli-command` | t3 command | 1004 | 有 |
| about | `mobile-app` | Mobile app | 1011 | 有 |
| about | `welcome-page` | Welcome page | 1017 | 有 |
| about | `privacy-policy` | Privacy policy | 1024 | 有 |
| about | `open-source-licenses` | Open source licenses | 1061 | 有 |
| archived | `archive` | Archived threads | 1559 | 有 |

## Schema 字段索引

以下为核心表与搜索索引之外的补充审计资料。逐行保留开源配置 schema 的类型及默认表达式，包括兼容、派生、只可通过配置文件编辑的字段。类型引用保留源码名称，表达式中的常量在同一文件或其 import 指向的文件展开。此附录按存储分类，与前面的 UI 项计数分开。

### ClientSettingsSchema（客户端）

| 字段 | 类型与默认表达式 | settings.ts 行 |
|---|---|---|
| `notificationMode` | `NotificationMode.pipe( Schema.withDecodingDefault(Effect.succeed("off" as const)), )` | 425 |
| `inAppNotificationsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 428 |
| `diffColorScheme` | `DiffColorScheme.pipe( Schema.withDecodingDefault(Effect.succeed("red-green" as const)), )` | 429 |
| `chatWidth` | `ChatWidth.pipe(Schema.withDecodingDefault(Effect.succeed("comfortable" as const)))` | 432 |
| `htmlPreviewWidth` | `HtmlPreviewWidth.pipe( Schema.withDecodingDefault(Effect.succeed("chat" as const)), )` | 433 |
| `effortDisplay` | `EffortDisplay.pipe(Schema.withDecodingDefault(Effect.succeed("label" as const)))` | 436 |
| `loadBalancingEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 437 |
| `loadBalancingWeights` | `LoadBalancingWeights.pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 438 |
| `appearanceContrast` | `AppearanceContrast.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_APPEARANCE_CONTRAST)), )` | 439 |
| `panelAnimationDurationMs` | `PanelAnimationDurationMs.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PANEL_ANIMATION_DURATION_MS)), )` | 443 |
| `browserDefaultViewport` | `PreviewViewportSetting.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_VIEWPORT)), )` | 446 |
| `browserDefaultZoomFactor` | `PreviewZoomFactor.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PREVIEW_ZOOM_FACTOR)), )` | 449 |
| `browserDefaultAppearance` | `PreviewAppearancePreference.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PREVIEW_APPEARANCE)), )` | 452 |
| `browserRecordingFrameRate` | `BrowserRecordingFrameRate.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_RECORDING_FRAME_RATE)), )` | 455 |
| `browserRecordingShowKeyPresses` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 458 |
| `browserRecordingShowMousePresses` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 461 |
| `browserLinkTarget` | `BrowserLinkTarget.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_LINK_TARGET)), )` | 465 |
| `browserSearchEngine` | `BrowserSearchEngine.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_SEARCH_ENGINE)), )` | 469 |
| `browserCustomSearchUrl` | `BrowserCustomSearchUrl.pipe( Schema.withDecodingDefault(Effect.succeed("")), )` | 474 |
| `browserAutoShowFloatingPreview` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_AUTO_SHOW_FLOATING_PREVIEW)), )` | 478 |
| `browserProfiles` | `Schema.Array(BrowserProfile).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 482 |
| `browserDefaultProfileId` | `BrowserProfileId.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_PROFILE_ID)), )` | 486 |
| `confirmQuit` | `QuitConfirmationModeSetting.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_QUIT_CONFIRMATION_MODE)), )` | 490 |
| `confirmThreadArchive` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 493 |
| `confirmTerminalClose` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 494 |
| `confirmThreadDelete` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 495 |
| `confirmThreadUnpin` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 496 |
| `diffFilesCollapsed` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 497 |
| `diffIgnoreWhitespace` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 498 |
| `diffLayout` | `DiffLayout.pipe(Schema.withDecodingDefault(Effect.succeed(DEFAULT_DIFF_LAYOUT)))` | 499 |
| `environmentIdentificationMode` | `EnvironmentIdentificationMode.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_ENVIRONMENT_IDENTIFICATION_MODE)), )` | 500 |
| `glassOpacity` | `GlassOpacity.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_GLASS_OPACITY)), )` | 503 |
| `fontSizeInterface` | `InterfaceFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_INTERFACE_FONT_SIZE)), )` | 506 |
| `fontSizePrompt` | `PromptFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PROMPT_FONT_SIZE)), )` | 509 |
| `fontSizeCode` | `CodeFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_CODE_FONT_SIZE)), )` | 512 |
| `fontSizeTerminal` | `TerminalFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_TERMINAL_FONT_SIZE)), )` | 515 |
| `fontFamilyCode` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 518 |
| `fontFamilyComposer` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 519 |
| `fontFamilySans` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 520 |
| `fontFamilyTerminal` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 521 |
| `fontSmoothing` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 523 |
| `onboardingCompletedAt` | `Schema.NullOr(Schema.String).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 525 |
| `persistComposerContextStrip` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 528 |
| `favorites` | `ModelFavorites.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 532 |
| `providerModelPreferences` | `ProviderModelPreferences.pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 533 |
| `pullRequestMergeMethodOverrides` | `Schema.Record( TrimmedNonEmptyString, PullRequestMergeMethod, ).pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 536 |
| `pullRequestLinksOpenInApp` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 541 |
| `composerRichTextEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 543 |
| `sendShortcut` | `Schema.Literals(["enter", "mod-enter-multiline", "mod-enter"]).pipe( Schema.withDecodingDefault(Effect.succeed("enter")), )` | 544 |
| `followUpBehavior` | `Schema.Literals(["queue", "steer"]).pipe( Schema.withDecodingDefault(Effect.succeed("steer")), )` | 547 |
| `sideThreadOpenTarget` | `SideThreadOpenTarget.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDE_THREAD_OPEN_TARGET)), )` | 550 |
| `proactivePanelsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 553 |
| `showSkillsInSlashMenu` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 554 |
| `boringSidebarEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 555 |
| `boringSidebarMultilineRows` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 556 |
| `toolCallVisibility` | `ToolCallVisibility.pipe( Schema.withDecodingDefault(Effect.succeed("showAll" as const)), )` | 559 |
| `screenReaderAnnouncements` | `ScreenReaderAnnouncements.pipe( Schema.withDecodingDefault(Effect.succeed("status" as const)), )` | 562 |
| `screenReaderWindowTitle` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 565 |
| `threadDetailsUsageEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 567 |
| `threadDetailsItems` | `Schema.Record(Schema.String, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 570 |
| `threadDetailsOrder` | `Schema.Array(Schema.String).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 575 |
| `sidebarRowLayout` | `Schema.Record(Schema.String, Schema.Array(Schema.String)).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 580 |
| `sidebarWorkingShelfEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 583 |
| `sidebarProjectGroupingMode` | `SidebarProjectGroupingMode.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_PROJECT_GROUPING_MODE)), )` | 584 |
| `sidebarProjectGroupingOverrides` | `Schema.Record( TrimmedNonEmptyString, SidebarProjectGroupingMode, ).pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 587 |
| `sidebarProjectSortOrder` | `SidebarProjectSortOrder.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_PROJECT_SORT_ORDER)), )` | 591 |
| `sidebarThreadSortOrder` | `SidebarThreadSortOrder.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_THREAD_SORT_ORDER)), )` | 594 |
| `timestampFormat` | `TimestampFormat.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_TIMESTAMP_FORMAT)), )` | 597 |
| `voiceMicrophone` | `Schema.String.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 601 |
| `voiceMicrophones` | `Schema.Array(VoiceMicrophoneEntry).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 603 |
| `voiceShortcutMode` | `VoiceShortcutMode.pipe(Schema.withDecodingDefault(Effect.succeed("auto")))` | 606 |
| `speechLanguage` | `SpeechLanguage.pipe(Schema.withDecodingDefault(Effect.succeed("auto")))` | 607 |
| `speechTranslateToEnglish` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 608 |
| `speechCustomWords` | `SpeechCustomWords.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 609 |
| `speechSilenceFiltering` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 610 |
| `speechStreaming` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 611 |
| `speechRemoveFillerWords` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 612 |
| `speechPostProcessingPrompt` | `SpeechPostProcessingPromptSettings.pipe( Schema.withDecodingDefault( Effect.succeed({ mode: "default" as const, customInstructions: "" }), ), )` | 613 |
| `speechCorrectionWord` | `SpeechCorrectionCue.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 618 |
| `language` | `Schema.String.pipe(Schema.withDecodingDefault(Effect.succeed("en")))` | 620 |
| `snapShotEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 621 |
| `snapShotIncludeAccessibility` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(true)), )` | 622 |
| `snapShotShortcut` | `SnapShotShortcut.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SNAP_SHOT_SHORTCUT)), )` | 625 |
| `snapShotPlaySound` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 628 |
| `snapShotSound` | `SnapShotSound.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SNAP_SHOT_SOUND)), )` | 629 |
| `snapShotFlash` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 632 |
| `snapShotAnimations` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 633 |
| `wordWrap` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 634 |
| `mathRenderingEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 637 |

### ServerSettings（服务端）

| 字段 | 类型与默认表达式 | settings.ts 行 |
|---|---|---|
| `favorites` | `Schema.NullOr(ModelFavorites).pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1435 |
| `providerModelPreferences` | `Schema.NullOr(ProviderModelPreferences).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1436 |
| `worktreeCleanup` | `WorktreeCleanup.pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1439 |
| `storageCleanup` | `StorageCleanupSettings.pipe( Schema.withDecodingDefault(Effect.succeed(Schema.decodeSync(StorageCleanupSettings)({}))), )` | 1440 |
| `worktreesDirectory` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1444 |
| `fastWorktreeCheckout` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1446 |
| `previousWorktreesDirectories` | `Schema.Array(TrimmedString).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 1448 |
| `responseStreamingMode` | `ResponseStreamingMode.pipe( Schema.withDecodingDefault(Effect.succeed("paragraph" as const)), )` | 1451 |
| `agentFeedback` | `Schema.Struct({ mode: AgentFeedbackMode.pipe(Schema.withDecodingDefaultKey(Effect.succeed("off" as const))), }).pipe(Schema.withDecodingDefault(Effect.succeed({ mode: "off" as const })))` | 1454 |
| `enableProviderUpdateChecks` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1457 |
| `continueThreadsAfterServerUpdate` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(true)), )` | 1458 |
| `keepAwakeWhileAgentsWork` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1462 |
| `requireConnectDeviceApproval` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 1464 |
| `enableAgentBrowserAccess` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1468 |
| `enablePreviewTunnel` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1470 |
| `cloudSpeechCredentials` | `CloudSpeechCredentials.pipe( Schema.withDecodingDefault(Effect.succeed({ openai: "", xai: "", openrouter: "" })), )` | 1471 |
| `speechModelId` | `Schema.String.pipe( Schema.withDecodingDefault(Effect.succeed("handy-computer/parakeet-unified-en-0.6b-gguf")), )` | 1474 |
| `speechAcceleration` | `SpeechAcceleration.pipe(Schema.withDecodingDefault(Effect.succeed("auto")))` | 1477 |
| `speechModelUnloadTimeout` | `SpeechModelUnloadTimeout.pipe( Schema.withDecodingDefault(Effect.succeed("min_15")), )` | 1478 |
| `speechProjectCustomWords` | `SpeechCustomWords.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1482 |
| `speechPostProcessingModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1484 |
| `projectAgentBrowserAccessOverrides` | `Schema.Record(ProjectId, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1487 |
| `defaultAutoPull` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1490 |
| `defaultProjectScripts` | `Schema.Array(ProjectScript).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 1491 |
| `projectScriptOverrides` | `Schema.Record(ProjectId, Schema.NullOr(Schema.Array(ProjectScript))).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1494 |
| `projectAutoPullOverrides` | `Schema.Record(ProjectId, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1497 |
| `defaultModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1500 |
| `fallbackModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1503 |
| `defaultRuntimeMode` | `RuntimeMode.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_RUNTIME_MODE)), )` | 1506 |
| `projectSettingsOverrides` | `Schema.Record( ProjectId, keepUnknownOverrideKeys(ProjectSettingsOverrides), ).pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 1510 |
| `projectSettingsFolded` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1515 |
| `enableAgentDeviceAccess` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1517 |
| `enableDeviceSupport` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1519 |
| `deviceOnboardingCompleted` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1520 |
| `deviceHosts` | `SshDeviceHostConfigs.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1521 |
| `easDeviceHosts` | `EasDeviceHostConfigs.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1522 |
| `simlockDeviceHosts` | `SimlockDeviceHostConfigs.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1523 |
| `simlockDeviceHostsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1525 |
| `sidebarAutoSettleAfterDays` | `Schema.NullOr(SidebarAutoSettleAfterDays).pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_AUTO_SETTLE_AFTER_DAYS)), )` | 1526 |
| `compactIdleThreads` | `LegacyCompactIdleThreads.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 1529 |
| `idleCompaction` | `Schema.optionalKey(IdleCompactionMode)` | 1532 |
| `snoozeLimitedThreads` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1533 |
| `autoResumeLimitedThreads` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1534 |
| `snoozePresets` | `SnoozePresetSettings.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SNOOZE_PRESETS)), )` | 1535 |
| `hiddenThreadTags` | `Schema.Array(Schema.Unknown).pipe( Schema.decodeTo( Schema.Array(Schema.String), SchemaTransformation.transform<ReadonlyArray<string>, ReadonlyArray<unknown>>({ decode: (values) => values.filter((value) => typeof value === "string"), encode: (values) => values, }), ), Schema.withDecodingDefault(Effect.succeed([])), )` | 1539 |
| `hideTaggedThreads` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1549 |
| `guestSharingEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1551 |
| `linkedEnvironmentsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1556 |
| `workflowsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1558 |
| `workflowSkippedRunsKept` | `WorkflowSkippedRunsKept.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_WORKFLOW_SKIPPED_RUNS_KEPT)), )` | 1560 |
| `promptSuggestionsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1564 |
| `sidebarAutoSettleKeepPullRequests` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 1565 |
| `sidebarAutoSettleOnMerge` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1568 |
| `backgroundActivity` | `BackgroundActivitySettings` | 1569 |
| `automaticGitFetchInterval` | `Schema.DurationFromMillis.pipe( Schema.withDecodingDefault( Effect.succeed(Duration.toMillis(DEFAULT_AUTOMATIC_GIT_FETCH_INTERVAL)), ), )` | 1571 |
| `providerHealthRefreshInterval` | `Schema.DurationFromMillis.pipe( Schema.withDecodingDefault( Effect.succeed(Duration.toMillis(DEFAULT_PROVIDER_HEALTH_REFRESH_INTERVAL)), ), )` | 1576 |
| `backgroundActivityProfile` | `BackgroundActivityProfile.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BACKGROUND_ACTIVITY_PROFILE)), )` | 1581 |
| `defaultTheme` | `DefaultThemePreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1584 |
| `defaultThemeSetAt` | `Schema.String.check(Schema.isMaxLength(64)).pipe( Schema.withDecodingDefault(Effect.succeed("")), )` | 1586 |
| `defaultAppearance` | `DefaultAppearancePreference.pipe( Schema.withDecodingDefault(Effect.succeed("" as const)), )` | 1589 |
| `defaultAppearanceSetAt` | `Schema.String.check(Schema.isMaxLength(64)).pipe( Schema.withDecodingDefault(Effect.succeed("")), )` | 1592 |
| `environmentIcon` | `ForwardCompatibleNullable(EnvironmentMachineKind).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1595 |
| `defaultThreadEnvMode` | `OmittedWhenNull(ThreadEnvMode)` | 1599 |
| `newWorktreesStartFromOrigin` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(true)), )` | 1600 |
| `worktreeSubmodules` | `ForwardCompatibleNullable(WorktreeSubmodules).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1604 |
| `addProjectBaseDirectory` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1607 |
| `ghqCloneLayout` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1609 |
| `textGenerationModelSelection` | `ModelSelection.pipe( Schema.withDecodingDefault( Effect.succeed({ instanceId: ProviderInstanceId.make("codex"), model: DEFAULT_TEXT_GENERATION_MODEL, options: [ { id: "reasoningEffort", value: DEFAULT_TEXT_GENERATION_REASONING_EFFORT, }, ], }), ), )` | 1610 |
| `threadTitleInstructions` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1624 |
| `branchNamingMode` | `BranchNamingMode.pipe( Schema.withDecodingDefault(Effect.succeed("static" as const)), )` | 1625 |
| `branchNamePrefix` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("t3")))` | 1628 |
| `branchNameInstructions` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1629 |
| `removeAgentCreditsOnMerge` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1630 |
| `sourceControlWritingStyle` | `SourceControlWritingStyleSetting.pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1631 |
| `sourceControlWriterModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1634 |
| `reviewGuidesEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1637 |
| `reviewGuideModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1638 |
| `reviewGuideInstructions` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1641 |
| `pullRequestMergeMethod` | `Schema.NullOr(PullRequestMergeMethod).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1643 |
| `providerInstances` | `Schema.Record(ProviderInstanceId, ProviderInstanceConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1648 |
| `observability` | `ObservabilitySettings.pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 1651 |
| `sourceControlHosts` | `Schema.Record(Schema.String, SourceControlHostSettings).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1652 |
| `offeredSourceControlProviders` | `Schema.Record(Schema.String, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1656 |
| `usageLimitSources` | `Schema.Record(UsageLimitSourceId, UsageLimitSourceConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1660 |
| `textGenerators` | `Schema.Record(ProviderInstanceId, TextGeneratorConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1663 |
| `secretProviders` | `Schema.Record(SecretProviderId, SecretProviderConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1666 |
| `usageHistoryRetentionDays` | `UsageHistoryRetentionDays.pipe( Schema.withDecodingDefault(Effect.succeed(92)), )` | 1670 |
| `usagePriceOverrides` | `Schema.Record(TrimmedNonEmptyString, UsageModelPriceOverride).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1674 |
| `usageModelAliases` | `Schema.Record(TrimmedNonEmptyString, TrimmedNonEmptyString).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1678 |
| `usageModelFilter` | `ForwardCompatibleOptional(UsageModelFilter)` | 1683 |
| `mcpServers` | `McpServers.pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 1685 |
| `disabledSkills` | `DisabledSkills.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1687 |

### ProjectSettingsOverrides（服务端项目覆盖）

| 字段 | 类型与默认表达式 | settings.ts 行 |
|---|---|---|
| `worktreeCleanup` | `Schema.optionalKey(WorktreeCleanup)` | 1270 |
| `defaultModelSelection` | `Schema.optionalKey(Schema.NullOr(ModelSelection))` | 1271 |
| `defaultRuntimeMode` | `Schema.optionalKey(RuntimeMode)` | 1272 |
| `defaultThreadEnvMode` | `Schema.optionalKey(ThreadEnvMode)` | 1273 |
| `newWorktreesStartFromOrigin` | `Schema.optionalKey(Schema.Boolean)` | 1274 |
| `worktreeSubmodules` | `ForwardCompatibleOptional(WorktreeSubmodules)` | 1275 |
| `defaultAutoPull` | `Schema.optionalKey(Schema.Boolean)` | 1276 |
| `defaultProjectScripts` | `Schema.optionalKey(Schema.Array(ProjectScript))` | 1277 |
| `enableAgentBrowserAccess` | `Schema.optionalKey(Schema.Boolean)` | 1278 |
| `enableAgentDeviceAccess` | `Schema.optionalKey(Schema.Boolean)` | 1279 |
| `textGenerationModelSelection` | `Schema.optionalKey(ModelSelection)` | 1280 |
| `threadTitleInstructions` | `Schema.optionalKey(TrimmedString)` | 1281 |
| `sourceControlWriterModelSelection` | `Schema.optionalKey(Schema.NullOr(ModelSelection))` | 1282 |
| `reviewGuideModelSelection` | `Schema.optionalKey(Schema.NullOr(ModelSelection))` | 1283 |
| `reviewGuideInstructions` | `Schema.optionalKey(TrimmedString)` | 1284 |
| `sourceControlWritingStyle` | `Schema.optionalKey(SourceControlWritingStyleSetting)` | 1285 |
| `removeAgentCreditsOnMerge` | `Schema.optionalKey(Schema.Boolean)` | 1286 |
| `branchNamingMode` | `Schema.optionalKey(BranchNamingMode)` | 1287 |
| `branchNamePrefix` | `Schema.optionalKey(TrimmedString)` | 1288 |
| `branchNameInstructions` | `Schema.optionalKey(TrimmedString)` | 1289 |
| `pullRequestMergeMethod` | `Schema.optionalKey(Schema.NullOr(PullRequestMergeMethod))` | 1290 |
| `sidebarAutoSettleOnMerge` | `Schema.optionalKey(Schema.Boolean)` | 1291 |
| `sidebarAutoSettleAfterDays` | `Schema.optionalKey(Schema.NullOr(SidebarAutoSettleAfterDays))` | 1292 |
| `sidebarAutoSettleKeepPullRequests` | `Schema.optionalKey(Schema.Boolean)` | 1293 |
| `continueThreadsAfterServerUpdate` | `Schema.optionalKey(Schema.Boolean)` | 1294 |
| `responseStreamingMode` | `Schema.optionalKey(ResponseStreamingMode)` | 1295 |
| `speechProjectCustomWords` | `Schema.optionalKey(SpeechCustomWords)` | 1296 |
| `providerInstances` | `Schema.optionalKey( Schema.Record(ProviderInstanceId, ProjectProviderInstanceOverride), )` | 1297 |
| `mcpServers` | `ForwardCompatibleOptional(McpServerProjectOverrides)` | 1301 |
| `disabledSkills` | `ForwardCompatibleOptional(DisabledSkillsProjectOverride), } satisfies Record<ProjectScopedServerSettingKey \| "providerInstances", unknown>); export type ProjectSettingsOverrides = typeof ProjectSettingsOverrides.Type; export const keepUnknownOverrideKeys = <Entry extends Schema.Struct<Schema.Struct.Fields>>(` | 1302 |
| `entry` | `Entry, ): Schema.Codec< Entry["Type"], Entry["Encoded"], Entry["DecodingServices"], Entry["EncodingServices"] > => Schema.StructWithRest(entry, [Schema.Record(Schema.String, Schema.Unknown)]); export function isNullableProjectSettingsOverride(key: ProjectScopedServerSettingKey): boolean { return NULLABLE_PROJECT_SETTINGS_OVERRIDES.has(key); } const NULLABLE_PROJECT_SETTINGS_OVERRIDES: ReadonlySet<ProjectScopedServerSettingKey> = new Set< { [K in ProjectScopedServerSettingKey]: null extends ProjectSettingsOverrides[K] ? K : never; }[ProjectScopedServerSettingKey] >([ "defaultModelSelection", "sourceControlWriterModelSelection", "reviewGuideModelSelection", "pullRequestMergeMethod", "sidebarAutoSettleAfterDays", ]); export const DATABASE_COMPACTION_RECOMMENDED_BYTES = 1024 ** 3; export const DatabaseStorageStatus = Schema.Struct({` | 1308 |
| `databaseBytes` | `Schema.Number` | 1336 |
| `reclaimableBytes` | `Schema.Number` | 1338 |
| `incrementalVacuumEnabled` | `Schema.Boolean` | 1340 |
| `compactCommand` | `Schema.String` | 1342 |
| `canReclaim` | `Schema.optionalKey(Schema.Boolean)` | 1344 |
| `reclaimFailure` | `Schema.optionalKey(Schema.String)` | 1346 |

### StorageCleanupSettings（服务端 storageCleanup）

| 字段 | 类型与默认表达式 | settings.ts 行 |
|---|---|---|
| `worktreeKeepWhen` | `WorktreeKeepWhen.pipe( Schema.withDecodingDefault(Effect.succeed("uncommitted-changes")), )` | 1396 |
| `worktreeAfterDays` | `StorageRetentionDays.pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1399 |
| `worktreeSettledAfterDays` | `SettledWorktreeRetentionDays.pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1400 |
| `worktreeOnMerge` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1403 |
| `worktreeOnDelete` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1404 |
| `worktreeUnchanged` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1405 |
| `browserArtifactsAfterDays` | `StorageRetentionDays.pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1406 |
| `logsAfterDays` | `StorageRetentionDays.pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1409 |
