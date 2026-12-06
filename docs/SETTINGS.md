# s1code 设置

## 1. 结论

- **界面照 Cursor 的 Agent Window**：设置不是弹窗，打开后左栏换成设置导航，右侧是最宽 680 px 的内容列；Back 或 Esc 回到原来的对话。每页是「页标题 + 说明」，下面是若干组；组标题在卡片外，卡片是浅灰圆角底、没有描边，行内左边标题加灰色说明，右边控件，行与行之间是内缩的 1px 分隔线。
- **设置项照 T3 Code 筛选**：内核与 T3 相同，所以 Agent（Provider）一页基本照搬 T3 的字段；只保留 s1code 已有对应功能、或这次补上后端就能真正生效的项。
- **不做**：主题与配色、侧栏杂项、快照、语音、设备、浏览器、预览窗口；自定义快捷键录入（先只读列表）。已有的浅色 / 深色 / 跟随系统保留，不扩展成主题系统。
- **只有一种墨色**：开关开启是墨色轨道，不用 Cursor 的蓝色；状态只用状态色（就绪绿、未登录琥珀、未安装红）。

## 2. 入口

| 方式 | 行为 |
| :--- | :--- |
| 左栏底部「Settings」 | 打开设置，停在上次的页面（默认 General） |
| `⌘,` | 同上；在设置里按 `⌘N` 会关掉设置并新建对话 |
| Back、Esc | 回到原来的界面；搜索框有内容时 Esc 先清空搜索 |
| 窄屏（`< 600`） | 先显示导航列表，选中后进入页面，顶栏左上角返回导航 |

导航顶部有搜索框，输入后右侧换成匹配的设置项列表，点任一项跳到所在页面。

## 3. 页面与设置项

存储一栏：**客户端** 存在 NSH `Storage` 的 `prefs`（以及原有的 `locale`、`theme`），只影响这台设备；**Daemon** 存在 `~/.s1code/settings.json`，对连到这个 Daemon 的所有客户端生效，变化经环境流的 `settings_changed` 事件同步。

默认值以代码为准，不在本文重复：客户端偏好见 `app/src/features/settings/prefs.ts`，Daemon 设置见 `crates/s1-protocol/src/settings.rs`。

### 3.1 General

| 设置 | 控件 | 存储 | 生效 |
| :--- | :--- | :--- | :--- |
| Language | 下拉：English / 简体中文 / 跟随系统 | 客户端 | 界面语言 |
| Theme | 分段：跟随系统 / 浅色 / 深色 | 客户端 | 外观 |
| Time format | 下拉：相对时间 / 12 小时制 / 24 小时制 | 客户端 | 回答下方与已归档列表的时间；不是今天的带日期 |
| Approval requests | 开关 | 客户端 | 窗口在后台时新审批发系统通知 |
| Finished chats | 开关 | 客户端 | 窗口在后台时，主对话从运行转为完成或失败就发通知，点通知打开该对话 |
| Confirm before archiving | 开关 | 客户端 | 左栏悬停按钮、右键菜单、顶栏更多菜单归档前弹确认 |
| Confirm before deleting | 开关 | 客户端 | 已归档页删除前弹确认 |

### 3.2 Agents

每个 Agent 一张卡片。卡片第一行是名称、状态点 + 状态 + 版本、启用开关；停用后其余行收起。

| 设置 | 控件 | 存储 | 生效 |
| :--- | :--- | :--- | :--- |
| 启用 | 开关 | Daemon | 停用后不再探测，不出现在新对话的 Agent 菜单；新建对话返回 `agent_disabled`；已有对话发消息时这一轮以失败结束 |
| Executable | 路径输入（失焦或回车保存） | Daemon | 覆盖 `agents.toml` 的 `command`，`~` 展开；探测与正式启动用同一个 |
| Config directory | 路径输入 | Daemon | Claude 设 `CLAUDE_CONFIG_DIR`，Codex 设 `CODEX_HOME` |
| Launch arguments | 文本输入 | Daemon | 按 shell 规则拆成 argv：Claude 追加在命令行末尾，Codex 追加在 `app-server -c thread_unload_delay_secs=0` 之后；引号不配对时拒绝保存 |
| Auto-compact | 开关（只对能关闭自动压缩的 Agent 出现，目前是 Claude） | Daemon | 关闭时 Claude 启动带 `DISABLE_AUTO_COMPACT=1`（用户在环境变量里自设的值优先）；也可在详情卡上下文区切换，属于启动配置 |
| Environment variables | 键值列表，可增删 | Daemon | 叠在登录 shell 环境与 `agents.toml` 的 `env` 之上，同名覆盖；键名须是合法的变量名 |
| Status | 提示 + Check now | — | 就绪时显示上次检查时间；未登录提示 `claude /login` 或 `codex login`；未安装提示安装或填路径 |
| Check interval | 下拉：1 / 5 / 15 / 30 / 60 分钟 | Daemon | 后台探测周期，改后立即按新间隔重排 |
| Check all agents | 按钮 | — | `agent.refresh`，等探测完返回 |

启动配置（启用、可执行文件、配置目录、启动参数、环境变量、自动压缩）变化后：Daemon 清掉该 Agent 的探测结果（显示检查中）并立即重新探测；空闲的对话马上断开驱动，下一条消息用新配置启动并以原会话恢复（Claude `--resume`，Codex `thread/resume`）；正在运行的对话在这一轮结束后断开。Codex 的共享 `app-server` 在启动配置变化且没有忙碌会话时换新进程。

### 3.3 Models

每个启用的 Agent 一组，下面是模型列表。

| 设置 | 控件 | 存储 | 生效 |
| :--- | :--- | :--- | :--- |
| Default model | 下拉：Agent 默认 + 可见模型 | Daemon | 新对话未指定模型时用它；Claude 传 `--model`，Codex 传 `thread/start`、`turn/start` 的 `model` |
| Reasoning effort | 下拉：Agent 默认 + 该模型支持的强度 | Daemon | 新对话未指定时用它；Claude 传 `--effort`（`low` / `medium` / `high` / `xhigh` / `max`），Codex 传 `turn/start.effort` 与 `collaborationMode.settings.reasoning_effort` |
| Fast mode（Claude） | 开关 | Daemon | `--settings` 里加 `"fastMode": true` |
| Speed（Codex） | 下拉：标准 + 目录给出的服务层级 | Daemon | `turn/start.serviceTier` |
| 模型列表 | 搜索框 + 每行开关 | Daemon | 存于 `hidden_models`；隐藏的模型不出现在输入框与新对话页的模型菜单 |
| 自定义模型 | 在搜索框输入模型 ID，回车或点 Add | Daemon | 存于 `custom_models`，与目录合并，可删除；ID 里不能有空白 |

模型目录：Claude 从探测阶段已发送的 `initialize` 响应的 `models` 中列出 CLI 别名（`opus`、`fable`、`sonnet`、`haiku`，随最新版本更新），直接使用 CLI 上报的显示名（`Opus 5.5`，品牌由 provider 徽标表达），并附带各模型支持的强度与快速模式；探测失败时回退为不带版本的裸别名。Codex 在探测时调用 `model/list`，获取显示名、支持的强度、默认强度与服务层级。

速度与快速模式是 Agent 级设置，改动对所有对话的下一轮生效。

### 3.3.1 Usage

在「Agent」下方，也可从 `⌘K` 的「打开用量」进入。

| 区块 | 内容 | 来源 |
| :--- | :--- | :--- |
| 用量统计 | 周期为 24 小时、7 天、30 天或 90 天。总 token 含未缓存输入、缓存读取、缓存写入及输出。趋势可按 Agent 或模型查看 token 与等效 API 费用，24 小时按本地小时作图，其余周期按本地日期作图。客户端传入本地分桶边界，Daemon 按原始时间戳归桶，包含夏令时变更。会话数按周期内有用量的会话去重 | Claude Code、Codex、`agy` 读取本机会话，包含 s1code 之外的用量。通用 ACP 在 s1code 内报告的用量也可计入 |
| 缓存与输出速度 | 命中率是缓存读取 token 除以全部输入 token。缓存读取节省以适用的未缓存输入单价与缓存读取单价之差估算，缺价条目标记为部分统计。模型输出速度以输出 token 总数除以对应的流式计时总长 | 速度仅取 s1code 记录中流式间隔至少一秒的回复 |
| 用量热力图 | 显示含当前周在内的 53 周每日 token 或有价记录的费用，按本地日期分桶。窄屏显示最近能完整容纳的周 | Daemon 在同一轮扫描返回趋势、去重会话数及历史日桶 |
| 自定义价格 | 按实际模型 ID 设置每百万 token 的美元价格，可编辑或移除。新输入和输出必填，缓存读取和写入留空时沿用输入费率，明确填零则免费 | Daemon 设置。保存后重新计算当前周期及历史用量 |
| 套餐额度 | 仅列出已启用且报告限额窗口的 Agent。有窗口时显示用量与可得的重置时间 | Claude 读取对话中的 `rate_limit_event`。Codex 探测时调用 `account/rateLimits/read`，会话中合并 `account/rateLimits/updated` |

Claude Code 和 Codex 的日志扫描缓存保存在 Daemon 数据目录中。重启后沿用已解析的用量记录和文件偏移。文件轮换、截断或缓存格式升级时重扫。

Daemon 从 [LiteLLM](https://github.com/BerriAI/litellm/blob/main/model_prices_and_context_window.json) 取得公开费率并缓存上一次成功结果。请求只获取公共价目文件。自定义费率优先，其次采用会话记录提供的费用，最后按模型费率估算新输入、缓存读取、缓存写入和输出。推理已包含在 Agent 报告的输出中。总额标星时只包含能计价的记录，缺少价格时显示「—」。订阅计费以 Agent 为准。Fake Agent 不参与统计。

### 3.4 Chat

| 设置 | 控件 | 存储 | 生效 |
| :--- | :--- | :--- | :--- |
| Default agent | 下拉 | Daemon | 新对话页预选；工作区自己的默认 Agent 优先；未设置时取第一个可用的 |
| Default permissions | 下拉：逐项审批 / 自动编辑 / 自动审查 / 完全放行 | Daemon | 新对话页预选；`thread.create` 未指定时也用它 |
| Send with | 分段：Enter / ⌘ Enter | 客户端 | 输入框提交键；Enter 模式下 `⇧Enter` 换行，`⌘ Enter` 模式下 `Enter` 换行 |
| Messages while working | 下拉：排队 / 插话 | Daemon | 排队：等这一轮结束再作为新一轮发送；插话：立即作为同一轮的追加输入交给驱动（Claude 写入 stream-json，Codex `turn/steer`）。输入框占位文字随之变化 |

### 3.5 Workspaces

列出所有工作区：名称、路径（单行）、默认 Agent 下拉、更多菜单（重命名、在 Finder 中显示、移除）。右上角「Add workspace」打开系统文件夹选择框。移除前总是确认，说明会删除其中的对话、不动磁盘上的文件夹。

「Worktree location」指定新建工作树的存放位置。留空使用 Daemon 数据目录下的 `worktrees/`。自定义位置接受 Daemon 本机绝对路径或以 `~/` 开头的路径，解析符号链接后仍须是文件系统根以外的目录。更改设置会记录旧位置，已创建的工作树继续使用原路径。新 worktree 可默认从远端基准 ref 的最新提交开始，未配置远端时使用本机 ref；创建时对话会显示当前阶段。取消或创建失败后，可以在原对话重试，也可以用本机检出继续；重新连接时会显示 Daemon 保存的进度。新对话默认运行位置在 Chat 页设置。

「Worktrees」按工作区显示默认、当前和历史存放位置里的工作树，列出路径、分支、关联线程、改动数和移除状态。可从 `⌘K` 跳转，列表可在 Finder 中显示路径。手动移除前会确认，Git 会保留分支。原线程保留工作区绑定。下次发送消息或打开终端时，Daemon 会自动恢复可重建的检出；若分支被其他检出占用，线程会显示原因并保留手动恢复入口。

清理规则默认关闭。「Delete now」立即按当前规则执行一次，「Last run」保留清理结果与原因。自动清理在规则变更、归档或删除线程后检查，并定期检查到了保留期限的工作树。清理保护有未合入提交、活动会话、共享线程或本机改动的检出，并在移除前再次检查。选择「已修改的跟踪文件」时允许删除未跟踪文件。孤立目录只报告。

### 3.6 Archived

已归档的对话，按时间倒序：标题、工作区 · 时间、Restore、删除。删除会停掉驱动并删掉对话及其事件、条目、队列与审批，子对话保留并解除父子关系。

### 3.7 Shortcuts

只读：`⌘N` 新对话、`⌘K` 搜索、`⌘,` 设置、`⌘B` 显示或隐藏侧栏、`⌘[` 后退、`⌘]` 前进、`Esc` 关闭；发送与换行随「Send with」变化。

### 3.8 Environment

这台 Mac 的 Daemon：在线状态、版本、PID、运行时长、Restart daemon（结束进程，连接会话自动拉起并补齐）；数据目录、设置文件、数据库、日志（存在时）、Socket，可复制、可在 Finder 中显示；登录 shell 的 `PATH`；「Agent 运行时保持唤醒」：有对话处于运行或等待审批时，Daemon 持有 `caffeinate -i -w <pid>`，全部停下后释放。

### 3.9 About

s1code、Daemon、协议与各 Agent 的版本；Copy diagnostics 把版本、数据目录与 Agent 状态复制到剪贴板。

## 4. 输入框里的变化

- 模型菜单：Agent 默认 + 可见模型，选中写入该对话的 `model_id`。
- 推理强度菜单：只在当前模型有可选强度时出现，选中写入该对话的 `effort`；换模型时不被新模型支持的强度回到默认。
- 新对话页同样有模型与强度两个菜单，默认值取自 Models 页；Agent 菜单只列启用的 Agent。

## 5. 协议与后端

操作在 `crates/s1-protocol/src/ops.rs`，`settings_changed` 事件在 `event.rs`，`Settings` 结构与默认值在 `settings.rs`。语义规则：

- `settings.update` 按 Agent 整条替换；回到默认值的条目不写入文件，所以 `settings.json` 只留用户改过的项。
- 校验失败返回 `invalid_params`（带 `field`）或 `agent_not_found`。
- 设置变化经环境流的 `settings_changed` 广播给所有客户端，环境快照里也带 `settings`。
- 更新参数里的空字符串表示清除：对话的 `model_id`、`effort`，工作区的默认 Agent。
- 文件写坏时 Daemon 用默认值启动，并把原文件另存为 `settings.json.invalid`。
- `agents.toml` 仍然有效，设置文件里的值优先。

```json
{ "defaults": { "agent_id": "codex", "follow_up": "steer" },
  "agents": [{ "agent_id": "claude", "launch_args": "--fallback-model sonnet" }] }
```

## 6. 组件

设置页面在 `app/src/features/settings/`，设置行与卡片在 `app/src/ui/Setting.tsx`，确认弹窗在 `app/src/features/shell/confirm.tsx`。

## 7. 测试

Daemon 侧走真实 server 的集成测试在 `crates/s1-daemon/tests/settings.rs`，前端无头用例在 `app/App.test.tsx`；截图用 `scripts/shots.sh settings`（见 [DEVELOPMENT.md](./DEVELOPMENT.md) §6.4）。

清理只移除能验证由 s1code 创建的工作树。附加已有工作树不会取得清理权限。即使 Git 忽略了目录，里面的嵌套仓库也会阻止移除。

移除和缓存清理只保留正在操作的检出目录。同一客户端连接里的其他工作树和项目根目录仍能接收消息并开始新轮次。在移除期间发给同一工作树的消息会留在队列里，恢复工作树后继续。 移除中断时，管理列表保留该工作树并提供重试。重试会重新检查本机文件和分支，分支留在仓库中。工作树登记和分支增删改名按 Git 共享目录串行。


构建缓存可按工作树或工作区清理，也可启用按空闲天数清理的规则。规则默认关闭。只处理 s1code 创建且空闲的工作树，并要求 Git 忽略整个目录、索引内没有该目录的文件。所有扫描都不跟随符号链接，包含嵌套仓库的目录保留。

固定名单为 `target`、`node_modules`、`.next`、`.nuxt`、`.svelte-kit`、`dist`、`build`、`out`、`.turbo`、`.parcel-cache`、`.gradle`、`.build`、`DerivedData`、`__pycache__`、`.pytest_cache`。
