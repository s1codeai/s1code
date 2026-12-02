# Cursor 3.32.24 Agents Window 界面实测

本机 `/Applications/Cursor.app` 的版本为 `3.32.24`，运行窗口显示 `Grok Build Agents`。截图为浅色模式，窗口 `1280 × 800`，左上角在屏幕 `(320, 140)`。当前显示器输出 `1920 × 1080 @ 1x`，`screencapture -R` 输出与矩形尺寸一致，没有可用的 `2x` 原始截图。本文尺寸均为逻辑 `px`。标为「约」的值来自截图测量，色值从截图转换到 `sRGB` 后取样。截图坐标以窗口左上为原点。

本次侧栏无会话，运行时可验证新对话页、筛选菜单和快捷键提示。已存在的样式与行为通过读取本机 `Contents/Resources/app/out/vs/workbench/` 下的 `workbench.glass.main.css`、`workbench.glass.main.js` 和 `workbench.anysphere-ui.js` 核对。后文注明源码分支，供实现时区分配置与实测值。未切换主题、改动菜单选项、输入或提交消息。

## A. 全局字体与色阶

| 用途 | 字体 | 字号 / 行高 | 字重 |
| --- | --- | --- | --- |
| UI 基础 | `var(--cursor-font-family, var(--vscode-font-family, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif))` | `13 / 18 px` | `400` |
| 新侧栏聊天标题、分组标签、菜单正文 | UI | `13 / 18 px` | 常规 `400` |
| 次要读数 | UI | token `12 / 16 px` 或 `11 / 14 px` | `400` |
| Glass 对话正文 | UI | `15 / 24 px` | 常规 `400` |
| 对话工具行、配套文字 | UI | `14 / 22 px` 工具 token，`13 / 18 px` tray token | 常规 `400` |
| 行内代码 | `--cursor-font-family-mono` | `0.9em`，默认正文中为 `13.5 px`，继承行高 | 继承 |
| 代码块 | `--cursor-font-family-mono` | 随代码渲染器及编辑器配置 | 继承 |

Mono stack 为 `var(--monaco-monospace-font, ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'Courier New', monospace)`。行内代码底色 `--markdown-inline-code-bg` 回退到 `--cursor-bg-secondary`。默认圆角 `4 px`，padding `1.5px 2px`，密度或渲染分支可覆盖。

Glass 基础色阶以 `--cursor-base` 为基色，primary、secondary、tertiary、quaternary 分别为 `100% / 74% / 62% / 36%`。Glass 描边 primary、secondary、tertiary、quaternary 分别为基色 `20% / 12% / 8% / 4%`。浅色截图取样约为主画布 `#FAFAFA`、输入框及浮层 `#FFFFFF`、静置输入框边缘 `#F1F1F1`、侧栏暖中性色约 `#F1F1EE` 至 `#F1F1F1`。侧栏底色会与窗口后方合成。bundle 中另有暗色基准 `--cursor-base: #F5F5F5`、`--cursor-pane: #191919` 和 `--cursor-bg-hover: #F5F5F514`，本次未实测暗色。

## B. 侧栏

![窗口控件与侧栏](cursor-shots/01-sidebar.png)

- 侧栏实测宽约 `260 px`，含右侧约 `1 px` 分隔线。macOS 顶栏 token 为 `40 px`。交通灯直径约 `14 px`，圆心约 `(21,20)`、`(44,20)`、`(67,20)`，第一个圆左边缘约 `14 px`、上边缘约 `13 px`。
- 首条 `New Chat` 从 `y≈48` 开始，距 chrome 下缘约 `8 px`，距交通灯下缘约 `21 px`。该行约 `243 × 30 px`，左右侧栏留白约 `8 px`，行间约 `2 px`，圆角约 `8 px`。左图标与文字起点约为 `x=17` 和 `x=40`。选中底色在此处取样约 `#E4E1E0`。
- 当下的一级分组标题是 `Projects` 和 `Repositories`，标签起点约 `x=17`，中心纵坐标约为 `171 px`、`251 px`。筛选和新增仓库按钮中心分别约 `x=202` 和 `235`。切换分组的菜单中有 `Workspace`。新侧栏 group label token 为 `13 / 18 px`，左右内距 `9 / 4 px`，上下各 `4 px`，单行高度为 `26 px`，分组间隔 `16 px`。
- 新版行由 `Sidebar.MenuButton` 渲染，默认 min-height `28 px`，圆角 `8 px`、行间隔 `2 px`、上下 padding 各 `5 px`、常规左右 padding 各 `8 px`。下一级行可附加 `10 px` 缩进。leading slot 为 `14 px`，右侧 accessory box 为 `20 px`，操作图标 `13 px`。默认选中和悬浮分别读 `--cursor-bg-active` 与 `--cursor-bg-hover`。工作区标题使用可折叠 group label，折叠与展开图标是 `folder` 和 `folder-open`。空置、hover、selected 三种底色由同一 CSS 变量切换，不改行几何。此列表为空，聊天和工作区行的屏幕像素尺寸未测。
- 同一 CSS 还含旧版 `.agent-sidebar-cell` 规则。单行由 `16 px` 行高和上下各 `6 px` padding 得到 `28 px`，圆角 `6 px`，左右 padding `5 / 8 px`，网格行 gap `1 px`，标题 `12 / 16 px`，时间等 caption `11 / 14 px`。旧版 header top row 高 `35 px`，section title 高 `24 px`。这些尺寸对应旧类。
- 新版相对时间采用 `tabular-nums` 且右对齐，常驻列固定 `26 px`。尾部距图标列的修正为 `(20 - 14) / 2 = 3 px`。打开 `Show → Updated` 时显示常驻读数，部分布局缺省在 hover 或 focus 的操作区域显示。尾部还能容纳环境与 PR 图标。
- `More` 使用同系列行样式，`tone: muted`。无图标时预留 leading slot。每次追加 `8` 项的分组路径源码可见，剩一项时会直接显示末项。

## C. 聊天行状态

普通 agent 行用 `agent-status-display-icon.react.js`，内部点来自 `AgentStatusDot`。点槽 `14 × 14 px`，静态点 `6 × 6 px`，圆角为满圆。普通项目行另有项目图标及 badge 分支。

| 状态 | 聊天行渲染 | 筛选菜单图标 |
| --- | --- | --- |
| Done / 已读 | 灰色实心点。填充为 `--cursor-icon-quaternary` 的 `55%` | `check-circle` |
| Unread / 完成未读 | `--cursor-icon-accent-primary` 实心点。普通行静置 `opacity: .88`，hover 或高亮时恢复 `1` | `bell` |
| Working / Running | `10 × 10 px`、`sine_3x3` 点阵，`8` 帧、每帧 `175 ms`、一轮 `1.4 s`。默认继承 `currentColor`，可用项目进度色覆盖 | `loading`，截图为放射状图标 |
| Needs Attention / Awaiting Approval | 黄色实心点，`--cursor-icon-yellow-primary`。待处理和审批归入 `needs_attention` 分支 | `exclamation-circle` |
| Error | 红色实心点，`--cursor-icon-red-primary` | `x-circle` |
| Draft | 空心圆，`1 px solid --cursor-icon-quaternary` | `circle-dashed` |
| Archived | `archive` 字形，`sm` 图标 size | 独立 `Archived` 开关 |

源码优先顺序为 `migrating → archived → draft → in_progress → needs_attention / error / done`。未读标记可存在于多个状态，普通行的 accent 点由 `done + hasUnreadMessages` 派生。运行迁移可借用 Working 点阵，其他静态状态的点无动画。

## D. 筛选与右键菜单

![筛选菜单和 Status 子菜单](cursor-shots/03-status.png)

一级菜单从上到下：

1. `Grouping`（当前值 `Repository`）
2. `Ordering`
3. `Show`
4. 分隔线、分组标题 `Filters`
5. `Status`
6. `PR`
7. `Environment`
8. `Source`
9. `Archived`
10. 分隔线、`Mark All as Read`

| 子菜单 | 顺序 |
| --- | --- |
| Grouping | `Repository` → `Workspace` → `Updated` → `Status` → `Environment` → `Source` |
| Ordering | `Chats` 下 `Updated` → `Status`，`Groups` 下 `Updated` → `Manual` |
| Show | `Updated` → `Environment` → `PR` → 分隔线 → `Workspace` → `Branch` → `Machine` |
| Status | `Needs Attention` → `Error` → `Unread` → `Working` → `Draft` → `Done` |
| PR | `PR Draft` → `PR Open` → `PR Merged` → `PR Closed` → `No PR` |
| Environment | `Cloud` → `Local` |
| Source | 本机可见顺序为 `Desktop` → `Mobile` → `Web` → `CLI` → `Grok Bot` → `Setup` → `Slack` → `Linear` → `Source Control` → 分隔线 → `SDK` → `API`。源码还列出 `Automations` → `Bugbot` → `Frontend QA` → `Local`，实际项依可用来源过滤。 |

主菜单、Status 子菜单各宽约 `218 px`，菜单项高度约 `30 px`，标签 `13 / 18 px`，左图标约 `14 px`。模块使用 popup 圆角 `12 px`、elevated 底色、popup shadow。子菜单贴右，与父行顶边对齐，勾选标记靠右。菜单 hover 实测约 `#F1F1F1`。截图见 [Grouping](cursor-shots/04-grouping.png)、[Ordering](cursor-shots/05-ordering.png)、[Show](cursor-shots/06-show.png)、[PR](cursor-shots/07-pr.png)、[Environment](cursor-shots/08-filter-environment.png)。

`agent-menu-controller.js` 的 `sidebar-context` 排序如下。行能力、是否归档、是否置顶与来源决定子集，未对空列表模拟右键。

| 顺序 | 源码文案 |
| --- | --- |
| Agent | `Pin` / `Unpin` → `Rename` → `Edit Icon`（项目） → `Mark as Read` / `Mark as Unread` |
| Organization | `Fork` → `New Agent`（项目） → `Move to` → `Add to Project` → `Group` |
| Meta | `Copy` → `Share` → `Invite`（项目） → `Open in Web`（Cloud） → `Open in New Window` |
| Lifecycle | `Archive` → `Archive All Below` → `Unarchive`（已归档）。草稿用 `Discard`，共享项目的相应分支用 `Leave Project`。 |

## E. 新对话页

![新对话输入框](cursor-shots/02-new-chat.png)

- 右侧主区域为 `x≈260–1280`。表单沿主区域横轴居中，中心 `x≈770`。在 `800 px` 高窗口，环境行中心约 `y=331`，框为 `x≈466–1074, y≈351–457`，chips 底边约 `y=497`。整个组约位于 `y=319–497`，中心 `y≈408`，接近主区域垂直中线。
- 上行是 `s1code ▾`、`main ▾`、`Cloud ▾`。第一项起点比框左边靠右约 `13 px`，字号 `13 / 18 px`，字重 `400`。[Run on](cursor-shots/09-run-on.png) 菜单依次显示 `Cloud`、`This Mac`、`This Mac (Self-Hosted Worker)`、`Remote Machine`。实测选择是 `Cloud`。[Branch](cursor-shots/10-branch.png) 包含搜索与当前分支 checkmark。
- 输入框约 `608 × 106 px`，圆角约 `20 px`，浅色底约 `#FFFFFF`，默认 hairline 约 `1 px`、`#F1F1F1`，共享 PromptInput 默认 `box-shadow: none`。Placeholder 原文 `Plan, Build, / for skills, @ for context`，左起约 `13 px`，字级 `15 / 24 px`，颜色为 tertiary。
- 底部左侧为圆形 `+`，直径约 `24 px`，左边缘距框 `9 px`。右侧顺序为 [Auto ▾](cursor-shots/11-model.png)、mic、约 `24 px` 的黑色语音波形圆钮，最右 inset 约 `9 px`。截图对应空白、仅显示 Auto 的账户状态，模型及 effort 文案依选择而变。
- Chips 位于框下约 `12 px`，高约 `28 px`，圆角约 `14 px`、水平间距约 `8 px`，文字 `13 / 18 px`。实测 `Set up Environment` → `Plan New Idea ⇧Tab`。源码还在相应条件下生成 `Multitask`、`Run in Cloud`，分别可位于 drafts 前后。

## F. 对话正文、用户气泡与 trace

此节为 bundle 中的 Glass 布局。宽度从 `agent-panel-constants.js`、`glass-chat-max-width.js` 和 `agent-conversation-composer-layout.js` 核对。

- 对话列基础最大宽 `780 px`，可由 `cursor.chatMaxWidth` 覆盖。为滚动条保留 gutter 的路径额外加左右各 `8 px`。Transcript host 传入水平 padding `16 px`。普通非用户行可再加双侧 `--conversation-glass-corner-rule`，值为 `12 + 1 = 13 px`。辅助紧凑布局可给气泡施加 `560 px` 额外上限。边缘需要依据容器宽和分支计算。
- 用户气泡为 hug-content，支持右对齐。共享气泡 `border-radius: 20px`，连续气泡相邻角 `6 px`，内距 `8px 12px`，字号同正文 `15 / 24 px`。对话宽度规则分别为 agent `calc(100cqi - 82px)` 和启用 sticky human 布局时的用户 `calc(100% - 82px)`。项目路径还可用 `clamp(0px, (100% - 480px) * .4, 20%)` 给对向端留白，用户侧最少 `32 px`。气泡底色由 `--glass-chat-bubble-background` 提供，项目布局使用 `--glass-project-chat-bubble-background`，部分共享渲染回退 elevated。编辑状态的容器有 `blur(10px)`、`0 1px 2px rgba(0,0,0,.05)`、`1 px` tertiary 边框，focus 提升至 secondary。
- Assistant 正文 `15 / 24 px`，工具和过程信息用较低色阶。Markdown 常量包含列表前后间距 `8 / 18 px`，列表项间距 `8 px`，标题下距 `4 px`，嵌入块上距 `12 px`。基础 transcript row gap 回退 `8 px`，常规 block gap `16 px`，密度分支可覆盖。
- 思考来源支持 `Thinking` 流式状态，结束后的 `Thought` 加秒数或 `briefly`。有正文时可展开，只有标题的思考会作为单行。渲染器使用 disclosure 状态并可切换展开。Cloud 初始化状态在 bundle 中包括 `Preparing request`、`Setting up environment`、`Environment ready`。完成反馈文案有 `Done` 或 `Worked for …`，也可出现在时间 tooltip 内。实际 transcript 中独立 `Worked` 行的显示、chevron hover 与展开后的像素尺寸未现场验证。
- 回合动作层支持反馈赞/踩、copy、reply、fork 及相对时间，实际出现组合由 capability 与 final-message 状态决定。动作行 gap 为 `4 px`，相对时间默认随 hover 显示，末回合的特定布局常驻。Glass 的时间字号用 `14 px` 工具字号。时间提示同时可显示绝对时间和工作耗时。Glass 在仅存在 trailing 部件时用 `margin-inline-start: -6px` 补偿首项对齐。

## G. 对话底部 composer

- 常用 follow-up placeholder 为 `Send follow-up`。共享 PromptInput 的编辑区域 max-height 为 `200 px`，内部处理垂直溢出。底部 follow-up 使用独立 chrome 与 overlay，和新对话的约 `608 × 106 px` 空白框是两个布局入口。
- 横向对齐相关的源码量为 transcript host 两侧 `16 px`、非用户正文角补偿两侧 `13 px`。`bodyOnComposerEdges` 分支给 lane 双侧 `16 px` 的 margin。当前无可打开的会话记录，无法用截图确认最终的「+」到正文左沿偏差、pill 比正文宽多少、单行外框高度及阴影分支。
- `glass-chat-status-bar` 的左边按条件显示 branch、environment/machine 与 side-chat origin，右边为 usage。条内水平起始 padding `4 px`、顶部 `8 px`、底部 `2 px`，有此条时外层底部另留 `8 px`。label 走 UI `13 / 18 px`。
- 离开底部后可出现 `Scroll to bottom`，组件使用圆形 icon-only 按钮、`arrow-down`、同名 tooltip 及进入/退出渐变。具体悬浮偏移未实测。

## H. 左浮动消息导航

`conversation-minimap*` 以普通用户消息为锚点，排除 steer、订阅事件和事件通知。开关 `showConversationMinimap` 与 feature flag `conversation_table_of_contents` 同时启用时加载。浮层从 chat 区左沿 `left: 0` 开始，右边界对齐 transcript column 左缘减 `16 px`，轨道 `top: 50%`、`translateY(-50%)`，槽位 pitch `10 px`。

| 组件 | 源码值 |
| --- | --- |
| 单个短横条 | `6 × 2 px`，每槽 `10 px`，可视垂直间隔 `8 px`。条靠左偏移为 `tab-container-padding + tab-editor-panel-padding-start + 1px`，fallback 为 `8 + 5 + 1 = 14 px` |
| 当前与远近 | 当前条为 `--cursor-icon-primary`。其他以 quaternary icon 色为基，距离越近混入越多 primary，最高 `60%`。键盘聚焦可提亮 |
| 预览锚点 | 右侧顶对齐 `right-start`，offset `-8 px`，hover 组 open/close delay 均为 `0 ms` |
| 预览文案 | 用户消息和一段去 Markdown 标记的回复摘要。回复选该回合最后一个 assistant markdown 块的首个非空有效行，截到 `160` 字符，预载用户文本上限 `280` 字符 |
| 预览排版 | 内容 max-width `280 px`，上下 gap `4 px`，两段各 clamp 到 `3` 行。文字 `12 / 16 px`，用户段 `500` / primary，回复段 `400` / tertiary。TooltipLayer 使用 tooltip 圆角 `8 px` 和 popup shadow |

## I. 键盘快捷键

![Settings tooltip 快捷键](cursor-shots/12-settings-kbd.png)

本机实际绘制 `Settings` 后跟独立的 `⌘` 与 `,` 盒子。打开设置时，同一组件把文案替换为 `Close Settings`。本次仅悬停齿轮。盒子 `sm` 高 `16 px`，单个 glyph 宽 `16 px`，文本键为 `min-width: 16px`、左右各 `3 px` 后按需扩张。常规 `md` 为 `18 × 18 px`，`lg` 为 `20 × 20 px`。

- `sm` 字号 `11 px`，内部 line-height `18 px`，字重继承，背景 `--cursor-bg-tertiary`，截图约 `#F5F5F5`，边框 `0 px`，圆角 `2 px`。同 chord 键距 `2 px`，不同 chord 的外层 gap `6 px`。
- Tooltip 文字 `13 / 18 px`、`400`。标题与 shortcut gap `12 px`。Settings tooltip 外框约 `114 × 28 px`，padding 约 `5px 9px`，圆角 `8 px`，底色 elevated。共享 tooltip padding token 的 fallback 为上下 `6 px`、两侧 `10 px`。
- 默认 popup shadow 为 `0 3px 8px, 0 2px 5px, 0 1px 1px`，三层颜色均用 `--cursor-shadow-secondary`，基础 token 折算为 `rgba(0,0,0,.12)`。
- 菜单支持独立的快捷键 trailing 文字或 keycap 渲染，取决于传入的 shortcut 与组件 variant。新对话 CTA `⇧Tab` 实测为普通紧凑文本。

## J. 上下文使用率环

`context-utilization-ring.react.js` 的默认 SVG 为 `14 × 14 px`，圆心 `(7,7)`，圆半径 `5 px`，stroke `2 px`，描线最外径 `12 px`，相对 SVG 外边缘每侧 `1 px`。背景轨道为 `--cursor-text-tertiary` × `0.28`，进度为 `--cursor-text-secondary`，从正上方顺时针绘制。底栏使用 `prominent`（`0–100%`），共享组件 `subdued` 的弧长上限为 `90%`。

底部右侧有 context 数据时才绘制。Tooltip 位于上方，标题 `<percent> context used`，能计算时附 `<used> / <total> tokens` 读数。旧 indicator 也能显示单行 `<percent> · <used> / <total> context used`。可用分析面板时有 `Show context usage` 提示，报告预览源码文案包括 `Context Usage`、`<percent>% Full`、`<used> / <total> Tokens`、`View Report`。另一个同形环的 tooltip 为 `Usage <percent>`，表示计划用量。

## s1code 落地建议

取 **左侧固定操作槽、居中正文列、可伸缩底部工具条** 三个可独立调节的布局基准。下表数值可直接作为 s1code 初始 token。实现时给菜单图标与聊天状态点各自保留槽位，并让时间列使用等宽数字。

| Token | Value |
| --- | --- |
| `font-ui-size`、`font-ui-line` | `13px`、`18px` |
| `font-chat-size`、`font-chat-line` | `15px`、`24px` |
| `font-inline-code-scale` | `0.9em` |
| `text-secondary-alpha`、`text-tertiary-alpha`、`text-quaternary-alpha` | `.74`、`.62`、`.36` |
| `stroke-subtle-alpha`、`stroke-hover-alpha` | `.08`、`.12` |
| `sidebar-width`、`sidebar-chrome-height` | `260px`、`40px` |
| `sidebar-row-height`、`sidebar-row-radius`、`sidebar-row-gap` | `30px`、`8px`、`2px`（以实测顶部操作行为基准） |
| `sidebar-leading-box`、`sidebar-status-dot`、`sidebar-time-width` | `14px`、`6px`、`26px` |
| `menu-row-height`、`menu-radius` | `30px`、`12px` |
| `new-chat-width`、`new-chat-height`、`new-chat-radius` | `608px`、`106px`、`20px` |
| `composer-icon-target`、`composer-editor-max-height` | `24px`、`200px` |
| `chat-column-max`、`chat-column-padding` | `780px`、`16px` |
| `user-bubble-padding`、`user-bubble-radius` | `8px 12px`、`20px` |
| `transcript-row-gap`、`transcript-block-gap` | `8px`、`16px` |
| `minimap-mark`、`minimap-pitch`、`minimap-preview-max` | `6px × 2px`、`10px`、`280px` |
| `kbd-size`、`kbd-radius`、`kbd-gap`、`tooltip-radius` | `16px`、`2px`、`2px`、`8px` |
| `context-ring-size`、`context-ring-stroke`、`context-track-opacity` | `14px`、`2px`、`.28` |
