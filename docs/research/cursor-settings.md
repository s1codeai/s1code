# Cursor Settings 桌面调研

环境为 macOS 上的 Cursor 3.32.10，1920 × 1080，显示缩放 1×，Cursor 当前处于浅色外观。本机可从 Agent Window 和传统 IDE 两处进入设置，两处栏目与栅格有差异。尺寸基于 1280 px 宽的窗口截图。标为「估算」的数值来自视觉或边缘测量，颜色来自截图的合成像素，受窗口透明度和桌面背景影响。

## 1. 打开与关闭

- **Agent Window** 通过左下角齿轮或 ⌘, 进入，也可从 macOS 的 Cursor → Settings 访问。首次落在 General，搜索框显示插入点。设置复用当前窗口，左栏和主内容切换为设置，底部账号和齿轮保留。点左上 Back 返回之前的视图。实测 ⌘⇧J 在该窗口未打开设置。[齿轮进入](shots/cursor/01-general-entry.png) · [⌘, 结果](shots/cursor/15-shortcut-command-comma.png)
- **传统 IDE** 通过右上角齿轮、⌘⇧J 或菜单 Cursor → Preferences → Cursor Settings 进入。菜单为 Cursor Settings 标注 ⌘,，另外为 VS Code Settings 标注 ⌘⇧,。Cursor Settings 自身是编辑器标签，默认 General，可以点标签右侧 × 关闭。右上 Agents Window 是切至 Agent Window 的入口。[IDE 标签](shots/cursor/16-ide-general-top.png) · [右上角齿轮](shots/cursor/28-ide-gear-entry.png) · [菜单路径](shots/cursor/27-ide-menu.png)
- 下拉菜单可用 Esc 收起。测试期间没有选择新值。

## 2. 整体布局

### Agent Window

| 部位 | 尺寸与排列 |
| --- | --- |
| 左栏 | 260 px 宽，含右边缘 1 px 分隔。交通灯之后是 Back；Search Settings 在 x=8、y=83，宽 243 px、高 28 px。 |
| 导航 | 第一个选项在 y=129，选中底宽 243 px、高 30 px，步距 32 px，圆角约 8 px。图标约 14 px，起点 x=17；文本起点 x=40。外链在标题后有小箭头。无分组标题，账号入口停靠底部。 |
| 内容 | 左栏之后占剩余宽度，常规卡片宽 680 px，从 x=430 到 x=1110，两侧各留约 170 px。这里测量的是当前窗宽下的列宽。右面板独立滚动，滚动条靠窗口右边缘。 |
| 排版 | 页面标题约 17 px / 22 px，中等字重；分组标题约 12–13 px / 18 px；行标题、描述和控件文字约 13 px / 19 px，常规字重。页面标题和分组标题较卡片边缘缩进 8 px。均为估算。 |
| 卡片与间距 | 普通卡片圆角约 12 px，微灰填充，边缘不画明显描边。行左右内边距约 12 px。双行文字的行高实测约 61 px，描述换行时随内容增高。分隔线约 1 px，从内边距开始。卡片后约 26 px 至下一组标签，标签到卡片约 8–10 px。 |

### IDE

- 面板宽 1280 px 时，导航位于 x=48 至 248，宽 200 px；内容自 x=296 至 1232，实测宽 936 px，间隔 48 px。面板顶部保留约 48 px 右留白和 20 px 顶留白。编辑器收窄到约 660 px 时，导航自动缩成约 28 px 宽的图标列，文字和搜索隐藏，卡片变为约 560 px。[窄布局](shots/cursor/16-ide-general-narrow.png)
- 宽布局将账号和套餐放在导航顶部，之后是约 200 × 29 px 的 Search settings。导航没有组名，用横线分隔为四组。每项步距约 25 px、选中高度约 24 px，图标约 12 px，文字约 13 px。
- 卡片保留 12 px 内缩、约 61 px 双行、1 px 内缩分隔和约 12 px 圆角。标题约 18 px 半粗体；在卡片和分组标题之间延续较大的留白。内容随编辑器大小变化，两次宽度观测不足以确定最大宽度。

## 3. 逐页结构与截图

### Agent Window

左栏共有 13 个入口，11 个窗口内页面和 2 个出站链接。

| 左栏 | 从顶部到底部 |
| --- | --- |
| General | 顶部蓝灰迁移横幅含说明、胶囊按钮和关闭图标。Account 单行卡；Startup 三行；Notifications 四行；Extension Security 单行；Privacy 状态块与登出入口。[顶部](shots/cursor/01-general-top.png) · [底部](shots/cursor/01-general-bottom.png) |
| Appearance | Theme 单行卡；Agent Conversations 放滑杆和开关；Colors 放滑杆、色样和开关；Typography 混排步进器、选择器、差异预览；底部有 High Contrast、Motion、Fun、Privacy 四个单行组。[顶部](shots/cursor/02-appearance-top.png) · [中段](shots/cursor/02-appearance-middle.png) · [底部](shots/cursor/02-appearance-bottom.png) |
| Plan & Usage | 两张等宽方案卡并排，间距约 16 px，升级卡用淡蓝底与细蓝边。下方是跨全宽额度卡，百分比作为主视觉，细进度条贴底；额外额度区放余额、动作和上限。[页面](shots/cursor/03-plan-usage-bottom.png) |
| Agents | Conversation、Third-Party Imports、Context and Tools、Execution and Approvals、Terminal and Editing。Run Mode 用可换行的左侧说明、右侧较长下拉和内联帮助链接；Computer Use 用卡内空状态。[顶部](shots/cursor/04-agents-top.png) · [中段](shots/cursor/04-agents-scroll.png) · [底部](shots/cursor/04-agents-bottom.png) |
| Remote Control | 页标题带一行说明。This computer、Paired devices、Other computers、Self-Hosted Workers 分卡；Connected 为内联绿色状态。配对空状态沿用左右行布局，操作在右侧。[页面](shots/cursor/05-remote-control-top.png) |
| Cloud Agents ↗ | 带外链标识的导航入口。[悬停](shots/cursor/06-cloud-agents-hover.png) |
| Models | 顶部两张单行配置卡；随后 28 px 搜索框占满列表顶部，旁有刷新图标。模型名与右侧开关组成约 44 px 高的密集行，底部用 Show more 和 API Keys 折叠入口收束。[顶部](shots/cursor/07-models-top.png) · [底部](shots/cursor/07-models-bottom.png) |
| Voice | 第一张卡混排总开关、选择器、音色试听图标、关键词标签输入。Status Chimes 四行在开关前放独立试听图标。[页面](shots/cursor/08-voice-top.png) |
| Source Control | Pull Requests、Attribution、Branches、Worktree Cleanup、Cursor-Managed Worktrees。工作树清理说明在卡片外、分组标题下；工作树无条目时留下短提示。[顶部](shots/cursor/09-source-control-top.png) · [底部](shots/cursor/09-source-control-bottom.png) |
| Browser & Network | 首卡是浏览器目标和三个开关。Network 卡的域名行在右侧并列两个文字动作，诊断行保留一个动作。[页面](shots/cursor/10-browser-network-top.png) |
| Code Intelligence | Tab、Codebase、Ignore Files、LSP。长说明自动换行；Ignored Files 右侧使用窄文本框。[顶部](shots/cursor/11-code-intelligence-top.png) · [底部](shots/cursor/11-code-intelligence-bottom.png) |
| Beta | 仅一张三行卡，下拉、开关、下拉。两条更新相关描述能自然折行。[页面](shots/cursor/12-beta-top.png) |
| Docs ↗ | 带外链标识的导航入口。[悬停](shots/cursor/13-docs-hover.png) |

### IDE

左栏共有 13 个入口，9 个内嵌设置页，另外是 VS Code Settings、Cloud Agents、Customize、Docs 四个跳转入口。Appearance 与 Remote Control 独立栏目仅在 Agent Window 的本次截图中出现。

| 栏目 | 结构与截图 |
| --- | --- |
| VS Code Settings ↗ | 打开另一个编辑器标签，顶部是搜索和 User／Workspace 切换，左侧是传统分类树。[跳转结果](shots/cursor/19-ide-vscode-settings.png) |
| General | 迁移横幅、Account、Preferences、Layout、Startup、Notifications、Extension Security、Privacy。Layout 用双图文选项呈现 Editor 与 Agent，然后混排选择器、开关和 NEW 标记。[顶部](shots/cursor/16-ide-general-top.png) · [中段](shots/cursor/16-ide-general-middle.png) · [底部](shots/cursor/16-ide-general-bottom.png) |
| Plan & Usage | 两栏方案卡、全宽使用量和余额卡。 [顶部](shots/cursor/17-ide-plan-usage-top.png) · [底部](shots/cursor/17-ide-plan-usage-bottom.png) |
| Agents | 增加 Applying Changes 组，Terminal and Editing 有更多 IDE 选项。 [顶部](shots/cursor/18-ide-agents-top.png) · [中段](shots/cursor/18-ide-agents-middle.png) · [审批组](shots/cursor/18-ide-agents-middle-2.png) · [底部](shots/cursor/18-ide-agents-bottom.png) |
| Models | 筛选区、逐行开关、目录展开与 API Keys。 [顶部](shots/cursor/20-ide-models-top.png) · [中段](shots/cursor/20-ide-models-middle.png) · [底部](shots/cursor/20-ide-models-bottom.png) |
| Voice | 通话配置卡与四行提示音卡。 [顶部](shots/cursor/21-ide-voice-top.png) · [底部](shots/cursor/21-ide-voice-bottom.png) |
| Source Control | 增加四行 Agent Review 组。 [顶部](shots/cursor/22-ide-source-control-top.png) · [底部](shots/cursor/22-ide-source-control-bottom.png) |
| Browser & Network | 分为浏览器自动化和网络卡。 [顶部](shots/cursor/24-ide-browser-network-top.png) · [底部](shots/cursor/24-ide-browser-network-bottom.png) |
| Code Intelligence | Tab、Codebase、Ignore Files 三组，包含 Edit 入口。 [顶部](shots/cursor/25-ide-code-intelligence-top.png) · [底部](shots/cursor/25-ide-code-intelligence-bottom.png) |
| Beta | 一张三行卡。 [页面](shots/cursor/26-ide-beta-top.png) |

### Customize

General 迁移横幅的 Open Customize 进入 Agent Window 的 Customize。顶部先放横幅，再放搜索和市场按钮，接着是一排胶囊过滤项。内容宽约 732 px。Rules 按来源显示数量与右对齐的 + New 次按钮。规则行用左图标、标题、可选描述和右侧省略号；单行约 45 px，双行约 51 px。MCPs 按连接状态分组，约 54 px 一行，用图标角标显示状态，标题旁显示来源胶囊，辅助动作靠右。Skills 沿用列表与 + New，长描述单行省略，分组下有 Show more。可用窗口历史返回或从左下角齿轮回到设置。[Skills](shots/cursor/14-customize-entry.png) · [Rules](shots/cursor/14-customize-rules.png) · [MCPs](shots/cursor/14-customize-mcps.png)

## 4. 控件与交互

| 控件 | 观察 |
| --- | --- |
| 开关 | 约 32 × 20 px，胶囊轨道，白色约 16 px 滑块，开启时滑块在右。双行设置中垂直居中。 |
| 下拉 | 高约 28 px，内容决定宽度，边框 1 px、圆角约 8 px，右侧细向下箭头。Window Restoration 展开始于触发器下方约 5 px，靠右对齐，下拉宽约 198 px。白色表面带轻微阴影，圆角约 16 px，内边距约 5 px，每项约 30 px。当前值用灰底和右勾标识。Esc 收起。[展开截图](shots/cursor/01-general-expanded.png) |
| 输入 | 搜索框左侧放约 14 px 放大镜，输入与占位符共享基线；常规输入有浅灰填充、1 px 线和约 6–8 px 圆角。 |
| 滑杆和步进器 | 滑杆轨道约 6 px 高，圆形滑块约 14 px，旁边或下方标值。步进器在同一个圆角外框里排减号、值、加号，约 112 × 28 px。 |
| 按钮 | 次按钮在浅底上用 1 px 中性边线，如 Account 的 Open。主按钮用蓝底白字，如 Pair a device。Unregister all 以中性小按钮呈现。登出独占底部动作位置。 |
| 标签和状态 | Connected 是挨着标题的淡绿胶囊；Voice 的关键词是灰底短标签，右侧有 ×。 |
| 列表与空状态 | Models 将筛选、刷新、逐条开关和展开动作放在同一列。Remote Control 的空状态保留左标题与说明、右侧主动作；Computer Use 和 Worktrees 使用短文本。 |
| 单选、复选框、分段选择 | IDE 的 Window Layout 使用约 162 × 61 px 的双选项图文分段，当前项底色更深。展开菜单以勾表示当前值。Agent Window 主页面未见独立复选框组。 |

IDE 的 Browser & Network 提供一个只读内联详情。点 Required Domains 的 Show 后，在原卡片中增加域名和用途两列的紧凑列表，右侧文案变为 Hide。按 Esc 后列表仍展开，收起入口是 Hide。配对、登录、购买和登出的弹窗未打开。[入口悬停](shots/cursor/24-ide-browser-network-hover.png) · [详情展开](shots/cursor/24-ide-browser-network-details.png) · [Esc 后](shots/cursor/24-ide-browser-network-after-escape.png)

## 5. 状态效果

真实鼠标悬停已分别采集导航、普通设置行、模型行、按钮、开关、下拉。下拉悬停空白区域由约 #F0F0F0 变为 #E5E5E5，边缘变深。已选导航项保留灰色圆角底，外链悬停保留箭头。初始搜索框出现插入点和较深边界，展开项以灰底与右侧勾表示选中。普通设置行悬停的空白区域像素不变。未选导航悬停约 #E3E3E2，Open 次按钮悬停填充约 #E5E5E5，开启开关悬停由 #1680F3 变为 #1776DE。按下帧、过渡时长以及系统光标形态只拍到部分控件，IDE 齿轮显示手形，详情内容区显示箭头。禁用样式没有通过改变设置强行触发。

[导航悬停](shots/cursor/01-general-hover-nav.png) · [普通行悬停](shots/cursor/01-general-hover-row.png) · [开关悬停](shots/cursor/01-general-hover-toggle.png) · [按钮悬停](shots/cursor/01-general-hover-button.png) · [下拉悬停](shots/cursor/01-general-hover-select.png) · [模型行悬停](shots/cursor/07-models-hover-row.png) · [键盘聚焦](shots/cursor/01-general-keyboard-focus.png)

## 6. 颜色与字体

以下是 General 在默认截图下的 RGB 取样，括号内为取样区域。像素抗锯齿会影响细字体的取样。

| 元素 | 采样 |
| --- | --- |
| 内容背景 | #F8F8F7 至 #F9F8F8（右侧空白） |
| 导航背景 | #EDE9E5 至 #EEECE9（Docs 下方空白区域） |
| 导航选中 | #DDDDDD（General 选中胶囊空白处） |
| 正文卡片 | #F1F0F0、#F0EFEF（Startup） |
| 分隔线 | 约 #E5E5E5（Startup 首两行之间） |
| 主文字 | #1C1C1C（General 标题、下拉已选值中的实色像素） |
| 描述文字 | 约 #646464（Tips 描述笔画样点） |
| 控件强调 | #1680F3（开启轨道） |
| 关闭开关与滑块 | #E0E0E0、#FFFFFF |
| 展开菜单选中行 | #EDEDED |

IDE 设置区域另测得白底 #FFFFFF、浅卡片 #F6F6F6、导航选中 #F2F2F2、分隔 #EDEDED。

字体外观接近 macOS 系统无衬线，Appearance 显示默认为 System font；代码示例使用 System monospace。导航、说明和标题字级估算见第 2 节，方案卡的名称约 18 px 半粗体，用量读数约 22 px，方案卡眉题约 11 px 大写并增加字距。

## 7. 设置项附录

控件以截图中出现的方式标注。模型和套餐等动态内容属于本次账号和版本快照。

### General

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Account | 访问账号和账单 | Open 按钮，带外部入口图标 |
| Tips | 空白页显示轮播提示 | 开关 |
| Window Restoration | 决定启动时恢复哪个窗口 | 下拉 |
| Continue Interrupted Agents | 重载或重启后继续 Agent 任务 | 开关 |
| System Notifications | Agent 完成或需要关注时通知 | 开关 |
| Warning Notifications | 显示低紧急度警告 | 开关 |
| Menu Bar Icon | 控制系统菜单栏图标 | 开关 |
| Completion Sound | 完成或需要关注时播放提示音 | 开关 |
| Verify Extension Signatures | 安装和加载扩展时验证签名 | 开关 |
| Privacy | 展示数据共享状态并提供隐私配置入口 | 状态标记、Configure 下拉 |
| Log Out | 退出当前账号 | 按钮 |

### Appearance

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Theme | 选择界面外观或跟随系统 | 下拉 |
| Tool Call Density | 调整对话工具调用的详情密度 | 带刻度滑杆 |
| Chat Width | 设置 Agent 对话最大宽度 | 带当前值和端点文字的滑杆 |
| Code Block Word Wrap | 对话代码块长行折行 | 开关 |
| Themed Diff Backgrounds | 应用主题的差异预览背景 | 开关 |
| Hue | 选择界面色调 | 滑杆和圆形色样 |
| Intensity | 调整色调混合强度 | 滑杆与百分比 |
| Reduce Transparency | 将半透明表面换成不透明表面 | 开关 |
| Zoom | 调整窗口缩放 | 带百分比的 − / + 步进器 |
| Code Font Size | 调整代码和差异视图字号 | 带数值的 − / + 步进器 |
| UI Font Family | 选择界面字体 | 下拉 |
| Code Font Family | 选择代码字体 | 下拉和内联差异预览 |
| Font Smoothing | 使用系统字形抗锯齿 | 开关 |
| Follow System High Contrast | 随系统启用高对比外观 | 开关 |
| Reduce Motion | 减少界面动画或跟随系统 | 下拉 |
| Give the Agent a Confetti Cannon | 允许 Agent 播放庆祝效果 | 开关 |
| Hide Email Address | 在界面内部分遮挡邮箱 | 开关 |

### Plan & Usage

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Current Plan | 显示当前方案和额度重置时间 | 摘要卡、Adjust Plan 次按钮 |
| Upgrade Available | 显示升级方案 | 强调卡、Upgrade 主按钮 |
| Weekly usage limit | 显示本期使用量 | 数值与进度条 |
| Additional usage credits | 显示额外额度余量 | 余额、Buy credits、Set auto top-up 按钮 |
| Monthly additional usage | 显示额外用量 | 数值 |
| Monthly additional usage limit | 显示上限设置 | 状态与 Edit 入口 |

### Agents

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Submit with ⌘ + Enter | 调整发送和换行的快捷键 | 开关 |
| Default Environment | 新 Agent 的默认环境 | 下拉 |
| Default Model | 新 Agent 的默认模型 | 下拉 |
| New Messages | 工作中收到新消息的默认处理方式 | 下拉 |
| Manually Sent Messages from Queue | 从队列手动发送消息时的默认处理方式 | 下拉 |
| Usage Summary | 控制对话底部用量摘要 | 下拉 |
| Auto-Approve Mode Transitions | 控制 Agent 模式切换确认 | 开关 |
| Include Third-Party Plugins, Skills, and Other Configs | 导入其他工具的 Agent 配置 | 开关 |
| Import Claude Code Conversations | 导入并继续其他工具的对话 | 开关 |
| Web Search Tool | 控制 Agent 网页搜索能力 | 开关 |
| Auto-Accept Web Search | 控制搜索审批 | 开关 |
| Web Fetch Tool | 控制 URL 内容获取能力 | 开关 |
| Wait for MCP Authentication | 控制 MCP 认证等待 | 开关 |
| Sync Skills for Cloud Agents | 将本地技能同步到云端 Agent | 开关 |
| Run Mode | 选择工具运行和审批模式 | 下拉、说明、Learn more 链接 |
| Read Access | 选择工作区外文件读权限 | 下拉 |
| File-Deletion Protection | 控制自动删除保护 | 开关 |
| External-File Protection | 控制工作区外写入保护 | 开关 |
| Allowlist Options | 提供自动模式允许列表配置入口 | 展开控制 |
| Computer Use | 显示被持久允许的应用 | 应用列表或空状态 |
| Legacy Terminal Tool | 为不兼容的 shell 使用旧终端工具 | 开关 |

### Remote Control

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Control local agents from your phone | 从手机访问当前电脑上的本地 Agent | 开关和 Connected 状态 |
| Computer name | 设置在手机端显示的电脑名称 | 文本框 |
| Prevent sleep | 插电时保持电脑在线 | 开关 |
| Paired devices | 显示已配对设备并提供入口 | 空状态、Pair a device 按钮 |
| Automatically register computers | 在其他电脑登录时自动注册 | 开关 |
| Disable on all of my computers | 注销所有已注册电脑 | Unregister all 按钮 |
| Enable local self-hosted workers | 接受云端 Agent 的本地运行 | 开关 |

### Models

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Explore Subagent Model | 选择探索子 Agent 的模型 | 下拉、信息图标 |
| Coordinator effort | 设定新 Project 的协调器工作强度 | 下拉 |
| Add or search model | 筛选或查找可加入选择器的模型 | 搜索框 |
| 模型目录 | 控制可在模型选择器看到的模型 | 逐行开关 |
| Show 35 more | 显示剩余目录条目 | 展开按钮 |
| API Keys | 显示密钥相关配置入口 | 折叠区 |

本次折叠状态下可见 Grok 4.7、Grok 4.6、Composer 2.5、Claude Opus 5.5、Gemini 4 Neon、Gemini 4 Carbon、Muse Wonder、GPT-5.6 Sol、Claude Fable 5.2、Claude Sonnet 5.5、Claude Opus 5、Claude Opus 4.8、Gemini 4 Hydrogen。

### Voice

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Voice chat | 显示或隐藏语音聊天入口 | 开关 |
| Agent Voice | 设定语音会话音色 | 下拉 |
| Speed | 设定语速 | 下拉 |
| Language | 设定语音会话语言 | 下拉 |
| Microphone | 选择输入设备 | 下拉 |
| Submit Keywords | 管理听写提交关键词 | 可删除的标签输入 |
| Task Sent | 任务发出时播放音效 | 开关 |
| Result Arrives | 结果到达时播放音效 | 开关 |
| Needs Decision | 需要用户决策时播放音效 | 开关 |
| Error | 出错时播放音效 | 开关 |

### Source Control

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Review Provider | 选择 PR 审查服务 | 下拉 |
| PR Link Destination | 决定打开 PR 的位置 | 下拉 |
| Manage Origin Settings | 进入 Origin 管理界面 | Open 按钮 |
| Commit Attribution | 为 Agent 提交添加共同作者标记 | 开关 |
| PR Attribution | 为 Agent 创建的 PR 添加来源标记 | 开关 |
| Branch Prefix | 配置 Agent 的分支前缀 | 文本框 |
| Max Worktrees | 控制保留的工作树数 | 数值步进器 |
| Max Total Size (GB) | 控制保留工作树的空间上限 | 数值步进器 |
| Cursor-Managed Worktrees | 列出受管理的工作树 | 列表或空状态 |

### Browser & Network

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Browser Automation | 选择浏览器自动化连接目标 | 下拉与状态说明 |
| Browser Protection | 防止 Agent 自动使用浏览器工具 | 开关 |
| Open Local Links in Cursor Browser | 在内置浏览器打开本机链接 | 开关 |
| Open Web Links in Cursor Browser | 在内置浏览器打开网页链接 | 开关 |
| HTTP Compatibility Mode | 选择 HTTP 兼容性配置 | 下拉 |
| Required Domains | 查看或复制需要连通的域名 | Show 与 Copy Domains 按钮 |
| Network Diagnostics | 检查服务的网络连通性 | Run Diagnostic 按钮 |

### Code Intelligence

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Cursor Tab | 使用上下文代码建议 | 开关 |
| Partial Accepts | 逐词接受建议 | 开关、信息图标 |
| Suggestions While Commenting | 在注释区域给出建议 | 开关 |
| Whitespace-Only Suggestions | 给出只修改空白字符的建议 | 开关 |
| Imports | 自动补充 TypeScript 导入 | 开关 |
| Ignored Files | 设置不触发建议的文件模式 | 带示例占位符的输入框 |
| Index Repositories for Instant Grep | 本地索引仓库以加速搜索 | 开关 |
| Hierarchical .cursorignore | 在子目录中应用忽略规则 | 开关 |
| Ignore Symlinks in .cursorignore Search | 搜索忽略文件时跳过符号链接 | 开关 |
| Enable LSPs | 在工作区启用语言服务器 | 开关 |
| Enable LSPs for Worktrees | 在 Agent 工作树中启用语言服务器 | 开关 |
| Maximum Local LSP Workspaces | 限制并发运行 LSP 的本地工作区数量 | 数值控件 |
| Maximum Remote LSP Workspaces | 限制并发运行 LSP 的远程工作区数量 | 数值控件 |

### Beta

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Update Access | 选择更新发布轨道 | 下拉 |
| Automatic Updates | 控制后台自动更新 | 开关 |
| Agents Window Type | 选择 Agent Window 版本 | 下拉 |

Cloud Agents 和 Docs 是出站导航，本次检查到悬停为止。API Keys 保持折叠，未读取密钥内容。截图中的账号区域和部分工作区标识已遮挡。


### IDE General 独有项

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Editor Settings | 打开编辑器偏好 | Open 按钮 |
| Keyboard Shortcuts | 打开快捷键编辑器 | Open 按钮 |
| Import Settings from VS Code | 导入设置、扩展与键位 | Import 按钮 |
| Reset “Don’t Ask Again” Dialogs | 查看此前隐藏的警告或提示 | Show 按钮 |
| Window Layout | 选择 Agent 或 Editor 默认布局 | 带缩略图的二选一分段 |
| Conversation Density | 调整对话中工具调用详情 | 下拉 |
| Title Bar | 控制 Agent 布局的标题栏 | 开关 |
| Status Bar | 控制窗口底部状态栏 | 开关 |
| Review Control Location | 选择行内差异审查控件的位置 | 下拉 |
| Auto-Hide Editor When Empty | 编辑器为空时扩张聊天区 | 开关 |
| Open Chat as Editor Tabs | 将聊天作为编辑器标签展示 | 开关、NEW 标签 |

IDE General 在本次快照中没有 Agent Window 的 Tips、Continue Interrupted Agents 和 Warning Notifications。

### IDE Agents 差异项

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Text Size | 调整对话文字大小 | 下拉 |
| Code Block Word Wrap | 对话代码块长行折行 | 开关 |
| Agent Autocomplete | 在写提示时给出上下文建议 | 开关 |
| Inline Diffs | 在编辑器内显示差异标记 | 开关 |
| Jump to Next Diff on Accept | 接受修改后跳到下一处差异 | 开关 |
| Auto Format on Agent Finish | Agent 完成后格式化文件 | 开关 |
| Toolbar on Selection | 选中代码时显示加入聊天工具栏 | 开关 |
| Themed Diff Backgrounds | 在行内差异显示主题背景 | 开关 |
| Terminal Hint | 在终端显示工作树入口 | 开关 |

IDE Agents 截图未显示 Agent Window 中的 Default Environment、Import Claude Code Conversations 或 Computer Use 空状态。

### IDE Source Control 差异项

| 设置项 | 说明 | 控件 |
| --- | --- | --- |
| Start Agent Review on Commit | 提交后自动审查修改 | 开关 |
| Include Submodules in Agent Review | 审查包含 Git 子模块里的修改 | 开关 |
| Include Untracked Files in Agent Review | 审查包含未追踪文件 | 开关 |
| Default Approach | 选择快速或更全面的审查方式 | 下拉 |

### 其他 IDE 差异

- **Code Intelligence** 在 Codebase 组增加 Ignore Files in .cursorignore，说明哪些文件排除在索引外，右侧 Edit。此次 IDE 页面没有显示 Agent Window 的 LSP 分组。
- **Browser & Network** 此次 IDE 页面没有显示 Agent Window 的 Open Web Links in Cursor Browser。
- **Plan & Usage、Models、Voice、Beta** 两处截图的主体控制类型一致。
