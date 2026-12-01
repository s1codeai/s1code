# s1code 前端页面规格

> **状态**：定稿 v2（2026-11-30），与 [ARCHITECTURE.md](./ARCHITECTURE.md) §13 配套。
> 可交互原型：[prototype/index.html](./prototype/index.html)，浏览器直接打开，无需构建。界面默认英文，可切中文。
> 实现方式已定：TSX 视图 + 自建 `ui` 层（基于 `nsh/base`）+ Rust 侧状态。
> 设计语言参考了 cursor.com/agents 的极简做法（2026-11-30 实际走查，包括跑了一条测试对话），布局与概念按 s1code 自己的模型重新设计。

## 1. 设计原则

1. **正文是主角，过程是一行灰字。** Agent 的回答用最大的字号和最深的颜色；读文件、搜索、编辑、运行命令都只是一行「动词 + 对象」的灰色文字，没有图标、没有边框、没有卡片。
2. **三层渐进展开。** 一轮工作收成一句 `Worked for 2m 08s`；点开是步骤列表；再点某一步才看到命令输出或 Diff。默认停在信息量最小的一层。
3. **只有一种墨色。** 层级靠透明度区分（100 / 74 / 58 / 42%），底色与分割线也是同一种墨色的低透明度。颜色只留给状态：需要你（琥珀）、增（绿）、删与失败（红）。
4. **容器极少。** 整个对话里带边框的只有三样：单步的细节框、一轮结束时的文件列表、审批。
5. **需要你的事停在输入框上方。** 审批不混在对话里随内容滚走，而是停靠在输入框上方，处理完自动让位给快捷入口。
6. **细节去右侧工作台。** 完整 Diff、子任务总览在右侧面板按需打开，不挤占对话。
7. **英文先行。** 所有布局先在英文下成立，再检查中文。英文文案普遍比中文长，按钮与单行文字以英文宽度为准。

## 2. 页面清单

| 页面 | 入口 | 内容 | 原型 |
| :--- | :--- | :--- | :--- |
| 主框架 | 启动 | 左栏 + 对话；右侧工作台按需出现 | 所有场景 |
| Thread | 左栏点击 | 标题、对话、审批停靠、输入框、环境状态行 | `#scene=parent` |
| 子 Thread | 委派行展开后的链接、左栏、工作台 | 同上；首条消息标注委派来源，Agent 与权限只读 | `#scene=child` |
| 新对话 | 左栏第一项、工作区行悬停时的加号、`⌘N` | 居中的输入框，上方选工作区与环境，下方三条快捷入口 | `#scene=new` |
| 首次启动 | 没有任何工作区时 | 同一个页面，快捷入口换成打开本机工作区与配对远程环境 | `#scene=empty` |
| 设置 | 左栏底部、`⌘,` | 左栏换成设置导航（Back、搜索、九个页面），右侧 680 宽的内容列；组标题在卡片外，浅灰圆角卡片里是「标题 + 说明 / 右侧控件」的行。规格见 [SETTINGS.md](./SETTINGS.md) | [prototype/settings.html](./prototype/settings.html) |
| 搜索 | 左栏第二项、`⌘K` | 居中的命令面板：对话、工作区（在其中新建对话）、操作；输入即过滤，回车执行，Esc 关闭 | — |
| 配对远程环境 | 快捷入口、设置、`s1://` 链接 | 粘贴链接、核对指纹、完成 | `#ov=pair` |
| 工作台 | 顶栏右上角、输入框上方的入口、文件列表 | 变更、子任务两个标签 | `#panel=changes` |
| 命令面板 | `⌘K` | 跳转 Thread、切换环境 | 未实现 |

原型地址栏参数：`#scene=`、`#lang=en|zh`、`#theme=light|dark`、`#ov=pair|approvals`、`#panel=changes|tasks`、`#open=g1,diff,check`（预先展开某些步骤）、`#auto=once|session|denied`（自动回答第一条审批并播放后续流程）、`#offline=1`。可用 `&` 组合。

## 3. 布局与断点

断点比较的是窗口宽度，不是设备类型。

| 档位 | 宽度 | 左栏 | 工作台 | 正文字号 | 浮层 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 宽 | ≥ 900 | 固定 240 | 与对话并排 | 15 / 24 | 下拉菜单、居中弹窗 |
| 紧凑 | 600–899 | 固定 204 | 盖住对话 | 14 / 22 | 同上 |
| 窄 | < 600 | 抽屉 | 盖住对话 | 15 / 24 | 全部改为底部抽屉 |

对话与输入框都居中，对话列最宽 720，输入框比它略宽一圈。窄屏上所有可点元素的触控区域不小于 44pt，即使画出来的控件更小。

**左栏**没有边线，只靠底色与主区分开，交互照 Cursor 的 Agents 窗口。自上而下：新对话（行尾 `⌘N`，停在新对话页时为选中态）、搜索（行尾 `⌘K`）、「工作区」分组、设置。界面上不再有「项目」与「审批列表」两个概念：项目统一叫工作区，待审批只在所属对话里处理。

- 分组标题「工作区」悬停时出现折叠箭头，点击折叠整个分组；右侧的文件夹加号打开一个本机文件夹作为工作区。
- 工作区行是文件夹图标 + 名称，展开时图标是打开的文件夹；悬停时图标换成折叠箭头，行尾出现加号（在该工作区新建对话）；点击行折叠或展开。
- 对话行与工作区行左对齐：行首是状态圆点，行尾是相对时间。每个工作区默认显示最近 5 条，其余收在「更多」里，当前对话始终可见；子对话缩进一级。
- 对话行悬停时在时间前出现归档按钮，停留片刻后在右侧弹出卡片（完整标题、工作区路径、Agent 与环境）；右键菜单提供归档。
- 图标按钮都有悬停提示，带快捷键的同时显示按键。
- 传输方式不在左栏出现，只在输入框下方的状态行和设置里显示。

**顶栏**只有标题（子 Thread 带上父 Thread 名，可点回去）、更多菜单和工作台开关。

**输入区**从上到下三层：审批停靠或快捷入口；输入框（左下角加号，右下角权限、Agent、发送）；环境状态行（环境、工作目录、传输方式、上下文占用）。

## 4. 对话的语法

### 4.1 步骤行

每个工具调用是一行：`动词 对象 尾注`。动词用第三级墨色，对象与尾注用第四级；悬停或展开后各加深一级。

Daemon 只下发动作代码与数据（ARCHITECTURE §9.2），动词文字由视图层按语言给出：

| 类别 | 动作代码 | 英文 | 中文 | 对象 | 尾注 | 展开后 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `read_search` | `read` | Read | 读取 | 文件名 | `184 lines` | 文件片段 |
| `read_search` | `list` | Listed | 列出 | 目录 | — | 条目列表 |
| `read_search` | `search` | Searched | 搜索 | 关键词或通配 | `7 matches in 3 files` | 匹配列表 |
| `edit_diff` | `edit` | Edited | 编辑 | 文件名 | `+6 −4` | 行级 Diff；完整文件去工作台 |
| `edit_diff` | `create` | Created | 新建 | 文件名 | `+86` | 同上 |
| `edit_diff` | `delete` | Deleted | 删除 | 文件名 | — | — |
| `edit_diff` | `move` | Moved | 移动 | 原路径 → 新路径 | — | — |
| `exec_command` | `execute` | Ran | 运行 | 命令 | 用时；非零退出时 `exit 1` / `退出码 1`，失败时 `failed` / `失败` | 命令与输出；运行中自动展开并跟随 |
| `delegation` | `delegate` | Delegated | 委派 | Agent 名 + 任务摘要 | 状态 | 子任务结论 + 打开子 Thread |
| `generic` | `fetch` | Fetched | 获取 | 网址或工具名 | — | 结构化结果 |
| `generic` | `call` | Called | 调用 | 工具名 | — | 结构化结果 |
| `thought` | — | Thought | 思考 | — | 用时 | 思考内容 |
| `plan` | — | Plan | 计划 | `4 items, 2 done` | — | 清单 |

进行态换成现在分词：`Running`、`Thinking`、`Editing`（中文：正在运行、思考中、正在编辑），并让动词做缓慢的透明度脉动。这是整个界面里唯一持续运动的元素。NSH 在 iOS 上不支持渐变裁字，所以不用流光。

另有三种状态行沿用同一样式：`Waiting for 1 subagent, continues when all finish`、`Received 2 subagent results`、`Waiting for your approval to run …`。

### 4.2 汇总

- 连续的读与搜合并为一行，如 `Explored 3 files, 1 search, 1 web page`，点开才列出每一步。中文动词用「浏览」，避免与单步的「读取」重名。
- 一轮结束后，在这一轮顶部出现 `Worked for 2m 08s`，过程默认收起，只留最终回答；点它展开步骤列表。
- 一轮里改过文件时，回答下方出现文件列表（文件名、增删行数，由子 Agent 改的标注 Agent 名），点任一行在工作台打开 Diff。

合并与总结是纯展示规则，由视图层根据相邻条目的类别计算，不进协议。

### 4.3 其他元素

| 元素 | 形态 |
| :--- | :--- |
| 用户消息 | 右对齐气泡，底色为第二级底色，圆角 16 |
| 委派来的首条消息 | 同样是气泡，上方一行小字标注由谁委派、来自哪个 Thread |
| Agent 回答 | 无头像、无气泡的正文；流式时末尾有光标 |
| 回答下方 | 复制按钮 + 时间，第四级墨色 |
| 新上下文 | 居中细线 + `New context` + 交接说明 |

## 5. 审批

1. 当前 Thread 或它的子 Thread 有待审批时，审批块停靠在输入框上方，共三行：谁请求做什么及来源；带工作目录前缀的命令；三个右对齐的操作。对话里对应位置只留一行灰字。
2. 三个操作从左到右：**Deny**、**Allow `cargo test` for session**、**Allow once**。只有 Allow once 是实心按钮。
3. 本会话允许的按钮上直接写出放行范围（可执行名或命令前缀），不扩大到同类别的其他命令。窄屏放不下时隐藏范围，只留 `Allow for session`。
4. 删除类操作不提供本会话允许。
5. 回答后审批块消失，同一位置换成快捷入口（Changes、Subagents）；对话里那行灰字变为实际执行的步骤行。
6. 其他对话的待审批不打扰当前对话：左栏对应的对话行首出现琥珀色圆点，点进该对话处理。没有跨对话的审批列表。
7. 环境断线时，该环境的审批按钮禁用，来源处改为琥珀色的 `Available after reconnect`。
8. 窗口不在前台时发系统通知。
9. 子 Thread 的权限菜单里，高于主 Thread 的选项禁用并说明原因；子 Thread 的 Agent 不能中途更换。

## 6. 状态

### 6.1 Thread

| 状态 | 左栏行首 | 对话里 | 输入框 |
| :--- | :--- | :--- | :--- |
| `idle` | 淡灰小点 | — | `Send a follow-up` |
| `running` | 旋转细环 | 进行态步骤行脉动 | `Steer without interrupting`；发送键变停止键 |
| `waiting_approval` | 琥珀色圆点 | 一行 `Waiting for your approval to run …` | 上方出现审批块 |
| `waiting_children` | 空心环 | 一行 `Waiting for 1 subagent …` | 可照常输入 |
| `completed`（未读） | 蓝色圆点 | — | — |
| `failed` / `interrupted` | 红色圆点 | 委派行尾注 `not finished` 或 `stopped` | — |

### 6.2 连接

| 状态 | 左栏小标题 | 输入框下方状态行 |
| :--- | :--- | :--- |
| 在线 | 环境名 | 绿点 + 环境名 + 工作目录 + 传输方式与延迟 |
| 重连中 | 环境名 + `reconnecting`（琥珀色） | 旋转环 + `Reconnecting to …, will catch up from seq N` |
| 离线 | 环境名 + `offline`，整组弱化 | — |

不使用横幅。重连成功后给一条提示，说明补齐了多少条事件；远端任务不受客户端断线影响。

## 7. 设计令牌

墨色是唯一的基色，其余层级全部由它加透明度得到。令牌写在 `app/theme.json`，每个都有浅色与深色两个值；界面代码里不出现原始色值。

`theme.json` 是 shadcn 的 `cssVars` 格式（`theme` / `light` / `dark`），值必须是 CSS 颜色：`ink` 写 `rgb(28 28 30)`，层级写 `rgb(28 28 30 / 0.74)`，也可以只定义 `ink`，在界面里用 `text-ink/74` 这类透明度修饰。shadcn 自带的 `foreground`、`muted-foreground`、`muted`、`border`、`primary`、`popover` 一并指向墨色体系，`TextView` 与 `DiffView` 的默认外观就会跟着走。下表的 `text-1…4` 在 `theme.json` 里命名为 `fg-1…4`（否则类名会变成 `text-text-1`），`accent` 命名为 `focus`（shadcn 的 `accent` 是悬停底色，语义不同）。

| 令牌 | 浅色 | 深色 | 用途 |
| :--- | :--- | :--- | :--- |
| `ink` | `28 28 30` | `238 238 240` | 一切文字、底色、线条的来源 |
| `background` | `#fcfcfc` | `#151516` | 对话区 |
| `sidebar` | `#f4f4f4` | `#0f0f10` | 左栏 |
| `raised` | `#ffffff` | `#1c1c1e` | 输入框、审批块、细节框、菜单 |
| `text-1` … `text-4` | 100 / 74 / 58 / 42% | 同左 | 正文 / 次要 / 步骤动词 / 步骤对象 |
| `surface-1` … `surface-3` | 3.5 / 6 / 9% | 4.5 / 7.5 / 11.5% | 悬停 / 气泡与选中 / 当前项 |
| `line-1`、`line-2` | 9 / 15% | 10 / 17% | 分割线 / 输入框与审批描边 |
| `warning` | `#c27a10` | `#e2a23c` | 审批圆点、等待审批、重连 |
| `success` | `#17824a` | `#4fbf85` | `+N`、新增行、在线 |
| `destructive` | `#c8372d` | `#f0736a` | `−N`、删除行、未完成 |
| `focus`（原 `accent`） | `#2f6fe4` | `#7da6ff` | 未读圆点、键盘焦点环 |
| `on-ink` | 同 `raised` | 同 `raised` | 墨色实心按钮上的文字 |
| `scrim` | 墨色 20% | 黑色 50% | 弹窗与抽屉的遮罩 |

字号：界面 13 / 18；对话正文 15 / 24（紧凑档 14 / 22）；代码 12 / 19 等宽。最小字号 12。
圆角：行 7、细节框 9、文件列表 11（令牌 `radius-files`）、菜单 12、审批块 14、输入框与气泡 16；按钮全圆角。
主按钮是墨色实心，没有品牌色。

## 8. 组件层

`nsh/base` 只提供行为，外观全部由 `app/src/ui/` 给出。业务组件（`app/src/features/`）只组合 `ui`，不直接引 `nsh/base`，全仓不引 `nsh-longbridge`，由 `cargo xtask lint-app` 的导入规则强制；`features` 可以写布局类名（flex、gap、padding），颜色、字号、圆角等外观一律收进 `ui`。

### 8.1 通用组件（`src/ui/`）

| 组件 | 基于 | 形态 |
| :--- | :--- | :--- |
| `Icon` | `Image` + 单色 SVG | 16 或 14，颜色跟随文字 |
| `Button` | `Button` | 三种：实心（墨色底）、幽灵（无底，悬停出现底色）、胶囊描边（快捷入口）；高 28，全圆角 |
| `IconButton` | `Button` | 28 见方，圆角 7 |
| `Input` | `Input` | 多行，无边框，放在输入框容器内 |
| `Switch` | `Switch` | 32 × 20，开启为墨色轨道（令牌 `track`、`knob`、`knob-on`） |
| `Select`、`Segmented`、`TextField`、`SearchField`、`Kbd`、`Setting` | `Menu`、`Button`、`Input`、`View` | 设置页用的下拉、分段、单行输入（失焦提交）、搜索框、按键、设置行与卡片，见 SETTINGS.md §6 |
| `Menu` | `Menu` | 圆角 12，行高随内容，支持勾选、次行说明、分隔线、底部注释 |
| `Dialog` | `Dialog` | 圆角 12，居中；窄屏自动换成 `Sheet` |
| `Sheet` | `Sheet` | 底部抽屉，顶部有拖动条 |
| `Tabs` | `Tabs` | 胶囊式标签，选中项有底色与细描边 |
| `Toast` | `ToastStack` | 墨色胶囊，底部居中 |
| `ListItem` | `Button` | 高 30，圆角 7，悬停与选中两级底色；基于 `Button` 才能拿到按下、焦点、选中状态 |
| `Tooltip`、`Separator`、`Spinner`、`Kbd` | 对应的 base 组件或 `View` | — |
| 基础件 `Txt`、`Frame`、`Glyph`、`Pressable`、`TitleBar`、`Markdown` | `Text`、`View`、`Button`、`TitleBar`、`TextView` | 文字层级、带边框的容器、状态符号、可按的行、隐藏标题栏时的顶栏、Agent 正文 |

实现要点：

- 窗口宽度小于 600 时，`ui/Menu` 改用 `Sheet` 呈现。NSH 的 `Menu` 只在手机形态才变成底部抽屉，不看窗口宽度。
- `ToastStack` 必须给宽度（`w-full`），否则提示条宽度为 0。
- `TitleBar` 的 padding 写在内层 `View` 上；写在 `TitleBar` 本身会覆盖它给窗口按钮留的避让。

### 8.2 领域组件（`src/features/`）

| 组件 | 说明 |
| :--- | :--- |
| `StepLine` | 动词、对象、尾注、展开箭头；进行态脉动 |
| `DetailBox` | 细节框：命令与输出、文件片段、内联 Diff |
| `DiffBlock` | 行级 Diff，新增与删除行有淡色底 |
| `FileList` | 一轮结束时的文件列表 |
| `ApprovalDock` | 审批块 |
| `Bubble` | 用户消息 |
| `Composer` | 输入框及其底部一行 |
| `StatusGlyph` | 左栏行首的状态符号 |

每个组件都要有悬停、按下、键盘焦点、选中、禁用几种可见状态。

## 9. 文案与国际化

- 界面里每一段给人读的文字都来自 `t(key)`，包括按钮、占位符、提示、无障碍标签。
- 键名说明用途而不是内容，如 `approval.allowOnce`；一整句放在一个键里，变量用 `%{name}`，不在代码里拼接半句话。
- 带数量的文案拆成 `.one` 与 `.other` 两个键。
- 时长（`2m 08s`、`2 分 08 秒`）与相对时间（`3d`、`3 天`）由 `src/i18n` 的辅助函数生成。
- Thread 标题、文件名、命令、Agent 的回答是内容，不翻译。Agent 名称是专有名词，不翻译。
- 中文用全角标点，中文与英文、数字之间留空格。
- 原型里的消息表与正式工程的 `locales/app.yml` 用同一种占位符与缺键表现，可直接迁移。

## 10. NSH 组件映射

组件名来自 NSH 文档，已按 [Spike A](./spikes/spike-a.md) 在 0.7.2 上实测。NSH 文档站跟随 main 分支，比发布版超前，写代码前以已安装的 crate 为准。

| 界面部件 | NSH 组件 | 备注 |
| :--- | :--- | :--- |
| 对话 + 工作台并排 | `ResizablePanelGroup` | 紧凑档以下工作台盖住对话 |
| 窄屏抽屉、底部抽屉 | `Sheet` | — |
| 左栏列表 | `List` | 只有两级缩进，不需要 `Tree` |
| 对话 | `List` | 变高行；`alignment="bottom"` 贴底跟随，`onLoadMoreAtStart` 加载更早历史（实测前插不跳动）；前插的条目在 store 里去重 |
| 步骤行 | `Text` 组合 | 纯文字 |
| Agent 正文 | `TextView` | Markdown；流式时开启 `options.streaming` 与 `streamingCaret`，`classes` 按部件给样式 |
| 行级 Diff | 自绘的行（对话内与 M0 工作台） | `DiffView` 是滚动容器，放进列表行需要固定高度，所以对话里的内联 Diff 用自绘的行。完整文件的 Diff 以后在工作台里用 `DiffView`（已验证 `oldValue`、`newValue`、`language`、`layout`、`expandAll`、`fontSize`、`lineHeight`），2000 行全部展开时滚动有偶发长帧，默认折叠 |
| 命令输出 | 等宽 `Text` + `Scroll` | 也可评估 `Terminal`（待验证） |
| 输入框 | `Input`（`nsh/base`） | 输入法组合态用 `onCompositionChange`；macOS 中文输入法待人工确认 |
| 命令面板 | `Command` 放在 `Dialog` 里 | 快捷键 `keymap.bind("mod+k")` |
| 系统通知、托盘 | `Notifications`、`Tray` | 需在 `nsh.json` 声明能力 |

效果与样式的实测结论：

- 渐隐：`style={{ maskImage: `linear-gradient(to right, ${token("ink")} 70%, transparent)` }}` 配合 `line-clamp-1 text-clip`，macOS 与 Web 生效；Windows 与 GPUI 不绘制遮罩，在这些目标上改回 `text-ellipsis`。Web 上英文会按单词断开后整词裁掉，若在意也改回省略号。
- 进行态的透明度脉动用 `animate-pulse`，用 `classList` 按状态开关。
- `Text` 的行数限制用 `line-clamp-*` 类，不是属性。
- `Menu` 的 `backdropClass` 只在以底部抽屉呈现时生效。
- Web 目标上 `active:` 不输出样式（[Spike A §7](./spikes/spike-a.md)）：按下时连悬停底色也会被清掉，app 里的 Button、ListItem 实测同样如此，原生端是否生效待确认。焦点环在 app 的步骤行上实测可见；Spike A Demo 的按钮上没有，原因未查清，MVP 之后统一核对。
- Tailwind 不支持 `before:` / `after:`；默认文字颜色在深浅模式下都是黑色，必须显式设置。

## 11. 状态归属

- **业务状态**（环境、项目、Thread 及其状态、对话条目、待审批）：全部在 Rust 客户端核心，经 `s1-native` 以只读访问器暴露，`src/store` 只做薄封装。
- **界面状态**（哪一步展开、抽屉与工作台是否打开、输入框草稿、滚动位置、语言与主题选择）：留在视图层，按 Thread 记忆。

对话的列表数据只在条目增删时变化；流式文本与命令输出更新的是单个条目自己的访问器。

## 12. 开发方式

- **固定场景**：客户端核心回放录制好的事件序列。场景由 `Storage` 里的 `scene` 键选择：`live`（按时间轴回放）、`manual`（停在审批处等手动处理）、`final`（直接显示结束状态）；不用启动参数，因为测试运行器读不到环境变量。M0 的场景是 Daemon 实录的「审批 → 执行命令 → 回答」一轮，子任务场景随 M2 补上。
- **内环**：`nsh run App.tsx --target web --port 8798`，TSX 保存即热更新；NSH 0.7.2 不监听 `locales/app.yml`，改文案后需再保存任一 TSX 文件或重启。
- **回归**：每个功能完成前在 macOS 原生目标上过一遍。
- **验收矩阵**：每个页面过 3 个宽度档位 × 2 种主题 × 2 种语言；状态以第 6 节的表为准。

## 13. 未覆盖

以下属于 Phase 2 及之后：交互式终端、项目 Scripts、Worktree 管理界面、扫码配对、工作台里的文件浏览。
