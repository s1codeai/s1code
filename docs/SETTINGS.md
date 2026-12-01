# s1code 设置

> **状态**：v1（2026-12-01）。样式稿：[prototype/settings.html](./prototype/settings.html)，浏览器直接打开，可交互，含全部页面、状态与功能清单。
> 调研依据：[research/cursor-settings.md](./research/cursor-settings.md)（界面）、[research/t3code-settings.md](./research/t3code-settings.md)（设置项）。

## 1. 结论

- **界面照 Cursor 的 Agent Window**：设置不是弹窗，打开后左栏换成设置导航，右侧是最宽 680 的内容列；Back 或 Esc 回到原来的对话。每页是「页标题 + 说明」，下面是若干组；组标题在卡片外，卡片是浅灰圆角底、没有描边，行内左边标题加灰色说明，右边控件，行与行之间是内缩的 1px 分隔线。
- **设置项照 T3 Code 筛选**：内核与 T3 相同，所以 Agent（Provider）一页基本照搬 T3 的字段；只保留 s1code 已有对应功能、或这次补上后端就能真正生效的项。
- **不做**：主题与配色、侧栏杂项、快照、语音、设备、浏览器、预览窗口；Git 文案生成与 Worktree 相关（s1code 还没有这些功能）；自定义快捷键录入（先只读列表）。已有的浅色 / 深色 / 跟随系统保留，不扩展成主题系统。
- **只有一种墨色**：开关开启是墨色轨道，不用 Cursor 的蓝色；状态只用状态色（就绪绿、未登录琥珀、未安装红）。

## 2. 入口

| 方式 | 行为 |
| :--- | :--- |
| 左栏底部「Settings」 | 打开设置，停在上次的页面（默认 General） |
| `⌘,` | 同上；在设置里按 `⌘N` 会关掉设置并新建对话 |
| Back、Esc | 回到原来的界面；搜索框有内容时 Esc 先清空搜索 |
| 窄屏（< 600） | 先显示导航列表，选中后进入页面，顶栏左上角返回导航 |

导航顶部有搜索框，输入后右侧换成匹配的设置项列表，点任一项跳到所在页面。

## 3. 页面与设置项

存储一栏：**客户端** 存在 NSH `Storage` 的 `prefs`（以及原有的 `locale`、`theme`），只影响这台设备；**Daemon** 存在 `~/.s1code/settings.json`，对连到这个 Daemon 的所有客户端生效，变化经环境流的 `settings_changed` 事件同步。

### 3.1 General

| 设置 | 控件 | 默认 | 存储 | 生效 |
| :--- | :--- | :--- | :--- | :--- |
| Language | 下拉：English / 简体中文 / 跟随系统 | English | 客户端 | 已有 |
| Theme | 分段：跟随系统 / 浅色 / 深色 | 跟随系统 | 客户端 | 已有 |
| Time format | 下拉：相对时间 / 12 小时制 / 24 小时制 | 相对时间 | 客户端 | 回答下方与已归档列表的时间；不是今天的带日期 |
| Approval requests | 开关 | 开 | 客户端 | 窗口在后台时新审批发系统通知（原来总是发） |
| Finished chats | 开关 | 关 | 客户端 | 窗口在后台时，主对话从运行转为完成或失败就发通知，点通知打开该对话 |
| Confirm before archiving | 开关 | 关 | 客户端 | 左栏悬停按钮、右键菜单、顶栏更多菜单归档前弹确认 |
| Confirm before deleting | 开关 | 开 | 客户端 | 已归档页删除前弹确认 |

### 3.2 Agents

每个 Agent 一张卡片。卡片第一行是名称、状态点 + 状态 + 版本、启用开关；停用后其余行收起。

| 设置 | 控件 | 存储 | 生效 |
| :--- | :--- | :--- | :--- |
| 启用 | 开关 | Daemon | 停用后不再探测，不出现在新对话的 Agent 菜单；新建对话返回 `agent_disabled`；已有对话发消息时这一轮以失败结束 |
| Executable | 路径输入（失焦或回车保存） | Daemon | 覆盖 `agents.toml` 的 `command`，`~` 展开；探测与正式启动用同一个 |
| Config directory | 路径输入 | Daemon | Claude 设 `CLAUDE_CONFIG_DIR`，Codex 设 `CODEX_HOME` |
| Launch arguments | 文本输入 | Daemon | 按 shell 规则拆成 argv：Claude 追加在命令行末尾，Codex 追加在 `app-server -c thread_unload_delay_secs=0` 之后；引号不配对时拒绝保存 |
| Environment variables | 键值列表，可增删 | Daemon | 叠在登录 shell 环境与 `agents.toml` 的 `env` 之上，同名覆盖；键名须是合法的变量名 |
| Status | 提示 + Check now | — | 就绪时显示上次检查时间；未登录提示 `claude /login` 或 `codex login`；未安装提示安装或填路径 |
| Check interval | 下拉：1 / 5 / 15 / 30 / 60 分钟 | Daemon | 后台探测周期，改后立即按新间隔重排 |
| Check all agents | 按钮 | — | `agent.refresh`，等探测完返回 |

启动配置（启用、可执行文件、配置目录、启动参数、环境变量）变化后：Daemon 清掉该 Agent 的探测结果（显示检查中）并立即重新探测；空闲的对话马上断开驱动，下一条消息用新配置启动并以原会话恢复（Claude `--resume`，Codex `thread/resume`）；正在运行的对话在这一轮结束后断开。Codex 的共享 `app-server` 在启动配置变化且没有忙碌会话时换新进程。

### 3.3 Models

每个启用的 Agent 一组，下面是模型列表。

| 设置 | 控件 | 存储 | 生效 |
| :--- | :--- | :--- | :--- |
| Default model | 下拉：Agent 默认 + 可见模型 | Daemon | 新对话未指定模型时用它；Claude 传 `--model`，Codex 传 `thread/start`、`turn/start` 的 `model` |
| Reasoning effort | 下拉：Agent 默认 + 该模型支持的强度 | Daemon | 新对话未指定时用它；Claude 传 `--effort`（low / medium / high / xhigh / max），Codex 传 `turn/start.effort` 与 `collaborationMode.settings.reasoning_effort` |
| Fast mode（Claude） | 开关 | Daemon | `--settings` 里加 `"fastMode": true` |
| Speed（Codex） | 下拉：标准 + 目录给出的服务层级 | Daemon | `turn/start.serviceTier` |
| 模型列表 | 搜索框 + 每行开关 | Daemon | `hidden_models`；隐藏的模型不出现在输入框与新对话页的模型菜单 |
| 自定义模型 | 在搜索框输入模型 ID，回车或点 Add | Daemon | `custom_models`，与目录合并，可删除；ID 里不能有空白 |

模型目录：Claude 用命令行别名 `fable` / `opus` / `sonnet` / `haiku`（随 Claude Code 指向最新版本）；Codex 在探测时调用 `model/list`，带显示名、支持的强度、默认强度与服务层级。

速度与快速模式是 Agent 级设置，改动对所有对话的下一轮生效。

### 3.4 Chat

| 设置 | 控件 | 默认 | 存储 | 生效 |
| :--- | :--- | :--- | :--- | :--- |
| Default agent | 下拉 | 第一个可用的 | Daemon | 新对话页预选；工作区自己的默认 Agent 优先 |
| Default permissions | 下拉：逐项审批 / 自动编辑 / 自动审查 / 完全放行（照 T3 四档） | 逐项审批 | Daemon | 新对话页预选；`thread.create` 未指定时也用它 |
| Send with | 分段：Enter / ⌘ Enter | Enter | 客户端 | 输入框提交键；Enter 模式下 ⇧Enter 换行，⌘ Enter 模式下 Enter 换行 |
| Messages while working | 下拉：排队 / 插话 | 排队 | Daemon | 排队：等这一轮结束再作为新一轮发送；插话：立即作为同一轮的追加输入交给驱动（Claude 写入 stream-json，Codex `turn/steer`）。输入框占位文字随之变化 |

### 3.5 Workspaces

列出所有工作区：名称、路径（单行）、默认 Agent 下拉、更多菜单（重命名、在 Finder 中显示、移除）。右上角「Add workspace」打开系统文件夹选择框。移除前总是确认，说明会删除其中的对话、不动磁盘上的文件夹。

### 3.6 Archived

已归档的对话，按时间倒序：标题、工作区 · 时间、Restore、删除。删除会停掉驱动并删掉对话及其事件、条目、队列与审批，子对话保留并解除父子关系。

### 3.7 Shortcuts

只读：`⌘N` 新对话、`⌘K` 搜索、`⌘,` 设置、`Esc` 关闭；发送与换行随「Send with」变化。

### 3.8 Environment

这台 Mac 的 Daemon：在线状态、版本、PID、运行时长、Restart daemon（结束进程，连接会话自动拉起并补齐）；数据目录、设置文件、数据库、日志（存在时）、Socket，可复制、可在 Finder 中显示；登录 shell 的 `PATH`；「Agent 运行时保持唤醒」：有对话处于运行或等待审批时，Daemon 持有 `caffeinate -i -w <pid>`，全部停下后释放。

### 3.9 About

s1code、Daemon、协议与各 Agent 的版本；Copy diagnostics 把版本、数据目录与 Agent 状态复制到剪贴板。

## 4. 输入框里的变化

- 模型菜单（原来只读的 Agent 菜单）：Agent 默认 + 可见模型，选中写入该对话的 `model_id`。
- 推理强度菜单：只在当前模型有可选强度时出现，选中写入该对话的 `effort`；换模型时不被新模型支持的强度回到默认。
- 新对话页同样有模型与强度两个菜单，默认值取自 Models 页；Agent 菜单只列启用的 Agent。

## 5. 协议与后端

| 新增 | 说明 |
| :--- | :--- |
| `settings.get` / `settings.update` | 读写 `Settings`；更新按 Agent 整条替换，回到默认值的条目不写入文件；校验失败返回 `invalid_params`（带 `field`）或 `agent_not_found` |
| `agent.refresh` | 立即探测全部启用的 Agent，返回最新 `AgentInfo` |
| `daemon.info` | 名称、版本、协议、PID、启动时间、各路径、登录 shell 的 `PATH` |
| `thread.delete` | 删除对话；广播 `thread_removed`，子对话广播 `thread_upserted` |
| `project.update` / `project.remove` | 改名与默认 Agent（空字符串清除）；移除工作区并停掉其下对话 |
| 事件 `settings_changed` | 环境流；快照里也带 `settings` |
| `ThreadSummary.effort` | 创建与更新参数同名字段；更新时空字符串表示清除（`model_id` 同理） |
| `AgentInfo` | 增加 `enabled`、`kind`、`command`（有效可执行文件）、`efforts`、`models`（含 `efforts`、`default_effort`、`service_tiers`、`custom`、`hidden`）、`checked_at`；`status` 增加 `disabled` |
| 错误码 `agent_disabled` | — |
| 数据库 v2 | `threads.effort` |

`settings.json` 示例：

```json
{
  "defaults": { "agent_id": "codex", "permission_mode": "auto-accept-edits", "follow_up": "steer" },
  "agents": [
    {
      "agent_id": "claude",
      "home_dir": "~/.claude-work",
      "env": { "ANTHROPIC_LOG": "debug" },
      "launch_args": "--fallback-model sonnet",
      "custom_models": ["claude-opus-5-5"],
      "hidden_models": ["haiku"],
      "default_effort": "high",
      "service_tier": "fast"
    },
    { "agent_id": "codex", "default_model": "gpt-6.2-sol", "service_tier": "priority" }
  ],
  "maintenance": { "keep_awake": true, "health_check_minutes": 15 }
}
```

文件写坏时 Daemon 用默认值启动，并把原文件另存为 `settings.json.invalid`。`agents.toml` 仍然有效，设置文件里的值优先。

## 6. 组件

`app/src/ui/` 新增 `Switch`（32 × 20，开启为墨色）、`Select`（26 高、细描边的触发器 + 菜单）、`Segmented`、`TextField`（失焦或回车提交）、`SearchField`、`Kbd`、`Setting`（`SettingsHeader`、`SettingGroup`、`SettingCard`、`SettingRow`、`SettingBlock`）；`Button` 增加 `danger`；`Menu` 增加 `narrow` 宽度；主题令牌增加 `track`、`knob`、`knob-on`、`radius-card`。设置页面在 `app/src/features/settings/`，确认弹窗在 `features/shell/confirm.tsx`。

## 7. 测试

- Rust：`s1-protocol` 设置的序列化与默认值；`s1-daemon` 设置文件的保存、校验、拆分参数、坏文件另存；Launcher 按设置生成探测与启动的命令、环境和模型目录；数据库迁移；`tests/settings.rs` 走真实 server 覆盖读写与广播、默认值、停用、删除与工作区、`daemon.info`、排队与插话；Claude 的 `--effort` 与 fastMode 参数，Codex 的 `effort` / `serviceTier` 与目录映射。
- 前端：`App.test.tsx` 覆盖切换语言、九个页面在英文与中文下无缺键、偏好落盘、设置搜索跳转、窄屏导航。
- 截图：`scripts/settings-shots.sh` 在隔离的数据目录里起带假 Agent 的 Daemon，用 macOS 宿主截下每一页，图片在 `app/shots/settings-*.png`。这个用例连接真实 Daemon，只能通过脚本运行，不要裸跑。
