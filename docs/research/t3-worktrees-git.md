# M6 研究报告：照 T3 实现 worktree 生命周期、根目录、提交与推送

> 范围：s1code 路线图 M6（第 5–7 周，关卡 G2「每条线程一个 worktree，在 s1code 里完成提交与推送」）的 M6.H1、M6.1–M6.9，外加 M5.1「单一 git 出口关口」。
> T3 源码基准：commit `89ba0007`，下文 T3 路径相对仓库根（`apps/server/src/...`、`packages/...`、`apps/web/src/...`）。s1code 路径相对 worktree 根。
> 标注：**[已核实]** 表示读过源码；**[推断]** 表示根据上下文推导、未逐行验证。未加标注的结论均已核实。

---

## 0. 先说结论（最重要的四条偏差）

1. **T3 没有「单一 git 出口」，也没有 lint 强制。** T3 有两条 spawn 路径：`GitVcsDriverCore.ts` 内部的 `execute`（约 :1395–:1590，自带 8/2 信号量、环境加固、hook 限制、trace2）和 `vcs/VcsProcess.ts` 的 `VcsProcess.run`（:403，给 `storageCleanup.ts`、`workspace/*` 等用）。两者共享的是 `VcsProcess.ts` 导出的**环境策略函数**（`unsetInheritedRepositoryEnv`、`serverGitConfigEnv`、`gitConfigEnv`），不是同一个函数。`project/worktreeContainer.ts:60` 甚至直接用 `ProcessRunner` 加这些环境函数。`oxlint-plugin-t3code/rules/` 里没有限制 git spawn 的规则。s1code M5.1 的「模块外无 `git` 调用；lint 强制」比 T3 更严，是**有意加强**，应在 PR 里写明「T3 靠约定，s1code 靠 lint」。
2. **T3 的临时分支是在「开线程时」改名，不是「首次提交时」。** `ThreadLaunchService.ts:722-757` 为 worktree 线程生成 `t3/<8hex>`，同时 fork 一个 LLM 调用按首条消息生成语义分支名（`BRANCH_NAME_TIMEOUT = "20 seconds"`，:77），worktree 建好后 `git.renameBranch`（:1024）。提交时只有「在默认分支上」才走 `featureBranch`（`GitManager.ts:4371 runFeatureBranchStep`）。M6.9 的 detail「首次提交时照 T3 的 `temporary_branch` 规则命名」与 T3 不符，**建议改写 M6.9 为「首条消息后改名」**（需开发者确认，走 `roadmap fork`）。
3. **T3 的本机检出 ↔ worktree 移交不搬运未提交改动。** 唯一的同机移交是 MCP 工具 `t3_worktree_handoff`（`mcp/toolkits/worktree/tools.ts:28`，单向本机 → worktree，从 base ref 新建分支），`WorktreeMcpService.ts` 里没有 stash/搬运逻辑；UI 上只允许「首条消息发出前」切换运行位置（`ChatView.tsx:2399 canOverrideServerThreadEnvMode`）。`threadHandoff.*` RPC（`packages/contracts/src/rpc.ts:623-626`）是**跨机器**移交，不是这个。M6 Fake 验收里「移交往返后未提交改动完整保留」是 s1code 自创需求，T3 没有可抄的实现，见 §M6.5。
4. **T3 没有「Worktrees 列表 + 手动移除按钮」的设置页。** 有的是：存放位置输入框、清理规则（默认关）、「Delete now」按钮触发一次 sweep、以及「Last run」报告（每项 `removed/kept/failed` + 理由 + 机器/项目/目录/线程）。M6.6 的列表最接近 T3 的清理报告，见 §M6.6。

---

## M5.1 / 横切：git 出口关口

### T3 合约与做法
- `apps/server/src/vcs/VcsProcess.ts`
  - `VcsProcessInput`（:28）：`operation`（诊断标签）、`command`、`args`、`cwd`、`stdin`、`env`、`allowNonZeroExit`、`timeoutMs`、`maxOutputBytes`、`outputMode`、`classifyFailure`、`concurrency`。
  - 常量（:64-70）：`DEFAULT_TIMEOUT_MS = 30_000`、`DEFAULT_MAX_OUTPUT_BYTES = 1_000_000`、`OUTPUT_TRUNCATED_MARKER = "\n\n[truncated]"`、`VCS_PROCESS_CONCURRENCY = 8`、非 git 进程上限为一半。
  - `GIT_INDEX_LOCKED_DETAIL`（:78）：`"Git's index is locked. Wait for other Git operations to finish, then try again."`，匹配 `fatal: unable to create '.../index.lock': File exists` 时替换错误文案。
  - `SERVER_GIT_CONFIG`（:145）：经 `GIT_CONFIG_COUNT/KEY_n/VALUE_n` 环境变量追加 `safe.bareRepository=explicit`、`maintenance.auto=false`、`gc.auto=0`，**不改 argv、不改用户配置**（:109 `gitConfigEnv` 的注释）。
  - `REPOSITORY_SELECTORS`（:159）：spawn git 前清掉继承来的 `GIT_DIR`、`GIT_WORK_TREE`、`GIT_COMMON_DIR`、`GIT_INDEX_FILE`、`GIT_OBJECT_DIRECTORY`、`GIT_ALTERNATE_OBJECT_DIRECTORIES`（防止 Daemon 被 git hook 拉起时继承 `GIT_DIR`）。
  - git 进程固定 `LANGUAGE=C`（因为失败分类靠英文 stderr）。
  - `classifyNonZeroExit`（:182）：`authentication` / `rate-limited` / `command-failed`；`isTransientGitExit`（:214）只对检查点捕获重试 2 次（75 ms 间隔）。
- `apps/server/src/vcs/GitVcsDriverCore.ts`
  - 信号量 `gitProcesses = 8`、`backgroundGitProcesses = 2`（:82-83），超过默认超时的长命令（`worktree add`、`push`，`timeoutMs: null`）不占信号量（:1568-1576）。
  - `writesSharedConfig` 命令按 `gitCommonDir` 加互斥锁（:1550-1556，防并发 `worktree add` 抢 `config.lock`；测试 `creates parallel worktrees in one repository without racing on its config`，`GitVcsDriverCore.test.ts:8056`）。
  - 状态轮询类命令加 `GIT_OPTIONAL_LOCKS=0`（:1414）；后台 fetch 用 `STATUS_UPSTREAM_REFRESH_ENV`（:153-159）：`GCM_INTERACTIVE=never`、`GIT_ASKPASS=""`、`GIT_TERMINAL_PROMPT=0`、`SSH_ASKPASS=""`、`SSH_ASKPASS_REQUIRE=never`。
  - 失败原因分类 `GIT_FAILURE_REASON_PATTERNS`（:522-556），**只读 `fatal:`/`error:`/`!` 开头的诊断行**，排除 `remote:` 行（hook 输出可伪造）；stderr 本身不进错误（可能含 URL 凭证）。

### s1code 现状
- 两个 spawn 点：`crates/s1-daemon/src/git.rs:88`（`Git::command`，`-c core.quotepath=false`、`GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`LC_ALL=C`、stderr 丢弃）与 `crates/s1-daemon/src/mcp/worktree.rs:17`（`git()`，`GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`、`GIT_ASKPASS=""`，stderr 原样塞进 `GitError::Failed`）。两套环境不一致。
- 另有 `crates/s1-provider/src/fake/sandbox.rs:19`（Fake 测试辅助）、`xtask/src/eval/mod.rs:240`、`xtask/src/dev_commands.rs:156`，不属于 Daemon。

### 建议路径（D、xtask）
1. 新建 `crates/s1-daemon/src/git/` 模块（把 `git.rs` 变成 `git/mod.rs`，`mcp/worktree.rs` 的底层函数并入 `git/worktree.rs`），唯一 spawn 函数形如 `GitCmd::new(op: &'static str, cwd).args(..).timeout(..).max_output(..).run().await -> Result<GitOutput, GitError>`。
2. 照抄 T3 的环境策略：清 `REPOSITORY_SELECTORS`、`LANGUAGE=C`（不要用 `LC_ALL=C`：T3 注释说明 `LANGUAGE` 不影响 hook 继承的 `LC_CTYPE`）、`GIT_CONFIG_COUNT` 追加三项服务端配置、交互凭证全关。
3. `GitError` 用 `thiserror` 枚举，带 `reason: Option<GitFailureReason>`（照抄 13 个值，见 §M6.8）；stderr 只用于分类，不进错误与日志。
4. 并发：`tokio::sync::Semaphore` 8 个 permit；`push`/`worktree add` 无超时且不占 permit；`writes_shared_config` 按 common dir 互斥。
5. lint：在 `cargo xtask lint` 里新增检查——`crates/s1-daemon/src` 中除 `git/` 外出现 `Command::new("git")` 或 `"git"` 作为程序名即失败。偏离 T3 的理由写进 PR：T3 因多入口出现过绕开策略的调用（`worktreeContainer.ts`）。

---

## M6.H1 沙盒双 worktree 与自定义根目录断言

### T3 对照
T3 没有 Fake 沙盒，对应的是真实仓库测试：`GitVcsDriverCore.test.ts:8478 creates worktrees under the configured worktrees directory`、`:8562 keeps generated worktree folders short without changing long branch names`、`:8056 creates parallel worktrees in one repository without racing on its config`；`review/ReviewService.test.ts:132 allows previous custom worktree locations but never a filesystem root`。

### s1code 现状
- `crates/s1-daemon/tests/fake_live.rs:501 fake_worktree_writes_in_two_separate_managed_checkouts`：已断言两个子线程各自落在 `daemon/worktrees` 下并写入不同内容（`/edit alpha`/`beta`，`crates/s1-provider/src/fake/sandbox.rs:260`）。
- `sandbox_repo`（`sandbox.rs` 约 :90-115）通过 `--git-common-dir` 回溯到 `repo/`，因此 worktree 内也能识别沙盒。

### 缺口与建议（s1-provider、D 测试）
- 增加一条测试：设置 `worktreesDirectory` 为临时自定义目录 → 新 worktree 落在新目录；旧 worktree 仍可 `/edit`；`previousWorktreesDirectories` 含旧值；清理列表同时列出两处。
- 增加：受管目录外路径的删除被拒；脏 worktree 删除被拒（依赖 M6.6 的操作）。
- 「准备 worktree 期间强杀 Daemon」：T3 用 `git worktree add --lock --reason t3-create-<uuid>`（`GitVcsDriverCore.ts:6720` 附近）加 `onWorktreeClaimed` 回调确定所有权；失败时 `releaseWorktreeRegistration`。s1code 可照抄 `--lock --reason s1code-create-<uuid>`：重启时扫描 `git worktree list --porcelain` 里 reason 以 `s1code-create-` 开头的条目，未被线程记录认领的就解锁并移除，已认领的解锁。这条是验收「要么可用要么标记失败」的最小实现。

---

## M6.1 工作区策略抽进 engine

### T3 合约（逐字）
`packages/contracts/src/orchestrationV2.ts:839`：
```text
OrchestrationV2ThreadLaunchWorkspaceStrategy = Union([
  { type: "root", branch?: GitRefName },
  { type: "existing_worktree", worktreePath: TrimmedNonEmptyString, branch?: GitRefName },
  { type: "worktree", baseRef: GitRefName, branch?: GitRefName,
    startFromOrigin?: boolean, repositories?: Array<{ path }> },
])
```
UI 与 MCP、定时任务（`scheduledTask.ts:257`）共用这一个类型，统一走 `orchestration-v2/ThreadLaunchService.ts`。

### T3 流程（`ThreadLaunchService.ts`）
1. 预检（约 :490-545）：base 是否解析（`startFromOrigin` 时先问远端，远端删了分支就别信本地名）；显式分支已存在 → `ThreadLaunchBranchExistsError`；与已有分支形成父子命名冲突 → `ThreadLaunchBranchConflictError`；**临时分支名不预检**（注释「Provisioning flattens temporary names that collide」）。
2. 分支（:722-741）：未指定分支的 worktree 线程用 `buildTemporaryWorktreeBranchName`；`branchNamingMode === "static"` 时套前缀。
3. 并行（:744-757）：首条消息存在时立即 fork LLM 生成分支名，与 fetch、checkout 重叠。
4. fetch base（:779-805）：`resolveWorktreeBaseRemote` + `fetchWorktreeBaseCommit`，成功则以远端 commit 为起点、`refs/remotes/<remote>/<branch>` 为 base 名。
5. base 解析失败时 `worktreeFallbackBase` 回退（:818-833）。
6. 临时名与已有父 ref 冲突则压平（:838-857）：`t3/abcd1234` → `t3-abcd1234`。
7. `createWorktree` + 进度事件（`prepared-run.progress`，phase `worktree`）。
8. 改名（:1002-1050）后 `thread.metadata.update`（带 `expectedBranch` 乐观校验），并把共享同一 worktree、仍挂旧分支名的子线程一并更新。
9. 准备失败回滚（:1255-1265）：`removeWorktree` + `deleteLocalBranch`（仅回滚时删分支）。

### s1code 现状
- `crates/s1-daemon/src/mcp/tools/launch.rs:54` 已有同形 `WorkspaceStrategy`（`Root`/`ExistingWorktree`/`Worktree`，`repositories` 为 `Vec<Value>` 占位）。
- 预检 `check_worktree_base`（:352）与 T3 一致；创建逻辑内联在 `launch`（:541-570）。
- `worktrees_root` 在三处重复：`launch.rs:391`、`tasks.rs:393`、`worktrees.rs`（handoff 内联，约 :540-547）。
- `thread.create`（`crates/s1-protocol/src/ops.rs:128 ThreadCreateParams`）没有工作区字段，`engine.rs:746` 的 handler 只建线程。

### 建议路径（D，为 M6.3 铺 P）
- 在 `engine`（或新 `crates/s1-daemon/src/workspace.rs`）放 `prepare_workspace(project, strategy, first_message) -> Result<PreparedWorkspace, WorkspaceError>`，`thread.create`、MCP `launch`、`tasks.rs::prepare_worktree`、handoff 全部调用它；`worktrees_root()` 收敛为一个函数并读 M6.2 的设置。
- 把 `WorkspaceStrategy` 搬进 `s1-protocol`（serde `tag = "type"`、`snake_case`，字段 `camelCase`，与 T3 线格式一致），**去掉 `repositories`**（s1code 一个工作区一个根目录，不做多仓库）。
- 错误：`thiserror` 枚举 `WorkspaceError { NotRepository, BaseRef, BranchExists, BranchConflict { conflicting }, Create(GitError) }`；协议层只发码与参数（AGENTS.md「不发句子」），MCP 层再翻成 T3 原文句子。
- 加 `git worktree add --lock --reason`（见 M6.H1），并在 store 里写 `worktree_path` 后再解锁。

---

## M6.2 `worktreesDirectory` 设置与路径校验

### T3 合约（逐字）
- `packages/contracts/src/settings.ts:1444`：`worktreesDirectory: TrimmedString`，默认 `""`（空 = 数据目录下 `worktrees/`）。
- `:1448`：`previousWorktreesDirectories: Array<TrimmedString>`，默认 `[]`，注释「Server-maintained history keeps old worktrees eligible for cleanup and review diffs」。
- 维护规则 `packages/shared/src/serverSettings.ts:549-560`：补丁改变 `worktreesDirectory` 时，`previous = previous.filter(d => d !== 新值) ++ (旧值非空且不在 previous ? [旧值] : [])`。测试 `serverSettings.test.ts:910 remembers previous custom locations so their worktrees stay managed`：`/a` → `/b` 得 `["/a"]`；再置空得 `["/a","/b"]`；再改回 `/a` 得 `["/b"]`。
- 能力位：`environment.capabilities.worktreesDirectory`（`StorageSettings.tsx:63-68`），客户端不支持时隐藏设置项。

### T3 路径校验（`apps/server/src/worktreesDirectory.ts`）
- `resolveWorktreesDirectory`（:11-23）：空 → 默认；展开 `~`；非绝对路径 → `null`；`path.resolve` 后若是文件系统根 → `null`。
- `isFilesystemRoot`（:26）：`dirname(d) === d`；注释要求解析符号链接后再查一次。
- `managedWorktreesDirectories`（:31-46）：默认目录 + 当前设置 + 所有 previous 的去重集合。
- `makeIsManagedWorktreePath`（:48-97）：客户端给的路径不可信；要求绝对、已规范化（`resolve(p) === p`，因为 `..` 在符号链接后 Git 与 `realPath` 结论不同）；对每个根与候选路径取「最近的真实祖先 + 缺失部分」（与 Git 跟随符号链接的位置一致）；**相对路径恰好 2 段且无空段与 `..`**，即「根 / 仓库 / 分支目录」。
- 用处：`workspace/restoreMissingWorktree.ts:238`（只重建受管路径）、`orchestration-v2/CheckpointRollbackService.ts:311`、`project/ProjectService.ts:515`。
- `createWorktree` 在解析失败时报错（`GitVcsDriverCore.ts:6680-6688`）：`The worktree location "<x>" must be an absolute folder on this machine, not a drive root. Change it in Settings → Worktrees.`
- 路径布局（`GitVcsDriverCore.ts:6689-6706`）：`<root>/<basename(cwd)>/<分支名 / 换 -，截到 23 字节>-<sha256(commonDir + "\0" + branch) 前 16 hex>`，已存在则追加 `-2`、`-3`。
- UI 文案（`StorageSettings.tsx:75`）：`"Folder where new worktrees are created, on any drive, such as D:\worktrees or ~/worktrees. Existing worktrees stay where they are. Leave empty to use the T3 home folder."`；重置按钮 aria `"Reset worktree location to default"`；输入框 aria `"Worktree location"`，占位 `"Default"`；失焦时提交。

### s1code 现状
- 路径布局已照抄：`crates/s1-daemon/src/mcp/worktree.rs:198 managed_path`（`BRANCH_PREFIX_MAX_BYTES = 23`、sha256 前 8 字节即 16 hex、`-2` 后缀），测试 `managed_paths_follow_t3`。
- 设置里没有任何 worktree 字段：`crates/s1-protocol/src/settings.rs:126 Settings { defaults, agents, maintenance }`。
- `home` 为空时退到 `temp_dir()/s1code-worktrees`（三处重复）。

### 建议路径
- **P**：`Settings` 增加 `worktrees: WorktreeSettings { directory: Option<String>, previous_directories: Vec<String> }`（serde 默认空）；`SettingsUpdateParams` 只允许改 `directory`，`previous_directories` 由 Daemon 维护（照 T3：服务端维护）。键名对外用 `worktreesDirectory` / `previousWorktreesDirectories` 以便对照（s1code 现有设置是 `snake_case`，按现有风格即可，文档注明对应关系）。
- **D**：`git/worktree_root.rs` 放 `resolve_root`、`managed_roots`、`is_managed_path`，逐条移植上面三个函数（含「最近真实祖先」算法与「恰好 2 段」）。保存设置时拒绝非法值并返回类型化错误码（如 `ErrorCode::InvalidParams` + `field=worktreesDirectory` + `reason=notAbsolute|filesystemRoot`），客户端走 i18n 文案。T3 在保存时不拒绝、在创建时才报错；s1code 在保存时拒绝更友好，属于小偏差。
- **C/N/A**：设置 › 工作区页（`app/src/features/settings/pages/Workspaces.tsx`）加「Worktree 存放位置」一行，照 T3 文案、失焦保存、重置按钮；`en`/`zh-CN` 同步。
- 测试：照 `serverSettings.test.ts:910` 写 previous 维护的 Rust 单测；`is_managed_path` 覆盖符号链接父目录、`..`、三段路径、根目录。

---

## M6.3 新对话页运行位置选择器

### T3 合约与规则
- `ThreadEnvMode = "local" | "worktree"`（`packages/contracts/src/environment.ts:57`）。
- 设置：`defaultThreadEnvMode: ThreadEnvMode | null`（`settings.ts:1599`，null = 先看 `t3.json`，再 `local`）；`newWorktreesStartFromOrigin: boolean`，默认 `true`（:1600）。
- 新线程默认值 `packages/shared/src/projectSettings.ts:244 resolveNewThreadEnvMode`：取配置值；仅在「项目刚由 T3 新建、没有线程」时强制 `local`。
- `startFromOrigin` 默认 `apps/web/src/lib/chatThreadActions.ts:40`：`envMode === "worktree" && newWorktreesStartFromOrigin`。
- 「沿用上次运行位置」的 T3 实际做法 **[已核实]**：没有全局粘性记忆；有三条入口——(a) 未提交内容的草稿被复用时保留其 `envMode`（`hooks/useHandleNewThread.ts` 约 :300-420）；(b) 线程右键「New thread on branch」携带 `worktreePath` 与 `envMode`（`hooks/useThreadActionMenu.ts:221`、`Sidebar.tsx:2846`），`startFromOrigin: false`；(c) 选择器里的「Previous worktree (<branch>)」项（`BranchToolbar.logic.ts:158 resolvePreviousWorktreeSeed`：同项目未归档线程中最近更新、且不是当前 worktree 的那一个）。s1code 决策 6「新线程沿用上次的运行位置」应按这三条实现，而不是另造一个全局记忆。
- 标签（`BranchToolbar.logic.ts`）：`resolveEnvModeLabel`（:122）`"New worktree"` / `"Current checkout"`；`resolveCurrentWorkspaceLabel`（:132）在 worktree 线程里显示 `"Current worktree"`；锁定后（:141）显示 worktree 目录名或 `"Local checkout"`；`resolvePreviousWorktreeLabel`（:191）`"Previous worktree ({branch})"`。
- 基准 ref 选择器：默认 `resolveDefaultWorktreeBaseBranch`（:278，默认分支优先，其次当前分支，只取列表里真实存在的 ref）；触发器文案 `resolveBranchTriggerLabel`（:284）：`"Select ref"`、`"From {branch}"`、`startFromOrigin` 且本地分支时 `"From {branch} (remote)"`。
- 何时可改：草稿任意改；已建线程只有「0 条消息、无 worktree、未锁定」时可改（`ChatView.tsx:2399`）；线程运行中切换 worktree 被禁止（`isWorktreeChangeBlocked`，:390）。
- 仅 git 项目显示选择器：`offersWorkspaceModes`（:85）。
- 测试：`BranchToolbar.logic.test.ts`（480 行，覆盖上面各函数）。

### s1code 现状
- 新对话页 `app/src/features/newthread/NewThread.tsx`：只有项目选择与「运行于」本机环境（:131-132），没有本机/worktree 选项。
- `EnvBar.tsx:69` 已显示分支或 `envbar.detached`。
- 引用列表已有：`git.refs`（`ops.rs:335`）与 MCP `s1_worktree_list`（`worktrees.rs:212`）。

### 建议路径
- **P**：`ThreadCreateParams` 增加 `workspace: Option<WorkspaceStrategy>`（复用 M6.1 的类型）；`Settings.defaults` 增加 `thread_env_mode: Option<ThreadEnvMode>` 与 `worktrees_start_from_origin: Option<bool>`（默认 true）。
- **D**：`thread.create` 调 M6.1 的 `prepare_workspace`；准备期间线程状态可见（T3 用 `prepared-run.progress` 的 phase `fetch`/`checkout`/`worktree`，s1code 可先只发「准备中/失败」两态）。
- **C**：业务状态（默认值计算、previous worktree 推导）放 `s1-client-core`，照抄 `resolvePreviousWorktreeSeed`、`resolveDefaultWorktreeBaseBranch`、`resolveEffectiveEnvMode` 的逻辑与测试。
- **A**：选择器三项「当前检出 / 新 worktree / 上一个 worktree（分支）」+ 基准 ref 选择器 + 「从远端最新开始」开关；英文文案照 T3。
- 不抄：`t3.json` 默认值、子模块选项（`WORKTREE_SUBMODULES_LABELS`）、多机器环境选择器、任务文件夹 `repositories`。

---

## M6.4 分支、领先落后与脏状态显示

### T3 合约（逐字，`packages/contracts/src/git.ts`）
- `VcsStatusLocalShape`（:233-260）：`isRepo`、`hasPrimaryRemote`、`isDefaultRef`、`refName: GitRefName | null`（null = detached 或检出已不存在）、`hasWorkingTreeChanges`、`workingTree { rootPath?, files[{path, insertions, deletions}], insertions, deletions }`、`branchChanges? { baseRef, insertions, deletions }`。
- `VcsStatusRemoteShape`：`hasUpstream`、`aheadCount`、`behindCount`、`aheadOfDefaultCount?`、`pr`。
- `VcsStatusStreamEvent`（:281）：`snapshot { local, remote }` / `localUpdated { local }` / `remoteUpdated { remote }`。
- RPC：`subscribeVcsStatus`、`vcs.refreshStatus`（`rpc.ts:560、756`）。

### T3 刷新时机（`vcs/VcsStatusBroadcaster.ts`）
- HEAD 文件监听（:484-487，checkout 立即推送）；**每轮结束**刷新远端划分（:851「Turn completion must update divergence even when background polling is paused」）；周期轮询 `DEFAULT_AUTOMATIC_GIT_FETCH_INTERVAL = 30s`（`settings.ts:1145`），失败指数退避 30 s → 15 min（:43-44）；同 cwd 的远端读写串行（:313-315，防止旧轮询覆盖新 PR）；index.lock 时指数重试（:47-52）。
- 窗口聚焦：T3 只在 Git 菜单空内容聚焦时 `refreshStatusForEmptyMenu`（`GitActionsControl.tsx:1596`）**[已核实]**；没有全局「窗口聚焦即刷新」。s1code 路线图要求「窗口聚焦时刷新」，属于小加强，代价低（调用一次 `git.summary`）。
- detached HEAD 下线程分支不回退：`GitActionsControl.logic.ts:614 resolveLiveThreadBranchUpdate`，测试 `returns null when git status is detached HEAD but the thread already has a ref`、`does not regress a semantic thread ref back to a temporary worktree ref`。

### s1code 现状
- `ThreadSummary.worktree_path`、`branch`、`git_status: Option<GitStatus { branch, dirty_files }>`（`crates/s1-protocol/src/model.rs:140、173-177`）。
- `git_status` 只由 `DriverEvent::GitStatus` 写入（`crates/s1-daemon/src/runtime.rs:705`），**只有 Fake 发**（`fake/sandbox.rs:350`、`fake/development.rs:174`）；Claude Code、Codex 不发，真实线程没有脏计数。
- `git.summary`（`ops.rs:333` → `GitSummary { repo, branch, upstream, ahead, behind, base_ref, against_base, uncommitted }`，`workbench.rs:14`）已有领先落后与未提交统计，但只在工作台按需拉取。
- 详情卡分支行 `app/src/features/workbench/DetailsCard.tsx:111`，状态行 `EnvBar.tsx:69`。

### 建议路径
- **D**：每轮结束（runtime 收到 turn 结束）由 Daemon 自己跑一次轻量 `status --porcelain=v2 --branch`，写 `git_status`，扩展为 `GitStatus { branch, dirty_files, ahead, behind, has_upstream }`；与 provider 无关，四类 Agent（Claude Code、Codex、agy、ACP）统一覆盖。Fake 的 `DriverEvent::GitStatus` 可保留作测试钩子，或改为 Daemon 统一产出后删除（建议删除，避免两套来源）。
- 不移植 T3 的后台 30 s fetch 轮询（M6 不需要远端实时性，且会跑网络）；只在 push/pull 后、轮次结束、窗口聚焦时刷新。远端 PR 部分留给 M7。
- **C/N/A**：状态行显示 `分支 · ↑a ↓b · N 个未提交`；detached 显示 `envbar.detached`；照抄 `resolveLiveThreadBranchUpdate` 的「detached 与临时名不覆盖已存分支名」规则。
- 断线重连：`git_status` 随 `ThreadUpserted` 下发，重连后快照自然补齐。

---

## M6.5 本机检出与 worktree 移交

### T3 实际提供的
- `t3_worktree_handoff`（`mcp/toolkits/worktree/tools.ts:28`）描述原文：`"Move THIS thread into a new git worktree on a new branch. Runs the setup script by default. ... Call last in your turn. The move ends the live session. continuationPrompt resumes work there next turn. Without it, the thread waits. The worktree stays after the thread is deleted. Fails if this thread has a worktree."`
- 实现 `mcp/WorktreeMcpService.ts`：已在 worktree → `already_in_worktree`（:165-173）；分支已存在报错（:230）；`baseRef` 缺省取项目当前分支，detached 时报 `"Could not determine the current branch of the project workspace (detached HEAD?). Pass baseRef explicitly."`（:246）；`startFromOrigin` 缺省读 `newWorktreesStartFromOrigin`（:137-141）；**不搬运未提交改动**。
- 「共享检出」保护 `git/sharedCheckoutGuard.ts`：`assertCheckoutIdle` 在 `switchRef`/`createRef`/`preparePullRequestThread` 前检查同一检出（含子目录、嵌套项目、已归档但仍在运行的线程）上有无运行中线程，文案 `"'<title>' is still working in this checkout. Wait for it to finish, or use a worktree for a separate branch."`。测试 `sharedCheckoutGuard.test.ts`：`refuses a switch from a subdirectory of a busy checkout`、`refuses a switch while a nested project or archived thread is working`、`allows a switch when no thread is working`、`keeps a busy thread when another lookup fails`。
- 本机检出分支漂移提示：`BranchToolbar.logic.ts:320 resolveLocalCheckoutBranchMismatch` + `chat/ThreadActivityBanners.tsx:304`（「The local checkout moved off the branch this thread last ran on.」）。

### s1code 现状
- 已有 MCP 版移交：`crates/s1-daemon/src/mcp/tools/worktrees.rs:471 handoff`（照 T3：并发守卫 `HandoffGuard`、已在 worktree、已归档、分支存在并指出被哪个 worktree 检出、detached 要求 `baseRef`、建完后再查一次线程状态并回滚、`set_worktree` 后 `engine.reload`）。
- 没有界面入口，也没有 worktree → 本机方向。

### 建议路径
- **第一步照 T3**：线程菜单与 `⌘K` 增加「移到新 worktree」，调用 Daemon 新 op（如 `thread.moveToWorktree { thread_id, branch?, base_ref?, start_from_origin? }`），内部复用 `handoff` 的核心（抽到 M6.1 的 workspace 模块）；运行中线程禁用（照 `isWorktreeChangeBlocked`）；分支名默认用临时名（M6.9）。
- **「worktree → 本机」与「保留未提交改动」是 T3 没有的**，需开发者决定。若要做，最小且不碰用户 stash 的方案 **[推断]**：
  1. 前置：目标检出必须干净（`status --porcelain` 为空）、两边都没有运行中线程（照 `assertCheckoutIdle`）。
  2. 本机 → worktree：在源检出生成 `git diff --binary HEAD` + 未跟踪文件列表，worktree 以源 `HEAD` 为起点创建，`git apply --index` 后复制未跟踪文件；全部成功后再 `git checkout -- . && git clean` 源检出的这些路径（**只清理刚搬走的路径**）。任何一步失败即删除新 worktree，源检出保持原样。
  3. worktree → 本机：本机需切到 worktree 的分支，但 Git 不允许同一分支被两个 worktree 同时检出，因此要先在 worktree 里 `checkout --detach`，再在本机 `checkout <branch>` 并应用补丁。这会改变用户主检出的分支，风险高，建议默认只提供「在本机开一个新线程（New thread on branch）」这一 T3 已有的做法，把真正的反向移交留到开发者确认。
  4. 这条与路线图「砍掉 stash」一致：不用 `git stash`。
- 若开发者接受 T3 的语义，应改写 M6 Fake 验收「移交往返后未提交改动完整保留」。

---

## M6.6 Worktree 清理列表

### T3 合约（逐字）
- `settings.ts:1200` `WorktreeKeepWhen = "any-local-files" | "uncommitted-changes" | "tracked-changes"`（默认 `"uncommitted-changes"`）。
- `StorageCleanupSettings`（:1395）：`worktreeKeepWhen`、`worktreeAfterDays: 1..3650 | null`、`worktreeSettledAfterDays: 0..3650 | null`、`worktreeOnMerge=false`、`worktreeOnDelete=false`、`worktreeUnchanged=false`，全部默认关闭 → **自动清理默认关**（与 s1code 决策 6 一致）。
- 项目级覆盖 `WorktreeCleanup = null | {mode:"off"} | {mode:"custom", rules}`（:1221）。
- 报告 `StorageCleanupReportEntry`（:1372）：`kind: "worktree"|"browser-artifacts"|"logs"`、`outcome: "removed"|"kept"|"failed"`、`reason`、`path`、`projectPath`、`threadId`、`threadTitle`、`bytes`、`files`；`StorageCleanupReport`（:1384）带 `trigger: "automatic"|"manual"`、`counts`、`omittedCount`、`bytesFreed`。

### T3 移除安全（全部已核实）
- `storageCleanup.ts:1288 worktreePathReason`：worktree 目录本身是符号链接 → `"worktree is a symbolic link"`（允许父目录是链接）；不在受管根内 → `"outside the managed worktree folder"`；`.git` 不是文件 → `"not a linked worktree"`。
- `:953 localChangesReason`：`status --porcelain=v1 -z --ignore-submodules=none --untracked-files=all|no`，输出超 64 KiB → `"local changes exceed the inspection limit"`；有改动 → `"has uncommitted changes (N files)"`；`any-local-files` 时再查忽略文件（跳过 `node_modules`）→ `"has ignored files (<file>)"`；另查隐藏的跟踪改动（`hiddenTrackedChange`，如 `skip-worktree`）**[推断：函数名与位置，未逐行读]**。
- 活动保护：线程运行或有待办 → `"thread is running or has pending work"`；provider 会话仍活 → `"provider session is still open"`；多个线程共享 → `"shared by N threads"`；有超出项目分支的提交 → `"has commits beyond the project branch"`（即「未推送/未合入」保护）；含项目检出 → `"contains a project checkout"`；检查期间设置或线程变了 → `"thread or cleanup settings changed since check"`（移除前二次检查）。
- 进行中的 rebase/merge/bisect 不删（:797-807，含 `MERGE_AUTOSTASH`）。
- 孤儿：`reportOrphanWorktrees`（:556），只报告、`outcome: "kept"`；修改时间 1 小时内的不报（`ORPHAN_WORKTREE_GRACE_MS`，:114）。
- **清理不删分支**（:750 附近注释「removal keeps branches」）；只有开线程失败回滚时才 `deleteLocalBranch`。
- 底层删除 `vcs/worktreeRemoval.ts:removeLinkedWorktree`：先 `realPath`；校验 `.git` 文件指向 `<common>/worktrees/<name>` 且其 `gitdir` 指回本目录（防删错目录）；有 `locked` 文件拒绝（不提供 `-f -f`）；非强制时拒绝子模块、`status --porcelain` 非空拒绝（用 `-c status.showUntrackedFiles=normal`，防用户配置隐藏未跟踪文件导致误删）；`.git` 最后删，删完再让 Git 清元数据。
- 测试：`GitVcsDriverCore.test.ts:8891 keeps a worktree whose untracked files status is configured to hide`、`:8954 leaves a folder alone that only shares the worktree's short name`、`:9093 removes a worktree when called from inside it`、`:9169 prunes stale registrations when removing an already-gone worktree`；`storageCleanup.test.ts:1842 keeps a checkout two top-level threads store through a symlinked parent`、`:2123 removes a deleted thread's worktree once its session stops`、`:3285 keeps a thread's worktree folder that lost its .git link`、`:2402 describe("orphan worktree reports")`。

### T3 界面（`components/settings/StorageSettings.tsx`）
- 「Cleanup」区块：`"Automatic worktree cleanup"`（Off / Custom / Inherit），规则行 `"Delete worktrees with deleted threads"`、`"Delete merged worktrees"`、`"Delete inactive worktrees"`、`"Delete settled worktrees"`、`"Delete unchanged worktrees"`（描述 `"Remove worktrees with no commits beyond the default branch."`）、`"Keep worktrees with local changes"`（`"Any local files"` / `"Uncommitted changes"` / `"Edited tracked files"`）。
- `"Delete now"` 按钮（进行中 `"Deleting…"`）手动跑一次；`"Last run"` 显示 `"{removed} removed, {kept} kept"` 与逐项报告（理由 + Machine / Project / Folder / Thread）。

### s1code 现状
- `crates/s1-daemon/src/mcp/worktree.rs:262 remove`：`worktree remove --force` + `branch -D`，**无任何安全检查**，目前只用于创建失败回滚（`launch.rs`、`worktrees.rs:561、579`），可以保留在回滚路径，但绝不能用于清理。
- 没有列表、没有设置、没有孤儿检测。

### 建议路径
- **P**：`worktree.list` → `Vec<WorktreeEntry { path, root, branch: Option<String>, thread_ids, dirty_files, unpushed: bool, keep_reason: Option<KeepReason>, orphan: bool }>`；`worktree.remove { path }` → `Result<(), WorktreeRemoveError>`。`KeepReason` 用类型化枚举（`Dirty{files}`、`Unpushed`、`Running`、`SessionOpen`、`Shared{threads}`、`NotManaged`、`Symlink`、`NotLinked`、`Locked`、`InProgressOperation`），客户端翻译；不发句子。
- **D**：
  - 列表来源：对 `managed_roots()` 下的 `根/仓库/目录` 两层扫描 + 线程记录的 `worktree_path`；孤儿 = 受管根内、无线程认领、修改时间超 1 小时。
  - 移除：照抄 `removeLinkedWorktree` 的校验顺序（`realpath` → 受管路径 → 指回校验 → `locked` → 子模块 → 脏）+ T3 cleanup 的活动/共享/未推送保护；**默认拒绝**脏与未推送，不提供强制（M6 不做）；不删分支。
  - 「未推送」：T3 用「有超出项目分支的提交」；s1code 可先用 `rev-list --count <upstream 或 base>..HEAD > 0`。
  - 自动清理：只加设置开关并默认关，M6 可以只做手动「移除」与列表，自动 sweep 延后（决策 6 只要求默认关）。
- **A**：设置 › 工作区 › Worktrees 列表，列：所属线程、分支、脏、未推送、根目录；被保护的行禁用「移除」并显示原因；孤儿行标记「孤儿」只列出。
- 不抄：任务文件夹、scratch 文件夹保留、按天数/已结算/合并后的规则、字节统计与测量预算、git-annex 与 Windows junction 处理、多机器报告。

---

## M6.7 提交弹层与 `git.commit`（详情卡 Git 快捷操作）

### T3 合约（逐字）
- `GitStackedAction = "commit" | "push" | "create_pr" | "commit_push" | "commit_push_pr"`（`git.ts:19`）。
- `GitRunStackedActionInput`（:134）：`actionId`、`cwd`、`action`、`commitMessage?`（≤10 000）、`featureBranch?`、`filePaths?`（≥1）、`threadId?`、`projectId?`。
- `GitRunStackedActionResult`（:329）：`branch { status: "created"|"skipped_not_requested", name? }`、`commit { status: "created"|"skipped_no_changes"|"skipped_not_requested", commitSha?, subject? }`、`push { status: "pushed"|"skipped_not_requested"|"skipped_up_to_date", branch?, upstreamBranch?, setUpstream? }`、`pr {...}`、`toast`。
- 进度事件 `GitActionProgressEvent`（:452-511）：`action_started { phases }`、`phase_started { phase, label }`、`hook_started { hookName }`、`hook_output { hookName, stream, text }`、`hook_finished { hookName, exitCode, durationMs }`、`action_finished { result }`、`action_failed { phase, message, createdBranch? }`；`GitActionProgressPhase = "branch"|"commit"|"push"|"pr"`。阶段文案：`"Preparing feature branch..."`、`"Generating commit message..."`、`"Committing..."`、`"Pushing..."`。
- `GitNothingToCommitError`（`GitVcsDriver.ts:83`），detail `"Staging found no changes."`。

### 主按钮文案随状态变化（`GitActionsControl.logic.ts:298 resolveQuickAction`，逐条）
| 条件（按判定顺序） | 文案 | 行为 |
| :--- | :--- | :--- |
| 忙 | `Commit`（禁用，提示 `Git action in progress.`） | — |
| 无状态 | `Commit`（禁用，`Git status is unavailable.`） | — |
| detached | `Commit`（禁用，`Create and checkout a ref before pushing or opening a pull request.`） | — |
| 有改动 且（落后 或 无 upstream 且无远端） | `Commit` | `commit` |
| 有改动 且（有打开的 PR 或 在默认分支） | `Commit & push` | `commit_push` |
| 有改动 | `Commit, push & PR` | `commit_push_pr` |
| 干净、无 upstream、无远端 | `Publish repository` | 打开发布 |
| 干净、无 upstream、不领先 | `Push`（禁用，`No local commits to push.`）；有 PR 时 `Commit`（禁用，`Branch is up to date. No action needed.`） | — |
| 干净、无 upstream、领先、（PR 或默认分支） | `Push` | `push` |
| 干净、无 upstream、领先 | `Push & create PR` | `create_pr` |
| 分叉（领先且落后） | `Sync ref`（禁用，`Branch has diverged from upstream. Rebase/merge first.`） | — |
| 落后 | `Pull` | 拉取 |
| 领先、（PR 或默认分支） | `Push` | `push` |
| 领先 | `Push & create PR` | `create_pr` |
| 有 PR 且同步 | `Commit`（禁用，`Branch is up to date. No action needed.`） | — |
| 相对默认分支有提交且不在默认分支 | `Create PR` | `create_pr` |
| 其他 | `Commit`（禁用，`Branch is up to date. No action needed.`） | — |

- 下拉菜单 `buildMenuItems`（:124）：`Commit` / `Push` / `Create PR`，禁用原因 `getMenuActionDisabledReason`（:198）：`Worktree is clean. Make changes before committing.`、`Detached HEAD: check out a branch before pushing.`、`Branch is behind upstream. Pull/rebase before pushing.`、`Add an "origin" remote before pushing.`、`No local commits to push.`。
- 默认分支确认（:487 `resolveDefaultBranchActionDialogCopy`）：标题 `Commit & push to default ref?` / `Push to default ref?`，描述 `This action will commit and push changes on "{branch}". You can continue on this ref or create a feature ref and run the same action there.`，按钮 `Abort` / `Commit & push to {branch}` / `Check out feature branch & continue`；无改动时不能建功能分支（:565）。
- 弹层（`GitActionsControl.tsx`）：显示 Folder、Branch（`(detached HEAD)`）、`Default branch` 标记；文件列表 `Include all files`、`({selected} of {total})`、`Include {path}`；`Commit message (optional)`，占位 `Leave empty to auto-generate`；按钮 `Cancel` / `Commit on new branch` / `Commit`。
- 测试 `GitActionsControl.logic.test.ts`：`resolveQuickAction prefers push`（干净、领先、有 PR）、`resolveQuickAction returns commit and push when local changes exist`（默认分支）、`resolveQuickAction pushes without committing when the tree is clean and ahead`、`keeps the commit action available without pushing, with or without an open PR`（落后）、`resolveQuickAction runs push and create PR when no upstream and commits are ahead`、`resolveQuickAction publishes when no origin remote exists`、`requires confirmation for push actions on default ref`、`offers a feature branch only to actions that commit the changes`。

### 服务端提交（`GitVcsDriverCore.ts:4201 commit`，`GitManager.ts:2714 runCommitStep`）
- 留空则生成：`prepareCommitContext` 得 `stagedSummary`（截 8 000）与 `stagedPatch`（截 50 000）后调文本模型；自填消息解析为 subject + body。
- 选文件提交：先 `stageCommitChanges`，再 `git commit -m <subject> [-m <body>] --only -- <paths>`（支持时用 `--pathspec-from-file=- --pathspec-file-nul` 走 stdin），提交后 `reset --quiet HEAD -- <paths>` 同步真实索引（`--only` 在临时索引上跑 hook）。
- 无可提交 → `GitNothingToCommitError` → 结果 `skipped_no_changes`；合并已解决到与 HEAD 同树时仍允许提交（检查 `MERGE_HEAD`）。
- hook 输出按行流式上报（`hook_started/output/finished`）。
- 测试 `GitManager.test.ts`：`creates a commit when working tree is dirty`（:3732）、`commits only selected files when filePaths is provided`（:4368）、`creates feature branch, commits, and pushes with featureBranch option`（:4392）、`pushes existing commits without committing dirty worktree changes`（:4589）；`GitVcsDriverCore.test.ts`：`commits selected files with git that rejects --pathspec-from-file`（:2537）、`stops a selected-file commit when another process holds the index lock`（:9823）、`reports a merge resolved to HEAD's tree as committable`（:10027）、`reports the exit code of a commit hook that rejects the commit`（:10311）。

### s1code 现状
- 无 `git.commit`。详情卡（`DetailsCard.tsx`）有分支行与改动行，无 Git 快捷操作行（`docs/roadmap/status.toml:102` 注记「PR 行与 Git 快捷操作行按计划随 M7、M6 接入」）。
- 文本生成已有：`s1_provider::TextRequest`，Claude Code（`crates/s1-claude/src/text.rs`）与 Codex（`crates/s1-codex/src/text.rs`）实现 `generate`，标题生成在 `crates/s1-daemon/src/titles.rs` 走同一通道。

### 建议路径
- **P**：`git.action { thread_id, action_id, action: GitAction, commit_message?, file_paths?, feature_branch? }`，`GitAction = commit | push | commit_push`（M6 只做这三个；`create_pr`/`commit_push_pr` 留 M7，但枚举可先按 T3 值预留）；`git.actionProgress` 事件照抄 7 种 `kind`；结果照抄 `branch/commit/push` 三段。
- **D**：在 `git/` 模块实现 `commit`（照抄 `--only` + `reset` 同步 + `MERGE_HEAD` 例外）与 `generate_commit_message`（复用 `titles.rs` 的文本通道；provider 无文本能力时返回能力缺失码，客户端隐藏「留空自动生成」提示）。hook 输出逐行转发，**不加 `--no-verify`**。
- **C**：`resolveQuickAction`、`buildMenuItems`、`getMenuActionDisabledReason` 是纯函数，放 `s1-client-core` 并**连同 T3 测试用例一起移植**（这是本里程碑最值得逐条照抄的部分）；M6 期间 `pr` 恒为 null，PR 分支自然不出现。
- **A**：详情卡新增「Git」行：主按钮文案来自 core；点击 `commit*` 打开弹层（文件勾选、提交信息、取消 / 在新分支提交 / 提交）；默认分支确认弹窗照抄文案；`en`/`zh-CN` 同步。
- Agent 覆盖：与 provider 无关；生成提交信息只对声明文本生成的 Agent 可用（Claude Code、Codex 可用；agy、ACP 在 M8 声明前为「不支持」）。

---

## M6.8 带 upstream 的推送

### T3 做法（`GitVcsDriverCore.ts:4463 pushCurrentBranch`）
- 先 `refreshStatusUpstream`，读分支/upstream/划分；`expectedBranch` 不符 → `"<branch> is no longer checked out at <cwd>. Nothing was pushed."`；detached → `"Cannot push from detached HEAD."`。
- **不用 `git push -u`**：显式 `git push -- <remote> HEAD:refs/heads/<publishBranch>`（或 `refs/heads/<expectedBranch>` 防止推送途中被切走），成功后 `recordPushedUpstream`（:4332）写 `branch.<b>.merge`、`branch.<b>.remote`，并按 `branch.autoSetupRebase` 写 `branch.<b>.rebase=true`（「Matches what `push -u` sets」）；写配置失败只记警告，结果 `setUpstream: false`（测试 `reports a push whose upstream could not be recorded`，:10888）。
- 目的地 `resolvePushDestination`（:4357）：无 upstream 时找推送远端（`pushRemote`/`pushDefault`/主远端）；upstream 被删时重新发布到同名分支（测试 `republishes a branch whose upstream was deleted`，:10786）；本地 upstream（`remote = "."`）视为 base，用完整本地名发布（`publishes a local-tracking branch named like a remote ref under its full name`，:11214）。
- 已同步 → `skipped_up_to_date`。无远端 → `"Cannot push because no git remote is configured for this repository."`。
- push 超时 `timeoutMs: null`（不设上限）。
- 失败分类（`GitCommandFailureReason`，`git.ts:368`）：`authentication_failed`、`branch_already_exists`、`branch_checked_out_in_worktree`、`config_locked`、`host_key_unverified`、`not_a_repository`、`path_already_exists`、`push_rejected_by_remote`、`push_rejected_non_fast_forward`、`ref_name_conflict`、`ref_not_found`、`remote_unreachable`、`tag_would_be_clobbered`；可操作的原因有固定句子（`GitVcsDriverCore.ts:559-566`）：
  - `push_rejected_by_remote`：`"The remote rejected the push. Push this branch from a terminal to see the server's message."`
  - `push_rejected_non_fast_forward`：`"The remote has commits this branch doesn't have. Pull or rebase, then push again."`
  - `config_locked`：`"Another Git process kept the repository's config locked. Wait for it to finish, then retry."`
- 测试：`explains a non-fast-forward push from a host with a translated Git`（:3331）、`reads a hook-declined push from git's rejection line, not the hook's output`（:3583）、`publishes a new branch at the same commit as its local upstream`（:10734）。

### s1code 现状
无推送。Fake `/push` 场景存在（`fake_live.rs:196 sandbox_edits_commit_and_push_are_real_and_unmarked_repositories_are_untouched`），推到 `origin.git` 裸仓库，可直接当验收夹具。

### 建议路径
- **D**：照抄 `push -- <remote> refs/heads/<b>:refs/heads/<b>` + 手写 upstream 配置的做法与 `skipped_up_to_date` 判定；`resolvePushDestination` 只移植三种情况：已有 upstream、无 upstream 用 `origin`（或唯一远端）、upstream 已删重新发布。`GitFailureReason` 照抄 13 个值与诊断行过滤规则。
- pre-push hook：hook 输出逐行进 `hook_output`，失败时把 Git 的拒绝行（不是 hook 文本）用于分类，**原样呈报、绝不加 `--no-verify`**（路线图风险条）。
- **A**：错误码 → i18n 文案（照 T3 三句英文，补 `authentication_failed`、`remote_unreachable`、`host_key_unverified` 的文案）。
- 不抄：push hook 审批（`PushHooksUnapprovedError`、`RepositoryHooksPolicy`，`GitVcsDriver.ts:381-407`，那是给 PR 自动化用的）、`pushRemote` 与 fork 场景、`pushesOnlyToFetchUrl` 检查。

---

## M6.9 临时分支命名

### T3 规则（逐字，`packages/shared/src/git.ts`）
- `WORKTREE_BRANCH_PREFIX = "t3"`（:15）。
- `buildTemporaryWorktreeBranchName`（:111）：`t3/<8 位小写 hex>`。
- `isTemporaryWorktreeBranch`（:129）：匹配 `^(t3[-/]<8hex>|t3code([-/]<8hex>|/<uuid-v4>))$`（含旧前缀兼容）。
- `flattenTemporaryWorktreeBranchName`（:121）：`t3-<8hex>`，用于已有 `t3` 分支挡住嵌套 ref 时。
- `sanitizeBranchFragment`（:23）：折叠拉丁变音、小写、去引号、非 `[a-z0-9/_-]` 变 `-`、合并重复、去首尾 `./_-`、截 64；空则 `"update"`。
- `formatGeneratedBranchName`（:42）：`BranchNamingMode = "static" | "semantic" | "custom"`（`settings.ts:1136`，默认 `"static"`，前缀默认 `"t3"`，:1625-1628）；`custom` 原样；`static` 为 `<prefix>/<sanitized>`。
- 改名冲突 `resolveAvailableBranchName`（`GitVcsDriverCore.ts:1756`）：大小写不敏感；被父 ref 挡住则把 `/` 压成 `-`；已占用则追加 `-1`…`-100`；`custom` 模式（`exactName`）冲突直接报错不加后缀（测试 `preserves exact custom names and refuses collisions without a suffix`，:7204）。
- 功能分支（提交在默认分支时）`resolveAutoFeatureBranchName`（:66）：默认 `feature/update`，冲突追加 `-2`、`-3`，大小写不敏感（测试 `increments suffix when the preferred ref name already exists`、`treats existing ref names as case-insensitive for collision checks`）。
- 时机：开线程时（见 §0 第 2 条）；改名生成超时 20 s 则保留临时名并告知线程（测试 `ThreadLaunchService.test.ts:1307 renames a temporary branch with a configured prefix when generation succeeds`、`:4049 tells the thread when its worktree branch could not be renamed`、`:4087 starts the agent on the temporary branch when branch naming hangs`、`:3961 starts the agent of a new worktree thread only after its branch is renamed`）。
- 测试 `packages/shared/src/git.test.ts:350 matches generated temporary worktree refs`、`:393 rejects non-temporary refName names`。

### s1code 现状
- `crates/s1-daemon/src/mcp/worktree.rs:180 temporary_branch()` → `s1code/<8hex>`；`mcp/tools/search.rs:286` 搜索时去掉 `s1code/` 前缀。没有识别函数、没有压平、没有改名。

### 建议路径（D）
- `git/branch_name.rs`：`TEMP_PREFIX = "s1code"`（产品名替换是唯一偏差）、`temporary()`、`is_temporary()`、`flatten_temporary()`、`sanitize_fragment()`、`resolve_available()`，逐个移植并照抄上面的测试用例。
- 时机：照 T3，线程以临时名开工；首条消息到达后用文本模型生成分支名（复用 `titles.rs` 的通道，20 s 超时），`git branch -m` 后更新线程 `branch`，并把共享该 worktree、仍挂旧名的线程一并改（T3 :1050 之后的循环）。若开发者坚持「首次提交时」改名，则在 `git.action` 的 commit 阶段前插入一次同样的改名，但这与 T3 不同，需在路线图里写明偏差。
- 不抄：`semantic`/`custom` 模式与自定义指令（M6 只做 `static`，前缀固定 `s1code`）、任务文件夹的多仓库改名。

---

## 横切：并发线程共用一个检出

T3 的处理点（都已核实）：
- 切分支/建分支前 `assertCheckoutIdle`（`sharedCheckoutGuard.ts`，见 M6.5）。
- 清理时 `"shared by N threads"` 与活会话保护（M6.6）。
- 改名时同步所有共享该 worktree 的线程（`ThreadLaunchService.ts` :1050 附近）。
- 状态读取 `GIT_OPTIONAL_LOCKS=0`，避免轮询抢 `index.lock`；`index.lock` 冲突给出固定文案。
- 并发 `worktree add` 按 common dir 串行写配置。

s1code 的 M5.5 已规定「同一检出目录有另一运行中线程时禁止回退」，M6 的提交、推送、移交应复用同一个「检出是否空闲」函数（建议放 workspace 模块，M6.1 一起做）。

---

## s1code 不应照抄的 T3 复杂度

| T3 机制 | 位置 | 理由 |
| :--- | :--- | :--- |
| APFS 快速检出缓存 | `vcs/worktreeCheckoutCache.ts`、`fastWorktreeCheckout` | 路线图已砍 |
| 稀疏检出、子模块选项 | `readWorktreeSparsePatterns`、`WorktreeSubmodules` | 已砍；依赖 `t3.json` |
| `t3.json` 默认值与 setup 脚本 | `VcsProjectConfig.ts`、`t3ProjectFileDefaults` | 已砍 |
| 任务文件夹 / 多仓库 worktree | `workspace/TaskFolders.ts`、`repositories` | 一个工作区一个根目录 |
| `git init`、发布仓库 | `VcsProvisioningService.ts`、`Publish repository` | 已砍（快捷操作里无远端时只显示禁用提示） |
| push hook 审批 | `PushHooks`、`RepositoryHooksPolicy` | 给自动化 PR 用，M6 用户主动推送一律跑 hook |
| 后台 30 s fetch 轮询与退避 | `VcsStatusBroadcaster.ts`、`VcsAutomaticFetchInterval.ts` | M6 无远端实时需求；M7 再评估 |
| trace2 监控、指标、span | `createTrace2Monitor`、`withMetrics` | 可观测性，非功能 |
| macOS fsync 重试、Windows junction、git-annex | `VcsProcess.ts` :236-、`worktreeRemoval.ts` | macOS-only + 罕见场景；s1code 不支持 Windows |
| 自动清理规则（天数、已结算、合并后、未变更） | `StorageCleanupSettings`、`storageCleanup.ts` sweep | 决策 6 只要求默认关；M6 只做列表与手动移除 |
| GitLab / 变更请求术语切换 | `changeRequestTerminologyFor` | s1code 只做 GitHub，文案固定 PR |
| 跨机器线程移交 | `threadHandoff.*` | M4 范畴 |

---

## 推荐的提交顺序（按依赖）

1. M5.1：`git/` 模块 + 单一 spawn + lint（不改行为）。
2. M6.1：workspace 模块收敛三处 `worktrees_root` 与创建逻辑；`WorkspaceStrategy` 进协议；`--lock --reason`。
3. M6.2：设置字段 + 路径校验 + 设置页一行。
4. M6.9：分支名工具函数与测试（纯函数，可并行）。
5. M6.4：Daemon 产出 `git_status`（带 ahead/behind），状态行与详情卡显示。
6. M6.3：`thread.create` 带工作区策略 + 新对话页选择器。
7. M6.7 → M6.8：`git.action`（commit/push/commit_push）+ core 里的 `resolveQuickAction` 移植 + 详情卡 Git 行与弹层。
8. M6.6：列表与手动移除。
9. M6.5：线程菜单「移到新 worktree」；反向与改动搬运待开发者决定。
10. M6.H1：随各项补 Fake 断言，最后补自定义根目录与强杀恢复。

## 需要开发者拍板的点

1. M6.9 改名时机：照 T3「首条消息后改名」，还是保留「首次提交时」（建议前者，`roadmap fork` 改写 detail）。
2. M6.5 是否接受 T3 语义（单向、不搬运改动）；若坚持往返保留改动，需接受 §M6.5 的自研方案与其风险。
3. M6.6 是否满足于「列表 + 手动移除 + 自动清理开关默认关」，自动 sweep 延后。
4. M5.1 的 lint 比 T3 严，确认接受。
