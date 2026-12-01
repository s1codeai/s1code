# Spike A：NSH mixed 验证

> **日期**：2026-11-30
> **范围**：ROADMAP「Spike A」的 12 个验证项。
> **实验归档**：本文中的 `spikes/nsh-mixed/` 路径指向 Git 提交 `1563bbc5e06b4489dbea648fcc0fc08727351bdc` 中的 Demo 和截图。
> **环境**：macOS 27.2（arm64，Mac mini），rustc 1.100.0，Xcode Command Line Tools（未装完整 Xcode）。
> **NSH 版本**：`nsh 0.7.2 (0c29b5e)`，2026-11-27 发布；crates 为 crates.io 上的 `nsh-core` / `nsh-base` 0.7.2。安装方式见 §4.1。

---

## 1. 结果

| # | 验证项 | 结论 | 证据或数据 |
| :--- | :--- | :--- | :--- |
| 1 | Rust 后台线程每秒 60 批写入界面 | 通过（手感需人工确认） | 自有线程模式实测 Rust 侧 60.0 批/秒、JS 侧 60 次/秒；流式 + 列表滚动 + 输入期间宿主 56–61 fps（多数 60），帧 p95 ≤ 9.3 ms，超预算帧 ≤ 1% |
| 2 | 能否从自有线程直接回推界面 | 不能直接回推；按「自有线程 → 通道 → 引擎任务」可行 | `Signal::set` 在自有线程上运行时 panic（`no reactive runtime`）；`Callback` 含 `Rc`，编译期即拒绝 `Send`；通道方案线程到引擎平均 0.02–0.05 ms，最大 1.5 ms |
| 3 | `List` 500 条变高行，贴底跟随，向上加载更早内容 | 通过（视觉需人工确认） | headless 前插 50 行 `shift=50 drift=0.0`；macOS 上停在历史区时流式 7 秒内位置 `index=470 offset=56.0` 不变；滚回底部恢复跟随；滚到顶部连续触发 6 次前插 |
| 4 | `TextView` 流式 Markdown，含代码块 | 通过（视觉需人工确认） | 文本从 130 增长到 22 607 字符，每次提交的挂载项稳定在 10–12，不随文档变长；截图中标题、列表、代码块、表格完整，无残留标记 |
| 5 | `DiffView` 2000 行 | 需人工确认（发布构建基本达标） | 2000 行全部展开连续滚动：开发构建 51–56 fps、每秒一帧约 75 ms 的长帧；`--release` 宿主 55–60 fps（多数 59）、帧 p95 ≤ 6.7 ms，但每秒仍有 1–2 帧 25–54 ms，超预算 0–3% |
| 6 | `Input` 多行，macOS 中文输入法 | 需人工确认 | 多行输入、`onChange`、按键输入已自动化通过；`onCompositionChange` 已接上并打日志，组合态与候选词只能人工验证 |
| 7 | `ext/` 下的 nshm 依赖根 workspace 的 crate；能否成为成员 | 通过（两种方案都能构建） | 路径依赖：check / build / test / run 全通过，改路径依赖会触发重建；成为成员：check / build / test 全通过。真正决定宿主版本的是 NSH 生成且被忽略的 `app/.nsh/rust/Cargo.lock`，它不跟随 ext 锁或根锁 |
| 8 | 同一工程 `--target web`，联网代码按 `cfg` 裁剪 | 通过（需补一个本地工具） | 装 `wasm32` 目标并提供 `llvm-ar` 后可构建；`cfg(not(target_arch = "wasm32"))` 裁剪的 tokio 与 Unix Socket 代码正常剔除，wasm 分支生效；7 个用例在 headless Chrome 中全部通过；TSX 热更新 58–70 ms，Rust 改动 3.4–5.9 s |
| 9 | `locales/app.yml` 热更新、运行时切换、缺键显示 | 部分通过 | 运行时切换与缺键显示（`en.probe.missing`）与 §13.7 一致；**保存 `app.yml` 不触发热更新**（macOS 与 Web 都是），要等下一次 TSX 保存才生效，macOS 上那次是整页重载 |
| 10 | 自建 `ui/Button`、`ui/Menu`、`ui/Dialog` | 通过（悬停与焦点需人工确认） | 用到的类名入口与状态变体全部被识别（`nsh build` 零 unknown class）；菜单勾选、次行说明、子菜单、禁用项、对话框淡入与遮罩在浅色、深色、中英文下截图正常 |
| 11 | 文字渐隐遮罩、透明度脉动 | macOS、Web 均生效；脉动动感需人工确认 | `maskImage` 在 macOS 与 Web 截图中都生效，但 Web 上英文在单词边界换行后被整词截掉，渐隐区只剩空白；文档写明 Windows 与 GPUI 不绘制；`animate-pulse` 在两个目标上都被识别并按状态切换 |
| 12 | 改一行 TSX、改一行 Rust 到看见结果 | 已记录 | TSX：组件重新渲染 46–65 ms（模块重新执行 58–127 ms）；Rust：nshm crate 2.7–3.8 s，父 workspace 里的路径依赖 3.1 s，状态全部丢失 |

**总体**：mixed 方案可以继续。项 1、3、4 自动化数据达标，没有触发「改用纯 Rust 模板」的条件；项 6 需要人工确认；项 5 的长 Diff 滚动有偶发长帧，需要人眼判断是否可接受。需要改动的是桥接契约（§3.1）：ARCHITECTURE §13.2 依赖的「Rust 返回 Signal、TSX 得到 Accessor」在 0.7.2 里不存在。

---

## 2. Demo 做了什么

工程布局模仿本项目：

```text
spikes/nsh-mixed/
├── Cargo.toml                    一次性父 workspace，members = crates/demo-core，exclude = app/ext
├── crates/demo-core/             纯 Rust：确定性的行内容、Markdown 回复、分块器、2000 行 diff 文本
└── app/                          nsh init --template mixed 生成后改写
    ├── nsh.json                  "theme": "theme.json"
    ├── theme.json                FRONTEND §7 令牌（shadcn cssVars 格式）
    ├── locales/app.yml           en + zh-CN，故意留一个只有 en 的键和一个两种语言都缺的键
    ├── App.tsx / App.test.tsx    入口与 7 个 headless 用例
    ├── visual/                   macOS 与 Web 宿主上的脚本化走查（截图、滚动、--fps），headless 下自动跳过
    ├── src/ui/                   Button、Menu、Dialog（只基于 nsh/base，颜色只用令牌）
    ├── src/features/             Header、Timeline、Composer、DiffPane、StatusBar
    ├── src/store/spike.ts        对 nshm 的薄封装：监听 Rust 推送，镜像成 TSX signal
    └── ext/s1-spike-native/      nshm crate：Stream、Timeline、Probe、Fixtures 四个模块
```

归档提交中的 `spikes/nsh-mixed/shots/` 保存了编号为 03、04、05、08、10、12、21、22、41、45 的截图，其余只在测试时生成。

一屏包含：左侧 501 行变高 `List`（500 行历史 + 1 行流式回复，`alignment="bottom"`，`onLoadMoreAtStart` 每次前插 50 行），最后一行是 `TextView` 流式 Markdown；左下多行 `Input`；右侧 2000 行 `DiffView`（unified，`expandAll`）；顶栏是带 `maskImage` 渐隐的长标题、带 `animate-pulse` 的运行状态、自建 Button / Menu / Dialog；底部状态栏显示 Rust 与 JS 两侧的批次速率、端到端延迟、线程名、行数、构建标记、Socket 探测和三条 i18n 探针。

流式数据有两种来源：

- **thread**：`std::thread` 按 60 批/秒产出分块，经 `tokio::sync::mpsc` 交给引擎线程上的 `spawn` 任务，任务更新 thread_local 状态并 `Callback::post` 给 TSX。
- **task**：引擎线程上的 `spawn` + `timer_until` 直接产出，Web 也能用。

代码遵守项目约定：无注释、界面文案全部走 `t(key)`、颜色只用 `theme.json` 令牌、没有引入 `nsh-longbridge`。

---

## 3. 逐项说明

### 3.1 前提：0.7.2 没有「返回 Signal 得到 Accessor」

NSH 文档（`/docs/nshm`、技能参考 `mixed.md`）写着：带 `cx` 的模块函数返回 `Signal<T>`，TSX 得到只读 `Accessor<T>`。照写后 0.7.2 编译失败：

```text
error[E0277]: the trait bound `nsh_core::element::Signal<StreamState>: Ret` is not satisfied
```

查证：这个能力是 main 分支 2026-11-29 合入的 `core: Return a Rust Signal or Memo to TSX as a tracked Accessor (#3652)`，晚于 v0.7.2（2026-11-27）。v0.7.2 标签下的 `mixed.md` 没有这段，`nsh-macros` 0.7.2 里也找不到对 `Signal` 返回值的处理。文档站跟随 main，比发布版超前。

所以 Demo 改用 0.7.2 已有的模式：

- Rust：状态放在 thread_local，导出同步的 `snapshot()` 和 `on_change(listener: Callback<T>) -> Stop`，状态变化时对每个监听者 `post`。
- TSX：`src/store` 启动时取一次快照，注册监听，把推送镜像进自己的 signal。

`Stop` 在 TSX 侧是 `() => void`。按文档，它会随调用方的 owner（组件，或热更新时的模块）自动释放，监听不需要手动清理；本次没有单独验证释放时机。

### 3.2 项 1：每秒 60 批

macOS 宿主（`nsh test --target macos --fps -v`，窗口 1200 × 800）上的分段数据，每段取 `--fps` 每秒一条的读数：

| 阶段 | fps | 帧 p95 最大 | 单帧最大 | 超预算帧 | CPU |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 流式，停在底部 | 59–61 | 6.2 ms | 23.5 ms（启动第一帧） | ≤ 1% | 33–36% |
| 流式 + 列表向上滚 | 59–60 | 8.0 ms | 9.6 ms | 0% | 35–44% |
| 流式 + 停在历史区 | 60 | 6.8 ms | 8.8 ms | 0% | 34–38% |
| 流式 + 列表向下滚 | 60 | 9.3 ms | 10.6 ms | 0% | 36–55% |
| 流式 + 多行输入 | 56–60 | 7.3 ms | 9.5 ms | 0% | 37–39% |

- 两侧速率：Rust 侧每秒统计 59.8–60.9 批，JS 侧每秒收到 59–61 次推送。
- 延迟：线程发出到引擎线程写入平均 0.02–0.05 ms、最大 1.5 ms；线程发出到 JS 回调执行 ≤ 1 ms（`Date.now()` 精度）。
- 推送内容：默认只推增量（每批 2–12 字符），TSX 拼接。「替换全文」模式的对比见 §3.2.1。
- 宿主是开发构建（依赖 `opt-level = 3`，本 crate `opt-level = 0`），发布构建只会更好。
- 「不掉帧」的主观感受要人眼确认，见 §6 第 1 步。

#### 3.2.1 推全文对比

在 Options 里切到「Replace full text」后，每批推送整条回复文本（测到 14.7 KB 时仍每秒 60 次整串跨桥）：

| 模式 | fps | 帧 p95 | 超预算帧 | JS 每次提交 p95 | CPU |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 推增量 | 59–61 | ≤ 9.3 ms | 0% | 0.26–0.35 ms | 33–44% |
| 推全文（至 14.7 KB） | 59–60 | ≤ 8.5 ms | 0% | 0.27–0.41 ms | 35–41% |

在这个规模下两者差别很小，单条条目整串推送是可以接受的；对几十 KB 以上的长回复或终端输出，推增量仍然更稳妥。

### 3.3 项 2：自有线程能否直接回推

三个实验：

1. **`Callback` 移入 `std::thread`**：编译失败，`Rc<dyn CallbackHandle>` cannot be sent between threads safely。
2. **`Signal` 移入 `std::thread` 再 `set`**：能编译（`Signal<T>` 只是一个 `Copy` 的句柄 ID，实现了 `Send`），但运行时 panic：

   ```text
   thread '<unnamed>' panicked at nsh-core-0.7.2/src/element/reactive.rs:164:9:
   no reactive runtime: signals are used on the engine thread, while components run
   ```

   引擎侧的值保持原样（`engine_value=0`）。这个错误**编译器发现不了**，只能靠评审或测试拦住。
3. **自有线程 → `tokio::sync::mpsc` → 引擎线程上的 `spawn` 任务**：可行。nsh-core 的执行器明确支持「Wakers may fire on any thread: they wake the engine」，任务里写状态并 `post`。状态栏显示引擎线程名 `nsh-engine`、生产线程名 `spike-producer-1`，证明写入确实发生在引擎线程。

结论：ARCHITECTURE §13.3 的模型成立，`background` 不是唯一入口——任何能跨线程唤醒 `Waker` 的通道都可以把自有线程（包括 Daemon 连接所在的线程）接到引擎线程上。

### 3.4 项 3：500 条变高列表

- 数据：500 行确定性生成的用户气泡、步骤行、Agent 段落（1–9 句），外加 1 行流式回复；`keyExtractor` 用行 id；`estimatedItemSize=56`。
- 贴底跟随：`alignment="bottom"` 单独就够，不需要 `maintainVisibleContentPosition`。截图 03、05 显示流式光标始终贴在输入框上方。
- 停在中间：macOS 上流式进行中向上滚 3000 pt 停在历史区，每秒记录一次 `measureScrollPosition()`，连续 7 次都是 `index=470 offset=56.0`；只滚 1200 pt 停在流式行内部时也保持 `offset=98.0` 不变。滚回底部后恢复跟随。
- 前插：headless 下按钮触发，前后测得 `before=492/221.0 after=542/221.0 shift=50 drift=0.0`，完全不动。macOS 上用触控板手势一直滚到顶部，自动触发 6 次 `onLoadMoreAtStart`（行数 501 → 801），每次 `shift` 为 49–50、`drift` 为 −38～+69 pt。测量跨越约 3–4 帧，期间手势仍以每帧 10 pt 滚动，漂移量与手势位移相符，不是列表在跳。是否「看起来跳」需要人眼确认，见 §6 第 2 步。
- 注意：前插后 `onLoadMoreAtStart` 会因为仍在阈值内而连续触发，需要在 store 里用 `loading` 标志去重（Demo 已做）。

### 3.5 项 4：流式 Markdown

- 用法：`<TextView markdown={text()} options={{ streaming: running }} streamingCaret={…} classes={…} />`。
- 证据：`--fps` 每条读数里的 `items`（每次提交的挂载项）在文本从 130 增长到 22 607 字符的全过程中稳定在 10–12，说明每批只重建正在写的那一块，已完成的块不重排。
- 截图 03–05、08 中标题、列表、行内代码、代码块（带高亮）、表格都完整，没有看到 `**`、反引号或表格竖线残留。
- 视觉上「逐段出现、不整段闪动」需要人眼确认，见 §6 第 3 步。

### 3.6 项 5：DiffView 2000 行

- 配置：`oldValue` / `newValue` 各约 2000 行（每 40 行一处修改、删除或新增），`language="rust"`，`layout="unified"`，`expandAll`（不折叠，真正滚过 2000 多行），字号 12 / 行高 19。
- 测法：`app.scroll("id:diff", 15000)` 再滚回，每帧 10 pt 连续滚动约 25 秒，读 `--fps`。

| 宿主 | fps | 帧 p95 | 每秒最长帧 | 超预算帧 | 每秒挂载项 | CPU |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 开发构建，同时流式 | 51–60 | ≤ 19.8 ms | 最高 70 ms | ≤ 6% | — | 36–62% |
| 开发构建，单独滚动 | 51–56 | 7.9–16.8 ms | 67–78 ms | 2–6% | 约 950 | 40–54% |
| 发布构建（`--release`），单独滚动 | 55–60（多数 59） | 1.5–6.7 ms | 15–54 ms | 0–3% | 约 950 | 7–24% |

- 发布构建的平均帧很轻，但每秒仍有一两帧 25–54 ms，推测是新行批量挂载（每秒约 950 个挂载项）。人眼是否能察觉，需要按 §6 第 1 步确认。
- 实际界面里 Diff 默认折叠未改动行（`contextLines` 默认 3），需要滚过的行数远少于 2000；全部展开 2000 行是最坏情况。
- 发布构建的 macOS 宿主首次编译 6m44s。

### 3.7 项 6：多行输入与中文输入法

- 已自动化：`app.type` 在 macOS 宿主上输入三行文字，`value` 长度 32，`onChange` 正常，发送按钮按 `disabled` 状态切换。
- `onCompositionChange({ composing, text })` 已接上：组合中时输入框下方显示 `Composing: …` / `输入法组合中：…`，并在终端打印 `[spike] ime composing=… text=…`。
- 拼音候选词位置、组合态下划线、回车与空格上屏、组合中按退格这些只能人工验证，步骤见 §6 第 4 步。

### 3.8 项 7：ext crate 与根 workspace

在 `spikes/nsh-mixed/` 搭了模仿本项目的父 workspace（根 `Cargo.toml` + `crates/demo-core` + `app/ext/s1-spike-native`），`demo-core` 用 `version.workspace = true` 等继承字段。分别试了两种方案：

**A. 路径依赖（当前 ARCHITECTURE 的写法）**：ext crate 保留模板自带的空 `[workspace]`，父 workspace `exclude = ["app/ext"]`，ext crate 写 `demo-core = { path = "../../../crates/demo-core" }`。

- `nsh check`、`nsh build`、`nsh test`、`nsh run`（macOS）全部通过，主 Demo 就是这个方案。
- 继承字段在 NSH 生成的 `.nsh/rust` workspace 里也能正确解析。
- `nsh run` 会监听路径依赖：改 `demo-core` 一行，3.1 s 后重建并重启。

**B. 成为父 workspace 成员**：删掉 ext crate 的 `[workspace]`，加入父 workspace `members`，去掉 `exclude`（在 scratch 副本里做，未改 Demo）。

- `cargo metadata` 显示两个成员；`nsh check`（其中的 `cargo check` 落在父 workspace 上下文，用根锁和根 `target/`）、`nsh build`、`nsh test`（重新编 headless runner 3m10s，7 个用例全过）都通过。
- 未在 B 下单独跑 macOS 宿主；headless runner 与 macOS 宿主都在同一个 `.nsh/rust` workspace 里以绝对路径依赖 crate，机制相同。
- 代价：根 workspace 的 `cargo check --workspace` / `cargo test --workspace` 会把 NSH 依赖（ext 锁里 174 个包）一起编译，Daemon 与中继的开发者也要承担；根 workspace 的 lints 只对写了 `[lints] workspace = true` 的成员生效。

**锁文件**（两种方案共同的事实）：

| 锁文件 | A 方案 | B 方案 | 作用 |
| :--- | :--- | :--- | :--- |
| 根 `Cargo.lock` | 有（只含根成员） | 有（含 ext crate 及 NSH 依赖） | 根 workspace 的构建与 `cargo check` |
| `app/ext/<crate>/Cargo.lock` | 有（174 个包） | 无 | 只供 ext crate 目录里的 `cargo check` |
| `app/.nsh/rust/Cargo.lock` | 有（658 个包） | 有 | **宿主、headless runner、发布包实际使用的版本** |

- 第三份由 NSH 生成，位于被 `.gitignore` 整个忽略的 `.nsh/` 下。
- 实验：把 ext 锁（A）或根锁（B）里的 tokio 钉到 1.50.0，宿主锁保持 1.54.1 不变；删掉宿主锁重新生成，仍解析为 1.54.1。也就是说**宿主锁既不跟随 ext 锁，也不跟随根锁**，B 方案下 `cargo check` 与宿主构建还会用到不同版本。
- 因此「两份锁文件对共享依赖的版本一致性由 CI 检查」应改为比对根锁与 `app/.nsh/rust/Cargo.lock`，并把后者纳入版本控制（`app/.gitignore` 加 `!.nsh/rust/Cargo.lock`）；对一致性要求高的依赖在 `s1-native` 的 `Cargo.toml` 里用 `=` 钉版本。

**建议**：保持 A 方案（与 ARCHITECTURE 一致），隔离 NSH 依赖；B 方案可行但收益只是少一份几乎无用的 ext 锁。

### 3.9 项 8：Web 目标

**构建前提**：

- `rustup target add wasm32-unknown-unknown`。
- 第一次 `nsh run --target web` 在编译 `zstd-sys`（NSH 运行时的依赖，构建脚本要编 C）时失败：`failed to find tool "llvm-ar"`。macOS 自带的 Apple clang 已含 wasm32 后端，只缺 `llvm-ar`。
- 没有装 Homebrew 的 llvm（文档推荐的做法），改用 `rustup component add llvm-tools`，再只在命令上设置 `AR_wasm32_unknown_unknown=~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar`，构建通过。全程只写用户目录。
- 首次编译 Web 开发运行时 2m13s，之后增量约 0.9 s。

**`cfg` 裁剪**：

- `tokio` 写在 `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`；Unix Socket 探测、`std::thread` 生产者、跨线程写 Signal 的探针都放在 `cfg(not(target_arch = "wasm32"))` 后，wasm 下各有一个返回 `unsupported` 或退回 task 模式的分支。
- wasm 构建通过；状态栏显示 `wasm32`、`socket probe: unsupported`，「Start stream」自动退回引擎任务模式，60 批/秒。
- 一个细节：只在原生分支用到的类型若不一起加 `cfg`，wasm 构建会报 dead_code 警告，已修正。

**在浏览器里可用**：

- `nsh test App.test.tsx --target web`（headless Chrome）7 个用例全部通过，覆盖语言切换、缺键、流式、前插、对话框。
- Web 走查截图（41–45）：流式、表格、代码块、滚动后保持位置、菜单、中文、深色都与 macOS 一致。引擎与生产都在 `ThreadId(1)`，即单线程。
- 没有测 Web 上的帧率（Web 目标不提供 `--fps` 浮层）。

**开发内环**（用独立配置目录的 headless Chrome 打开开发页，经 DevTools 协议读页面控制台计时）：

| 改动 | 结果 |
| :--- | :--- |
| 改 TSX 一行 | +408、+61、+58、+70、+60 ms |
| 改 nshm crate 一行 | +5.9、+3.5、+3.4 s（运行时增量编译约 0.9 s，然后整页重载） |
| 保存 `app.yml` | 15 秒内不生效；下一次保存 TSX 时带上（+216 ms），与 macOS 相同 |

- 文档说开发页会把应用日志发到终端，0.7.2 实测终端只有连接与重建记录，`console.log` 只出现在浏览器控制台。

### 3.10 项 9：国际化

| 子项 | 结果 |
| :--- | :--- |
| `t(key, params)` | 正常，`%{name}` 替换正常 |
| 运行时切换 | 通过菜单 `setLocale("zh-CN")` / `setLocale("en")` / `setLocale(null)`，界面立即切换（headless 用例 + macOS 截图 09、12） |
| 回退 | `zh-CN` 缺的键回退到 `en`（`probe.onlyEn` 显示 `English fallback text`） |
| 两种语言都缺 | 显示 `en.probe.missing` / `zh-CN.probe.missing`，与 §13.7 一致；同时宿主日志打 `warn i18n: no translation for "probe.missing" in en …`，可被 CI 抓取 |
| 保存 `app.yml` 热更新 | **不生效**。macOS 上 `nsh run` 期间改了 4 次 `app.yml`，15 秒内没有任何重建日志；下一次保存 TSX 时新文案才出现，而且那次是整页重载（`loading build 18` 并重新执行入口），不是热更新 |
| 默认英文与测试 | 启动时强制 `setLocale("en")` 后，`open("./App.tsx", { locale: "zh-CN" })` 仍显示英文。要测中文，需用 `open(…, { storage: { locale: "zh-CN" } })` 预置保存的选择 |
| 首帧 | 保存的语言从异步的 `Storage` 读出，启动先按 `en` 渲染再切换，冷启动可能闪一下英文（未人工确认） |

### 3.11 项 10：自建组件层

`src/ui/` 里三个组件只依赖 `nsh/base` 的 `Button`、`Menu`/`MenuItem`/`MenuSeparator`/`Submenu`、`Dialog`，样式全部是令牌类名。实际用到并被 `nsh build` 识别的入口：

| 组件 | 部件入口 | 状态变体 |
| :--- | :--- | :--- |
| Button | `class`、`classList`；`selected`、`busy`、`disabled` 属性 | `hover:`、`active:`、`selected:`、`disabled:`、`focus-visible:`（`ring-focus`）、`group` + `group-hover:`、`group-selected:` |
| Menu | `trigger`、`popupClass`、`popupStartingClass`、`popupEndingClass`、`backdropClass`；条目 `class`、`indicatorClass`、`indicator` | 触发器 `aria-expanded:`、`group-aria-expanded:`；条目 `hover:`、`focus:`、`active:`、`checked:`、`group-checked:`、`disabled:` |
| Dialog | `class`、`backdropClass`、`animation="fade"`、`accessibilityLabel` | — |

- 令牌：`text-text-1`、`bg-surface-2`、`border-line-1`、`bg-ink/20`（自定义令牌加透明度修饰）、`rounded-(--radius-menu)` 都可用。
- 菜单截图（08、12）里勾选指示、次行说明、子菜单、禁用项、底注、入场过渡都正常；对话框截图（10）遮罩与圆角正常。
- `Menu` 的 `backdropClass` 只在以底部抽屉呈现时生效（手机），桌面弹出菜单没有遮罩。
- 没有图标体系，子菜单箭头临时用旋转的边框 View 画，没有用字符。
- 悬停、按下、键盘 Tab 焦点环需要人工确认，见 §6 第 5 步。

### 3.12 项 11：渐隐遮罩与脉动

- 渐隐：Tailwind 不支持任意属性，`maskImage` 只能写在 `style` 里：`style={{ maskImage: \`linear-gradient(to right, ${token("ink")} 70%, transparent)\` }}`。遮罩只用透明度，色值用 `token()` 取，不违反「不写原始色值」。文字用 `line-clamp-1 text-clip` 截断，不出现省略号。macOS 浅色、深色截图都正确渐隐。
- 各目标：macOS 通过；Web 上遮罩生效（中文标题逐字渐隐，截图 45），但英文标题在 `line-clamp-1` 下按单词边界换行，第二行被裁掉，可见文字停在一个完整单词后、渐隐区里是空白，效果不如 macOS 的逐字裁切；Windows、GPUI 按文档不绘制 `maskImage`（本机无法验证）。由于用了 `text-clip`，不绘制遮罩的目标上会出现硬切边，需要按平台改回 `text-ellipsis`。
- 脉动：`animate-pulse` 被识别，用 `classList` 按运行状态开关；流式光标同样脉动。静态截图无法证明动画在跑，需人工确认，见 §6 第 6 步。

### 3.13 项 12：改动到生效的时间

均在 `nsh run`（macOS 宿主）运行中测量，时间起点是写文件的时刻，终点是新代码在宿主里打出的日志时间戳。

| 改动 | 次数 | 结果 |
| :--- | :--- | :--- |
| 改 TSX 模块里的一行（`src/hot.ts`） | 5 | 模块重新执行 +127、+66、+58、+59、+59 ms；宿主日志 `hot update applied in ~230 µs` |
| 改组件文件里的一行（`StatusBar.tsx`） | 5 | 组件重新渲染 +54、+65、+57、+46、+64 ms |
| 改 nshm crate 里的一行（`probe.rs`） | 3 | 应用以新代码重启 +3.8、+2.7、+2.8 s（增量编译 crate 0.4–0.8 s + 链接宿主 0.8–1.5 s + 启动） |
| 改父 workspace 里路径依赖的一行（`demo-core`） | 1 | +3.1 s，同样被监听并重启 |

- TSX 改动保留其他组件的状态；Rust 改动重启进程，所有状态丢失。
- 首次构建：`nsh check` 3m04s，headless 测试 runner 3m01s，macOS 开发宿主 1m53s（已有部分缓存）。之后 `nsh check` 1.5 s、`nsh test` 约 6 s。
- REVIEW.md §1.1 曾以「改一行界面到看见结果」5 秒为界衡量纯 Rust 模板。本次没有另建纯 Rust 模板工程；mixed 里改 nshm crate 一行同样是「增量编译一个 crate + 链接宿主 + 重启」，2.7–3.8 s 可作为纯 Rust 模板改界面耗时的近似，落在 5 秒内。差别在于重启后页面状态全部丢失，要重新点到原来的界面，而 TSX 改动约 60 ms 且保留状态。

---

## 4. 文档与实测的差异

### 4.1 安装

按 `/docs/installation` 的 macOS 方式：先下载 `https://nsh.dev/install.sh` 检查内容（只下载 release 包、校验 SHA-256、解压到 `~/.nsh`、链接 `~/.local/bin/nsh`），再执行。没有用到 sudo，没有改系统配置。另外为 Web 目标执行了 `rustup target add wasm32-unknown-unknown` 与 `rustup component add llvm-tools`（都写入 `~/.rustup`），没有装 Homebrew 包，没有改 shell 配置或 PATH。

### 4.2 差异清单

| # | 文档说法 | 0.7.2 实测 |
| :--- | :--- | :--- |
| 1 | 带 `cx` 的模块函数返回 `Signal<T>`，TSX 得到 `Accessor<T>`（`/docs/nshm`、`mixed.md`） | 不存在，编译报 `Signal<T>: Ret` 未实现。main 分支 #3652（2026-11-29）才加入 |
| 2 | `nsh test --attach` 可驱动正在运行的 `nsh run` 窗口（`tooling.md`、测试文档） | 0.7.2 没有这个参数：`unexpected argument '--attach'` |
| 3 | 保存 `locales/` 下的文件会像保存代码一样重建（`/docs/i18n`） | macOS 与 Web 的 `nsh run` 都不监听 `locales/`；下一次 TSX 保存时才带上，macOS 上那次是整页重载 |
| 4 | Web 构建需要 `clang` 与 `llvm-ar`，macOS 上建议 Homebrew 的 llvm | 属实。Apple clang 即可，只缺 `llvm-ar`；用 `rustup component add llvm-tools` 提供的 `llvm-ar` 配合 `AR_wasm32_unknown_unknown` 也行，不必装 Homebrew llvm |
| 5 | `nsh run --target web` 的开发页把应用日志发到终端（`/docs/web`） | 终端看不到 `console.log`，只在浏览器控制台里 |

另有几处文档没写、实测得到的事实：

- 宿主实际在 `app/.nsh/rust/` 下生成一个独立 Cargo workspace（`describe`、`test`、`macos-host`、`web` 等十几个成员）来编译，ext crate 以绝对路径依赖进去，这个 workspace 有自己的 `Cargo.lock`，而 `.nsh/` 被模板的 `.gitignore` 整个忽略。
- 无文档注释的导出每条命令都会打一行 `warn … exports items without a doc comment`，不阻断构建，也没有开关关掉。
- `nsh test` 的单个宿主步骤上限 30 秒（`the host did not take the step in 30 s`），`app.scroll` 固定每帧 10 pt，长距离滚动要拆成多步；stdin 步骤整体也只有 30 秒。
- `nsh run --fps` 的性能浮层固定在窗口右上角，会挡住那里的控件，测试点击也会被它截走。
- 测试运行器读不到外部 shell 的环境变量（`process.env` 为空）。

---

## 5. 对 ARCHITECTURE §13 与 FRONTEND §10 的修改建议

只是建议，未改动这两份文档。

### 5.1 ARCHITECTURE

1. **§13.2 桥接契约**：
   - 访问器（Accessor）依赖 NSH 0.7.2 之后的版本。二选一：等含 #3652 的发布版；或在 0.7.2 上改为「同步 `snapshot()` + `onX(listener) -> Stop`」，由 `src/store` 镜像成 signal。建议现在就按后者写，`src/store` 对外只暴露读取函数，日后换成 Accessor 时 features 不用改。
   - 不建议为此切到 nightly：mixed 应用即使用 nightly CLI，crate 仍取 crates.io 上最近发布版；要用 main 只能 `--nsh-source` 指向源码检出。
   - 流式条目：实测 15 KB 以内整串推送与推增量差别很小（§3.2.1），两种都可以。仍建议默认推增量（追加的文本片段，TSX 拼接），整条只在结束或重连补齐时推一次，给更长的回复和终端输出留余量。
2. **§13.3 线程模型**：
   - 写明「自有线程不能写 Signal，也不能持有 Callback；用跨线程通道把数据交给引擎线程上的 `spawn` 任务」。
   - 补一条：`Signal<T>` 实现了 `Send`，误用只会在运行时 panic，需要在评审清单或测试里覆盖。
   - 「16 ms 合并」可保留为可选：实测不合并、每批一次写入在 60 批/秒下没有压力。
3. **§5 仓库结构与锁文件**：
   - 路径依赖方案可用，ext crate 依赖根 workspace 的 crate 能构建、能被 `nsh run` 监听。
   - 「两份锁文件」实际是三份：根 `Cargo.lock`、`app/ext/s1-native/Cargo.lock`（只供 `cargo check`）、`app/.nsh/rust/Cargo.lock`（真正决定宿主与发布包的版本）。第三份默认被忽略，且重新生成时按最新版本解析、不沿用 ext 的锁。建议在 `app/.gitignore` 加 `!.nsh/rust/Cargo.lock` 提交它，CI 比对根锁与它的共享依赖版本；关键依赖在 `s1-native` 的 `Cargo.toml` 里用 `=` 钉住。
   - workspace 成员方案见 §3.8。
4. **§13.5 开发内环**：
   - Web 目标可以作为内环：同一工程、同一份 TSX，TSX 热更新约 60 ms，Rust 改动约 3.5 s。
   - 开发环境要求补上 `wasm32-unknown-unknown` 目标和 `llvm-ar`（Homebrew llvm，或 rustup `llvm-tools` + `AR_wasm32_unknown_unknown`），写进开发者上手文档；`CC` 用 Apple clang 即可。
   - 浏览器端日志只在浏览器控制台，不在 `nsh run` 终端，调试习惯要相应调整。
   - 「Web 与原生差异最大」得到印证：同样的 `line-clamp-1 text-clip` 在 Web 上按单词断开，在 macOS 上逐字裁切；性能数据只能在原生宿主上量。
5. **§13.7 国际化**：
   - 删掉「开发时保存即热更新」，改为「保存 `app.yml` 后需保存任一 TSX 文件或重启 `nsh run` 才生效（0.7.2）」。
   - 测试改为 `open("./App.tsx", { storage: { locale: "zh-CN" } })`，因为启动时强制 `en` 会覆盖 `locale` 选项。
   - 启动顺序：同步 `setLocale("en")`，再异步读 `Storage` 覆盖。冷启动保存为中文时可能先闪英文，需在首次走查时确认；若明显，可把语言选择也放进 Rust 侧同步读取。
   - 缺键时的 `warn i18n: no translation for …` 日志可直接作为 CI 检查的输入，补充 xtask 的静态检查。
6. **§2 工程约定**：NSH 对无文档注释的导出只发 warn，不阻断，「代码不写注释」可以照常执行；在 CI 里过滤这一条 warn 即可。

### 5.2 FRONTEND

1. **§7 令牌**：
   - `theme.json` 是 shadcn 的 `cssVars` 格式（`theme` / `light` / `dark`），值必须是 CSS 颜色。`ink` 写成 `rgb(28 28 30)`，`text-2` 等写成 `rgb(28 28 30 / 0.74)`，不能写成 RGB 三元组。也可以只定义 `ink`，界面里用 `text-ink/74` 这类透明度修饰。
   - `accent` 与 shadcn 自带的 `accent`（悬停高亮底色）同名但语义不同，Demo 改名为 `focus`；`sidebar`、`background`、`destructive` 同名且语义一致，可以直接覆盖。
   - 令牌名 `text-1` 会生成 `text-text-1` 这样的类名，能用但难读；可考虑改为 `fg-1`…`fg-4`。
   - 覆盖 `foreground`、`muted-foreground`、`muted`、`border`、`primary`、`popover` 指向墨色体系，`TextView` 与 `DiffView` 的默认外观就会跟着走（Demo 已这样做，截图里两者都随深色切换）。
2. **§10 NSH 组件映射**：
   - 对话列表：`alignment="bottom"` + `onLoadMoreAtStart` 即可，`maintainVisibleContentPosition` 可以删掉。前插要在 store 里去重。
   - Agent 正文：`TextView` 的 `options.streaming`、`streamingCaret`、`classes` 按部件给样式都已验证。
   - 行级 Diff：「属性待验证」可去掉。已用到 `oldValue`、`newValue`、`language`、`layout`、`expandAll`、`fontSize`、`lineHeight`；文档另有 `patch`、`contextLines`、`renderHunkActions`、`classes`。全部展开 2000 行滚动有偶发长帧（§3.6），工作台里默认保持折叠。
   - 输入框：`onCompositionChange` 存在；macOS 输入法表现待人工确认。
   - 渐隐：写成 `style={{ maskImage }}` 配合 `line-clamp-1 text-clip`，在不绘制遮罩的平台（Windows、GPUI）改回 `text-ellipsis`；Web 上英文会整词截断，若在意可在 Web 上也改回省略号。
   - 脉动：`animate-pulse` 可用。
   - `Text` 的行数限制用 `line-clamp-*` 类，不是属性。

---

## 6. 需要用户手动确认的步骤

在归档提交的检出目录中运行。`nsh run` 打开 macOS 原生窗口（1200 × 800）。需要看帧率时改用 `nsh run --fps`，它的浮层会挡住顶栏右侧的按钮。

```sh
cd spikes/nsh-mixed/app
nsh run
nsh run --fps
```

1. **掉帧感受（项 1、3、5）**：点「Start stream」。流式进行中用触控板在左侧列表快速上下滑动，再在右侧 Diff 上快速滑动；同时在输入框里打字。观察是否有可感知的卡顿。用 `--fps` 运行时浮层的 FPS 应保持在 58 以上。
2. **位置不跳动（项 3）**：流式进行中把列表往上滑到历史区停住，看屏幕上的行是否保持不动；继续滑到最顶端，底部状态栏的行数每次增加 50，看加载时屏幕上的行是否跳动。滑回底部，确认重新贴底跟随。
3. **流式 Markdown（项 4）**：盯着最后一行，确认标题、列表、代码块、表格是逐段出现的，没有整段闪烁或重排，没有一闪而过的 `**`、反引号、表格竖线。
4. **中文输入法（项 6）**：切到「简体拼音」，点击输入框：
   - 输入 `nihao`，候选词窗口应出现在光标附近；输入框下方显示 `Composing: nihao`（中文界面为「输入法组合中：nihao」），组合中的文字带下划线。
   - 按空格选第一个候选上屏，下方恢复为字符数，内容为「你好」。
   - 组合中按退格、方向键选词、按 Esc 取消，确认行为正常；回车在多行输入里应换行。
   - 在流式进行中重复一遍，确认组合态不被打断。
   - 终端会打印 `[spike] ime composing=… text=…`，可以把这几行附在反馈里。
5. **悬停、按下、焦点（项 10）**：鼠标悬停顶栏按钮出现浅底色，按下更深；按 Tab 在顶栏按钮间移动，应出现蓝色焦点环；打开 Options 菜单，用方向键移动、回车选择、Esc 关闭；打开 About 对话框，确认 Esc 和点遮罩都能关闭。
6. **动效（项 11）**：流式进行中顶栏的「Running」和末尾光标应缓慢明暗脉动，停止后不再脉动；顶栏左侧长标题右端应渐隐而不是省略号。
7. **深色与中文**：系统切到深色，或在 Options 里切到简体中文，重复看一遍布局是否完整。
8. **冷启动语言**：在 Options 里选简体中文后退出（Ctrl-C），再 `nsh run`，看启动瞬间是否先闪一下英文。
9. **Web**：

   ```sh
   rustup component add llvm-tools
   AR_wasm32_unknown_unknown=~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar nsh run --target web
   ```

   用浏览器打开 `http://127.0.0.1:8790/`，重复第 1–7 步（Web 上流式走引擎任务模式）。重点看：滚动是否顺滑、中文输入法在浏览器输入框里的组合态、顶栏英文标题的截断效果。

---

## 7. 浏览器实测（2026-11-30）

用 ego-browser（Chromium）驱动 Demo 的 Web 目标（`nsh run --target web --release`），把第 6 节里能在浏览器中验证的项目跑了一遍。帧时间来自页面内 `requestAnimationFrame` 的间隔，位置来自锚点行的 `getBoundingClientRect`。

| 项 | 做法 | 结果 |
| :--- | :--- | :--- |
| 1 流式 60 批/秒 | 「Start on engine task」后连续采样 4–6 秒 | 60.2 fps，帧 p95 17.2 ms，最长 17.7 ms，没有超过 33 ms 的帧 |
| 1 + 3 流式中滚动列表 | 流式进行时来回滚动 25 次 | 帧 p95 17.2 ms，最长 17.7 ms，没有超过 33 ms 的帧 |
| 3 停在历史区 | 滚到历史区停住，流式继续 3 秒 | 锚点行位置始终不变（y=248） |
| 3 前插不跳动 | 停在历史区，点 3 次「Load older」，每次前插 50 行 | 内容高度每次增加 2800 px，滚动位置同步补偿 2800 px，锚点行始终在 y=237，偏移为 0 |
| 3 回到底部 | 滚回底部后流式继续 2.5 秒 | 内容增长 450 px，与底部的距离始终为 0，重新贴底跟随 |
| 4 流式 Markdown | 每帧扫描可见文本中的 `**`、` ``` `、表格竖线 | 4 秒内 0 次命中；截图中标题、列表、行内代码、表格完整 |
| 5 Diff 2000 行 | 全部展开，连续滚到底 | 帧 p95 17.4 ms，约 3% 的帧（64/2129）超过 33 ms，最长 50 ms，与原生端结论一致 |
| 6 输入法（Web） | CDP `Input.imeSetComposition` / `Input.insertText` | 组合态提示、组合中退格、上屏「你好」、回车换行、取消组合都正确，字数统计正确 |
| 10 悬停 | 悬停按钮 | 底色变为 `surface-1` |
| 10 按下 | 按住普通按钮 | **不生效**：`active:bg-surface-2` 没有输出，按下时连悬停底色也被清掉 |
| 10 键盘焦点 | Tab 到按钮 | **不生效**：元素匹配 `:focus-visible`，但 `focus-visible:ring-2 ring-focus` 没有输出任何样式，看不到焦点环 |
| 10 菜单键盘操作 | 焦点在触发器上按回车、方向键、Esc | 回车打开且焦点落在第一项，方向键移动，Esc 关闭 |
| 10 对话框 | 打开后按 Esc、点遮罩 | 两种方式都能关闭 |
| 11 脉动 | 读取「Running」的计算样式 | 带 `nsh-pulse` 动画，透明度在 0.5–1.0 之间变化 |
| 7 深色 + 中文 | 模拟深色并切到简体中文 | 布局完整，中文长标题逐字渐隐 |

仍需在 macOS 原生窗口里人工确认：中文输入法（AppKit 宿主的组合态与候选窗）、滚动手感、按下态与焦点环是否在原生端生效、冷启动是否先闪英文。冷启动这一项本次没测：NSH 0.7.2 同一时间只允许一个 `nsh run` 开发会话，即使端口不同，后启动的也会结束前一个，测试中途 Demo 的服务被前端工程的开发会话顶掉了。

