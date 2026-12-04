# 界面轨道调研：M12.4 剩余项、M12.12、M9.1–M9.6 对照 T3 Code

取证日期 2026-12-04。T3 源码为 `pingdotgg/t3code` 提交 `89ba0007`（本地副本，路径前缀记作 `T3/`）；`W` = `T3/apps/web/src`，`C` = `T3/packages/contracts/src`，`S` = `T3/packages/shared/src`，`R` = `T3/packages/client-runtime/src`，`SV` = `T3/apps/server/src`。s1code 路径相对 worktree 根。NSH 源码取自本机 cargo 缓存 `nsh-*-0.7.2`（记作 `NSH/`，即 `~/.cargo/registry/src/index.crates.io-*/`）。

凡是推断而非读源码确认的结论，标注「（推断）」。

---

## 0. 总览：每项一句话结论

| 项 | T3 的做法 | s1code 现状 | 建议 |
| :--- | :--- | :--- | :--- |
| M12.4 图片 | 「看过的图」按轮聚成 10rem 缩略图条，展开行内 16rem 大图；工具输出图片最多 8 张 | 只渲染 MCP 结果里的 base64 图片块；Claude `Read` 图片与 Codex `imageView` 不出图 | 协议加 `viewed_image_path`，Daemon 加只读图片读取，照 T3 双尺寸呈现 |
| M12.4 待办 | 每次更新一行「Tasks 3/7 · 当前项」，展开为 ✓◉○ 清单；详情卡另有「Agent tasks」行（默认隐藏） | `Plan` 项已有清单视图；摘要文案不同；ACP `plan` 更新被丢弃 | 摘要文案照 T3；补 ACP `plan`；详情卡任务行可后置 |
| M12.4 网页抓取 | 只有 `web_search` 一种：展开列查询词与「标题+外链图标+摘要」结果 | 统一为 `Generic{Fetch}`，结果当纯文本预览 | 在 `Generic` 结果上解析结构化结果列表，不新增 item 种类 |
| M12.4 在工作台打开 | **T3 没有**；命令输出 `max-h-80` 滚动 + 「Earlier output not shown」，文件改动有「Open diff」 | 头尾截断已做，无完整输出 | 这是 s1code 自己的需求：Daemon 落盘完整输出，工作台以只读文件标签打开 |
| M12.12 | `ComposerContextRecord`（`review-comment`、`terminal`、`mention`）+ 提示词里的 `t3-context://` 链接 + 服务端拼 `<t3_context>` 信封 | 只插入 `@path` 文本 | 照抄记录类型、链接语法与信封格式，放进 `s1-protocol` 与 `s1-daemon` |
| M9.1 | T3 的「visual replies」是 `html_render` 工具产物（附件 + 沙盒 iframe），**不渲染围栏 `html`**；mermaid 用 `pele` 在 DOM 内渲染并经 DOMPurify 净化 | 无 | NSH 0.7.2 有 `WebView`（`html` 源）+ `TextView.renderCodeBlock`，可行；但 NSH 总会注入 `window.nsh.postMessage` 桥，需要和开发者对齐验收口径 |
| M9.2 | 粘贴/拖拽/选择，≥32 KiB 粘贴文本转 `pasted-text.txt`，图片缩到长边 2000，限额 100 个 / 图片合计 80 MiB | 协议、存储、各 Agent 投递都已在（MCP 路径），缺客户端入口与 `message.send` 字段 | 只补 P→A 的「用户入口」一段 |
| M9.3 | `@` 触发 `projects.searchEntries`，插入 Markdown 文件链接 | **已基本等价**（`workspace.search` + `[name](./path)`） | 只差：已跟踪文件优先/忽略项、目录项；可小改收尾 |
| M9.4 | 服务端 `orchestration.v2.searchThread`，对渲染后的可见文本计数，带 `start`/`offset` 分页导航 | 无 | 照 T3 契约，Daemon 在 SQLite 历史上扫描，客户端只管高亮与滚动 |
| M9.5 | `DEFAULT_KEYBINDINGS` 表 + `when` 表达式 + 每个命令必须有可翻译标签（有测试） | `Shell.tsx` 手写 `keymap.bind`，快捷键页手写列表，`⌘K` 手写动作 | 照 T3 的命令 id 与表结构做只读注册表；不做改绑 |
| M9.6 | `SETTINGS_SEARCH_ITEMS` 静态索引，`⌘K` 搜索时把每个设置作为一行 | 设置页内有简单子串搜索；`⌘K` 只有「设置」一项 | 抽出共享索引，`⌘K` 输入时追加「设置」分组 |

---

## 1. M12.4 按工具类型的视图（剩余部分）

### 1.1 T3 的分类与呈现骨架

**数据模型。** T3 的时间线条目是 `OrchestrationV2TurnItem` 联合（`C/orchestrationV2.ts:2030-2238`）。与本节相关的成员：

- `todo_list`：`{ planId, steps: OrchestrationV2PlanStep[], explanation? }`（`C/orchestrationV2.ts:2045-2051`）。`OrchestrationV2PlanStep = { id, text, status: "pending" | "running" | "completed", durationAnchorAt?, durationMs? }`（`C/orchestrationV2.ts:1622-1628`）。
- `web_search`：`{ patterns?: string[], results?: OrchestrationV2WebSearchResult[] }`（`C/orchestrationV2.ts:2091-2095`）。`OrchestrationV2WebSearchResult = { title?, url?, snippet? }`（`C/orchestrationV2.ts:1881-1885`）。
- `file_search`：`{ pattern?, results?: { fileName, line?, column?, preview? }[] }`（`C/orchestrationV2.ts:1873-1878`）。
- `dynamic_tool`：`{ toolName, viewedImagePath?, input, output?, outputOmitted? }`（`C/orchestrationV2.ts:2226-2234`）——所有 MCP/自定义工具与「看图」都落在这里，`viewedImagePath` 是图片视图的关键字段。
- `command_execution`：`{ input, output?, outputOmitted?, outputIndicatesFailure?, exitCode?, monitor?, completionWake? }`。
- Provider 运行时层的工具生命周期类型：`"command_execution" | "file_change" | "mcp_tool_call" | "dynamic_tool_call" | "collab_agent_tool_call" | "web_search" | "image_view"`（`C/providerRuntime.ts:13-21`）。`image_view` 在投影时变成带 `viewedImagePath` 的 `dynamic_tool`。

**分类函数。** 行图标与分组摘要由 `toolGroupAction()`（`R/work-log/presentation.ts:434-491`）决定，枚举 `ToolGroupAction = "link-pr" | "unlink-pr" | "list-prs" | "watch-pr" | "unwatch-pr" | "read" | "edit" | "command" | "thread-create" | "browser" | "device" | "file-search" | "code-search" | "search" | "other" | "update"`（`presentation.ts:116-132`）。要点：

- `entry.viewedImagePath !== undefined` 直接判为 `read`（`presentation.ts:443`）。
- `web_search` 但标题含 `grep` 视为本地 `code-search`，否则为 `search`（`presentation.ts:420-432`、`480-489`）。
- 图标映射在 `W/components/chat/TimelineWorkEntryRow.logic.ts:14-57`：`read→eye`、`search→globe`、`file-search/code-search→search`、`command→terminal`、`edit→square-pen`；`todo_list` 单独用 `list-todo`（同文件 `:176`）。

**两层呈现。** 折叠时是一行灰色标签（`WorkEntryLogRow`，`W/components/chat/TimelineWorkEntryRow.tsx:349-`）；展开时交给 `V2ItemInspector`（`W/components/chat/V2ItemInspector.tsx:307-502`），外层统一用 `WorkLogDetails kind="panel" | "compact-panel" | "media"` 容器。是否可展开由 `turnItemHasDetail()`（`R/work-log/itemDetail.ts:416-457`）决定，例如 `todo_list` 需 `steps.length > 0`，`web_search` 需有结果或查询词。

### 1.2 图片视图

**T3 行为（已读源码确认）：**

1. **两种来源。** (a) 「看过的图」：`viewedImagePath` 指向工作区内的图片文件，扩展名白名单 `.avif .bmp .gif .ico .heic .heif .jpeg .jpg .png .svg .tif .tiff .webp`（`S/mediaPreview.ts:22-36`，校验 `isWorkspaceImagePreviewPath` 在 `:118`）；路径必须单行、≤4096 字符（`R/work-log/toolPresentation.ts:24-28`、`133-140`）。没有 `viewedImagePath` 时，`read` 类条目的 `detail` 若是图片路径也算（`presentation.ts:500-518`）。(b) 工具输出里的图片块：`toolOutputImages()` 只认 provider 支持的 MIME（gif/jpeg/png/webp），最多 `MAX_TOOL_OUTPUT_IMAGES = 8` 张（`S/toolOutput.ts:397-416`），单张上限沿用 `PROVIDER_SEND_TURN_MAX_IMAGE_BYTES = 10 MiB`（`C/chatAttachment.ts:15`）。
2. **运行中或失败不出图。** `workEntryViewedImagePath()` 在 `inProgress`/`failed` 时返回 `null`，注释说明文件可能尚未存在、且已打开的行不会重试失败的资源 URL（`presentation.ts:494-498`）。
3. **两种尺寸。** 一组工具折叠时，整组看过的图在组下方排成一行缩略图条 `ViewedImagesTimelineRow`，`maxHeightRem={10}`（`TimelineWorkEntryRow.tsx:317-346`，行由 `viewedImagesRows()` 生成，`W/components/chat/MessagesTimeline.logic.ts:735-743`）。单条展开时在 `WorkLogDetails kind="media"` 里放 `maxHeightRem={16}` 的大图（`TimelineWorkEntryRow.tsx:772-783`）。工具输出图片同样 `maxHeightRem={16}`，`alt` 为「Tool output image」（`V2ItemInspector.tsx:177-189`）。
4. **点击放大为画廊。** 点图用 `workGroupImageGallery` 在本组所有看过的图之间翻页（`TimelineWorkEntryRow.tsx:620-625`）。
5. **线上不带字节。** 投影到 wire 时剥离图片 base64，只保留标记，客户端按 `tool-output-image` 资源 id 另取（`R/work-log/itemDetail.ts:404-414`；`SV/orchestration-v2/WireProjection.ts:194-203`）。

**锁定行为的测试：**
- `W/components/chat/MessagesTimeline.browser.test.tsx`：「opens a viewed image as a gallery of the images beside it」(:2603)、「keeps an unavailable viewed image inside the 10rem work-log strip」(:2644)、「opens an image from an expanded tool row as a gallery of the turn's viewed images」(:2745)。
- `SV/orchestration-v2/WireProjection.test.ts`：「preserves image metadata through wire and JSON contracts while redacting output」(:89)、「leaves a screenshot's bytes out of the fetched tool output」(:258)、「keeps image markers when the rest of a tool output is too large to send」(:314)、「bounds a tool output made of many images」(:332)。

**s1code 现状：**
- 只有 `Generic` 结果里的 MCP 图片块会出图：`result_images()`（`app/ext/s1-native/src/views.rs:729-756`）拼成 `data:` URL，`GenericDetail` 用 NSH `Image` 渲染 `max-h-[240px]`（`app/src/features/thread/Steps.tsx:88-112`）。没有数量上限、没有 MIME 白名单、没有画廊。
- Codex `imageView` 被映射为 `Generic{action: Read, tool: "view_image", target: path, result: None}`（`crates/s1-codex/src/items.rs:238-243`），**不出图**。
- Claude `Read` 读图片时，工具结果里的 `image` 块被 `tool_result_text()` 丢弃（`crates/s1-claude/src/tools.rs:294-307`，只保留 `text` 块），**不出图**。
- ACP：`tool_body()` 只特判 `diff` 内容（`crates/s1-provider/src/acp.rs:978-`），图片内容块没有处理（推断：ACP `content` 里 `{type:"content", content:{type:"image"}}` 目前不会进 `images`）。
- `workspace.file.read` 对二进制只返回 `binary: true` 不带字节（`crates/s1-protocol/src/ops.rs:213-223`；Daemon 读上限 `MAX_READ_BYTES = 256 KiB`，`crates/s1-daemon/src/files.rs:20`），没有办法取工作区图片。

**建议路径：**
- **P**：`ItemBody::ReadSearch` 与 `ItemBody::Generic` 各加 `viewed_image_path: Option<String>`（对应 T3 的 `viewedImagePath`）；新增 `workspace.image.read {thread_id, path} -> {mime_type, data_base64}`，复用 `MAX_IMAGE_BYTES = 10 MiB`（`crates/s1-protocol/src/attachment.rs:5`）和 T3 的扩展名白名单。`Generic.result` 里的图片块在 Daemon 侧限 8 张。
- **D**：Claude 适配层在 `Read` 结果含 `image` 块时设 `viewed_image_path = input.file_path`；Codex `imageView` 设 `viewed_image_path = path`；ACP 若 `kind == "read"` 且 `locations[0].path` 是图片扩展名，设同一字段（只按扩展名判定，不按厂商分支，符合 AGENTS.md「共用 ACP 层不按厂商分支」）。agy 走 ACP，同上。`workspace.image.read` 走 `files::resolve` 防越界（`files.rs:391`）。
- **C**：`views.rs` 的 `ItemView` 加 `viewed_image: Option<String>`；`status` 为 `running`/`failed` 时置空（照 T3）。
- **N/A**：组级缩略图条（`max-h-[160px]`，对应 10rem）放在 `ExploredStep` 下方；单条展开时 `max-h-[256px]`（16rem）。图片异步取回后以 `data:` URL 交给 NSH `Image`。画廊放大可先做成工作台「图片」预览标签（推断：NSH 无现成 lightbox，用工作台标签比自建浮层便宜）。
- **不抄**：T3 的资源 URL 签发、长效 URL 刷新（`useLongLivedAssetUrl`）、HEIC 解码、深浅主题 `<picture>`。

### 1.3 待办（todo）视图

**T3 行为：**
1. **每次更新是一条安静的行**，标签为 `"Tasks {done}/{total} · {current}"`，没有当前项时为 `"Tasks {done}/{total}"`；当前项取第一个 `running`，否则第一个 `pending`（`W/session-logic.ts:526-541`）。
2. **展开**为纯文本清单，每行前缀 `✓`（completed）/`◉`（running）/`○`（pending）（`V2ItemInspector.tsx:490-500`）。
3. **详情卡任务行** `ThreadDetailsTasks`（`W/components/chat/ThreadDetailsTasks.tsx`）：取最新且未被 `superseded` 的 `todo_list`，按 run 序号而不是快照顺序判定最新（`W/session-logic.ts:249-265`）；折叠时只显示当前项或「All done」，展开显示全部，列表 `max-h-48` 滚动，状态标签 `Pending` / `Running` / `Completed`，`step.durationMs` 存在时右侧显示耗时。该行 id `tasks`，标签「Agent tasks」，**默认隐藏**（`W/components/chat/threadDetailsItems.ts:29`）。
4. 测试：`W/session-logic.test.ts`「finds the newest task list by run order, not snapshot order」(:759)。

**s1code 现状：**
- `ItemBody::Plan { entries: Vec<PlanEntry> }`，`PlanEntry { content, status: Pending | InProgress | Completed }`（`crates/s1-protocol/src/item.rs:222-234`）。
- 视图 `PlanList` 已有图标清单（`Steps.tsx:37-55`），摘要 `planSummary()` 用 `tn("step.planItems", n, {done})`（`app/src/features/thread/describe.ts:135-138`），进行中自动展开（`Steps.tsx:157-159`）。
- Claude `TodoWrite` 与 Task 列表已归一（`crates/s1-claude/src/tools.rs:95-`），Codex 走 `turn/plan/updated`（`crates/s1-codex/src/items.rs:360`）。
- **缺口**：ACP 的 `sessionUpdate: "plan"` 在 `emit_update()` 里落入 `_ => return`（`crates/s1-provider/src/acp.rs:916-973`），agy 与通用 ACP 的计划全部丢失。

**建议：**
- **D**：ACP 适配层处理 `plan` 更新，`entries[].content/status` 原样映射（ACP 规范字段与 `PlanEntry` 同名同值，`in_progress` ↔ `InProgress`）。在 `crates/s1-provider/tests` 加一条 ACP 录制回放。
- **A**：摘要文案改为 T3 句式（`en`：「Tasks {done}/{total} · {current}」；`zh-CN`：「任务 {done}/{total} · {current}」），让当前项一眼可见；展开保留现有图标清单（比 T3 的纯文本更贴合 s1code 的图标语言，属于合理偏离）。
- 详情卡「Agent tasks」行可放进 M12.3 的可选行，默认隐藏，与 T3 一致；不是 M12.4 必须项。
- **不抄**：`durationAnchorAt` 计时（各 Agent 不报，s1code 无数据源）。

### 1.4 网页抓取 / 搜索视图

**T3 行为：**
1. T3 只有 `web_search` 一种结构化 item；WebFetch 类工具若 provider 没给结构化结果就是 `dynamic_tool`，走通用参数+输出视图（推断：WebFetch 在 T3 中由 `classifyToolActivity` 归到 `search` 或 `other`，未单独建模）。
2. 展开时先以等宽字列出查询词 `patterns.join("\n")`（`V2ItemInspector.tsx:417-419`），再列结果：每条是标题（缺省用 URL，再缺省「Search result」）加 `ExternalLinkIcon` 的外链，下面一行灰色 `snippet`（`V2ItemInspector.tsx:433-460`）。外链经 `resolveExternalWebLinkHref` 校验，点击按设置决定在应用内浏览器还是系统浏览器打开（`WebSearchResultLink`，`:226-259`）。
3. 无结果且查询词就是标签时，展开不重复显示（`inspectorRepeatsLabel`，`W/components/chat/V2ItemInspector.logic.ts:59-60`）。
4. 复制/查找用的纯文本为「标题\nURL\n摘要」，条目间空行（`R/work-log/itemDetail.ts:384-397`）。
5. 测试：`MessagesTimeline.browser.test.tsx`「opens a web search result in the thread's Browser when links open in T3 Code」(:914)。

**s1code 现状：**
- Claude `WebFetch`/`WebSearch` → `Generic{action: Fetch, target: url 或 query}`（`crates/s1-claude/src/tools.rs:380-381`），结果为文本。
- Codex `webSearch` → `Generic{action: Fetch, tool: "web_search", target: 查询词, result: None}`（`crates/s1-codex/src/items.rs:232-237`），**结果没有带进来**。
- ACP `kind: "fetch"` 走通用 `action()`（`acp.rs:448-450`）。
- 视图只有 `GenericDetail` 的文本预览（`Steps.tsx:88-112`）。

**建议：**
- **P**：不新增 item 种类，在 `Generic.result` 上约定一个可选结构 `{"web_results": [{title?, url?, snippet?}]}`（字段名照 T3 `OrchestrationV2WebSearchResult`）。
- **D**：Codex `webSearch` 完成时若有 `results` 就填（推断：Codex app-server 的 `webSearch` item 有 `results` 字段，当前测试样例里为 `null`，需真实录制确认）；Claude `WebSearch` 结果文本里通常含链接列表，能稳定解析才填，否则保持文本。
- **C**：`views.rs` 增 `web_results: Vec<WebResultView>`。
- **A**：展开视图照 T3：标题 + 外链图标 + 灰色摘要；`WebFetch` 保持「URL 一行 + 正文预览」。外链用现有 `openLink`（`app/src/features/thread/open.ts`）。
- **不抄**：应用内浏览器打开（s1code 没有浏览器面板）、favicon/`toolIcon`（`R/work-log/toolPresentation.ts:66-97` 的 website/native-app/themed-logo 图标体系）。

### 1.5 「在工作台打开」大体积输出

**T3 实际做法（已确认 T3 没有「在工作台打开」）：**
- 命令输出：展开行内 `CommandOutputPanel`，`max-h-80` 滚动、贴底跟随（`FOLLOW_SLACK_PX = 8`），被截断时首行斜体「Earlier output not shown」（`W/components/chat/CommandOutputPanel.tsx:27-103`）。服务端只保留尾部 `TERMINAL_OUTPUT_TAIL_CHARS = 64 * 1024`（`S/terminalOutput.ts:41`），流式帧间隔 100 ms、单订阅累积超过 16 KiB 改发整段尾部（`SV/orchestration-v2/CommandOutputHub.ts:32-41`）。
- wire 上命令输出总是 `outputOmitted: true`，展开时再按 `getTurnItem` 拉取（`SV/orchestration-v2/WireProjection.ts:171-180`）；`dynamic_tool` 输出也是如此（`:194-203`）。对应测试「omits even small dynamic tool results while retaining input」(`WireProjection.test.ts:162`)、「keeps failure evidence without retaining command output」(:346)。
- 文件改动有「Open diff」按钮：`onOpenToolDiff({threadId, itemId, revision})` 把 Diff 面板切到该工具调用的差异并打开右侧栏（`V2ItemInspector.tsx:390-405`；`W/components/chat/useRightPanelActions.ts:317-322`）。
- 全局唯一的「Open full screen」只用于 `html_render` 的页面（`W/components/chat/HtmlRenderFrame.tsx:105-140`）。

**s1code 现状：** `CommandOutput { head, tail, omitted_bytes, artifact_path }`（`crates/s1-protocol/src/item.rs:251-261`），头 8 KiB、尾 24 KiB（`crates/s1-provider/src/output.rs:5-6`），`artifact_path` 恒为 `None`（`output.rs:74`）。视图 `ToolDetail` 限高 204 px（`app/src/features/thread/ToolDetail.tsx:30-38`），中间提示「省略 N 字节」（`ToolDetail.tsx:45-61`）。

**建议（这是 s1code 自定需求，没有 T3 原型可抄）：**
- **D**：`OutputBuffer` 在 `omitted_bytes > 0` 时把完整原始输出写入 `S1_HOME/artifacts/<thread>/<item>.log`（上限可取 T3 的 `DEFAULT_MAX_OUTPUT_BYTES = 8 MiB`，`SV/processRunner.ts:150`），回填 `artifact_path`。新增 `artifact.read {thread_id, item_id}`，按 `MAX_READ_BYTES` 分段读取，不复用 `workspace.file.read`（后者限定工作区根目录内的路径）。
- **A**：`ToolDetail` 底部在 `artifact_path` 存在或 `Generic` 预览超过限高时显示「在工作台打开」按钮，打开只读文件标签（复用 `FileView`），标签标题为命令首行。`editDiff` 行照 T3 加「打开差异」（s1code 已有 M12.9 的「最新一轮」范围，可直接定位到文件）。
- 对齐 T3 的「Earlier output not shown」：s1code 采用头尾两段，保留现有「省略 N 字节」更准确，不改。
- **不抄**：T3 的 `outputOmitted` 按需拉取 + 流式订阅（s1code 的头尾缓冲已足够，YAGNI）。

### 1.6 Agent 覆盖结论（M12.4）

| Agent | 图片 | 待办 | 网页 |
| :--- | :--- | :--- | :--- |
| Claude Code | `Read` 图片：补 `viewed_image_path`；MCP 图片块已支持 | 已支持（`TodoWrite`/Task） | `WebSearch`/`WebFetch` 已归类，结构化结果按可解析程度 |
| Codex | `imageView`：补 `viewed_image_path` | 已支持（`turn/plan/updated`） | `webSearch`：结果需真实录制确认 |
| agy（ACP） | `kind:read` + 图片扩展名 | **需补 ACP `plan`** | `kind:fetch` 通用视图 |
| 通用 ACP | 同 agy | 同 agy | 同 agy |

---

## 2. M12.12 选区加入对话

### 2.1 T3 契约（照抄对象）

**记录类型。** `C/composerContext.ts` 全文是契约。关键部分：

- 种类 `COMPOSER_CONTEXT_KINDS = ["image", "file", "terminal", "element", "preview-annotation", "review-comment", "mention", "skill", "thread", "environment", "response"]`（`:21-33`）。
- 公共字段 `recordBase = { version: 1, contextId: ComposerContextId, label }`，`ComposerContextId` 为 `/^[a-z0-9_-]+$/i` 且 ≤128 字符，`label` ≤ `COMPOSER_CONTEXT_LABEL_MAX_CHARS = 200`（`:36-60`、`:93-97`）。
- 与本项相关的三种：
  - `TerminalContextRecord`：`{ kind: "terminal", terminalId (≤255), terminalLabel (≤255), lineStart, lineEnd, text (≤ COMPOSER_CONTEXT_TERMINAL_TEXT_MAX_CHARS = 64_000) }`，校验 `lineEnd >= lineStart`（`:119-127`）。
  - `ReviewCommentContextRecord`（差异选区与文件查看器选区共用）：`{ kind: "review-comment", sectionId (≤255), sectionTitle, filePath (≤2048), startIndex, endIndex, rangeLabel, text (≤16_000), diff (≤32_000), fenceLanguage? (≤64), pullRequest? }`，校验 `endIndex >= startIndex`（`:186-199`）。
  - `MentionContextRecord`：`{ kind: "mention", path (≤2048) }`（`:202-206`）。
- 整体 `OrchestrationMessageContext = { version: 1, guest?, records: unknown[] }`，最多 `COMPOSER_CONTEXT_MAX_RECORDS = 200` 条、序列化 ≤16 000 000 字符、`contextId` 不得重复；无法解码的记录被丢弃而不是整条失败（`:302-340`）。消息、`user_message` turn item 与 `turn.start` 命令都带可选 `context` 字段（`C/orchestrationV2.ts:1607`、`:2016`、`:3740`）。

**提示词里的引用语法。** 草稿与已发送的 `text` 中以 Markdown 链接表示一个胶囊：`[label](t3-context://v1/<kind>/<contextId>)`，图片前加 `!`（`S/composerContextReferences.ts:20-28`、`:142-150`）。`contextId` 由 `toKindScopedComposerContextId(kind, producerId)` 生成：合法则原样，否则 slug（≤48）+ FNV-1a 64 位摘要（`:31-58`）。围栏代码块或行内代码里的链接视为示例，不展开（`:160-205`、`:483-486`）。

**发给 Agent 的格式。** 服务端在启动 turn 时调用 `projectComposerContextForProvider({ text, records })`（`SV/orchestration-v2/ProviderTurnStartService.ts:904`、`:1355`；steer 路径 `ProviderTurnControlService.ts:469`）：

1. 正文里每个链接替换为标记 `[<Kind 首字母大写、连字符换空格>: <label>; ref=<contextId>]`，例如 `[Review comment: parser.rs +12 to +15; ref=review-comment_abc]`（`S/composerContextReferences.ts:293-304`）。
2. 正文末尾追加信封，每个 contextId 只出现一次、按首次出现排序：

```text
<t3_context version="1">
<context kind="review-comment" id="review-comment_abc">
file: src/parser.rs
range: +12 to +15 (40-43)
section: File comment
comment:
  <用户写的评论>
diff:
  @@ -12,3 +12,4 @@
  ...
</context>
<context kind="terminal" id="terminal_xyz">
terminal: Terminal 1
120 | $ cargo test
121 | error[E0425]: ...
</context>
</t3_context>
```

   终端每行加 `<行号> | ` 前缀，且只输出 `lineEnd - lineStart + 1` 行（`:360-367`）；`review-comment` 的正文与 diff 各缩进两格，diff 标题用 `fenceLanguage ?? "diff"`（`:389-400`）；`mention` 只给 `path: ...`（`:401-402`）；找不到记录时输出 `<context ... unavailable="true"/>`（`:436-447`）。
3. 载荷文本里的 `<t3_context` / `<context` 被转义为 `&lt;`，防止伪造记录（`:306-312`）。

**三个入口如何产生记录：**
- **差异面板**：在行号上选中范围 → `buildDiffReviewComment()`（`W/reviewCommentContext.ts:461-516`）：`sectionId`/`sectionTitle` 由调用方给，`startIndex/endIndex` 是 diff 行序号（含展开的上下文），`rangeLabel` 形如 `+12 to +15`、`-3`，跨两侧时退化为「N lines」（`:436-455`），`diff` 是带 `@@ -a,b +c,d @@` 头的片段，`fenceLanguage: "diff"`，另存 `selection` 便于恢复高亮（`:165-` 测试锁定）。
- **文件查看器**：`buildFileReviewComment()`（`W/reviewCommentContext.ts:61-86`）：`sectionId = "file:<path>"`，`sectionTitle = "File comment"`，`startIndex = startLine - 1`，`rangeLabel = "L3"` 或 `"L3 to L9"`，`diff` 为选中的原文行，`fenceLanguage` 按扩展名推断，无扩展名为 `"text"`（`:88-99`）。T3 的交互是：选中行号范围即在该行下方打开内联评论框，提交后（评论可为空）才加入草稿（`W/components/files/FilePreviewPanel.tsx:1015-1111`）。
- **终端**：右键菜单「Add to chat」（id `add-to-chat`，无选区时禁用）、「Copy」、「Paste」、「Select all」、「Jump to latest」（`W/components/ThreadTerminalDrawer.tsx:426-461`）。记录标签 `formatTerminalContextLabel` 为 `"<terminalLabel> line N"` 或 `"<terminalLabel> lines A-B"`（`W/lib/terminalContext.ts:58-71`），界面显示走 i18n（`:73-87`）。文本先规范化：`\r\n→\n`，去首尾空行，空文本视为过期（`:39-56`）。
- **文件树**右键「Add to chat」插入的是 `mention` 而非选区（`W/components/files/FileBrowserPanel.tsx:269`）。

**展示。** 输入框里是内联胶囊节点；已发送的用户气泡由 `UserMessageContextChips`（`W/components/chat/UserMessageContextChips.tsx:430-520`）按 `kind` 渲染胶囊，点开弹层显示文件、范围与片段（`review-comment` 片段经 `buildReviewCommentRenderablePatch` 渲染为差异，`W/reviewCommentContext.ts:518-`）。标签的英文原文留在记录里发给 Agent，界面显示另行翻译（`W/lib/composerContextRecords.ts:101-142`）。

**测试：**
- `S/composerContextReferences.test.ts`：「round-trips kind and id」(:32)、「ignores context links inside fenced code blocks」(:93)、「uses the payload kind when a reference disagrees with its record」(:262)、「escapes envelope markup in reference labels」(:271)、「does not emit terminal lines outside the captured range」(:281)、「keeps a review excerpt's trailing blank line and whitespace」(:292)、「emits no terminal lines when the captured range is inverted」(:315)、「emits every marker in place and each payload once, escaped, in first-reference order」(:325)、「preserves authoritative paths and skill names when labels differ」(:354)、「marks duplicate identities unavailable instead of choosing one payload」(:489)、「keeps fenced context link examples literal while projecting prose references」(:504)、「keeps inline-code context link examples literal ...」(:520)。
- `W/reviewCommentContext.test.ts`：「keeps attribute-like and closing-block text as data in file comments」(:17)、「formats mixed diff-side selections with the mobile review-comment contract」(:34)、「falls back to a line-count label when mixed diff-side line numbers decrease」(:88)、「keeps a selection's trailing blank line and whitespace in the rendered excerpt」(:133)、「restores Pierre line selections from persisted diff comment row indexes」(:165)。
- `W/components/ChatView.browser.test.tsx`：「/side sends the draft's attachments and context, and keeps them when it does not start」(:1165)。

### 2.2 s1code 现状

- `MessageSendParams { thread_id, client_msg_id, text }`，**没有 context 字段**（`crates/s1-protocol/src/ops.rs:143-148`）。
- `addToChat(reference)` 只把字符串拼到草稿末尾（`app/src/features/workbench/actions.ts:146-152`），调用方都传 `@${path}`：文件查看器（`app/src/features/workbench/FileView.tsx:98`）、文件树（`FilesPanel.tsx:154`）。
- 差异面板与终端没有选区入口（终端右键只有复制全部、粘贴，`TerminalPanel.tsx:115-116`）。
- 输入框已有内联「提及」节点（`app/src/features/composer/editor.tsx:53`、`richDraft.ts`），可作为胶囊载体。

### 2.3 建议路径

- **P（`s1-protocol`）**：新增 `context.rs`，Rust 化 T3 三种记录：

```rust
#[serde(tag = "kind", rename_all = "kebab-case")]
enum ContextRecord {
    Terminal { context_id, label, terminal_id, terminal_label, line_start, line_end, text },
    ReviewComment { context_id, label, section_id, section_title, file_path,
                    start_index, end_index, range_label, text, diff, fence_language: Option<String> },
    Mention { context_id, label, path },
}
struct MessageContext { version: u8, records: Vec<ContextRecord> }
```

  字段名用 camelCase 序列化以与 T3 线上格式一致（同 `Attachment` 的做法，`attachment.rs:28`）；长度上限常量照抄（64 000 / 16 000 / 32 000 / 200 条）。`MessageSendParams` 加 `#[serde(default)] context: Option<MessageContext>`；`ItemBody::UserMsg` 加同名字段以便气泡回显。未知 kind 丢弃不报错（对应 T3 `ForwardCompatibleArray`）。
- **D**：把 `projectComposerContextForProvider` 移植为纯函数 `s1_provider::context::project(text, records) -> String`，放在 `prompt_text()`（`crates/s1-provider/src/attachment.rs:11`）旁，由各 Agent 驱动共用——Claude、Codex、agy、通用 ACP 全部走同一文本，不需要分 Agent 适配。标记与信封标签名可改为 `s1_context`（推断：Agent 不依赖 `t3_` 前缀；若追求「照抄」也可保留结构只换前缀）。移植 T3 上述 `composerContextReferences.test.ts` 用例为 Rust 单测。
- **C**：草稿状态里存 `records`（业务状态在 Rust，符合 AGENTS.md §4），`addToChat` 改为 `add_context(record)` 返回胶囊链接文本；发送时只提交正文里仍被引用的记录。
- **N/A**：
  - 差异面板：行号区拖选 → 「加入对话」浮钮或右键菜单项，按 T3 `buildDiffReviewComment` 生成记录（行序号、`+a to +b` 标签、带 `@@` 头的片段）。
  - 文件查看器：行号选区 → 「加入对话」（建议先不做 T3 的内联评论框，`text` 留空即可；T3 允许空评论提交）。
  - 终端：右键菜单加「加入对话」（无选区禁用），取 NSH `Terminal` 选区文本与起止行。
  - 气泡：`Bubble.tsx` 按 kind 显示胶囊，点开弹层显示片段。
- **偏离与理由**：只实现 `terminal`、`review-comment`、`mention` 三种（路线图仅要求这三种入口）；`image`/`file` 留给 M9.2（附件已有独立字段），其余 `element`、`preview-annotation`、`thread`、`environment`、`response`、`skill` 不做。
- **不抄**：Pierre diff 选区恢复（`restoreDiffReviewCommentRange`）、PR 评审元数据 `pullRequest`、`guest` 字段、旧占位符迁移（`composerContextLegacy.ts`）、剪贴板序列化（`composerContextClipboard.ts`）。

---

## 3. M9.1 行内渲染（`html` / `mermaid`）

### 3.1 T3 的两套机制

**（a）Visual replies = `html_render` 工具，不是围栏块。** 文档原文：「Agents can render self-contained HTML visuals ... The rendered page appears above the agent's reply, adapts to your light/dark theme, and runs sandboxed away from your T3 Code session.」并说明发布前用打包的无头 Chromium 预检、「Previews can load public CDN assets」（`T3/docs/user/html-renders.md`）。实现上：

- 工具名 `HTML_RENDER_TOOL_NAME = "html_render"`；高度 `HTML_RENDER_MIN_HEIGHT = 80`、`HTML_RENDER_MAX_HEIGHT = 2000`、`HTML_RENDER_MAX_FIT_HEIGHT = 20_000`，列宽 `HTML_RENDER_COLUMN_WIDTH = 728`，标题 ≤200（`S/htmlRender.ts:9-26`）。
- 页面作为附件存储，由 `HtmlRenderFrame` 加载（`W/components/chat/HtmlRenderFrame.tsx:37-152`）：先用服务端测得的高度，页面加载后上报实际高度并缓存最多 200 个（`:22-35`）；右上角悬停出现「Open full screen」（`:105-131`），失败显示「Unable to load {title}」。
- 沙盒：`<iframe sandbox="allow-scripts allow-forms" allow="fullscreen">`，注释「Never allow-same-origin: the opaque origin keeps the page out of the app's session」（`W/components/files/BrowserDocumentFrame.tsx:449-458`）；服务端对 HTML 资源返回 `Content-Security-Policy: sandbox allow-scripts allow-forms allow-popups allow-downloads`（`SV/http.ts:79-80`、`:142`）。主题、快捷键与链接请求经 `postMessage` 往返（`BrowserDocumentFrame.tsx:287-421`）。
- **T3 对普通 Markdown 围栏 `html` 不做渲染**（在 `ChatMarkdown`、`MarkdownCodeBlock*` 中没有 `html` 渲染分支，已检索确认）。

**（b）Mermaid = 围栏块，DOM 内渲染。** `MarkdownMermaidCodeBlock`（`W/components/chat/MarkdownMermaidCodeBlock.tsx`）：流式中只显示代码；完成后显示图，右上角切换按钮文案「Show code」/「Show diagram」；渲染失败回落为代码块（`RenderErrorBoundary`）；处于查找状态时保留一份隐藏源码供命中。渲染器是 `pele`（mermaid 兼容实现，按图类型分块懒加载），选项 `links: false, images: false, zoom: false, autoDirection: false`，输出 SVG 经 DOMPurify `USE_PROFILES: { svg: true, svgFilters: true }` 净化（`W/components/chat/MermaidDiagram.tsx:9-48`、`:155-186`、`:240-255`）；加载失败文案「The diagram renderer failed to load.」带重试；点击图放大为图片（序列化 SVG 为 blob URL）。

### 3.2 s1code 路线图与 T3 的差异

路线图 M9.1 要求「围栏 `mermaid` 与 `html` 块默认在对话内、紧贴所属回答渲染，照 T3 的 visual replies 呈现方式」，且「不带同源权限、不能访问桥接、CSP 禁止一切网络请求，mermaid 运行库内联」，同时砍掉「T3 的 `html_render` 工具与无头 Chromium 预检、MCP Apps、渲染块访问公网 CDN」（`docs/roadmap/revisions/r3.toml` M9 notes 与 M9.1）。所以：**呈现方式**（高度自适应、上下限、全屏按钮、深浅主题）抄 T3；**触发方式**是 s1code 自己的围栏块；**沙盒**比 T3 更严（T3 允许 CDN）。

### 3.3 NSH 可用能力（已读 NSH 0.7.2 源码确认）

- **WebView 元素**：`web_view_html(html, base_url)`（`NSH/nsh-core-0.7.2/src/element/host.rs:676-678`）；可设 `java_script_enabled`、`scrollable`、`incognito`、`injected_java_script_before_content`、`url_scheme`（自定义 scheme 由应用供字节）、`on_load`/`on_error`/`on_unavailable`/`on_process_terminated`（`host.rs:1591-1760`）。`web_view_available()` 可预先探测（`element/ambient.rs:1320`）。权限：`allows_webviews()`「inline HTML needs only this」，顶层导航受 `webview.hosts` 约束（`NSH/nsh-core-0.7.2/src/access.rs:2440-2470`）。s1code 的 `app/nsh.json` 目前没有声明 `capabilities`（推断：未声明时为不受限，需在 spike 中确认并显式声明 `webview`）。
- **Web 目标实现**：WebView 是 `<iframe srcdoc>`，`sandbox` 为 `allow-forms allow-popups allow-popups-to-escape-sandbox allow-modals allow-downloads`，开 JS 时再加 `allow-scripts`；`html` 源**不加** `allow-same-origin`；开 JS 时注入桥脚本，`window.nsh.postMessage(data)` 经 `MessageChannel` 到 `onMessage`（`NSH/nsh-platform-web-0.7.2/web/nsh.js:7322-7380`）。
- **macOS 实现**：`loadHTMLString:baseURL:`（`NSH/nsh-platform-macos-0.7.2/src/native.rs:2566-2574`），桥 `window.nsh = { postMessage: ... window.webkit.messageHandlers.nsh.postMessage(String(data)) }`（`:1807-1808`），只有**顶层导航**过 `decidePolicyForNavigationAction` 的能力检查（`:1856-1880`）；子资源请求（img/fetch/script src）不经过该回调（推断，符合 WebKit 语义）。
- **代码块替换钩子**：`TextView` 的 `render_code_block` 属性，TS 侧为 `renderCodeBlock`（`NSH/nsh-base-0.7.2/src/text_view/view.rs:82`、`:453`），s1code 的 `Markdown` 组件目前未使用它（`app/src/ui/Markdown.tsx:36-50`）。

### 3.4 建议路径（spike 方向）

1. **A**：`Markdown` 加 `renderCodeBlock`，语言为 `mermaid`/`html` 且非流式时返回 `InlineRender` 组件，否则保持默认代码块（流式中只显示代码，照 T3）。
2. **A/N**：`InlineRender` 用 `WebView.html(wrapped)`，`incognito(true)`、`scrollable(false)`；`wrapped` 由 Rust 生成（便于单测），结构为：

```html
<!doctype html><html><head>
<meta http-equiv="Content-Security-Policy"
      content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'">
<style></style>
</head><body>…用户内容或内联 mermaid 运行库 + 源码…</body></html>
```

   CSP 用 `<meta>` 是两个平台都唯一可控的网络闸门（Web 端 srcdoc 无响应头；macOS 子资源不经导航回调）。注意 NSH 把桥脚本与 `<base>` 插在文档最前面、在 meta 之前（`nsh.js:7357-7375`），桥脚本自身是内联脚本且先于 CSP 执行（推断：meta CSP 只约束其后解析的内容），不影响网络封锁。
3. **高度**：页面内脚本测量 `document.documentElement.scrollHeight` 后经 `window.nsh.postMessage` 回报，宿主 `onMessage` 只接受一个数字并夹到 `[80, 2000]`（T3 常量），超出时底部显示「在工作台打开」（工作台标签以同样的沙盒 WebView 全尺寸展示）。
4. **mermaid**：内联 mermaid 运行库（`securityLevel: "strict"`、关闭 `htmlLabels`）在同一 WebView 内渲染；或评估 T3 用的 `pele`（体积更小、按图类型拆分，T3 选它就是为了懒加载；内联时拆分优势消失，需实测体积）。失败时回落为代码块并显示「图表无法渲染」，切换按钮文案照 T3「Show code / Show diagram」。
5. **桥的问题（需开发者裁决）**：NSH 在 `java_script_enabled` 时**总会**注入 `window.nsh.postMessage`（两平台），路线图验收「沙盒内访问不到桥接对象」按字面无法满足。可选口径：(a) 接受「桥只能发字符串、宿主只认高度消息」为「不能访问桥接」；(b) mermaid 改为在 Rust/隐藏 WebView 里预渲染为 SVG，再以 `java_script_enabled(false)` 展示（html 块则无法执行脚本）；(c) 向 NSH 提需求增加「无桥」选项。建议 (a)，并在 `ARCHITECTURE.md` §3 第 1 条写明。
6. **验收测试**（照路线图）：Fake `/render` 场景，恶意块（外链 `<img>`、`fetch()`、`<script src>`）对本机探针端口零命中；Web 目标可在 `scripts/shots.sh` 下断言，macOS 原生按 AGENTS.md 不自行构建，留给开发者。
7. **不抄**：`html_render` 工具与附件存储、无头 Chromium 预检、多宽度预测高度（`HTML_RENDER_MEASURE_WIDTHS`）、主题 postMessage 协议、链接/图片请求代理、MCP Apps。

---

## 4. M9.2 用户附件

### 4.1 T3 契约与行为

- 常量（`C/chatAttachment.ts:13-31`）：`PROVIDER_SEND_TURN_MAX_INPUT_CHARS = 120_000`、`PROVIDER_SEND_TURN_MAX_ATTACHMENTS = 100`、单图 `10 MiB`、图片合计 `80 MiB`、单文件 `50 MiB`、原生图片 MIME `gif/jpeg/png/webp`、上传 data URL ≤14 000 000 字符。
- 类型：`ChatImageAttachment { type: "image", id, name ≤255, mimeType ≤100 且 ^image/, sizeBytes ≤10 MiB, source? }`、`ChatFileAttachment { type: "file", id, name, mimeType, sizeBytes 1..50 MiB, source?: {_tag: "pasted-text"} }`、`ChatUnknownAttachment`（前向兼容）（`:150-197`）。错误文案「You can attach up to 100 files per message or question response.」「Images can total up to 80 MiB per message or question response. Use smaller images or send fewer at once.」（`:205-222`）。
- 入口（`W/components/chat/useComposerAttachmentIntake.ts:160-300`）：同步校验以便并发粘贴共享名额；超额「You can attach up to {max} files per message.」；不支持的图片「''{name}'' is not a supported image type. Attach GIF, HEIC, HEIF, JPEG, PNG, or WebP images.」；空文件「''{name}'' is empty or could not be read.」；服务端不支持文件时「This server does not support file attachments.」。
- 大段粘贴转附件：`PASTED_TEXT_ATTACHMENT_THRESHOLD_BYTES = 32 * 1024`，按字符数或 UTF-8 字节数任一达到即转为 `pasted-text.txt`、`pasted-text-2.txt`…；`⌘⇧V`（非 mac 为 `Ctrl+Shift+V`）强制内联；提示「Large paste attached as {name}」「{size} · Use {shortcut} to keep a large paste inline.」（`R/textPaste.ts:1-58`；`useComposerAttachmentIntake.ts:259-272`）。
- 图片压缩：长边 `IMAGE_ATTACHMENT_MAX_EDGE = 2000`（`R/imageAttachmentSize.ts:6`），质量阶梯 `[0.92, 0.85, 0.78, 0.68]`（`W/lib/imageCompression.ts:27-32`）。
- 能力门控：`fileAttachmentStagingLimit()` 未知能力时按 50 MiB，不支持时为 `null`（`W/components/chat/composerAttachmentFiles.ts:198-206`）；阻塞原因「Waiting for the server before file attachments can send」「This server does not accept file attachments right now. Remove the files to send.」（`:208-226`）。
- 测试：`W/composerDraftStore.test.ts`「enforces the combined file and image limit across separate updates」(:548)、「persists a pending file as a needs-reattach marker instead of dropping it」(:456)；`W/components/chat/useComposerAttachmentIntake.browser.test.tsx`「prepares a repeated paste without a tile, and still keeps a different image」(:240)；`W/components/chat/ComposerAttachButton.browser.test.tsx`「opens the Files and Folder menu with a mouse click and picks a folder」(:7)。

### 4.2 s1code 现状（大部分已在）

- 协议已照抄：`Attachment`、`AttachmentKind`、`AttachmentSource::PastedText`、`MAX_IMAGE_BYTES`/`MAX_FILE_BYTES`/`MAX_ATTACHMENTS`/`MAX_TOTAL_IMAGE_BYTES`、`limit_error()` 文案一字不差（`crates/s1-protocol/src/attachment.rs:1-80`）。
- Daemon 存储与 HMAC 上传令牌、`/api/attachments/upload/<token>`、TTL 与清扫（`crates/s1-daemon/src/attachments.rs:20-27`）；提交 `6c5134f` 说明 Claude 收图片与 PDF 块（会话预算 28 MiB、100 页），Codex 收图片 data URL，提示词末尾追加 `[Attached file "x" is saved at: …]`（`crates/s1-provider/src/attachment.rs:11-35`，与 T3 文案同构）。
- 能力声明 `Capabilities.attachments: Vec<AttachmentKind>`（`crates/s1-protocol/src/model.rs:267`），输入框据此显示加号（`app/src/features/composer/Composer.tsx:122`、`ComposerBar.tsx:275-283`，目前加号只插入 `@`）。
- 气泡已显示文件名（`app/src/features/thread/Bubble.tsx:57-70`）。
- **缺口**：`message.send` 不带附件（`ops.rs:143-148`）；客户端没有粘贴/拖拽/选择、预览 chip、上传进度；附件入口只有 MCP 工具（`s1_attachment_prepare_upload` 等）。

### 4.3 建议

- **P**：`MessageSendParams` 加 `#[serde(default)] attachments: Vec<Attachment>`（只带已上传的 id）；新增 `attachment.prepare_upload {thread_id?, kind, name, mime_type, size_bytes} -> {upload_url, token, id}` 与 `attachment.discard`，复用 Daemon 现有 `prepare`/`discard`（`attachments.rs:360`、`:422`）。
- **D**：`message.send` 时把 pending 附件移入线程存储（复用 `s1_thread_send_attachments` 的路径），再走现有投递。
- **C**：草稿附件列表、上传状态（`uploading{progress}` / `ready` / `failed{reason}`，照 T3 `AttachmentUploadStatus`，`R/state/attachmentUploads.ts:31-35`）、限额校验调用 `limit_error()`。
- **N**：s1-native 提供文件选择、读剪贴板图片、拖放文件路径（需核对 NSH 的 `pick_files`/drop 事件 API，推断存在）；图片压缩到长边 2000 可在 Rust 用 `image` crate 做。
- **A**：chip 条：图片 40px 缩略图、文件图标+名称+大小、失败态可重试、移除按钮；≥32 KiB 粘贴转 `pasted-text.txt`，`⌘⇧V` 保持内联。按 `capabilities.attachments` 门控：不含 `image` 时拒绝图片并提示，不含任何类型时不显示控件（路线图 M9 notes）。
- **Agent 覆盖**：Claude Code（图片+文件）、Codex（图片；文件以路径提示）已在；agy/通用 ACP 视其 `promptCapabilities.image` 声明（推断：ACP 初始化结果里有该字段，应映射到 `Capabilities.attachments`）。
- **不抄**：HEIC/HEIF 解码、needs-reattach 标记持久化、提示词暂存（路线图已砍）、文件夹附件、SnapShot 无障碍树。

---

## 5. M9.3 输入框文件提及

### 5.1 T3

- 输入 `@` 形成 `path` 触发器，候选依次为线程、机器、模型、工作区条目（`W/components/chat/useComposerMenuItems.ts:210-253`）；条目 `label` 为文件名，`description` 为父目录。
- 查询走 `projects.searchEntries`：`ProjectSearchEntriesInput { cwd, query ≤256, limit ≤200, kind?: "file" | "directory", imageOnly? }`，结果 `{ entries: { path, kind, ignored? }[], truncated }`（`C/project.ts:20`、`:276-299`）。服务端索引上限 `WORKSPACE_INDEX_MAX_ENTRIES = 25_000`，扫描超时 15 s，60 s 被动刷新，15 分钟闲置回收（`SV/workspace/WorkspaceSearchIndex.ts:53-61`）。
- 选中后插入 Markdown 文件链接：`serializeComposerFileLink(path)` = `[<escaped basename>](<encoded path，必要时加 ./>)` 加一个空格（`S/composerTrigger.ts:48-52`；`W/components/chat/ChatComposer.tsx:2155-2169`）；插入前检查候选是否仍对应当前查询（`isPathSuggestionCurrent`），防止过期结果替换文本。

### 5.2 s1code 现状

已基本等价：`@` 触发后 100 ms 防抖调用 `composerSearch`（`app/src/features/composer/ComposerBar.tsx:149-178`），Daemon `workspace.search`（`crates/s1-protocol/src/workbench.rs:159-195`）做模糊匹配（`crates/s1-daemon/src/files.rs:175-340`，上限 `MAX_SEARCH_PATHS = 50_000`、`MAX_SEARCH_LIMIT = 200`），插入 `[label](./href)`（`app/src/features/composer/mentions.ts:82-87`）。文档 `docs/FRONTEND.md:73` 已描述。

### 5.3 剩余差距与建议

- 路线图要求「由 Daemon 在已跟踪文件上做搜索」：确认 `files::search` 在 git 仓库内优先用 `git ls-files`（`with_dirs(files)` 分支，`files.rs:232`），否则 `walk_paths`；建议把 `ignored` 标记带回（T3 的 `ProjectEntry.ignored`），候选里灰显。
- 目录候选：s1code 过滤为 `kind === "file"`（`ComposerBar.tsx:170`），T3 允许目录；建议放开目录（插入同样的链接）。
- 过期结果保护：s1code 用 `current` 标志与 `key/needle` 比对（`ComposerBar.tsx:157-160`），已等价。
- 结论：M9.3 只需上述两处小改；可与 M9.2 同 PR 或直接标为完成后补小 PR。
- **不抄**：FFF 文件名回退、符号链接扫描、内容搜索（`git grep`）。

---

## 6. M9.4 线程内查找

### 6.1 T3 契约

- 请求 `OrchestrationV2SearchThreadInput { threadId, theme?: "dark" | "light", skills?: {name, displayName?}[] (≤1000), query: 非空 ≤200, index?, offset?, start?: { entryId, occurrence } }`（`C/orchestrationV2.ts:4875-4893`）。
- 结果 `OrchestrationV2SearchThreadResult { complete?, snapshotSequence, totalMatches, activeIndex, match: { entryId, runId, occurrence } | null, navigation?: { entryId, runId, startIndex, count }[] (≤17) }`（`:4895-4917`）；错误文案「Could not search this thread. Please retry.」（`:4919-4926`）。
- 匹配规则：大小写折叠，`ς→σ`，弯引号 `‘’` 视作直引号 `'`，处理 `İ` 小写化的长度变化以保持偏移，非重叠计数（`S/threadSearch.ts:1-43`）。
- 搜索范围：只搜**渲染后的可见文本**——用户消息、助手消息、计划（`proposed_plan`）；技能标签按显示名、文件胶囊按当前主题可见的那张图（`SV/orchestration-v2/ThreadFind.ts:80-125`）。服务端缓存渲染结果，闲置一分钟释放。
- 客户端：`mod+f` → `chat.find`（`when: "!terminalFocus && !previewFocus"`，`S/keybindings.ts:120`）；查找条 `ThreadFindBar` 文案「Find in thread」「Previous match」「Next match」「Close find」「Searching…」「Search failed」「Retry」，计数格式 `"{n}/{total}"`，无结果 `"0/0"`，Enter 下一个、Shift+Enter 上一个（`W/components/chat/ThreadFindBar.tsx`；`W/components/chat/threadFind.ts:17-25`）。从当前阅读位置开始搜索（`start`），找不到更晚的命中时回绕。
- 测试（`SV/orchestration-v2/ThreadFind.test.ts`）：「returns bounded navigation counts around the selection, including wraparound」(:283)、「keeps navigation compact for a message with thousands of occurrences」(:320)、「cycles relative to the current match when new matches are inserted」(:332)、「searches visible rendered messages and plans in canonical item order」(:385)、「starts at the reading position and wraps when no later match exists」(:547)、「finds matches beyond the recent history window」(:577)、「invalidates cached counts when streamed text changes or a run rolls back」(:636)、「takes the page around a match far back without reading the whole thread」(:964)。客户端 `W/components/chat/threadFind.test.ts`、`threadFindStore.test.ts`。

### 6.2 s1code 现状与建议

- 现状：无查找；历史分页 `thread.history { thread_id, before_item, limit }`（`crates/s1-protocol/src/ops.rs:104-108`）。
- **P**：`thread.find { thread_id, query (≤200), start?: {item_id, occurrence}, offset?: i32 } -> { total, active_index, hit: Option<{item_id, turn_id, occurrence}>, nav: Vec<{item_id, start_index, count}> (≤17) }`，字段语义照 T3。另加 `thread.history_around { thread_id, item_id, limit }` 以便跳到未加载的远处历史（对应 T3「takes the page around a match far back」）。
- **D**：在 SQLite 的 `UserMsg`/`AgentMsg`/`ProposedPlan` 文本上扫描；先用「去 Markdown 标记的纯文本」（可复用客户端 `plainMarkdown` 的规则，`app/src/features/thread/preview.ts:3-14`，在 Rust 重写一份）而不是完整渲染——与 T3「渲染后可见文本」有偏差但足以 MVP（偏离点：链接 URL、代码围栏标记不计入）。折叠规则照抄 `S/threadSearch.ts`，移植其测试。
- **C**：查找状态（query、active、total、命中 item）在 Rust；跳转时若 item 不在已加载页，先 `history_around` 再滚动。
- **A**：`⌘F` 打开查找条（终端聚焦时不拦截），高亮命中（NSH `TextView` 是否支持区间高亮需在实现时确认，推断可用 `renderCustom` 或文本样式范围），计数与上一/下一按钮文案照 T3 双语。
- **不抄**：主题相关的图片胶囊计数、技能显示名、`snapshotSequence` 流式一致性、渲染缓存与闲置回收。

---

## 7. M9.5 统一快捷键注册表

### 7.1 T3 契约

- 命令 id 是封闭枚举 `STATIC_KEYBINDING_COMMANDS`（`C/keybindings.ts:58-128`）+ `script.<id>.run`；规则 `KeybindingRule { key ≤64, command, when? ≤256 }`，最多 256 条（`:136-157`）；`when` 支持 `!`、`&&`、`||`、括号，标识符如 `terminalFocus`、`composerFocus`、`rightPanelOpen`、`isMac`、`isDesktop`（`C/keybindings.ts:195-208`；`S/keybindings.ts:50-56`）。
- 默认表 `DEFAULT_KEYBINDINGS`（`S/keybindings.ts:58-163`），与 s1code 已有功能对应的默认键：`mod+b sidebar.toggle`、`mod+[ / mod+] navigation.back/forward`（`!terminalFocus`）、`mod+j terminal.toggle`、`mod+alt+b rightPanel.toggle`、`mod+alt+e rightPanel.toggleMaximized`、`mod+shift+b threadPanel.toggle`、`mod+t rightPanel.new`（`rightPanelOpen && !terminalFocus`）、`mod+w rightPanel.close`（`!terminalFocus`）、`mod+shift+t view.reopenClosed`、`mod+d diff.toggle`（`!terminalFocus`）、`mod+k commandPalette.toggle`、`mod+p filePicker.toggle`、`mod+shift+f projectSearch.toggle`、`mod+n chat.new`、`mod+f chat.find`、`mod+shift+m modelPicker.toggle`、`mod+o editor.openFavorite`、`mod+shift+[ / ] thread.previous/next`、`mod+1..9 thread.jump.N`（`!modelPickerOpen && isDesktop`）。
- 快捷键页分组：Navigation（navigation、sidebar、rightPanel、commandPalette、filePicker、projectSearch、editor）、Threads（thread、chat、pullRequest）、Composer（composer、modelPicker）、Terminal、Preview & diff、Appearance、Project scripts、Other（`W/components/settings/KeybindingsSettings.logic.ts:256-298`）。
- 测试：`W/components/settings/KeybindingsSettings.logic.test.ts`「gives every built-in command a translatable label」(:130)、「finds a shortcut by the label its row shows」(:30)、「lists back and forward under Navigation」(:68)、「marks only bindings shadowed by later unconditional or matching conditions」(:161)；`S/keybindings.test.ts`（解析）。

### 7.2 s1code 现状

- `keymap.bind({...})` 在 `app/src/features/shell/Shell.tsx:92-145` 手写：`mod+[`、`mod+]`、`mod+b`、`mod+k`、`mod+n`、`mod+,`、`mod+alt+b`、`mod+shift+b`、`mod+alt+e`、`mod+shift+d`、`mod+shift+f`、`mod+j`、`mod+shift+s`、`mod+w`、`mod+shift+t`。
- 快捷键页手写行（`app/src/features/settings/pages/Shortcuts.tsx`）；`⌘K` 动作手写 `shortcut` 字段（`app/src/features/search/SearchPalette.tsx:57-75`）；按键显示 `keyParts()`（`app/src/ui/keys.ts`）。三处各自维护，已存在漂移风险。
- 与 T3 默认键的差异：s1code 用 `mod+shift+d` 打开差异（T3 `mod+d`）、`mod+shift+f` 打开文件（T3 为项目搜索）、`mod+shift+s` 侧聊（T3 为 `thread.settle`）。这些是既有决定，注册表只登记现状，不在本项改键（如要对齐 T3，应单独征求开发者意见）。

### 7.3 建议（层级 A，符合路线图 effort S）

- `app/src/features/shell/keybindings.ts`：`type Command = "sidebar.toggle" | "navigation.back" | ...`（**命令 id 照抄 T3**，s1code 独有的用同一风格，如 `sideChat.new`、`settings.open`）；`DEFAULT_KEYBINDINGS: { key, command, when? }[]`；`COMMAND_LABELS: Record<Command, i18nKey>`。
- 同一张表驱动四处：`keymap.bind`（`Shell.tsx`）、悬停提示与 `Kbd`（按命令查键）、快捷键页（按 T3 分组渲染）、`⌘K` 动作行的快捷键列。
- `when` 只做 s1code 需要的两三个上下文（`terminalFocus`、`composerFocus`、`workbenchOpen`），用函数而不是表达式解析器。
- 测试：照路线图「注册表测试断言每个绑定在双语下都有文案」——移植 T3「gives every built-in command a translatable label」，对 `en` 与 `zh-CN` 两份 locale 断言非空。
- **不抄**：可编辑快捷键（路线图已砍）、`when` 表达式语言与 AST、冲突/遮蔽检测、键盘布局捕获、项目脚本命令、`MAX_KEYBINDINGS_COUNT` 配置文件。

---

## 8. M9.6 设置搜索与 `⌘K` 入口

### 8.1 T3

- 静态索引 `SettingsSearchItem { id, title, to: SettingsPath, targetId?, searchTerms?, scope?, desktopOnly?, macOnly?, ... }`（`W/components/settings/settingsSearch.ts:53-80`），按平台/能力过滤（`settingsForThisPlatform`，`:1737`）。
- `searchSettings(query)`：规范化后按空格切词，**每个词都要命中**任一字段（标题英文原文、显示语言标题、分区名、导航名、`searchTerms` 的原文与译文），按「是否次要 → 标题命中等级 → 原顺序」排序（`:1757-1800`）。
- 快捷键也进设置搜索：可按命令标签、命令 id、默认键找到（测试「finds keybinding commands by label, command id, and default key」，`settingsSearch.test.ts:272`）；无默认键的命令跳到分区。
- `⌘K`：只有在用户输入时才列出设置，每个设置一行，`searchTerms` 同时含英文与显示语言，描述「Settings · {section}」，执行时导航到页面并滚动到 `targetId ?? id`（`W/components/CommandPaletteSettingsItems.tsx:14-54`；分组标签「Settings」，`W/components/CommandPalette.logic.ts:666-671`）。
- 其他测试：「matches titles, sections, and remembered setting details」(:59)、「ranks a setting by its displayed title in the active language」(:96)、「matches query words across fields and ranks the strongest result first」(:177)、「hides settings whose controls are unavailable」(:195)、「finds rows by the titles shown on their pages」(:289)。

### 8.2 s1code 现状与建议

- 现状：`SettingsView` 有 `searchIndex: [page, key, label][]` 与简单子串匹配（`app/src/features/settings/SettingsView.tsx:40-60`、`:115-125`、`:165`）；`⌘K` 只有一项「设置」（`SearchPalette.tsx:60`）。
- 建议（层级 A）：
  1. 把 `searchIndex` 抽到 `features/settings/searchIndex.ts`，条目结构照 T3 `{ id, titleKey, page, targetId?, terms?: string[] }`，并把 M9.5 注册表的每个命令生成一条（`id: "keybinding-<command>"`，`page: "shortcuts"`）。
  2. 匹配照 T3：切词全命中，同时匹配英文与当前语言（双语用户在中文界面输入英文术语也能找到）。
  3. `⌘K` 输入非空时追加「设置」分组，描述「设置 · {分区}」，执行时打开设置页并滚动到行（行需要 `testID`/锚点，现有 `SettingRow` 需补 id）。
  4. 「新增页面与面板」：工作台各面板（差异、文件、终端、侧聊）的开关已在 `⌘K`（`SearchPalette.tsx:63-75`），补齐 M12 新增的入口时以注册表为准，避免再手写。
- **不抄**：平台/能力维度的十余个可见性开关（s1code 设置项少，按需要逐个加）、高级排版联动展开、旧路径迁移 `movedSettingsPath`。

---

## 9. 分层落地顺序建议（按依赖）

1. **M12.4 图片 + 待办 + 网页**（P→D→C→A，一个 PR 可完成）：协议字段 `viewed_image_path` 与 `workspace.image.read`、ACP `plan`、Codex/Claude 映射、视图。
2. **M12.4 在工作台打开**（D→C→A）：输出落盘、`artifact.read`、按钮。
3. **M12.12**（P→D→C→N→A）：`context.rs` + `project()` 纯函数与移植测试 → 三个入口 → 气泡胶囊。
4. **M9.5 → M9.6**（A）：先注册表，再让设置搜索和 `⌘K` 消费它。
5. **M9.3 收尾**（D→A，小改）。
6. **M9.2**（P→D→C→N→A）：协议字段 + prepare_upload op + 客户端入口。
7. **M9.4**（P→D→C→A）。
8. **M9.1**（spike 先行，A/N）：先在 Web 目标验证 CSP + 高度回报 + 探针零命中，再请开发者在原生端确认；桥的口径先与开发者对齐。

## 10. 需要开发者拍板的点

1. M9.1 验收「访问不到桥接对象」与 NSH 必注入 `window.nsh.postMessage` 冲突，建议改为「桥只接受高度消息、无任何能力」（§3.4 第 5 条）。
2. M12.12 的信封标签是否沿用 `t3_context` 名称还是改为 `s1_context`（结构不变）。
3. 快捷键与 T3 默认键的三处差异（`mod+shift+d`、`mod+shift+f`、`mod+shift+s`）是否在 M9.5 顺带对齐 T3。
4. 「在工作台打开」没有 T3 原型，落盘位置与保留期限（建议随线程删除级联清理）。
