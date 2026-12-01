# Claude Code 桌面端工具轨迹实测

Claude Desktop 6.28899.6、Code 模式、macOS、浅色外观、繁体中文界面、英文提示词，逻辑尺寸 900 × 700 pt（1×）。在一个临时目录中新开窗口执行双文件工具轨迹测试，下文所有截图均取自该窗口。助手的英文工具描述与应用的本地化标签出现在同一轮对话中。

## 进行态与完成态标签

| 活动 | 进行态观测 | 完成态观测 |
| --- | --- | --- |
| Read | `正在讀取 beta.txt`，后接 `11 秒` | `已讀取 alpha.txt` 与 `已讀取 beta.txt` 分行显示 |
| List 与 glob | 第一条计划项处于激活态 | Listed files and found txt files |
| Search | Read/search 计划项处于激活态 | Searched for marker in txt files |
| Fetch | Fetching example.com | 子行显示 Fetch example.com，后接一条子消息 |
| Edit | `編輯中 alpha.txt` | `已編輯 alpha.txt`，附带 `+2 −2` |
| Create、move、delete | Creating summary, move to result, create and deleting temp file | Created summary, move to result, create and deleted temp file。Agent 将这些操作合并到了同一条命令中。 |
| Shell | 当前命令描述替换了读取标签 | Printed 250 numbered lines |
| Failure | Printing expected failure to stderr | Print expected failure to stderr and exit 7，带红色 `失敗` 尾注 |
| Plan | 7 行清单，当前激活项使用更深墨色 | 本轮结束后清单消失 |
| Delegation | 独立统计标记 | 两条子行与两条返回消息行 |
| Thinking | 高推理强度下的 Opus 5.5 在下一个工具前于同一行显示圆点、已用秒数与 `思考中`。另一轮在一条命令后回到 `思考中`。 | 下一个活动接替后，思考指示器消失。 |
| Approval | 手动模式下，命令卡片上方保留进行态工具描述与标记。卡片位于输入框上方，包含描述、命令与审批操作按钮。两个并发读取请求还会为另一个请求生成一行等待态。 | 点「Allow once」后卡片移除。执行行显示其描述与已用时间。命令完成后归入其所在片段。 |

![进行态读取与计划](claude-code-shots/live-read.jpg)

计划项的行首标记区分已完成、当前与待办条目。计划下方的活动行包含一个小型暖色动态标记、不断变化的文字标签、已用秒数以及尾部折叠箭头。在录制的这一段里，计时器跨多个不同工具从 11 秒推进到 38 秒，说明已用时间覆盖的不只是单次工具调用。

## 分组与折叠

正文消息会把工作切分成不同分组。第一个折叠组统计了 4 条命令、2 次读取、2 个子 Agent、2 条消息与 1 次失败；下一个组汇总了 1 个已编辑文件、1 条命令与行增删数。本轮结束时，已展开的分组保持展开状态。本次录制中完成态只出现分片段汇总，未观察到整轮级别的单个 “Worked for” 标签。

![已完成的分组与最终回答](claude-code-shots/completed.jpg)

![展开后的分组](claude-code-shots/history.png)

在原生尺寸下，分组左缘距窗口边缘约 81 pt。子行文字起始于约 x = 94 pt，相对分组缩进约 13 pt。相邻行间距约 37 pt，中间有一条细分隔线。折叠箭头紧跟在标签最后一个可见部分之后。对象使用的墨色比动词更深。落定行里只有成功与失败计数带颜色。

## 细节与动效

![内联编辑](claude-code-shots/edit.png)

编辑详情在其对应行下方展开，重复文件名并展示旧/新行号、红绿变更行、彩色前置竖条以及未改动上下文。

![命令输出](claude-code-shots/output.png)

命令在单独的带描边等宽行里展开，下方紧接纯等宽输出。在这张截图中，250 行结果的前 6 个完整行可见于输入框上方；这里只反映视口裁切。

第二次一次性会话在浅深两种外观下使用 900 × 700 pt 的 Code 窗口。仅录制窗口的 ScreenCaptureKit 流请求 60 Hz，录制器保留了呈现时间戳，包括合成器未输出新帧时的间隔。浅色活动视频采用可变采样间隔的 macOS 窗口录像，其帧表给出解码帧序号与毫秒级呈现时间；不同帧表的时间起点各自独立。

| 元素 | 触发条件 | 可见变化 | 实测时长与缓动 | 证据 |
| --- | --- | --- | --- | --- |
| 实时文字 | 稳定且较长的命令描述 | 一道高光从左到右扫过字形，计时器不参与扫光。 | 峰值每 3,000 ms 重复一次。在 268 px 的标签上，半高宽测得 121–125 px。第一次扫过时，峰值在两个 100 ms 间隔内从 x=66 移到 165 再到 218，靠近右缘时减速。下一次扫过在 1 像素误差内复现了相同位置。 | [33.6–37.2 s 标签裁剪](claude-code-shots/live-label-frames.png) |
| 执行标记 | 一条前台命令保持其描述 32 s | 四个暖色圆点组成正方形，对角两对交替擦肩移动、短暂排成一条对角线，随后恢复正方形。读取与思考调用还出现了单点与三点一行两种形态。 | 在固定执行裁剪区内，2.50 s 时滞下的红减蓝通道平均绝对差为 0.09 灰阶，对比 1.25 s 时的 0.63 与 0.63 s 时的 4.14。连续运动对约每 625 ms 切换一次。2.50 s 周期适用于该执行态变体。 | [标记序列](claude-code-shots/mark-frames.png) |
| 标签切换 | 文件对象到达，或命令切回思考 | 两个字符串短暂共处同一基线：旧字形淡出，新字形淡入，尾注随标签宽度变化水平移动。 | 命令文字在 39,033 ms 时完整；39,083 ms 时两个标签同时存在；旧文字在约 39,150 ms 融入背景。尾注移动在约 200 ms 内减速停止。首个 50 ms 采样间隙限制了起始时刻精度。 | [读取](claude-code-shots/read-frames.png) · [命令切思考](claude-code-shots/think-frames.png) |
| 实时组入场 | 提交高推理强度轮次 | 暖色圆点出现在活动基线处，随后开始变形。 | 第 28 帧无彩色标记；第 29 帧裁剪区内红减蓝通道总和已达 3,514 灰阶（第 31 帧为 4,063）。首个可见圆点在一个采样间隔内出现。 | [活动入场](claude-code-shots/activity-entrance.png) |
| 清单入场 | 首条计划项及后续更新 | 容器立刻占满高度，把下方活动行推下去。首条计划项在最终位置淡入；后续条目在第一个变化采样帧即占满整行。 | 首条在 8,150 ms 几乎透明，在 8,317 ms 清晰可读，约 170 ms。第二行出现在 8,317 至 8,350 ms 之间。 | [清单入场](claude-code-shots/entrance-frames.png) |
| 子项与详情 | 展开或收起折叠项 | 子项在相邻采样帧之间立即占据或释放全部布局高度。 | 第 19 到 20 帧间展开至多耗时 18 ms；第 55 到 56 帧间收起至多耗时 22 ms。前一次命令详情收起在点击后 115.5–132.2 ms 之间，旧布局到落定布局间隔 16.7 ms。 | [布局](claude-code-shots/disclosure-frames.png) |
| 折叠箭头 | 同一次点击 | 箭头独立于子项布局旋转。 | 展开在进入向下角度前产生 4 个中间角度（第 20–23 帧），从最后静止水平帧到首个落定垂直帧测得 90 ms，前半段完成大部分旋转。收起有 2 个中间帧，在第 58 帧落定（距第 55 帧 58 ms）。 | [箭头放大 4×](claude-code-shots/chevron-frames.png) |
| 本轮结束 | 命令完成且单词回答到达 | 实时命令与完成描述重叠；标记淡出，标签左移补位；回答出现在下方。 | 最大布局变化发生在 10,275 ms；主要重叠见于 10,345 ms；文字减速移动，约在 10,550 ms 进入静止位置 1 像素以内。 | [完成](claude-code-shots/end-of-turn.png) |
| 思考与审批 | 高推理强度，随后在另一轮进行手动权限决策 | 思考尾注与已用时间共处活动行；审批在卡片上方保留目标描述；批准后已用时间尾注恢复。 | 状态观测：等待轨迹不会切到独立弹窗，也不会隐藏待审批命令。 | [思考](claude-code-shots/high-effort-thinking.png) · [浅色审批](claude-code-shots/approval-light.png) · [深色审批](claude-code-shots/approval-dark.png) |

扫光分析先从背景中分离出字形像素，每个像素减去观测到的最暗值，再用 17 px 均值滤波平滑各列差值。标记分析分离出彩色像素，以最近原始帧重采样至 60 Hz 后在一系列时间滞后上对比同一裁剪区。统计过渡状态时从未使用插值帧。

| 采样像素 | 浅色 RGB | 深色 RGB | 有效黑 / 白覆盖率 |
| --- | --- | --- | --- |
| 背景 | 255,255,255 | 25,25,25 | 基准 |
| 摘要、子行动词、未强调命令描述、用时尾注 | 102,102,102 | 156,156,156 | 白底 60% 黑 / 深底 57% 白 |
| 已完成读取子行中的文件名 | 25,25,25 | 239,239,239 | 90% / 93% |

颜色采样在浅色外观取最暗的实心字形像素，深色外观取最亮的像素。有效覆盖率按纯黑或纯白相对实测背景计算，反映的是合成后的像素表现，而非唯一的 CSS alpha。[同外观对照裁剪](claude-code-shots/ink-tiers.png)

s1code 保留了外层用时折叠行；在其内部，正文将计数的动作片段隔开。原生与 Web 实现均在实时文字上使用渐变遮罩，并采用四点执行图案。标签交叉淡变与箭头旋转使用 NSH 的透明度与变换通道，这些动效通道无法自动插值文本固有宽度。失败尾注在窄屏下保留独立布局空间，折叠后的外层整轮行亦然。

## Provider 实测证据

Claude stream-json 与 Codex app-server 各自跑完了一轮隔离 Daemon 对话。Claude 会话产生了思考、独立的读取、通用 web-fetch 与子工具结果、编辑与命令；该 CLI 会话未上报计划工具，且将 “scratch directory” 理解成了自身的 scratchpad，因此编辑的文件与桌面端不同，测试脚本现已明确写明项目工作目录。Codex 产生了 3 条计划项、文件编辑、命令与网页搜索条目，失败命令完整保留了 stderr 与退出码 7。桥接录制文件包含轮次边界以及权限请求与裁决。

agy 直接经 ACP stdio 运行。一次编辑在同一个 tool call ID 下经历了启动、挂起、恢复与完成；其位置与 diff 路径一致，新旧文本产出 2 增 2 删。ACP 更新可能省略字段，未来的驱动必须按 call ID 保留先前值，分开映射 pending 与 in-progress，并将审批请求与 pending 状态区分开。

归一化模型已能表达读/搜位置、文件改动块、命令输出、思考与通用工具结果。对 ACP 而言，驱动可在具备文件数据时把 read/search 映射到 `readSearch`、edit/move/delete 映射到 `editDiff`，具备命令数据时把 execution 映射到 `execCommand`，未分类调用则以标题映射为通用条目。类型化 ACP 终端引用需要终端实现，嵌入式媒体与关联会话需要额外的展示支持。当前检出中尚未实现 agy 与通用 ACP 的 Daemon 驱动。公开字段定义见 [ACP tool-call 规范](https://agentclientprotocol.com/protocol/tool-calls)。

## s1code 固定场景对比

在 820 pt 高度下打开 `final` 场景，截图前先展开用时折叠行。`before` 图为初版 fixture；`after` fixture 在第二片段中新增了一条已完成的 Claude 子工具结果与一条 Codex 退出码 7 的命令，两者共用原有的正文分隔、最终回答与文件列表。截图均为平台捕获的无损 WebP 导出。`manual` 回放也在两端渲染器上验证了单次审批与展开的失败命令。[权限与失败细节](claude-code-shots/replay/approval-and-failure.webp)

| 宽度 | 语言 | 外观 | macOS | Web |
| --- | --- | --- | --- | --- |
| 480 | en | light | [before](claude-code-shots/replay/before-macos-en-480-light.webp) · [after](claude-code-shots/replay/after-macos-en-480-light.webp) | [before](claude-code-shots/replay/before-web-en-480-light.webp) · [after](claude-code-shots/replay/after-web-en-480-light.webp) |
| 480 | en | dark | [before](claude-code-shots/replay/before-macos-en-480-dark.webp) · [after](claude-code-shots/replay/after-macos-en-480-dark.webp) | [before](claude-code-shots/replay/before-web-en-480-dark.webp) · [after](claude-code-shots/replay/after-web-en-480-dark.webp) |
| 480 | zh-CN | light | [before](claude-code-shots/replay/before-macos-zh-CN-480-light.webp) · [after](claude-code-shots/replay/after-macos-zh-CN-480-light.webp) | [before](claude-code-shots/replay/before-web-zh-CN-480-light.webp) · [after](claude-code-shots/replay/after-web-zh-CN-480-light.webp) |
| 480 | zh-CN | dark | [before](claude-code-shots/replay/before-macos-zh-CN-480-dark.webp) · [after](claude-code-shots/replay/after-macos-zh-CN-480-dark.webp) | [before](claude-code-shots/replay/before-web-zh-CN-480-dark.webp) · [after](claude-code-shots/replay/after-web-zh-CN-480-dark.webp) |
| 760 | en | light | [before](claude-code-shots/replay/before-macos-en-760-light.webp) · [after](claude-code-shots/replay/after-macos-en-760-light.webp) | [before](claude-code-shots/replay/before-web-en-760-light.webp) · [after](claude-code-shots/replay/after-web-en-760-light.webp) |
| 760 | en | dark | [before](claude-code-shots/replay/before-macos-en-760-dark.webp) · [after](claude-code-shots/replay/after-macos-en-760-dark.webp) | [before](claude-code-shots/replay/before-web-en-760-dark.webp) · [after](claude-code-shots/replay/after-web-en-760-dark.webp) |
| 760 | zh-CN | light | [before](claude-code-shots/replay/before-macos-zh-CN-760-light.webp) · [after](claude-code-shots/replay/after-macos-zh-CN-760-light.webp) | [before](claude-code-shots/replay/before-web-zh-CN-760-light.webp) · [after](claude-code-shots/replay/after-web-zh-CN-760-light.webp) |
| 760 | zh-CN | dark | [before](claude-code-shots/replay/before-macos-zh-CN-760-dark.webp) · [after](claude-code-shots/replay/after-macos-zh-CN-760-dark.webp) | [before](claude-code-shots/replay/before-web-zh-CN-760-dark.webp) · [after](claude-code-shots/replay/after-web-zh-CN-760-dark.webp) |
| 1200 | en | light | [before](claude-code-shots/replay/before-macos-en-1200-light.webp) · [after](claude-code-shots/replay/after-macos-en-1200-light.webp) | [before](claude-code-shots/replay/before-web-en-1200-light.webp) · [after](claude-code-shots/replay/after-web-en-1200-light.webp) |
| 1200 | en | dark | [before](claude-code-shots/replay/before-macos-en-1200-dark.webp) · [after](claude-code-shots/replay/after-macos-en-1200-dark.webp) | [before](claude-code-shots/replay/before-web-en-1200-dark.webp) · [after](claude-code-shots/replay/after-web-en-1200-dark.webp) |
| 1200 | zh-CN | light | [before](claude-code-shots/replay/before-macos-zh-CN-1200-light.webp) · [after](claude-code-shots/replay/after-macos-zh-CN-1200-light.webp) | [before](claude-code-shots/replay/before-web-zh-CN-1200-light.webp) · [after](claude-code-shots/replay/after-web-zh-CN-1200-light.webp) |
| 1200 | zh-CN | dark | [before](claude-code-shots/replay/before-macos-zh-CN-1200-dark.webp) · [after](claude-code-shots/replay/after-macos-zh-CN-1200-dark.webp) | [before](claude-code-shots/replay/before-web-zh-CN-1200-dark.webp) · [after](claude-code-shots/replay/after-web-zh-CN-1200-dark.webp) |
