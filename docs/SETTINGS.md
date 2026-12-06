# s1code 设置

## 1. 结论

- **界面照 Cursor 的 Agent Window**：设置不是弹窗，打开后左栏换成设置导航，右侧是最宽 680 px 的内容列；Back 或 Esc 回到原来的对话。每页是「页标题 + 说明」，下面是若干组；组标题在卡片外，卡片是浅灰圆角底、没有描边，行内左边标题加灰色说明，右边控件，行与行之间是内缩的 1px 分隔线。
- **设置项照 T3 Code 筛选**：内核与 T3 相同，智能体提供方页面采用 T3 的配置字段；提供方页面使用 T3 的实例与状态模型，并保留 s1code 提供的模型默认值。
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

### 3.2 智能体提供方

左栏每行是一个提供方实例，显示提供方标志、实例名称、版本、检查状态与启用开关。选中实例后右侧显示配置，窄屏中详情排在列表下方。可以在顶部刷新全部，也可以在详情中检查单个实例。全局搜索可直接打开某个实例。

| 设置 | 生效 |
| :--- | :--- |
| 显示名称 | 用于模型选择、工作区设置和对话搜索；实例 ID 保持稳定 |
| 启用 | 停用后从新对话菜单隐藏，暂停后台探测，已有对话不能开始新一轮 |
| 可执行路径与启动参数 | 探测和正式启动共用配置。路径支持 `~`，参数按 shell 规则解析为 argv，通用 ACP 需要自定义命令 |
| 配置目录 | 按驱动设置 `CLAUDE_CONFIG_DIR`、`CODEX_HOME`、`DSH_HOME` 或 `PI_CODING_AGENT_DIR` |
| 独立主目录 | Codex 共享原 `CODEX_HOME` 中的会话和配置；独立目录保存自己的 `auth.json`、认证锁与模型缓存 |
| 环境变量 | 实例配置覆盖登录 shell 环境，变量名须合法 |
| 状态 | 显示安装检查与认证状态；驱动上报的套餐和账号信息在详情中展示 |
| 检查间隔 | 修改后按新周期重新安排后台检查。选择「关闭」（`0`）停止定期检查，启动检查、配置变更触发的检查和手动检查仍可用 |

添加流程先选驱动，再填显示名称与 ID、配置运行环境、完成认证。向导从显示名称建议 ID，默认名称沿用驱动 ID，发生冲突时添加数字后缀。支持登录命令的驱动使用内嵌终端。DeepSeek Harness 使用环境变量或 `DSH_HOME` 中的认证配置，通用 ACP 的认证由所选 CLI 管理。

运行环境改变后，Daemon 立即重新探测。空闲对话断开驱动，下一轮通过原会话恢复；运行中的对话等本轮结束后断开。移除自定义实例保留历史对话；重新添加相同实例 ID 后可尝试用原账号与配置恢复。首次升级时，原 `agents.toml` 的自定义驱动、名称、路径和环境变量迁入设置文件。旧设置中的运行选项覆盖 `agents.toml`，原模型偏好和对话 ID 保留。

#### 模型

在选中的提供方下配置新对话的默认模型、推理强度、Claude 快速模式或 Codex 的服务层级。模型列表支持搜索、批量隐藏、置顶、排序与添加自定义型号。隐藏项从对话模型菜单移除，自定义 ID 不能含空白。

模型目录：Claude 从探测阶段已发送的 `initialize` 响应的 `models` 中列出 CLI 别名（`opus`、`fable`、`sonnet`、`haiku`，随最新版本更新），直接使用 CLI 上报的显示名（`Opus 5.5`，品牌由 provider 徽标表达），并附带各模型支持的强度与快速模式；探测失败时回退为不带版本的裸别名。Codex 在探测时调用 `model/list`，获取显示名、支持的强度、默认强度与服务层级。

速度与快速模式是 Agent 级设置，改动对所有对话的下一轮生效。

### 3.3 Chat

| 设置 | 控件 | 存储 | 生效 |
| :--- | :--- | :--- | :--- |
| Default provider | 下拉 | Daemon | 新对话页预选；工作区自己的默认提供方优先；未设置时取第一个可用的 |
| Default permissions | 下拉：逐项审批 / 自动编辑 / 自动审查 / 完全放行 | Daemon | 新对话页预选；`thread.create` 未指定时也用它 |
| Send with | 分段：Enter / ⌘ Enter | 客户端 | 输入框提交键；Enter 模式下 `⇧Enter` 换行，`⌘ Enter` 模式下 `Enter` 换行 |
| Messages while working | 下拉：排队 / 插话 | Daemon | 排队：等这一轮结束再作为新一轮发送；插话：立即作为同一轮的追加输入交给驱动（Claude 写入 stream-json，Codex `turn/steer`）。输入框占位文字随之变化 |

### 3.4 Workspaces

列出所有工作区：名称、路径（单行）、默认提供方 下拉、更多菜单（重命名、在 Finder 中显示、移除）。右上角「Add workspace」打开系统文件夹选择框。移除前总是确认，说明会删除其中的对话、不动磁盘上的文件夹。

「Worktree location」指定新建工作树的存放位置。留空使用 Daemon 数据目录下的 `worktrees/`。自定义位置接受 Daemon 本机绝对路径或以 `~/` 开头的路径，解析符号链接后仍须是文件系统根以外的目录。更改设置会记录旧位置，已创建的工作树继续使用原路径。新 worktree 可默认从远端基准 ref 的最新提交开始，未配置远端时使用本机 ref；创建时对话会显示当前阶段。取消或创建失败后，可以在原对话重试，也可以用本机检出继续；重新连接时会显示 Daemon 保存的进度。新对话默认运行位置在 Chat 页设置。

「Worktrees」按工作区显示默认、当前和历史存放位置里的工作树，列出路径、分支、关联线程、改动数和移除状态。可从 `⌘K` 跳转，列表可在 Finder 中显示路径。手动移除前会确认，Git 会保留分支。原线程保留工作区绑定。下次发送消息或打开终端时，Daemon 会自动恢复可重建的检出；若分支被其他检出占用，线程会显示原因并保留手动恢复入口。

清理规则默认关闭。「Delete now」立即按当前规则执行一次，「Last run」保留清理结果与原因。自动清理在规则变更、归档或删除线程后检查，并定期检查到了保留期限的工作树。清理保护有未合入提交、活动会话、共享线程或本机改动的检出，并在移除前再次检查。选择「已修改的跟踪文件」时允许删除未跟踪文件。孤立目录只报告。

### 3.5 Archived

已归档的对话，按时间倒序：标题、工作区 · 时间、Restore、删除。删除会停掉驱动并删掉对话及其事件、条目、队列与审批，子对话保留并解除父子关系。

### 3.6 Shortcuts

只读：`⌘N` 新对话、`⌘K` 搜索、`⌘,` 设置、`⌘B` 显示或隐藏侧栏、`⌘[` 后退、`⌘]` 前进、`Esc` 关闭；发送与换行随「Send with」变化。

### 3.7 Environment

这台 Mac 的 Daemon：在线状态、版本、PID、运行时长、Restart daemon（结束进程，连接会话自动拉起并补齐）；数据目录、设置文件、数据库、日志（存在时）、Socket，可复制、可在 Finder 中显示；登录 shell 的 `PATH`；「Agent 运行时保持唤醒」：有对话处于运行或等待审批时，Daemon 持有 `caffeinate -i -w <pid>`，全部停下后释放。

### 3.8 About

s1code、Daemon、协议与各提供方的版本；Copy diagnostics 把版本、数据目录与提供方状态复制到剪贴板。

## 4. 输入框里的变化

- 模型菜单：Agent 默认 + 可见模型，选中写入该对话的 `model_id`。
- 推理强度菜单：只在当前模型有可选强度时出现，选中写入该对话的 `effort`；换模型时不被新模型支持的强度回到默认。
- 新对话页同样有模型与强度两个菜单，默认值取自该提供方的模型设置；提供方菜单只列启用的实例。

## 5. 协议与后端

操作在 `crates/s1-protocol/src/ops.rs`，`settings_changed` 事件在 `event.rs`，`Settings` 结构与默认值在 `settings.rs`。语义规则：

- `settings.update` 的 `provider_instance_mutation` 支持 `create`、`upsert`、`patch`、`remove`，以稳定的实例 ID 寻址。客户端分别提交提供方字段补丁和模型字段补丁（`agent_model_patch`），Daemon 按写入顺序合入当前设置。内置实例的 ID 等于驱动名，未覆盖的默认配置由 Daemon 提供。
- 校验失败返回 `invalid_params`（带 `field`）或 `agent_not_found`。
- 设置变化经环境流的 `settings_changed` 广播给所有客户端，环境快照里也带 `settings`。
- 更新参数里的空字符串表示清除：对话的 `model_id`、`effort`，工作区的默认提供方。
- 文件写坏时 Daemon 用默认值启动，并把原文件另存为 `settings.json.invalid`。
- `provider.refresh` 检查指定实例。`provider.login` 用实例的环境打开认证终端，输出、输入和关闭走终端流。

```json
{ "defaults": { "agent_id": "codex", "follow_up": "steer" },
  "provider_instances": {"claude": {"driver": "claude", "config": {"launch_args": "--fallback-model sonnet"}}} }
```

## 6. 组件

设置页面在 `app/src/features/settings/`，设置行与卡片在 `app/src/ui/Setting.tsx`，确认弹窗在 `app/src/features/shell/confirm.tsx`。

## 7. 测试

Daemon 侧走真实 server 的集成测试在 `crates/s1-daemon/tests/settings.rs`，前端无头用例在 `app/App.test.tsx`；截图用 `scripts/shots.sh settings`（见 [DEVELOPMENT.md](./DEVELOPMENT.md) §6.4）。

清理只移除能验证由 s1code 创建的工作树。附加已有工作树不会取得清理权限。即使 Git 忽略了目录，里面的嵌套仓库也会阻止移除。

移除和缓存清理只保留正在操作的检出目录。同一客户端连接里的其他工作树和项目根目录仍能接收消息并开始新轮次。在移除期间发给同一工作树的消息会留在队列里，恢复工作树后继续。 移除中断时，管理列表保留该工作树并提供重试。重试会重新检查本机文件和分支，分支留在仓库中。工作树登记和分支增删改名按 Git 共享目录串行。


构建缓存可按工作树或工作区清理，也可启用按空闲天数清理的规则。规则默认关闭。只处理 s1code 创建且空闲的工作树，并要求 Git 忽略整个目录、索引内没有该目录的文件。所有扫描都不跟随符号链接，包含嵌套仓库的目录保留。

固定名单为 `target`、`node_modules`、`.next`、`.nuxt`、`.svelte-kit`、`dist`、`build`、`out`、`.turbo`、`.parcel-cache`、`.gradle`、`.build`、`DerivedData`、`__pycache__`、`.pytest_cache`。
