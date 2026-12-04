# T3 检查点服务对照（M5）

取证日期 2026-12-04，基于 `pingdotgg/t3code` 提交 `89ba0007`（2026-12-01，路线图约定的对照版本）。只读源码，没有运行 T3。路径相对 T3 仓库根，`S` 表示 `apps/server/src`，`C` 表示 `packages/contracts/src`，`W` 表示 `apps/web/src`。

本文记录 T3 的数据契约、流程和边界情况，以及 s1code 各条目应该怎么对照实现。凡是与路线图 r3 写法不一致的地方，都集中列在第 9 节，需要开发者拍板。

## 1. 结论速览

- **一个线程一条检查点序列。** 每条线程有一个根作用域（scope）。序号 0 是第一轮之前的基线，序号 N 是第 N 轮结束后的状态。每个序号对应一个隐藏 ref，ref 指向一个 commit，commit 里是整个工作区的完整快照树。
- **按轮 diff 就是比较两个 ref 的树。** 第 N 轮的 diff 是 `N-1` 对 `N`；全线程 diff 是 `0` 对 `N`。provider 上报什么都不影响结果。
- **回退是把整个检出目录恢复到某个序号。** 不存在「只撤销中间某一轮」，也没有 Restore/重做。界面入口是用户消息上的「回到这条消息之前」：对话回滚到这一轮之前，用户的提示词放回输入框，并可选「同时回退文件」。
- **文件回退只允许在隔离的 worktree 里进行。** 没有 worktree 的本地线程，或与其他线程、侧聊共用检出目录的线程，服务端直接拒绝文件回退，只能回滚对话。
- **捕获不碰用户的暂存区。** 用临时 `GIT_INDEX_FILE` 加 `write-tree`/`commit-tree`/`update-ref` 写 commit，不跑 hooks，不改 `HEAD`、分支和 stash。

## 2. T3 分层与文件

| 层 | 文件 | 职责 |
| :--- | :--- | :--- |
| Git 进程出口 | `S/vcs/VcsProcess.ts` | 检查点、清理与工作区类调用的 git 进程出口（`GitVcsDriverCore.ts:1442` 另有一条自己的启动路径，共用同一组环境函数）：并发上限 8、默认超时 30 秒、输出上限 1 MB 加截断标记 `\n\n[truncated]`、清掉继承来的 `GIT_DIR` 等仓库选择变量、注入 `safe.bareRepository=explicit`、`gc.auto=0`、`maintenance.auto=false`，以及索引锁冲突时的固定文案 `GIT_INDEX_LOCKED_DETAIL` |
| Git 检查点原语 | `S/vcs/GitVcsDriver.ts:1005-2700` | `captureCheckpoint`、`resolveCleanHead`、`captureHeadCheckpoint`、`hasCheckpointRef`、`copyCheckpointRef`、`restoreCheckpoint`、`diffCheckpoints`、`listAuthoredPaths`、`deleteCheckpointRefs`，接口见 `S/vcs/VcsDriver.ts` 的 `VcsCheckpointOps` |
| 捕获索引缓存 | `S/vcs/checkpointCaptureIndex.ts` | 每个 ref 保留一份临时索引，下次捕获复用 stat 缓存。属于性能优化 |
| 存储门面 | `S/checkpointing/CheckpointStore.ts` | 在 VCS 驱动外包一层，接口与驱动一一对应 |
| numstat 解析 | `S/checkpointing/Diffs.ts` | `parseTurnDiffFilesFromNumstat`，`-z` 格式，支持重命名的三段记录 |
| 编排服务 | `S/orchestration-v2/CheckpointService.ts` | ref 命名、作用域、基线、捕获、恢复、清理；按 `cwd` 加锁 |
| 捕获时机 | `S/orchestration-v2/CheckpointCaptureService.ts` | 在一轮结束（settled）后执行，至少一次语义，可幂等重试 |
| diff 查询 | `S/checkpointing/CheckpointDiffQuery.ts` | `getTurnDiff`、`getFullThreadDiff` |
| 回退 | `S/orchestration-v2/CheckpointRollbackService.ts`、`CheckpointRestoreSafety.ts` | 对话回滚加可选文件恢复、隔离检查 |
| 清理 | `S/storageCleanup.ts:2090-2175` | 按删除标记清理对应 ref |
| 契约 | `C/checkpointDiff.ts`、`C/orchestrationV2.ts:1142-1745` | 作用域、检查点记录、diff 输入输出、回退命令 |
| 界面 | `W/components/DiffPanel.tsx`、`W/components/chat/useTimelineRewind.ts`、`W/components/chat/ChatOverlayHosts.tsx:199-300` | 差异面板选轮、回退确认框 |

## 3. 数据模型

**ref 命名**（`S/orchestration-v2/CheckpointService.ts:37,287-299`）：`refs/t3/orchestration-v2/checkpoints/<base64url(sha256(scopeId)前 32 位十六进制)>/ordinal/<n>`。全部放在同一个命名空间下，删除时可以按前缀批量处理。旧版命名 `refs/t3/checkpoints/<thread>/turn/<n>` 只为兼容清理而保留。

**作用域** `OrchestrationV2CheckpointScope`（`C/orchestrationV2.ts:1142`）：字段包括 `id`、`threadId`、`runId`、`nodeId`、`parentScopeId`、`kind`（`root_run`、`subagent`、`tool`、`provider_thread`、`manual`）和 `cwd`。多仓库项目还会再派生出 repository scope。s1code 一个工作区只对应一个根目录，只需要根作用域。

**检查点记录** `OrchestrationV2Checkpoint`（`C/orchestrationV2.ts:1691`）：

| 字段 | 含义 |
| :--- | :--- |
| `ordinalWithinScope` | 序号，0 是基线 |
| `appRunOrdinal` | 对应第几轮（turn count），基线为 `null` |
| `ref` | 上面的隐藏 ref |
| `status` | `ready`、`missing`（不是 git 仓库，或没能捕获）、`error`、`stale` |
| `files` | `{ path, kind, additions, deletions }` 列表，来自 numstat；线上只传前缀时附 `filesTotal: { count, additions, deletions }` |
| `parentCheckpointId`、`capturedAt` | 链接与时间 |

**快照 commit 的结构**（`S/vcs/GitVcsDriver.ts:1983-2005`）：tree 是整个工作区（遵守 `.gitignore`，未跟踪但不被忽略的文件也会收进去）。第一父是当时的 `HEAD`，方便判断两次检查点之间 `HEAD` 怎么动过。只有发生过分支切换时才有第二父。message 是 `t3 checkpoint ref=<ref>`，作者和提交者固定为 `T3 Code <t3code@users.noreply.github.com>`。

## 4. 捕获流程

1. **轮次开始，补基线**（`CheckpointService.ts` `captureScopeBaseline`）：如果序号 `N-1` 的 ref 已存在（通常就是上一轮结束时的快照），直接跳过。只有第一轮或缺失时才捕获，而且限时 `BASELINE_CAPTURE_BUDGET = 5 秒`；同一目录连续超时两次后就不再尝试基线。所以两轮之间用户手动改的文件，会算进下一轮的 diff。
2. **轮次结束，捕获序号 N**（`CheckpointCaptureService.ts`）：一轮 settled（`completed`、`interrupted`、`cancelled`）之后执行，`previousCheckpointRef = N-1`，返回 `VcsCheckpointRange`（`from`、`to`、`unchanged` 等），然后用 numstat 生成 `files` 并写入检查点记录。已经有检查点的 run 直接跳过，所以重试不会写重复数据。已回滚的 run 也跳过。
3. **并发**：同一个 `cwd` 共用一把 `KeyedLock`，捕获、基线和恢复互斥。等锁期间如果前一次捕获已经超时，就直接跳过，避免排队一起超时。
4. **非 git 工作区**：`probeRepository` 返回 `missing`，记录照样写入但状态是 `missing`、文件列表为空。仓库探测本身失败时记为 `error`，不会当成「不是仓库」。
5. **干净目录快路径**：`resolveCleanHead` 只跑一次 `git status --porcelain=v2`；没有任何改动时直接用 `HEAD^{tree}` 生成快照，不需要暂存（`captureHeadCheckpoint`）。

### 4.1 Git 捕获算法

先列 MVP 必须保留的骨架（`GitVcsDriver.ts:1263-2160`）：

1. 一次 `rev-parse --path-format=absolute --git-common-dir --git-path index --show-toplevel --show-prefix --verify --quiet HEAD`，拿到公共目录、用户索引路径、顶层目录、前缀和 `HEAD`。没有 `HEAD`（仓库还没有提交）也要能工作。
2. 在 git 公共目录下建临时索引 `t3-checkpoint-index-<uuid>`，结束时一定删掉（连同 `.lock`）。
3. **用用户的索引做种子**：先复制用户索引，再 `read-tree --reset HEAD`，最后恢复复制前的 mtime（保住 git 的 racy 判定）。这样未改动的文件保留 stat 缓存、不用重新哈希，开销只和改动文件数成正比。这就是路线图「风险」里写的临时索引种子。复用失败时退回到全新的 `read-tree HEAD`。
4. 设置 `GIT_INDEX_FILE=<临时索引>`，跑 `git add -A -- . <排除项>`。用 `-c core.safecrlf=false`，避免 CRLF 规则拒收文件；遇到无法暂存的嵌入仓库时，排除没有提交的嵌套仓库后带 `--ignore-errors` 重试。
5. `write-tree` 得到 tree。`commit-tree <tree> -p HEAD -m 't3 checkpoint ref=...'` 写 commit，通过环境变量设置固定身份。`commit-tree` 不会触发 hooks。
6. `update-ref <ref> <commit>` 发布。最后才更新 ref，保证中途失败不会留下指向半成品的 ref。
7. 返回范围 `{ from: previous.commit, to, unchanged: tree == previous.tree, ... }`。

以下是 T3 后来补上的加固，s1code 第一版可以先不做，但要在代码与测试里留出位置：

| 加固项 | T3 位置 | 解决的问题 |
| :--- | :--- | :--- |
| 私有对象目录与隔离发布 | `GitVcsDriver.ts:1330-1450,2006-2108` | git-lfs 清理过滤器被杀时残留临时文件、并发写对象 |
| `core.fsync` 持久化写 | `GitVcsDriver.ts:1141-1153` | macOS 崩溃后留下空 ref |
| 捕获索引缓存 | `checkpointCaptureIndex.ts` | 大仓库连续捕获的速度 |
| 稀疏检出、`assume-unchanged`、`skip-worktree` | `GitVcsDriver.ts:1240-1290,1520-1660` | 状态命令看不见这些标记位下的改动 |
| 分支切换的轮起点重放（`HEAD` reflog 标记） | `GitVcsDriver.ts:1171-1215,1852-1980` | 本轮切换分支时，被换掉的文件不算本轮写的 |
| `listAuthoredPaths`（排除 pull/rebase 带进来的文件） | `GitVcsDriver.ts:2560+`、`CheckpointDiffQuery.ts:135-150` | 拉取上游后 diff 被别人的改动淹没 |
| 子模块递归捕获与恢复 | `GitVcsDriver.ts:2140-2160,2470-2495` | 子模块里的改动 |
| 嵌套仓库作用域、`excludePaths` | `CheckpointService.ts:128-170` | 多仓库项目 |

## 5. diff 查询

- **输入**（`C/checkpointDiff.ts`）：`OrchestrationGetTurnDiffInput { threadId, fromTurnCount, toTurnCount, ignoreWhitespace? }`，要求 `fromTurnCount <= toTurnCount`；`OrchestrationGetFullThreadDiffInput { threadId, toTurnCount, ignoreWhitespace? }`。
- **输出** `ThreadTurnDiff { threadId, fromTurnCount, toTurnCount, diff, repositories? }`，其中 `diff` 是统一 patch 文本。超过上限时截断，并以 `CHECKPOINT_DIFF_TRUNCATED_MARKER = "\n\n[truncated]"` 结尾。上限是 `CHECKPOINT_DIFF_MAX_OUTPUT_BYTES = 10_000_000`。
- **`ignoreWhitespace` 默认为 `true`**（`CheckpointDiffQuery.ts:257`）。
- **git 参数**（`GitVcsDriver.ts:2496-2560`）：`-c diff.relative=false -c diff.suppressBlankEmpty=false diff --patch --no-color --no-ext-diff --no-textconv --submodule=short [--ignore-all-space] <from>^{commit} <to>^{commit}`。路径用 `:(top,literal)` 前缀，因为工作区可能是子目录。
- **错误**（`S/checkpointing/Errors.ts`）：`CheckpointTurnRangeUnavailableError`（请求的轮次超出现有轮次）、`CheckpointRefUnavailableError { checkpoint: "from" | "to" }`、`CheckpointThreadNotFoundError`、`CheckpointWorkspacePathMissingError`。
- **界面**（`W/components/DiffPanel.tsx:415-457`）：选中某一轮就请求 `fromTurnCount = max(0, n-1)`、`toTurnCount = n`；按 `turn:<runId>` 缓存。差异面板里分支、提交范围和按轮范围是并列的选项。

## 6. 回退语义

**命令**（`C/orchestrationV2.ts:3877`）：`checkpoint.rollback { commandId, threadId, scopeId, checkpointId, restoreFiles? }`。界面传入的目标检查点是「这条用户消息之前」，也就是第 `turnCount - 1` 轮的检查点（`W/session-logic` 的 `findRevertCheckpoint`）。

**执行**（`CheckpointRollbackService.ts`）：

1. 校验目标检查点，以及当前 provider 是否支持对话回滚（能力位 `providerCanRollbackConversation`）。Claude 用 SDK 的 `resumeSessionAt` 把会话头钉到目标消息（`S/orchestration-v2/Adapters/ClaudeAdapterV2.ts:3311-3370,16264`）；Codex 用原生线程回滚加上轮数（`CodexAdapterV2.ts:1239-1257`）。
2. `restoreFiles` 为真时先做隔离检查，再调用 `CheckpointService.restore`。恢复前对每个目录先快照一次；任何一步失败，就把已经恢复的目录放回原样，保证「全部恢复或全部不动」。
3. 目标之后的 run 标记为 `rolled_back`，它们的检查点 ref 作废（序号会被复用）。

**Git 恢复步骤**（`GitVcsDriver.ts:2273-2495`）：`git restore --source <commit> --worktree --staged -- .`，接着 `git clean -fd -- .`（最多 4 遍，因为删掉一个新加的 `.gitignore` 会暴露它原先隐藏的文件），最后 `git reset --quiet -- .` 把用户的暂存区放回 `HEAD`。被中断时也会执行 reset 收尾。仓库里一个已跟踪文件都没有时跳过 restore。

**隔离规则**（`CheckpointRestoreSafety.ts:19-140`）：线程没有 `worktreePath` 就视为共享，拒绝文件恢复。有 worktree 时，还要检查同一个 worktree 上的其他线程：只回答过问题的空闲侧聊可以忽略，已完成的应用侧子任务可以忽略，其余都算共享。被拒时的文案常量是 `SHARED_WORKSPACE_RESTORE_MESSAGE`：`File restore requires an isolated worktree. This workspace may contain changes from another thread or a side chat. Rewind the conversation without restoring files instead, or delete side chats you no longer need.`

**失败码** `CheckpointRollbackExecutionError.reason`：`rollback-target-invalid`、`active-provider-changed`、`provider-turn-unavailable`、`unexpected-failure`、`shared-workspace`。给客户端的文案只有两种：索引被锁时显示 `GIT_INDEX_LOCKED_DETAIL`，其余一律显示 `ROLLBACK_FAILED_MESSAGE`，不把内部 id 或 git 原始输出暴露给用户。

**界面文案**（`W/components/chat/ChatOverlayHosts.tsx:255-291`、`W/components/chat/useTimelineRewind.ts`）：

- 确认框正文：`Rewind chat to before this message. Your prompt and attachments return to the composer. “Revert files too” also undoes your own edits.`
- 按钮：`Revert files too`、`Revert and keep changes`；不满足隔离条件时不提供 `Revert files too`。
- 前置拒绝：`This provider does not support reverting conversation history. Start a new thread instead.`、`Interrupt the current turn before reverting checkpoints.`、`Reconnect {environment} before reverting checkpoints.`
- 进行中：`Rewinding conversation`。

## 7. 清理

`S/storageCleanup.ts:2090-2175`：根据线程的删除标记推出要清理的 ref 前缀，而不是看本库里有没有这个线程，因为另一个 T3 数据目录可能在同一个仓库里拥有自己的 ref。前缀不超过 64 个时逐个 `for-each-ref`，否则一次列出整个命名空间。worktree 已被删除也照样清理，因为 ref 存在公共仓库里。

## 8. 单一 git 出口（对应 M5.1）

T3 其实有两条 git 进程启动路径：`VcsProcess.run`（检查点、存储清理、工作区类调用）和 `GitVcsDriverCore.ts:1395-1590` 里的 `execute`（分支、提交、推送、worktree）。两者共用 `VcsProcess.ts` 导出的环境函数（`unsetInheritedRepositoryEnv`、`serverGitConfigEnv`、`gitConfigEnv`），但没有 lint 强制，`project/worktreeContainer.ts:60` 就绕开了两者。s1code 的 M5.1 用 lint 强制单一出口，比 T3 更严，是有意加强，PR 里要写明。s1code 的 `git.rs` 已有 `Git::command` 统一设置 `GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`LC_ALL=C`。对照 T3 还缺：

- 清掉继承来的 `GIT_DIR`、`GIT_WORK_TREE`、`GIT_COMMON_DIR`、`GIT_INDEX_FILE`、`GIT_OBJECT_DIRECTORY`、`GIT_ALTERNATE_OBJECT_DIRECTORIES`。Daemon 从 git hook 或 Agent 子进程里启动时会继承这些变量；检查点要自己设置 `GIT_INDEX_FILE`，必须先清干净。
- 用 `GIT_CONFIG_COUNT` 环境变量注入 `safe.bareRepository=explicit`、`gc.auto=0`、`maintenance.auto=false`，不改用户配置、不改参数。
- 超时、输出上限加截断标记、全局并发上限（8），以及类型化的失败：区分退出码非零、超时、git 不存在。
- 允许调用方传入额外环境变量（检查点要用 `GIT_INDEX_FILE` 和身份变量）、stdin 以及「允许非零退出」。

`crates/s1-daemon/src/mcp/worktree.rs:17` 是目前唯一绕开 `git.rs` 的地方。

## 9. 与路线图 r3 的差异与决定

| # | 路线图 r3 写法 | T3 做法 | 影响 |
| :--- | :--- | :--- | :--- |
| D1 | M5.5「回退某轮改动，仅限该轮动过的文件；文件此后又被修改则返回类型化冲突……支持 Restore」 | 没有单轮撤销，也没有 Restore。回退等于把整个检出目录恢复到目标轮之前，后面所有轮的改动一起撤掉，并与对话回滚绑定 | r3 的单轮反向补丁、冲突检测和 Restore 都是 s1code 自己设计的，T3 没有验证过 |
| D2 | 决策 3：只做代码侧回退，对话回溯与 provider 回滚放到窗口之后 | 回退的主体是对话回滚，文件恢复只是可选项（`restoreFiles`）。T3 没有「只回退文件、保留对话」的入口 | 只回退文件会让 Agent 的上下文里还记着已被撤销的改动 |
| D3 | 「同一检出目录有另一运行中线程时禁止回退」 | 只有隔离 worktree 才允许文件恢复；本地线程一律拒绝 | M6 之前多数线程跑在项目根目录，按 T3 规则在 G1 时点不能回退文件 |
| D4 | 「轮次开始与结束时捕获」 | 基线只在缺失时补，平时直接复用上一轮结束的快照；两轮之间用户手改的文件算进下一轮 | 照 T3，捕获次数减半 |
| D5 | 变更面板三种范围：本轮、未提交、分支 | 按轮、全线程、分支、提交并列；按轮请求的 `ignoreWhitespace` 默认为真 | 小差异，照 T3 即可 |

开发者 2026-12-04 决定：D1 到 D3 完全照 T3，D4、D5 也照 T3。落地前先 fork 路线图修订，内容如下：

- M5.5 改为「回到这条消息之前」。对话回滚覆盖 Claude（`resumeSessionAt`）、Codex（线程回滚）和 Fake；agy 与通用 ACP 按能力位隐藏。文件恢复只在隔离 worktree 中提供，文案和失败码照搬第 6 节。
- 删除 r3 自创的单轮反向补丁、冲突码和 Restore。
- G1 的「回退」改由 worktree 线程验收：委派时选 `isolation: worktree` 的子线程现在就有独立 worktree；M6 落地后根线程也能有。也可以把 M6.1 的运行位置选择提前到 G1 之前。

## 10. 各条目对照实现路径

| 条目 | 对照 T3 | s1code 落点 |
| :--- | :--- | :--- |
| M5.1 抽出 git 模块与出口关口 | `S/vcs/VcsProcess.ts` | 把 `git.rs` 的 `Git::command` 升级为唯一出口（第 8 节列出的缺项），`mcp/worktree.rs` 改为调用它；lint 禁止 `git.rs` 之外出现 `Command::new("git")` |
| M5.H1 Fake `/checkpoint` 场景 | `S/vcs/GitVcsDriver.test.ts`、`S/checkpointing/CheckpointStore.test.ts` | Fake 连续写几轮文件（新增、修改、删除、未跟踪、`.gitignore` 里的文件），为按轮 diff、全线程 diff 和回退提供 fixture |
| M5.3 检查点存储 | 第 3、4 节 | Daemon 新增 `checkpoint` 模块：ref 命名 `refs/s1/checkpoints/<thread>/ordinal/<n>`；捕获骨架为第 4.1 节第 1 到 7 步；按 `cwd` 加锁；在 `runtime.rs` `start_turn` 中补基线（缺失时才补，5 秒预算），在 `finish_turn` 之后异步捕获，完成后推送检查点事件；数据库新增 `checkpoints` 表，字段照 `OrchestrationV2Checkpoint` 精简；`status` 用 `ready`、`missing`、`error` 三值 |
| M5.4 按轮与全线程 diff | 第 5 节 | 在 `DiffScope` 中新增按轮范围，参数为 `from_turn`、`to_turn`；`ignore_whitespace` 默认为真；输出沿用现有 `GitDiff`，截断标记照 T3；差异面板的「本轮」改用它，替换现在从对话 hunk 拼接的做法；轮末文件卡片使用检查点的 `files` |
| M5.5 回到这条消息之前 | 第 6 节 | 新增协议操作 `checkpoint.rollback { thread_id, checkpoint, restore_files }`；Claude 驱动接 `resumeSessionAt`、Codex 驱动接线程回滚、Fake 接回滚场景，能力位 `can_rollback_conversation`；Git 恢复三步照搬；隔离检查、失败码与确认框文案照搬；提示词放回输入框 |
| M5.8 保留策略 | 第 7 节 | 删除线程时按前缀删除对应 ref；回退作废的序号要在复用前删除 |

**测试对照**（行为照 T3 的用例，测试名改为 Rust 风格）：

- 捕获不改用户索引，文件路径与范围正确：`CheckpointStore.test.ts` 「preserves file paths and turn ranges without changing the user index」
- 只有完全没有改动时才算干净：「reads a folder as clean only when nothing in it differs from HEAD」
- 超大 diff 截断，但文件统计仍然完整：「counts changes whose full patch exceeds the output limit」
- 恢复不碰工作区之外的路径：`GitVcsDriver.test.ts` 「restores empty checkpoints without changing paths outside the workspace」
- 首次提交之前也能恢复，并且不暂存文件：「restores a checkpoint before the first commit without staging its files」
- 复制 ref 时不产生新 commit：「copies a checkpoint under another name without making a commit」
- 读取不了对象时报错，ref 不存在时返回不存在：「GitVcsDriver fails a checkpoint ref lookup when git cannot read its object」「reads an absent checkpoint ref as absent despite a Git warning」
- 捕获期间的 racy 编辑被保留：「checkpoint capture preserves racy edits made after resetting the index」
- 捕获过程中途被中断时，删除私有索引：「checkpoint recovery preserves interruption and removes the private index」

## 11. 不照搬

- `CheckpointRollbackService` 中多仓库、任务目录（`taskFolder`）和 repository scope 相关的部分：s1code 一个工作区只有一个根目录。
- 捕获指标、OpenTelemetry span、Windows 长路径与 `MAX_PATH` 处理。
- 第 4.1 节加固表中的各项，第一版先不做；等遇到真实问题时，再按 T3 的实现逐项补上。
