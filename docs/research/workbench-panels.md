# 右侧工作台调研：T3 Code 与 Cursor

取证日期 2026-12-03。T3 Code 以公开仓库 `pingdotgg/t3code` main（提交 `e8885753`）为主，对照本机安装的 T3 Code (Beta) `0.1.13`（构建自 `bc0f04da94f6`，解包 `app.asar` 后检查 `apps/server/dist/client/assets` 下的分块）。公开仓库略新于安装版，本文涉及的面板功能两者一致，仅在注明处有差异。Cursor 部分来自本机 `/Applications/Cursor.app` 的 `out/vs/workbench/` 打包产物。两者都只读源码与打包文件，没有点击或驱动正在运行的应用，悬停效果取自样式类与 CSS 变量。

T3 源码路径相对仓库根，`W` 表示 `apps/web/src`。本文只记交互契约与数据契约，s1code 的取舍写在路线图 M12 与 `docs/FRONTEND.md`。

## 1. T3 Code

### 1.1 名称对照

| 界面（zh） | 源码文案 | 概念 |
| :--- | :--- | :--- |
| 收起时的浮动小面板 | `Thread details` | `ThreadDetailsCard`，浮在对话画布右上角，不属于右侧栏 |
| 打开面板 | `Open a surface` | 空右侧栏的启动列表 `RightPanelEmptyState`（`W/components/RightPanelTabs.tsx:352-614`） |
| 会话关系 | `Lineage` | `ThreadRelationshipsPanel`（`W/components/chat/ThreadRelationshipsControl.tsx:539`） |
| 已关联项 | `Linked items` | surface `pull-requests` |
| 侧聊 | `Side chat` | surface `thread`，lineage 带 `sideChat: true` |
| 提交并推送 | `Commit & push` | Git 快捷操作，文案随状态变化 |

### 1.2 右上角控件

来源 `W/components/chat/PanelLayoutControls.tsx`，快捷键默认值在 `packages/shared/src/keybindings.ts:67-82`，全部可在设置里改绑。

| 控件 | 快捷键 | 行为 |
| :--- | :--- | :--- |
| 详情卡开关 | `mod+shift+b` | 切换浮动详情卡；窄画布下改为挂在按钮上的弹层 |
| 底部终端抽屉 | `mod+j` | 每线程一个底部终端抽屉；「底部」只用于终端，没有通用底部停靠 |
| 右侧栏开关 | `mod+alt+b` | 恢复上次的标签与激活标签；关闭时把焦点还给对话 |
| 最大化 | `mod+alt+e` | 仅右侧栏打开时出现；关闭右侧栏会取消最大化 |

四个按钮都是 `Toggle variant="ghost" size="sm"`：`h-7 min-w-7 hover:bg-accent data-pressed:bg-(--contrast-accent)`，提示在下方。右侧栏关闭时按钮组固定在窗口右上角，顺序为「详情、终端、右侧栏」；打开后后三个移进右侧栏标签条最右端，顺序为「最大化、终端、右侧栏」，详情开关留在对话顶栏，关闭时用动画滑回。这就是两张截图里按钮组合不同的原因。

其余面板快捷键：`mod+t` 打开「+」菜单，`mod+w` 关闭当前标签，`mod+shift+t` 重开已关闭标签，`mod+d` 切换 Diff，`mod+shift+j` 切换预览。

### 1.3 收起态：线程详情卡

- **两种呈现**：画布放得下时是绝对定位的浮动卡片（`right: 12px`，对话列为它让出宽度，正文不会跑到卡片下面）；放不下时同一张卡片改为挂在详情开关上的弹层（`W/components/chat/threadDetailsCardLayout.ts:15-54`）。卡片外壳 `dropdown-glass rounded-2xl`，内部可滚动并带上下渐隐。
- **密度三档**按可用高度选择：`full` 全显示；`compact` 隐藏环境、服务、自动化与会话关系；`essential` 再隐藏「在编辑器中打开」与仓库列表（`W/components/chat/ThreadDetailsPanel.tsx:188-205`）。
- **行可配置**：在卡片上右键弹出「Show in thread details」勾选列表与「Reset to default」，设置页有同一菜单。全部隐藏时只剩一行「Choose what to show」。公开仓库还支持拖拽排序，安装版没有。默认显示：环境与 worktree、在编辑器中打开、项目脚本、分支与 PR、Git 快捷操作、改动、服务、自动化、会话关系、侧聊；默认隐藏：Agent 任务、用量、上下文、机器负载（`W/components/chat/threadDetailsItems.ts:6-37`）。只保存与默认值不同的部分。
- **行样式**（`W/components/chat/threadDetailsPanelStyles.ts`）：行 `h-8 rounded-lg gap-2.5 px-2.5 text-[13px] font-medium text-foreground/80`，静置透明，悬停与按下 `bg-black/[0.035]`（暗色 `bg-white/[0.08]`）；图标 `size-4 text-muted-foreground`。「主操作加箭头」的分体行只在悬停或菜单打开时显出中间 `h-4 w-px` 的细分隔线，箭头半区 `w-8`。分组之间 `border-t border-border/65`，仅在两侧都有内容时出现。

逐行契约：

| 行 | 显示 | 交互 |
| :--- | :--- | :--- |
| 环境与工作区 | 机器图标与名称；右侧文件夹图标，悬停显示工作区路径 | 线程开始后锁定为纯文本行；未开始时是运行位置菜单（Run on 环境单选、Workspace：当前目录 / 新 worktree / 既有 worktree）。右键「Copy full path」 |
| 在编辑器中打开 | 首选编辑器图标与「Open in X」 | 分体：主操作打开线程目录；箭头列出**已安装**的编辑器，选中即成为首选，首选项标 `mod+o`。无编辑器时显示「No installed editors found」 |
| 添加项目脚本 | 无脚本时一行「+ Add project script」 | 有脚本后变成「Run 上次脚本」分体，菜单里每项带快捷键与悬停齿轮 |
| 分支 | 分支图标、中间截断的分支名、箭头 | 打开分支选择器：搜索、分页 ref 列表、「Create new ref」、可识别 PR 引用并检出。右键复制分支名，`mod+shift+g` |
| PR | 状态色 PR 图标、两行标题、`#N`、检查数弹层、关注眼睛、**至多一个**行动胶囊 | 胶囊状态机见 §1.8；多个 PR 时「Show N more」 |
| Git 快捷操作 | 文案随仓库状态变化 | 状态表见下；箭头菜单列出 Commit / Push / Create PR，不可用项悬停说明原因；运行中箭头换成进度与耗时 |
| 改动 | `Changes`、灰色 `vs <base>`、等宽 `+N −M` | 点击打开 Diff 标签并把范围重置为「Changes」；悬停显示代码、测试、生成文件等分类统计。数字与 Diff 面板同一查询，始终一致 |
| 会话关系 | 父对话、fork、子任务、「Previous agents」折叠组 | 每组先列 6 行，再按 12 行分页；行悬停提示「Open side chat / Open subagent …」；「…」菜单只有一项「Disconnect agent session」 |
| 侧聊 | 「Side chats · N running」列表 | 点击在右侧栏打开对应侧聊 |
| 上下文 | 进度条与 `已用 / 上限`，80% 转警告色、90% 转错误色，已知自动压缩阈值时画刻度 | 悬停显示百分比与 token 数 |

Git 快捷操作的文案（`W/components/GitActionsControl.logic.ts:381-520`）：有改动且落后或无远端为 `Commit`；有改动且已有 PR 或在默认分支为 `Commit & push`；其余有改动为 `Commit, push & PR`；干净且领先为 `Push` 或 `Push & create PR`；落后为 `Pull`；分叉为禁用的 `Sync ref`；无远端为 `Publish repository`；与基准有差异但无 PR 为 `Create PR`；已同步为禁用的 `Commit` 并提示「Branch is up to date」。提交弹窗有按文件勾选、「Include all files」、可留空自动生成的提交信息与「Commit on new branch」；在默认分支上操作先弹确认。

### 1.4 展开态：外壳、标签条与启动列表

- **停靠与尺寸**：只停靠右侧；窗口宽度不超过 980 px 时改为右侧覆盖层。默认宽 540 px，最小 360 px，最大取「窗口 70%」与「保证对话至少 360 px」中较小者（`W/hooks/usePreviewPanelInlineSize.ts`）。拖拽把手宽 1 px，悬停显出分隔线，拖动时变主色。开合动画默认关闭。最大化时占满整行、隐藏对话列。
- **按线程记忆**：打开与否、标签列表、激活标签、最大化与宽度都按线程存于 localStorage（`W/rightPanelStore.ts:141-176`）。删除线程时一并清理。
- **标签条**（`W/components/RightPanelTabs.tsx:1007-1214`）：标签 `h-6 max-w-36 rounded-md pl-1.5 pr-2 text-xs`；激活 `bg-accent text-foreground`；未激活 `text-muted-foreground hover:bg-accent/60 hover:text-foreground`。**关闭按钮占用图标位**：悬停标签或键盘聚焦时，左侧图标换成 `X`，平时不显示。中键关闭。标题超长截断并带完整提示。「+」紧跟最后一个标签。标签放不下时横向滚动，鼠标竖向滚轮转为横向，右侧出现 ‹ › 按钮，激活标签自动滚入视野。拖拽可重排（6 px 起拖）。
- **标签状态点**：侧聊与子任务标签图标右上角 `size-1.5` 圆点，需要审批或输入为信息色，运行中为灰色。
- **标签右键菜单**：Open in main view（侧聊、子任务）、Rename（仅设备）、Copy path（文件）、Duplicate 与静音（浏览器）、Close、Close others、Close to the right、Close all。
- **关闭规则**：关闭后激活左侧最近的标签；关掉最后一个标签即收起右侧栏；除终端与在线浏览器外，关掉的标签进入「最近关闭」栈，`mod+shift+t` 重开。只渲染激活标签的内容，终端与浏览器例外，切走仍保持挂载。
- **单例与多例**：Diff、Files、Linked items 只能各开一个；浏览器、终端、单个文件、每个 PR、每个侧聊或子任务都可以多开。重复打开同一 id 只会激活已有标签。
- **启动列表与「+」菜单**同一组条目与单字母键：浏览器 B、终端 T、文件 F、Diff D、PR P、已关联项 L、设备 M、侧聊 S。启动列表居中 `max-w-xs`，标题「Open a surface」，行 `h-8 gap-2.5 px-2.5 text-sm`，悬停与键盘高亮 `bg-accent/60`，右侧键帽。不可用项 `opacity-50` 并用提示说明原因（例如 PR 为「No pull request on this branch yet.」，侧聊为「Available after the first message.」）。启动列表可见或「+」菜单打开时，直接按字母即触发，方向键移动高亮、回车执行。浏览器后的箭头是浏览器配置文件选择。
- **已关联项为何置灰**：只有线程上**显式关联**了 PR 或 Issue 才可用；按分支自动识别出的 PR 不算。
- **主动打开**（设置项，默认关）：PR 被关联时自动打开 PR 标签；一轮改动不少于 3 个文件或 50 行时自动打开 Diff。用户在此期间操作过面板则不抢焦点。

### 1.5 Diff 面板

来源 `W/components/DiffPanel.tsx`，渲染库为 `@pierre/diffs`。

- **表头**左侧：范围选择、仓库选择（多仓库项目）、`head → base`；右侧：统计、刷新、全部折叠、上下 / 左右布局切换、自动换行、空白、隐藏测试文件、文件树。容器窄于 30 rem 时隐藏统计与布局切换，窄于 20 rem 时只显示 `vs`。
- **范围选择**：`Changes`（基准与 HEAD 的 merge-base 对比**工作区**，含未跟踪文件，是默认值）、`Uncommitted`（工作区对比 HEAD）、`Latest turn`、`Turn ▸`（每个已完成轮次一行，右侧时间）、`Commits ▸`（基准以来的提交，最多 100 条，带短 SHA 链接）。没有单独的「已暂存」。还有一个只能从对话工具行进入的隐藏范围 `Tool call`。
- **基准选择**（仅 `Changes`）：`w-72` 弹层，搜索 ref、「Automatic」、本地与远端并存时用开关切换 `origin/x`。基准按线程记忆，切到 Uncommitted 再切回仍保留。
- **工具栏按钮**：刷新（转圈）；全部折叠与展开；布局切换写入全局设置 `diffLayout`；换行只是组件状态，重新挂载后丢失；空白开关传给服务端（`git diff --ignore-all-space`），默认隐藏空白变化；「隐藏测试文件」只在有测试文件改动时出现，纯显示过滤；文件树开关默认关闭，打开后在 diff **右侧**出现可拖宽的树，行上带 A / D / M / R 状态字母。按钮悬停 `bg-accent`，分段控件 `rounded-lg bg-input/40 p-0.5`，选中项 `bg-background shadow-xs`。
- **单文件表头**（粘顶，高 32）：展开箭头、变更类型图标、路径（点击打开文件标签，点表头其他位置折叠）、复制路径、大文件提示、`+N −M`。右键：Open、Reveal in Finder、Open with ▸ 编辑器。**没有**回退、暂存、标记已读或按文件加入对话。
- **未改动行**：分隔条显示「N unmodified lines」，每次点击展开 100 行，Shift 点击展开整段；首尾只有单向箭头。
- **行内评论**：行号旁悬停出现「+」，可选单行或范围，写评论后作为**输入框里的上下文胶囊**发给当前 Agent（标签形如 `App.tsx L12 to L15`），不发到 GitHub。
- **大文件与懒加载**：统计来自服务端每文件元数据，补丁按需每批 4 个加载，所以只加载部分文件时总数仍准确。整体预览上限 120 KB、单文件 1 MB。二进制图片在工作区范围内直接显示。
- **刷新模型**：Diff 是按修订号失效的查询，没有推送流。Agent 改文件的工作区修订号或 git 状态指纹变化时重新查询，隐藏标签重新可见时至多每 10 秒复查一次，没有定时轮询。
- 默认文件折叠状态为「全部折叠」（设置项），工具调用 diff 例外。

### 1.6 文件面板

来源 `W/components/files/FileBrowserPanel.tsx` 与 `FilePreviewPanel.tsx`。

- **子表头**：刷新、`Search files` 输入框、全部展开与折叠。
- **树**：逐目录懒加载（展开时才读，最多 4 个并发）；只有一个子目录的链条自动展开；`.git` 不列出，被忽略的条目由 `git check-ignore` 标记，图标半透明、文字降一级灰度。展开状态按「环境 + 目录」记忆。
- **蓝点**：文件面板只把「已忽略」状态交给树组件，树组件会给任何含状态条目的目录画蓝点，所以文件面板里的蓝点表示「含已加载的忽略项」，**并非未提交改动**。真正的改动标记只出现在 Diff 的文件树里。复刻时需要有意决定。
- **搜索**：服务端模糊匹配**路径**（不搜内容），120 ms 防抖，最多 200 条；结果连同补出的祖先目录合入树并隐藏不匹配项。`mod+f` 聚焦搜索，Esc 先清空再失焦。内容搜索另有 `projects.searchContents`，供项目搜索面板使用。
- **刷新**：手动刷新、Agent 改文件的修订号变化、断线重连后重试失败目录。没有文件监听，也没有轮询。
- **点文件**：每个文件开一个独立标签，预览在左、树在右侧可拖宽的列（可隐藏）。预览**可编辑**并在 500 ms 后自动保存，只读连接、超大文件、软链接越界与媒体文件不可编辑。工具栏：面包屑、在编辑器中打开、渲染 / 源码切换、换行、复制内容、在预览浏览器打开、下载、显示或隐藏文件树。支持 Markdown、Mermaid、CSV、HTML、PDF、图片、音视频、Office 等预览。
- **右键菜单**：Open、Reveal in Finder、Open with ▸、Copy path、Copy mention（复制成 Markdown 链接）、Add to chat（在输入框末尾插入提及）。树行可直接拖进输入框成为提及。

### 1.7 终端

- **位置**：既可以在每线程的底部抽屉（默认高 280，最小 180，最多视口 75%），也可以作为右侧栏标签；两处不能互相移动。
- **多终端**：每个终端标签一个分组，最多 4 个分屏（左右或上下）。抽屉内多于一个终端时右侧出现 `w-36` 列表，行 `h-6 text-xs`，悬停时图标换成关闭。
- **命名**：不能重命名；有子进程运行时显示进程名，否则「Terminal N」。
- **关闭确认**：默认每次都确认（设置项 `confirmTerminalClose`），文案「This stops the running process and clears its history.」；Shell 自己退出时直接关闭。
- **工作目录**：无选择器，取线程 worktree，否则项目根。
- **重连与重启**：重连后重放最多 512 KiB 输出；服务端把历史持久化到日志目录（5000 行 / 8 MiB），重启后用新 Shell 并带上旧历史，进程本身不保留。
- **后端与渲染**：服务端 `node-pty`，默认 120×30，`$SHELL`；前端用编译成 WASM 的 libghostty-vt 加 Canvas 渲染。
- **右键**：Add to chat（选中内容变成「Terminal 1 lines 3-9」胶囊）、Copy、Paste、Select all、Jump to latest。链接点击在应用内浏览器或系统浏览器打开，文件路径在首选编辑器打开。
- **快捷键**（终端聚焦时）：`mod+d` 左右分屏、`mod+shift+d` 上下分屏、`mod+n` 新终端、`mod+w` 关闭、`cmd+shift+[ / ]` 切换；清屏 `Ctrl+L` 与 `Cmd+K` 固定不可改。

### 1.8 PR

- **详情卡行动胶囊**（`W/components/pullRequest/pullRequestDetail.logic.ts:384-399`）：PR 不是打开状态则无；有冲突为 `Resolve`（红）；草稿且有权限为 `Ready`；有失败或取消的检查为 `Fix`（红）；检查进行中**不显示**；可合并为 `Merge`（弹确认，按项目记住的合并方式）。胶囊 `h-5 rounded-md px-1.5 text-xs font-medium`，中性 `bg-black/[0.035]`，危险 `text-destructive bg-destructive/10`，按下缩到 0.97。`Fix` 与 `Resolve` 把提示词写进当前对话输入框，带 ↗ 时在新线程处理。
- **PR 标签**：标题（可编辑）、作者、时间、复制检出命令、基准分支落后提示与「Update branch」、新提交到达横幅。子标签 Summary（评审人、标签、描述、检查、评论列表，每条评论可 Add to chat、Fix in a thread）、Guide、Timeline（含评审线程 Resolve）、Code（diff、已读标记、行评论、提交评审）。
- **操作**：Check out（独立 worktree 或当前仓库）、Resolve conflicts、Ready for review、自动合并、Merge（两次点击 3 秒内确认）；「更多」菜单含刷新、提问、解释 PR、合并方式单选、打开、复制链接、关闭、重开、回退、删除分支等。
- **状态色**：打开绿、草稿灰、关闭红、已合并紫；检查汇总通过、失败（红）、进行中（琥珀）。
- **数据**：凭证顺序为设置里保存的 token、`GH_TOKEN` / `GITHUB_TOKEN`、`gh auth token`；token 缓存 5 分钟。服务端读缓存 15–60 秒；`pullRequests.subscribeRefreshes` 推送一个 epoch 计数，Agent 每轮结束后递增，客户端据此重取。详情卡 PR 行每 10 分钟刷新，检查进行中时每 45 秒复查，用户 6 分钟无操作即停。
- **已关联项**：列出线程显式关联的 Issue 与 PR，行上有关注、检查与评审图标，悬停出现操作条，菜单含复制链接、打开、关注、取消关联；底部「Link pull request」。

### 1.9 侧聊

- **本质**：当前线程的**隐藏 fork**，共用父线程的 worktree 与权限档位，不出现在侧栏列表，只出现在父线程的右侧栏标签、详情卡「侧聊」区与提示横幅里。侧聊里不能再开侧聊，子任务也不能开侧聊。
- **上下文**：Agent 支持原生 fork 时 fork 原会话，否则走可移植的上下文转移；首轮提示词前再加一段侧聊前言：固定框定语（「You are in a side chat beside the main thread. The main thread may still be running in the same worktree. Answer the user's questions; do not continue or redo the main thread's task.」）、fork 点以来主线程活动摘要（最多 8000 字符）和「用 `t3_thread_read` 读取主线程实时状态」的提示。界面上侧聊**不显示**父线程的历史行，只有一条「Context from」分隔。
- **入口**：启动列表键 `S`（开空白侧聊）；在输入框整条输入 `/side 问题` 或 `/btw 问题`（草稿、附件随首轮带过去）。父线程第一条消息之前不可用。
- **模型**：取父线程输入框当前的模型与权限档位，交互模式重置为默认。
- **回流**：侧聊表头「Add to chat」把整个侧聊作为线程上下文胶囊插入父线程输入框；没有自动合并。
- **生命周期**：关闭从未发过消息的侧聊标签即删除它；发过消息的可以重开。表头有删除与关闭按钮。父线程删除或归档时级联处理侧聊。
- **打开位置**：设置项 `sideThreadOpenTarget` 默认右侧栏，Cmd 点击或中键切到主视图。

### 1.10 浏览器、设备与传输

- **浏览器**：桌面版每个标签是 Electron `webview`，服务端另有无头 Chromium 以 JPEG 帧流推给网页客户端，并有「Take control」控制权模型。地址栏、截图与录屏、元素标注后发给 Agent、悬浮小窗、设备工具栏、缩放、查找、配置文件。Agent 经 `preview_*` MCP 工具操作同一页面。
- **设备**：通过 expo-device-hub 推流并操控 iOS 模拟器与 Android 模拟器，含首次设置向导与大量调试开关，Agent 经 `device_*` 工具操作。
- **传输**：所有面板走同一条 WebSocket 上的 Effect RPC。git 状态、终端、预览与设备是推送流；Diff 与文件是按修订号失效的查询；PR 是轮询加 epoch 推送。重连后线程按 `afterSequence` 重放最多 128 个事件，否则发快照；命令带客户端生成的 `commandId`，服务端按回执去重，可安全重发。

### 1.11 T3 数据契约索引

| 面板 | 推送流 | 查询与命令 |
| :--- | :--- | :--- |
| 详情卡 git 行、改动行 | `subscribeVcsStatus {cwd}`：快照后增量推送本地（分支、工作区每文件增删、对比基准的分支增删）与远端（upstream、领先落后、PR、refs 修订号） | `vcs.refreshStatus`、`vcs.listRefs`、`review.getDiffPreview {sourceKind: "branch-range", metadataOnly}`、提交推送建 PR 等组合操作、`shell.openInEditor` |
| Diff | 同上 | `review.getDiffPreview`（先跟踪文件后未跟踪文件，两段返回；带 `file` 时取单文件补丁）、`review.getDiffFileContents`、`review.getBranchCommits`、`orchestration.getTurnDiff`、`orchestration.getFullThreadDiff` |
| 文件 | 无 | `projects.listEntries {cwd, directoryPath}`、`projects.searchEntries {query, limit}`、`projects.readFile`、`projects.writeFile` |
| 终端 | `terminal.attach`（snapshot、output、exited、closed、error、cleared、restarted、activity），`subscribeTerminalMetadata` | `terminal.open`、`terminal.write`（单次至多 65536 个 UTF-16 单元，分段发送）、`terminal.resize`、`terminal.clear`、`terminal.close` |
| PR | `pullRequests.subscribeRefreshes`（epoch） | `pullRequests.detail`、`checks`、`activity`、`runAction`、`update`、`submitReview` 等 |
| 侧聊 | 线程流 | `thread.fork {sideChat: true}`、`thread.turn.start`、`thread.delete {onlyIfUnused}` |

## 2. Cursor（Agents 窗口，3.33.10）

打包文件在 `Contents/Resources/app/out/vs/workbench/`：`workbench.glass.main.js`（下称 G，模块形如 `"<模块名>"`，可直接 grep）、`workbench.glass.main.css` 与 `workbench.anysphere-ui.js`（组件库，其 CSS 是 G 里的 `uiPackageCss` 字符串）。令牌：`--cursor-spacing-N` 为 N×4 px；圆角 `lg` 8、`xl` 12；高度 `md` 24、`lg` 28、`xl` 32；时长 `fast` 100 ms。

### 2.1 外壳

- **名称与位置**：用户看到的是「Apps Panel」，内部叫 `editorPanel`，只停靠右侧，没有底部停靠，除「全屏」（`⌘⇧M`）外没有最大化。内部其实是可平铺的分栏：每个分栏有自己的标签条，把标签拖到分栏边缘即拆分，分栏最小 320 px（`"glass-editor-panel-panes.js"`）。
- **开合**：`⌘⌥B` 切换。右侧栏隐藏时对话顶栏显示「Show Apps」按钮，打开后按钮移到右侧栏右上角变为「Hide Apps」。每个应用有切换式快捷键：右侧栏可见且该应用已是激活标签时，再按即隐藏右侧栏，否则显示并激活（`function XT0(`）：`⌘E` 变更、`⌘J` 终端、`⌘G` 文件、`⌘⇧B` 浏览器、`⌘⇧S` 新侧聊、`⌘U` 计划、`⌘T` 新标签菜单。关掉最后一个可见标签即隐藏；没有被别的控件消费的 Esc 也会关闭右侧栏。
- **可见性记忆**：全局意图与每个 Agent 的意图各带时间戳，取较新者；用快捷键打开只写当前 Agent 的意图。窗口过窄时自动隐藏，宽度恢复后自动回来；刚被用户打开时先自动收起左栏，仍不够才转全屏。
- **尺寸**：宽度是「左栏以外空间」的比例，默认 0.5，最小 384 px，对话区至少保留 424 px，全局记忆。拖拽把手热区 4 px，悬停时显出 2 px 线，**双击复位**。
- **标签条**：栏高 44 px；标签高 32 px、圆角 8、等宽 88–140 px、间距 2 px、左右内距 10 px。文字静置为三级灰，悬停与激活为主色；背景静置透明，悬停 `--cursor-bg-card`（基色 6%），激活 `--cursor-bg-active`（基色 8%）并带 1 px 描边。**关闭按钮在右侧**，悬停淡入，同时把标签文字末端做渐隐遮罩；键盘用 Delete 关闭。中键关闭，拖拽重排，溢出时横向滚动并两端 24 px 渐隐，无溢出菜单。临时（预览）标签用斜体，下一次预览打开会替换它，双击、「Keep Open」或拖动即固定。Agent 控制的终端标签用琥珀色。文件标签文字带 git 状态色。
- **标签右键**：Rename（终端、侧聊）、Close、Close Others、Close to the Right、Close All、Keep Open（预览标签）、Pin to workspace，文件标签附加文件树菜单与 Open in IDE。`⌘W` 关闭，`⌘⇧T` 重开（最近 50 个），`⌃]` / `⌃[` 切换标签。
- **「+」菜单**：每个分栏一个，280 × 420 的可搜索菜单，输入框提示「Open any file, URL, ...」。无输入时按固定顺序列出可用应用（文件、变更、PR 列表、终端、浏览器、侧聊等，各带快捷键），已有侧聊时出现「Side Chats ▸」子菜单。有输入时依次给出 PR 号匹配、URL、应用、计划、侧聊、浏览历史（最多 5）、文件（最多 8），总数上限 12。
- **自动种入的应用标签**：变更、浏览器新标签、PR 列表等在可用时自动出现；用户关掉后记为「已驳回」，直到从菜单、快捷键或收起栏重新打开。
- **标签归属**：文件、浏览器、计划标签属于某个 Agent，只在选中该 Agent 时显示；终端与用户浏览器标签在同一工作区的 Agent 间共享。
- **空态**：一组应用卡片，`repeat(auto-fit, minmax(0, 7.5rem))`，卡片 5:4、1 px 描边、圆角 12，悬停描边加深并铺 `--cursor-bg-card`。
- **收起栏**（`"collapsed-apps-rail.react.js"`）：右侧栏隐藏时贴在对话旁。带标签模式宽 260 px：先「Open Tabs」列出已开标签，再「On <工作区>」按固定顺序列出变更（带 `+a −d`）、每个 PR（状态色图标加标题）、浏览器、终端（子菜单）、文件、侧聊（新建）等，最后是可折叠的「Side chats」（最多 5 行）。宿主窄于 880 px 或用户最小化时变成 40 px 纯图标竖条。点任意行先打开右侧栏再激活对应应用。右侧栏里**没有**单独的「Agent 详情卡」，分支、环境与上下文在输入框的环境栏与托盘里。

### 2.2 变更（Changes）

- **范围菜单**：Last Agent Turn、Uncommitted、Staged、Unstaged、All Changes（功能开关）、Commits ▸（全部提交或前 6 条，可勾选两个形成区间）。每行右侧带 `+a −d`，静置四级灰，悬停时转绿红。默认取上次选择，但「Last Agent Turn」不作为偏好记住。分支范围可选基准分支。
- **表头右侧**：刷新环、「Editor Options」**⋯ 菜单**（Layout ▸ Unified / Split、Ignore Whitespace、Word Wrap、Find in Changes、Collapse All、Refresh Changes）、View PR、提交分体按钮、文件树开关。显示类选项都收在 ⋯ 里，表头只留少量图标。
- **提交分体按钮**：Commit、Commit & Push、Commit & Create PR、Push、Create PR、Create Branch & Commit 等；选过的动作记为默认。有 PR 时换成合并、标记就绪、自动合并、解决冲突与合并方式单选。**这些 git 动作由客户端拼成带类型参数的模拟用户消息交给 Agent 执行**（锚点 `Execute the selected diff-tab commit action.`），只有暂存、取消暂存与丢弃在本地直接执行。
- **文件树**：在 diff 右侧，默认收起，宽 220（180–460）。行高 28；每文件有暂存复选框、`+a −d`、状态图标（新增绿、修改橙、删除红、重命名青），悬停出现丢弃。顶部可搜索与按「已删除 / 测试文件」过滤。
- **文件卡片**：粘顶表头 30 px：图标、路径、`+a −d`、New / Deleted / Renamed 标记、丢弃（未暂存范围）、暂存复选框。点表头折叠，Alt 点击全部折叠；勾选暂存后自动折叠该卡片；Cmd 点击某行在该行打开文件。右键：Open File、Copy File Path、Copy Remote URL。未改动区域可展开。超过 200 KB 或 1000 行的 diff 默认隐藏，显示「Load Diff」，超过 5 MB 不可显示。
- **行选区**：在行号上选中范围即把带 diff 文本的代码引用插入输入框；普通文本选区浮出「Add to Chat / Add to Side Chat」。`⌘L` 同样加入。
- **丢弃确认**：区分已跟踪与未跟踪文件，按钮「Discard Tracked Only / Discard All」，或只有未跟踪时「Move to Trash」，并写明不可撤销。
- **空态**按范围分别给文案，例如「No changes in the last turn」「No uncommitted changes on your local branch」；非 git 目录提供「Initialize Repository」。
- **数据**：工作区与分支范围来自 git（`--numstat`），由文件监听、git 事件、窗口聚焦与手动 `⌘R` 触发刷新；「Last Agent Turn」**不走 git**，而是由该轮 Agent 的编辑工具调用拼出，运行中每 500 ms 流式更新。
- **快捷键**（变更标签内）：`⌘R` 刷新、`⌘F` 查找、`⌃\` 打开提交菜单、`⌃H` 切换暂存、`⌃;` 折叠当前文件、`⌃⇧;` 全部折叠、`⌃↩` 按范围执行暂存或提交推送、`⌃Y` / `⌃U` 下一个与上一个文件、`⌘L` 加入对话。

### 2.3 文件

- 文件标签分三块：表头、正文（编辑器或预览）、**右侧**文件树（默认展开，宽 220，180–460；正文窄于 400 px 时自动收起，打开媒体文件时也收起）。树有「文件 / 搜索 / 引用」三种模式。
- 表头 40 px：后退、前进（按标签记录历史）、可横向滚动的面包屑（每段可选同级文件）、Markdown / SVG / CSV 的「预览 / 源码」分段切换、⋯ 菜单（保存、丢弃、在 Finder 中显示、复制相对路径、复制远端链接、Diff View 开关、行号、换行、Git Blame、自动保存等）、搜索文件、浏览文件（收起时悬停 75 ms 弹出浮动文件树）。
- 单击文件以**预览标签**打开，编辑或双击后固定。

### 2.4 终端

- 每个终端一个标签。表头 40 px 显示终端标题；Agent 正在使用的终端显示「Agent is using this terminal. It's read-only.」并禁止输入。右侧有终端列表开关，列表在**右侧**，默认收起，分组为「当前工作区」「Agents」「Other Agents」（默认折叠）。
- 用户终端关闭前确认，Agent 终端不能从标签关闭、可从列表结束。终端可重命名。
- 终端快捷键会在只有非终端内容时**向下拆分**一个终端分栏，已有底部终端分栏时复用。终端输出选区可「Add to Chat」（`⌘L`）。

### 2.5 PR

- PR 标签图标随状态着色（打开绿、已合并紫、关闭红、草稿无色）。表头三行：第一行「head → base」分支（点击复制）与右侧刷新、⋯ 菜单（Refresh、Edit Title、Edit Description、Copy Link、Open on Web、Fix Merge Conflicts、Close PR、Reopen PR、Link / Unlink PR）、Approve、主行动按钮；第二行 18 px 标题（最多 3 行）加 `#N`，其后「Add to Chat」与「Copy URL」；第三行子视图：**Description、Changes N、Commits N、Checks、Reviews**，子视图标签高 24、静置三级灰、悬停与激活加底色。
- 主行动按钮：创建 PR（草稿或就绪）、合并（合并方式单选，可「Bypass failing requirements」）、Merge when ready、Mark as Ready、Resolve Merge Conflicts。Close 与 Reopen 不确认。
- 刷新：`⌘R` 手动；headSha、提交数、评审数变化时局部刷新；检查每 30 秒轮询，出错按 1.5 倍退避到 3 分钟；实时流健康时跳过轮询；变更后进入短时间密集轮询。只在标签激活且右侧栏可见时拉取。
- 输入框上方另有「Git Actions」胶囊（与变更表头同一组动作）与按 Agent 的 PR 托盘；`/commit`、`/push`、`/create-pr`、`/fix-merge-conflicts` 等斜杠命令同样交给 Agent 执行。

### 2.6 侧聊

- 侧聊是以父对话为上下文的持久子 Agent，「runs alongside without interrupting the main chat」。每个侧聊一个标签，内容是完整对话界面与独立输入框；首条追问会固定预览标签。侧聊里不能再开侧聊。
- 入口：`⌘⇧S`（会把当前选中文本作为提及带入）、`/side`、`/btw`、选区菜单「Add to Side Chat」、排队消息菜单「Move to Side Chat」、「+」菜单与收起栏。
- 关闭：关闭标签只是**隐藏**，不停止；侧聊仍在运行时弹窗「Side Chat Is Still Running」，按钮 Close、Stop and Close、Cancel。隐藏的侧聊可从「+」菜单或收起栏重开。

## 3. 两者的共同点与分歧

| 主题 | T3 Code | Cursor |
| :--- | :--- | :--- |
| 停靠 | 只停靠右侧；终端另有底部抽屉 | 只停靠右侧；内部可平铺拆分 |
| 开关快捷键 | `mod+alt+b` | `⌘⌥B` |
| 收起态 | 浮动「线程详情卡」：信息加操作，可配置行 | 「收起栏」：已开标签与应用入口，带改动数与 PR 状态 |
| 标签关闭按钮 | 悬停时替换左侧图标 | 悬停时在右侧淡入并遮罩文字 |
| 打开文件 | 每个文件一个标签 | 预览标签，固定后才常驻 |
| Diff 范围 | Changes（对比基准，默认）/ Uncommitted / Latest turn / Turn ▸ / Commits ▸ | Last Agent Turn / Uncommitted / Staged / Unstaged / Commits ▸ |
| Diff 显示选项 | 工具栏逐个图标 | 收进 ⋯ 菜单 |
| Diff 写操作 | 没有回退与暂存 | 暂存、丢弃；提交推送交给 Agent |
| 行选区 | 写评论后成为输入框胶囊 | 选中即成为输入框引用 |
| 文件树位置 | 右侧 | 右侧 |
| 终端 | 抽屉或标签，最多 4 分屏，不可重命名，关闭总是确认 | 标签，可重命名，Agent 终端只读，用户终端关闭确认 |
| PR | 详情卡胶囊（Resolve / Ready / Fix / Merge）加 PR 标签（Summary / Guide / Timeline / Code） | PR 标签（Description / Changes / Commits / Checks / Reviews）加 Git Actions 胶囊 |
| 侧聊 | 隐藏 fork，共用 worktree；关闭未使用的即删除 | 子 Agent；关闭只隐藏，运行中确认 |
| 刷新模型 | 推送 git 状态，Diff 按修订号失效，无轮询 | 文件监听加 git 事件；PR 检查 30 秒轮询 |
