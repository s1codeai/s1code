# Spike A: NSH Mixed Validation

> **Date**: 2026-11-30
> **Scope**: The 12 validation items of ROADMAP "Spike A".
> **Experiment Archive**: Paths under `spikes/nsh-mixed/` in this document refer to the demo and screenshots in Git commit `1563bbc5e06b4489dbea648fcc0fc08727351bdc`.
> **Environment**: macOS 27.2 (arm64, Mac mini), rustc 1.100.0, Xcode Command Line Tools (full Xcode not installed).
> **NSH Version**: `nsh 0.7.2 (0c29b5e)`, released 2026-11-27; crates are `nsh-core` / `nsh-base` 0.7.2 from crates.io. Installation details in §4.1.

---

## 1. Results

| # | Validation Item | Verdict | Evidence / Data |
| :--- | :--- | :--- | :--- |
| 1 | Rust background thread pushes 60 batches/sec to UI | Pass (feel requires manual check) | Dedicated-thread mode measured 60.0 batches/s on Rust side, 60 callbacks/s on JS side; host stayed at 56–61 fps (mostly 60) during streaming + list scrolling + typing, frame p95 ≤ 9.3 ms, over-budget frames ≤ 1% |
| 2 | Can a dedicated thread push directly to UI | Cannot push directly; "dedicated thread → channel → engine task" works | `Signal::set` panics at runtime on a dedicated thread (`no reactive runtime`); `Callback` contains `Rc` and fails `Send` at compile time; channel path thread-to-engine latency averaged 0.02–0.05 ms, max 1.5 ms |
| 3 | `List` with 500 variable-height rows, stick-to-bottom, prepend older items upward | Pass (visuals require manual check) | Headless prepend of 50 rows gave `shift=50 drift=0.0`; on macOS while parked in history during 7 s of streaming, position stayed at `index=470 offset=56.0`; scrolling back to bottom resumed sticking; scrolling to top triggered 6 consecutive prepends |
| 4 | `TextView` streaming Markdown with code blocks | Pass (visuals require manual check) | As text grew from 130 to 22,607 chars, mounted items per commit stayed steady at 10–12 regardless of document length; screenshots show complete headings, lists, code blocks, and tables with no leftover markers |
| 5 | `DiffView` with 2,000 lines | Requires manual check (release build essentially meets bar) | Continuous scroll through all 2,000 lines expanded: debug build 51–56 fps with one ~75 ms long frame per second; `--release` host 55–60 fps (mostly 59), frame p95 ≤ 6.7 ms, still 1–2 frames/s at 25–54 ms, 0–3% over-budget |
| 6 | Multi-line `Input` with macOS Chinese IME | Requires manual check | Multi-line input, `onChange`, and keystrokes passed automated checks; `onCompositionChange` is wired and logs events; composition styling and candidate window can only be verified manually |
| 7 | nshm crate under `ext/` depends on root workspace crate; whether it can be a workspace member | Pass (both approaches build) | Path dependency: check / build / test / run all pass, and editing the path dep triggers rebuilds; workspace member: check / build / test all pass. Actual host versions are determined by the NSH-generated, gitignored `app/.nsh/rust/Cargo.lock`, which follows neither the ext lock nor the root lock |
| 8 | Same project with `--target web`, networking code stripped via `cfg` | Pass (needs one local tool) | Builds after installing `wasm32` target and providing `llvm-ar`; tokio and Unix socket code gated by `cfg(not(target_arch = "wasm32"))` are cleanly stripped and wasm branches take effect; all 7 tests pass in headless Chrome; TSX hot reload 58–70 ms, Rust edits 3.4–5.9 s |
| 9 | `locales/app.yml` hot reload, runtime switching, missing-key display | Partial pass | Runtime switching and missing-key display (`en.probe.missing`) match §13.7; **saving `app.yml` does not trigger hot reload** (on both macOS and Web) and only takes effect on the next TSX save, which causes a full reload on macOS |
| 10 | Custom `ui/Button`, `ui/Menu`, `ui/Dialog` | Pass (hover and focus require manual check) | Every class slot and state variant used was recognized (`nsh build` had zero unknown classes); menu checkmarks, secondary descriptions, submenus, disabled items, dialog fade-in and scrim rendered properly in light/dark and EN/ZH screenshots |
| 11 | Text fade-out mask and opacity pulse | Works on macOS and Web; pulse motion requires manual check | `maskImage` works in both macOS and Web screenshots, but on Web English text wraps at word boundaries and drops whole words, leaving the fade region blank; docs note Windows and GPUI do not draw it; `animate-pulse` is recognized and toggles by state on both targets |
| 12 | Edit one line of TSX / one line of Rust to seeing the result | Recorded | TSX: component re-render 46–65 ms (module re-execution 58–127 ms); Rust: nshm crate 2.7–3.8 s, path dependency in parent workspace 3.1 s, with full state loss |

**Overall**: The mixed architecture can proceed. Items 1, 3, and 4 meet the bar on automated data and do not trigger the condition to switch to a pure-Rust template; item 6 requires manual confirmation; occasional long frames during long Diff scrolling in item 5 need human judgment on acceptability. What needs updating is the bridge contract (§3.1): ARCHITECTURE §13.2's assumption that "Rust returns a `Signal` and TSX receives an `Accessor`" does not exist in 0.7.2.

---

## 2. What the Demo Built

The project layout mirrors this repository:

```text
spikes/nsh-mixed/
├── Cargo.toml                    Disposable parent workspace, members = crates/demo-core, exclude = app/ext
├── crates/demo-core/             Pure Rust: deterministic rows, Markdown reply, chunker, 2000-line diff text
└── app/                          Generated by nsh init --template mixed and customized
    ├── nsh.json                  "theme": "theme.json"
    ├── theme.json                FRONTEND §7 tokens (shadcn cssVars format)
    ├── locales/app.yml           en + zh-CN, intentionally leaving one en-only key and one key missing in both locales
    ├── App.tsx / App.test.tsx    Entry point and 7 headless tests
    ├── visual/                   Scripted walkthrough on macOS and Web hosts (screenshots, scrolling, --fps), auto-skipped in headless
    ├── src/ui/                   Button, Menu, Dialog (built only on nsh/base, colors via tokens only)
    ├── src/features/             Header, Timeline, Composer, DiffPane, StatusBar
    ├── src/store/spike.ts        Thin wrapper over nshm: subscribes to Rust pushes and mirrors into TSX signals
    └── ext/s1-spike-native/      nshm crate: Stream, Timeline, Probe, Fixtures modules
```

`spikes/nsh-mixed/shots/` in the archive commit stores screenshots numbered 03, 04, 05, 08, 10, 12, 21, 22, 41, and 45; the rest are only generated during test runs.

A single screen includes: on the left, a 501-row variable-height `List` (500 history rows + 1 streaming reply row, `alignment="bottom"`, `onLoadMoreAtStart` prepending 50 rows each time) whose last row is a `TextView` streaming Markdown; at bottom left, a multi-line `Input`; on the right, a 2,000-line `DiffView` (`unified`, `expandAll`); in the top bar, a long title with `maskImage` fade-out, a running indicator with `animate-pulse`, and custom Button / Menu / Dialog; in the bottom status bar, Rust and JS batch rates, end-to-end latency, thread names, row count, build tag, socket probe, and three i18n probes.

Streaming data has two sources:

- **thread**: a `std::thread` produces chunks at 60 batches/s and sends them via `tokio::sync::mpsc` to a `spawn`ed task on the engine thread, which updates `thread_local` state and calls `Callback::post` into TSX.
- **task**: a `spawn` + `timer_until` task directly on the engine thread, which also works on Web.

The code follows repository conventions: zero comments, all UI copy via `t(key)`, colors solely from `theme.json` tokens, and no `nsh-longbridge` imports.

---

## 3. Item-by-Item Details

### 3.1 Prerequisite: 0.7.2 Lacks "Return a Signal, Receive an Accessor"

The NSH docs (`/docs/nshm`, skill reference `mixed.md`) state that a module function taking `cx` can return `Signal<T>` and TSX receives a read-only `Accessor<T>`. Writing it that way fails to compile on 0.7.2:

```text
error[E0277]: the trait bound `nsh_core::element::Signal<StreamState>: Ret` is not satisfied
```

Investigation: this feature landed on `main` on 2026-11-29 in `core: Return a Rust Signal or Memo to TSX as a tracked Accessor (#3652)`, after v0.7.2 (2026-11-27). The `mixed.md` at the v0.7.2 tag does not contain that section, and `nsh-macros` 0.7.2 has no handling for `Signal` return values. The docs site tracks `main` and runs ahead of the released version.

The demo therefore used the pattern already available in 0.7.2:

- Rust: store state in `thread_local`, export a synchronous `snapshot()` and `on_change(listener: Callback<T>) -> Stop`, and call `post` on each listener whenever state changes.
- TSX: `src/store` takes an initial snapshot at startup, registers a listener, and mirrors pushed updates into its own signal.

On the TSX side, `Stop` has type `() => void`. Per the docs, it is automatically disposed with the caller's owner (component, or module on hot reload), so listeners do not need manual cleanup; disposal timing was not separately verified here.

### 3.2 Item 1: 60 Batches per Second

Segmented readings from the macOS host (`nsh test --target macos --fps -v`, 1200 × 800 window), taking one `--fps` line per second in each phase:

| Phase | fps | Max Frame p95 | Max Single Frame | Over-Budget Frames | CPU |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Streaming, parked at bottom | 59–61 | 6.2 ms | 23.5 ms (first startup frame) | ≤ 1% | 33–36% |
| Streaming + scrolling list up | 59–60 | 8.0 ms | 9.6 ms | 0% | 35–44% |
| Streaming + parked in history | 60 | 6.8 ms | 8.8 ms | 0% | 34–38% |
| Streaming + scrolling list down | 60 | 9.3 ms | 10.6 ms | 0% | 36–55% |
| Streaming + multi-line typing | 56–60 | 7.3 ms | 9.5 ms | 0% | 37–39% |

- Rates on both sides: Rust measured 59.8–60.9 batches/s; JS received 59–61 pushes/s.
- Latency: producer thread to engine-thread write averaged 0.02–0.05 ms, max 1.5 ms; producer thread to JS callback execution ≤ 1 ms (`Date.now()` resolution).
- Payload: defaults to pushing deltas only (2–12 chars per batch), concatenated in TSX. Comparison with "replace full text" mode is in §3.2.1.
- The host ran a dev build (deps at `opt-level = 3`, this crate at `opt-level = 0`); release builds will only be faster.
- The subjective feel of "no dropped frames" requires human visual confirmation; see §6 step 1.

#### 3.2.1 Full-Text Push Comparison

Switching to "Replace full text" in Options pushes the entire reply string on every batch (tested up to 14.7 KB across the bridge 60 times/s):

| Mode | fps | Frame p95 | Over-Budget Frames | JS Commit p95 | CPU |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Push deltas | 59–61 | ≤ 9.3 ms | 0% | 0.26–0.35 ms | 33–44% |
| Push full text (up to 14.7 KB) | 59–60 | ≤ 8.5 ms | 0% | 0.27–0.41 ms | 35–41% |

At this scale the difference is tiny, so pushing a single item's full string is acceptable; for long replies or terminal output tens of KB or larger, pushing deltas remains safer.

### 3.3 Item 2: Can a Dedicated Thread Push Directly

Three experiments:

1. **Moving `Callback` into `std::thread`**: fails to compile (`Rc<dyn CallbackHandle>` cannot be sent between threads safely).
2. **Moving `Signal` into `std::thread` and calling `set`**: compiles (`Signal<T>` is just a `Copy` handle ID and implements `Send`), but panics at runtime:

   ```text
   thread '<unnamed>' panicked at nsh-core-0.7.2/src/element/reactive.rs:164:9:
   no reactive runtime: signals are used on the engine thread, while components run
   ```

   The engine-side value remains unchanged (`engine_value=0`). Because the **compiler does not catch this**, it must be guarded by code review or tests.
3. **Dedicated thread → `tokio::sync::mpsc` → `spawn`ed task on engine thread**: works. `nsh-core`'s executor explicitly states "Wakers may fire on any thread: they wake the engine"; the task updates state and calls `post`. The status bar displays engine thread name `nsh-engine` and producer thread name `spike-producer-1`, confirming writes occur on the engine thread.

Conclusion: ARCHITECTURE §13.3's model holds, and `background` is not the only entry point—any channel capable of waking a `Waker` across threads can bridge a dedicated thread (including the daemon connection thread) onto the engine thread.

### 3.4 Item 3: 500-Row Variable-Height List

- Data: 500 deterministically generated user bubbles, step rows, and agent paragraphs (1–9 sentences), plus 1 streaming reply row; `keyExtractor` uses row id; `estimatedItemSize=56`.
- Stick-to-bottom: `alignment="bottom"` alone is sufficient; `maintainVisibleContentPosition` is not needed. Screenshots 03 and 05 show the streaming caret staying pinned above the composer.
- Parked mid-history: while streaming on macOS, scrolling up 3,000 pt into history and calling `measureScrollPosition()` once per second produced `index=470 offset=56.0` for 7 consecutive readings; scrolling up only 1,200 pt to park inside the streaming row likewise held steady at `offset=98.0`. Scrolling back to the bottom resumed sticking.
- Prepending: triggered by button in headless mode, measured `before=492/221.0 after=542/221.0 shift=50 drift=0.0`—zero movement. On macOS, continuously scrolling to the top with a trackpad gesture automatically triggered `onLoadMoreAtStart` 6 times (row count 501 → 801), with `shift` of 49–50 and `drift` of −38 to +69 pt per trigger. Each measurement spanned ~3–4 frames while the gesture continued scrolling at 10 pt/frame, matching the gesture displacement rather than list jumping. Whether it "looks jumpy" requires human eyes; see §6 step 2.
- Note: after a prepend, `onLoadMoreAtStart` keeps firing if still within the threshold, so the store must deduplicate with a `loading` flag (done in the demo).

### 3.5 Item 4: Streaming Markdown

- Usage: `<TextView markdown={text()} options={{ streaming: running }} streamingCaret={…} classes={…} />`.
- Evidence: `items` (mounted items per commit) in each `--fps` reading stayed steady at 10–12 as the text grew from 130 to 22,607 characters, confirming each batch only rebuilds the active block without re-laying out completed blocks.
- Screenshots 03–05 and 08 show complete headings, lists, inline code, syntax-highlighted code blocks, and tables, with no stray `**`, backticks, or table pipes.
- Visually confirming "appears incrementally without whole-paragraph flicker" requires human review; see §6 step 3.

### 3.6 Item 5: 2,000-Line DiffView

- Config: ~2,000 lines each for `oldValue` / `newValue` (one edit, deletion, or addition every 40 lines), `language="rust"`, `layout="unified"`, `expandAll` (unfolded, actually scrolling across 2,000+ lines), font size 12 / line height 19.
- Method: `app.scroll("id:diff", 15000)` and back, scrolling continuously at 10 pt/frame for ~25 s while reading `--fps`.

| Host | fps | Frame p95 | Longest Frame/s | Over-Budget Frames | Mounts/s | CPU |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Dev build, while streaming | 51–60 | ≤ 19.8 ms | up to 70 ms | ≤ 6% | — | 36–62% |
| Dev build, scroll only | 51–56 | 7.9–16.8 ms | 67–78 ms | 2–6% | ~950 | 40–54% |
| Release build (`--release`), scroll only | 55–60 (mostly 59) | 1.5–6.7 ms | 15–54 ms | 0–3% | ~950 | 7–24% |

- Average frames in the release build are very light, though 1–2 frames/s still take 25–54 ms, likely from batch-mounting new rows (~950 mounts/s). Whether this is perceptible requires confirmation per §6 step 1.
- In the real UI, diffs fold unchanged lines by default (`contextLines` defaults to 3), so far fewer than 2,000 lines are scrolled; fully expanding 2,000 lines is worst-case.
- First release build of the macOS host took 6m44s.

### 3.7 Item 6: Multi-Line Input and Chinese IME

- Automated: `app.type` entered three lines on the macOS host (`value` length 32), `onChange` worked, and the send button toggled according to `disabled`.
- `onCompositionChange({ composing, text })` is wired: during composition, `Composing: …` / `输入法组合中：…` appears below the input and `[spike] ime composing=… text=…` is logged to the terminal.
- Pinyin candidate-window placement, composition underline, committing with Space/Enter, and Backspace during composition can only be verified manually; see §6 step 4.

### 3.8 Item 7: ext Crate and Root Workspace

Set up a parent workspace mirroring this repository under `spikes/nsh-mixed/` (root `Cargo.toml` + `crates/demo-core` + `app/ext/s1-spike-native`), with `demo-core` using workspace-inherited fields such as `version.workspace = true`. Tested two approaches:

**A. Path dependency (current ARCHITECTURE approach)**: the ext crate keeps the template's empty `[workspace]`, the parent workspace sets `exclude = ["app/ext"]`, and the ext crate declares `demo-core = { path = "../../../crates/demo-core" }`.

- `nsh check`, `nsh build`, `nsh test`, and `nsh run` (macOS) all pass; the main demo uses this setup.
- Workspace-inherited fields resolve properly inside NSH's generated `.nsh/rust` workspace.
- `nsh run` watches path dependencies: editing one line in `demo-core` triggers a rebuild and restart after 3.1 s.

**B. Member of the parent workspace**: remove `[workspace]` from the ext crate, add it to the parent workspace `members`, and remove `exclude` (tested in a scratch copy without modifying the demo).

- `cargo metadata` lists both members; `nsh check` (whose `cargo check` runs in the parent workspace context using the root lockfile and root `target/`), `nsh build`, and `nsh test` (rebuilding the headless runner took 3m10s; all 7 tests passed) all pass.
- Did not separately run the macOS host under B; both the headless runner and macOS host depend on the crate by absolute path inside the same `.nsh/rust` workspace, so the mechanism is identical.
- Trade-off: `cargo check --workspace` / `cargo test --workspace` at the root compiles all NSH dependencies (174 crates in the ext lockfile), which daemon and relay developers also have to pay; root workspace lints only apply to members that opt into `[lints] workspace = true`.

**Lockfiles** (facts common to both approaches):

| Lockfile | Approach A | Approach B | Role |
| :--- | :--- | :--- | :--- |
| Root `Cargo.lock` | Yes (root members only) | Yes (includes ext crate and NSH deps) | Root workspace builds and `cargo check` |
| `app/ext/<crate>/Cargo.lock` | Yes (174 packages) | No | Used only for `cargo check` inside the ext crate directory |
| `app/.nsh/rust/Cargo.lock` | Yes (658 packages) | Yes | **Versions actually used by the host, headless runner, and release bundles** |

- The third lockfile is generated by NSH inside `.nsh/`, which is ignored as a whole by `.gitignore`.
- Experiment: pinning `tokio` to 1.50.0 in either the ext lockfile (A) or root lockfile (B) left the host lockfile at 1.54.1; deleting the host lockfile and regenerating it still resolved to 1.54.1. In other words, **the host lockfile follows neither the ext lockfile nor the root lockfile**, and under B `cargo check` and host builds can even use different versions.
- Therefore, "CI checks version consistency of shared dependencies across the two lockfiles" should be changed to compare the root lockfile against `app/.nsh/rust/Cargo.lock`, tracking the latter in Git (adding `!.nsh/rust/Cargo.lock` to `app/.gitignore`); dependencies requiring strict alignment should be pinned with `=` in `s1-native`'s `Cargo.toml`.

**Recommendation**: Stay with Approach A (matching ARCHITECTURE) to isolate NSH dependencies; Approach B works, but its only benefit is dropping one mostly unused ext lockfile.

### 3.9 Item 8: Web Target

**Build prerequisites**:

- `rustup target add wasm32-unknown-unknown`.
- The first `nsh run --target web` failed while compiling `zstd-sys` (a dependency of the NSH runtime whose build script compiles C): `failed to find tool "llvm-ar"`. macOS's bundled Apple clang already includes the wasm32 backend and only lacks `llvm-ar`.
- Rather than installing Homebrew's llvm (the docs' recommendation), ran `rustup component add llvm-tools` and set `AR_wasm32_unknown_unknown=~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar` per command; the build succeeded while writing only inside the user directory.
- First build of the Web dev runtime took 2m13s; incremental rebuilds afterwards took ~0.9 s.

**`cfg` stripping**:

- Placed `tokio` under `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`; gated the Unix socket probe, `std::thread` producer, and cross-thread Signal-write probe behind `cfg(not(target_arch = "wasm32"))`, with wasm branches returning `unsupported` or falling back to task mode.
- The wasm build passed; the status bar displays `wasm32` and `socket probe: unsupported`, and "Start stream" automatically falls back to engine-task mode at 60 batches/s.
- Minor detail: types used only in native branches emit `dead_code` warnings under wasm unless also gated with `cfg`; fixed.

**Browser usability**:

- `nsh test App.test.tsx --target web` (headless Chrome) passed all 7 tests covering locale switching, missing keys, streaming, prepending, and dialogs.
- Web walkthrough screenshots (41–45): streaming, tables, code blocks, scroll-position preservation, menus, Chinese, and dark mode all match macOS. Both engine and producer run on `ThreadId(1)` (single-threaded).
- Did not measure frame rate on Web (the Web target has no `--fps` overlay).

**Inner dev loop** (opening the dev page in headless Chrome with an isolated profile and reading console timestamps via DevTools Protocol):

| Edit | Result |
| :--- | :--- |
| Edit one line of TSX | +408, +61, +58, +70, +60 ms |
| Edit one line of nshm crate | +5.9, +3.5, +3.4 s (incremental runtime compile ~0.9 s, followed by full page reload) |
| Save `app.yml` | No effect within 15 s; picked up on the next TSX save (+216 ms), matching macOS |

- The docs claim the dev page forwards app logs to the terminal, but in 0.7.2 the terminal only shows connection and rebuild logs while `console.log` appears only in the browser console.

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

### 3.11 Item 10: Custom Component Layer

The three components in `src/ui/` depend solely on `Button`, `Menu`/`MenuItem`/`MenuSeparator`/`Submenu`, and `Dialog` from `nsh/base`, styled exclusively with token classes. Slots and state variants actually used and recognized by `nsh build`:

| Component | Part Slots | State Variants |
| :--- | :--- | :--- |
| Button | `class`, `classList`; `selected`, `busy`, `disabled` props | `hover:`, `active:`, `selected:`, `disabled:`, `focus-visible:` (`ring-focus`), `group` + `group-hover:`, `group-selected:` |
| Menu | `trigger`, `popupClass`, `popupStartingClass`, `popupEndingClass`, `backdropClass`; item `class`, `indicatorClass`, `indicator` | trigger `aria-expanded:`, `group-aria-expanded:`; item `hover:`, `focus:`, `active:`, `checked:`, `group-checked:`, `disabled:` |
| Dialog | `class`, `backdropClass`, `animation="fade"`, `accessibilityLabel` | — |

- Tokens: `text-text-1`, `bg-surface-2`, `border-line-1`, `bg-ink/20` (custom token with opacity modifier), and `rounded-(--radius-menu)` all work.
- Menu screenshots (08, 12) show checkmarks, secondary descriptions, submenus, disabled items, footer notes, and entry transitions rendering properly; dialog screenshot (10) shows proper scrim and border radius.
- `Menu`'s `backdropClass` only takes effect when presented as a bottom sheet (mobile); desktop popup menus have no backdrop.
- Without an icon system yet, the submenu chevron was temporarily drawn with a rotated bordered `View` rather than a character.
- Hover, active/pressed, and keyboard Tab focus rings require manual confirmation; see §6 step 5.

### 3.12 Item 11: Fade-Out Mask and Pulse

- Fade-out: Tailwind does not support arbitrary CSS properties here, so `maskImage` must go in `style`: ``style={{ maskImage: `linear-gradient(to right, ${token("ink")} 70%, transparent)` }}``. The mask only uses alpha and pulls the color via `token()`, adhering to "no raw color literals". Text truncates with `line-clamp-1 text-clip` without an ellipsis. Both light and dark macOS screenshots fade cleanly.
- Across targets: passes on macOS; on Web the mask works (Chinese titles fade character-by-character, screenshot 45), but English titles under `line-clamp-1` wrap at word boundaries and clip the second line, leaving visible text ending after a whole word and the fade zone blank—less clean than macOS's per-character clipping; Windows and GPUI do not render `maskImage` per the docs (could not test locally). Because `text-clip` is used, targets that do not draw masks show a hard cut and must switch back to `text-ellipsis` per platform.
- Pulse: `animate-pulse` is recognized and toggled by running state via `classList`; the streaming caret pulses likewise. Static screenshots cannot prove animation is running, so manual confirmation is needed; see §6 step 6.

### 3.13 Item 12: Edit-to-Visible Latency

All measured while `nsh run` (macOS host) was running, starting from file-write time and ending at the timestamp logged by the new code inside the host.

| Edit | Trials | Result |
| :--- | :--- | :--- |
| Edit one line in a TSX module (`src/hot.ts`) | 5 | Module re-execution +127, +66, +58, +59, +59 ms; host log `hot update applied in ~230 µs` |
| Edit one line in a component file (`StatusBar.tsx`) | 5 | Component re-render +54, +65, +57, +46, +64 ms |
| Edit one line in the nshm crate (`probe.rs`) | 3 | App restarts with new code +3.8, +2.7, +2.8 s (incremental crate compile 0.4–0.8 s + host link 0.8–1.5 s + startup) |
| Edit one line in a parent workspace path dep (`demo-core`) | 1 | +3.1 s, also watched and restarted |

- TSX edits preserve state in other components; Rust edits restart the process and lose all state.
- Cold builds: `nsh check` 3m04s, headless test runner 3m01s, macOS dev host 1m53s (partially cached). Subsequent `nsh check` ~1.5 s, `nsh test` ~6 s.
- REVIEW.md §1.1 previously set a 5-second bar for "edit one line of UI to seeing the result" when evaluating the pure-Rust template. We did not create a separate pure-Rust template project; editing one line in the mixed nshm crate follows the same "incremental compile one crate + link host + restart" path, so 2.7–3.8 s approximates pure-Rust UI edit latency and falls under 5 s. The difference is that restarting discards all UI state and requires navigating back, whereas TSX edits take ~60 ms and preserve state.

---

## 4. Discrepancies Between Docs and Observed Behavior

### 4.1 Installation

Followed `/docs/installation` for macOS: first downloaded `https://nsh.dev/install.sh` to inspect it (only downloads the release archive, verifies SHA-256, extracts to `~/.nsh`, and symlinks `~/.local/bin/nsh`), then ran it. No `sudo` was used and no system configuration was modified. For the Web target, also ran `rustup target add wasm32-unknown-unknown` and `rustup component add llvm-tools` (both write under `~/.rustup`), without installing Homebrew packages or modifying shell config or `PATH`.

### 4.2 Discrepancy List

| # | Documented Behavior | Observed in 0.7.2 |
| :--- | :--- | :--- |
| 1 | Module functions taking `cx` can return `Signal<T>` and TSX gets `Accessor<T>` (`/docs/nshm`, `mixed.md`) | Does not exist; compile error `Signal<T>: Ret` not satisfied. Added on `main` in #3652 (2026-11-29) |
| 2 | `nsh test --attach` drives a running `nsh run` window (`tooling.md`, testing docs) | Flag does not exist in 0.7.2: `unexpected argument '--attach'` |
| 3 | Saving files under `locales/` rebuilds like code (`/docs/i18n`) | Neither macOS nor Web `nsh run` watches `locales/`; changes only take effect on the next TSX save, which triggers a full reload on macOS |
| 4 | Web builds require `clang` and `llvm-ar`; docs recommend Homebrew llvm on macOS | Accurate. Apple clang suffices and only `llvm-ar` is missing; `llvm-ar` from `rustup component add llvm-tools` with `AR_wasm32_unknown_unknown` also works without Homebrew llvm |
| 5 | `nsh run --target web` dev page forwards app logs to the terminal (`/docs/web`) | `console.log` does not appear in the terminal, only in the browser console |

Several additional undocumented behaviors observed in practice:

- The host actually generates a standalone Cargo workspace under `app/.nsh/rust/` (with a dozen members including `describe`, `test`, `macos-host`, and `web`) and depends on the ext crate by absolute path; that workspace has its own `Cargo.lock`, while `.nsh/` is gitignored as a whole by the template.
- Exported items without doc comments print `warn … exports items without a doc comment` on every command; it does not fail the build and cannot be disabled.
- Each host step in `nsh test` has a 30-second cap (`the host did not take the step in 30 s`), and `app.scroll` moves at a fixed 10 pt/frame, so long scrolls must be split into multiple steps; stdin steps as a whole also have a 30-second limit.
- `nsh run --fps` pins its performance overlay to the top-right corner of the window, obscuring controls there and intercepting test clicks.
- The test runner cannot read outer shell environment variables (`process.env` is empty).

---

## 5. Proposed Updates to ARCHITECTURE §13 and FRONTEND §10

Proposals only; neither document was modified in this spike.

### 5.1 ARCHITECTURE

1. **§13.2 Bridge Contract**:
   - `Accessor` requires an NSH release newer than 0.7.2. Two options: wait for a release containing #3652, or adopt "synchronous `snapshot()` + `onX(listener) -> Stop`" on 0.7.2 with `src/store` mirroring pushes into signals. Recommend writing the latter now while having `src/store` expose read functions only, so `features` will not need changes when migrating to `Accessor` later.
   - Switching to nightly is not recommended: even with the nightly CLI, mixed apps still pull the latest published crates from crates.io; using `main` requires `--nsh-source` pointing at a source checkout.
   - Streaming items: within 15 KB there is little difference between pushing full text and pushing deltas (§3.2.1), so either works. Still recommend pushing deltas by default (appended text fragments concatenated in TSX) and pushing the full item once on completion or reconnect catch-up, leaving headroom for longer replies and terminal output.
2. **§13.3 Threading Model**:
   - State explicitly: "Dedicated threads must neither write `Signal` nor hold `Callback`; pass data over a cross-thread channel to a `spawn`ed task on the engine thread."
   - Add: "`Signal<T>` implements `Send`, so misuse only panics at runtime and must be covered by review checklists or tests."
   - Keep "16 ms coalescing" optional: without coalescing, one write per batch at 60 batches/s showed no strain.
3. **§5 Repository Layout and Lockfiles**:
   - The path-dependency layout works: the ext crate builds against root workspace crates and is watched by `nsh run`.
   - "Two lockfiles" is actually three: root `Cargo.lock`, `app/ext/s1-native/Cargo.lock` (only for `cargo check`), and `app/.nsh/rust/Cargo.lock` (what actually determines host and release bundle versions). The third is ignored by default and resolves to latest versions when regenerated rather than inheriting the ext lockfile. Recommend tracking it via `!.nsh/rust/Cargo.lock` in `app/.gitignore` and having CI compare shared dependency versions between the root lockfile and it; pin critical dependencies with `=` in `s1-native`'s `Cargo.toml`.
   - See §3.8 for the workspace-member option.
4. **§13.5 Inner Dev Loop**:
   - The Web target works as an inner loop: same project, same TSX, ~60 ms TSX hot reload, ~3.5 s Rust edits.
   - Add `wasm32-unknown-unknown` and `llvm-ar` (Homebrew llvm, or rustup `llvm-tools` + `AR_wasm32_unknown_unknown`) to developer setup docs; Apple clang suffices for `CC`.
   - Browser logs only appear in the browser console, not the `nsh run` terminal; adjust debugging habits accordingly.
   - "Web diverges most from native" was confirmed: the same `line-clamp-1 text-clip` breaks on word boundaries on Web vs character-by-character on macOS; performance measurements must be taken on native hosts.
5. **§13.7 国际化**:
   - Remove 「开发时保存即热更新」 and replace it with 「保存 `app.yml` 后需保存任一 TSX 文件或重启 `nsh run` 才生效（0.7.2）」.
   - Update tests to `open("./App.tsx", { storage: { locale: "zh-CN" } })`, since forcing `en` at startup overrides the `locale` option.
   - Startup sequence: call `setLocale("en")` synchronously, then read `Storage` asynchronously to override it. Cold-starting with Chinese saved may briefly flash English; confirm during the first walkthrough, and if noticeable, move the language preference to synchronous reading on the Rust side.
   - The `warn i18n: no translation for …` log on missing keys can serve directly as CI check input alongside xtask's static check.
6. **§2 Engineering Conventions**: NSH only emits warnings (non-blocking) for exported items without doc comments, so the zero-comment rule remains intact; simply filter that warning in CI.

### 5.2 FRONTEND

1. **§7 Tokens**:
   - `theme.json` uses shadcn's `cssVars` format (`theme` / `light` / `dark`), and values must be valid CSS colors. Write `ink` as `rgb(28 28 30)` and `text-2` etc. as `rgb(28 28 30 / 0.74)`—not raw RGB triplets. Alternatively, define only `ink` and use opacity modifiers like `text-ink/74` in the UI.
   - `accent` collides in name with shadcn's built-in `accent` (hover highlight surface) while carrying a different meaning, so the demo renamed it to `focus`; `sidebar`, `background`, and `destructive` match in both name and semantics and can be overridden directly.
   - Naming a token `text-1` generates classes like `text-text-1`, which works but reads awkwardly; consider renaming to `fg-1`…`fg-4`.
   - Overriding `foreground`, `muted-foreground`, `muted`, `border`, `primary`, and `popover` to point at the ink palette makes `TextView` and `DiffView` inherit default styling automatically (done in the demo; screenshots confirm both follow dark mode).
2. **§10 NSH Component Mapping**:
   - Conversation list: `alignment="bottom"` + `onLoadMoreAtStart` is enough; `maintainVisibleContentPosition` can be dropped. Deduplicate prepends in the store.
   - Agent body: `TextView`'s `options.streaming`, `streamingCaret`, and part-level `classes` are all verified.
   - Line-level diff: "props pending verification" can be removed. Verified `oldValue`, `newValue`, `language`, `layout`, `expandAll`, `fontSize`, and `lineHeight`; docs also list `patch`, `contextLines`, `renderHunkActions`, and `classes`. Scrolling 2,000 expanded lines had occasional long frames (§3.6), so keep unchanged lines folded by default in the workbench.
   - Input: `onCompositionChange` exists; macOS IME behavior awaits manual confirmation.
   - Fade-out: use `style={{ maskImage }}` paired with `line-clamp-1 text-clip`, falling back to `text-ellipsis` on platforms that do not draw masks (Windows, GPUI); on Web English truncates by whole words, so switch back to ellipsis on Web as well if undesirable.
   - Pulse: `animate-pulse` works.
   - Line clamping on `Text` uses `line-clamp-*` classes rather than a prop.

---

## 6. Manual Confirmation Steps

Run inside a checkout of the archive commit. `nsh run` opens a native macOS window (1200 × 800). Use `nsh run --fps` when checking frame rate; note that its overlay obscures buttons on the right side of the top bar.

```sh
cd spikes/nsh-mixed/app
nsh run
nsh run --fps
```

1. **Frame-drop feel (Items 1, 3, 5)**: Click "Start stream". While streaming, rapidly scroll up and down in the left list with the trackpad, then rapidly scroll the right Diff pane, while typing in the input box. Watch for perceptible stutter. Under `--fps`, the overlay FPS should stay at or above 58.
2. **Scroll stability (Item 3)**: While streaming, scroll up into history and stop; verify on-screen rows stay stationary. Continue scrolling to the very top so the status bar row count increases by 50 each time, and verify rows do not jump when loading. Scroll back to the bottom and confirm stick-to-bottom resumes.
3. **Streaming Markdown (Item 4)**: Watch the last row and confirm headings, lists, code blocks, and tables appear incrementally without whole-paragraph flicker or reflow, and without brief flashes of `**`, backticks, or table pipes.
4. **Chinese IME (Item 6)**: Switch to Simplified Pinyin (`简体拼音`) and click the input box:
   - Type `nihao`; the candidate window should appear near the caret, `Composing: nihao` (or `输入法组合中：nihao` in the Chinese UI) should appear below the input, and the composing text should be underlined.
   - Press Space to commit the first candidate; the footer should revert to character count and the text should read `你好`.
   - Confirm Backspace during composition, arrow-key candidate selection, and Esc cancellation work normally; Enter should insert a newline in the multi-line input.
   - Repeat while streaming is active and confirm composition is not interrupted.
   - The terminal prints `[spike] ime composing=… text=…`; include those lines in feedback.
5. **Hover, active, and focus (Item 10)**: Hovering top-bar buttons should show a subtle background, darker on press; pressing Tab across top-bar buttons should show a blue focus ring; open the Options menu and test arrow keys, Enter to select, and Esc to close; open the About dialog and confirm both Esc and clicking the backdrop close it.
6. **Motion (Item 11)**: While streaming, "Running" in the top bar and the trailing caret should pulse smoothly in opacity and stop pulsing once halted; the long title on the left of the top bar should fade out at the right edge instead of showing an ellipsis.
7. **Dark mode and Chinese**: Switch the system to dark mode or switch to Simplified Chinese (`简体中文`) in Options and re-check layout completeness.
8. **Cold-start locale**: Select Simplified Chinese (`简体中文`) in Options, exit (Ctrl-C), and run `nsh run` again to check whether English flashes briefly on startup.
9. **Web**:

   ```sh
   rustup component add llvm-tools
   AR_wasm32_unknown_unknown=~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar nsh run --target web
   ```

   Open `http://127.0.0.1:8790/` in a browser and repeat steps 1–7 (Web streams in engine-task mode). Pay special attention to scroll smoothness, Chinese IME composition in the browser input, and truncation of the English title in the top bar.

---

## 7. Browser Verification (2026-11-30)

Drove the demo's Web target (`nsh run --target web --release`) with ego-browser (Chromium) to run every item from §6 verifiable in a browser. Frame timings came from in-page `requestAnimationFrame` intervals, and scroll positions from an anchor row's `getBoundingClientRect`.

| Item | Method | Result |
| :--- | :--- | :--- |
| 1 Streaming at 60 batches/s | Clicked "Start on engine task" and sampled continuously for 4–6 s | 60.2 fps, frame p95 17.2 ms, max 17.7 ms, zero frames over 33 ms |
| 1 + 3 Scrolling list while streaming | Scrolled back and forth 25 times during streaming | Frame p95 17.2 ms, max 17.7 ms, zero frames over 33 ms |
| 3 Parked in history | Scrolled into history and held while streaming continued for 3 s | Anchor row position stayed constant (`y=248`) |
| 3 Prepend stability | Parked in history and clicked "Load older" 3 times (50 rows each) | Content height grew by 2,800 px each time, scroll offset compensated by 2,800 px in sync, anchor row stayed at `y=237` with 0 drift |
| 3 Return to bottom | Scrolled back to bottom and streamed for 2.5 s | Content grew by 450 px while distance to bottom stayed 0; stick-to-bottom resumed |
| 4 Streaming Markdown | Scanned visible text every frame for `**`, `` ``` ``, and table pipes | 0 hits over 4 s; screenshots show complete headings, lists, inline code, and tables |
| 5 2,000-line Diff | Fully expanded, scrolled continuously to bottom | Frame p95 17.4 ms, ~3% of frames (64/2,129) over 33 ms, max 50 ms—matching native findings |
| 6 IME (Web) | CDP `Input.imeSetComposition` / `Input.insertText` | Composition indicator, Backspace mid-composition, committing `你好`, Enter newline, and cancel composition all worked; character count accurate |
| 10 Hover | Hovered a button | Background changed to `surface-1` |
| 10 Active/pressed | Held down a regular button | **Did not work**: `active:bg-surface-2` produced no style output, and pressing even cleared the hover background |
| 10 Keyboard focus | Tabbed to a button | **Did not work**: element matched `:focus-visible`, but `focus-visible:ring-2 ring-focus` emitted no styles; no focus ring visible |
| 10 Menu keyboard nav | Pressed Enter, arrow keys, and Esc with focus on the trigger | Enter opened with focus on the first item, arrows navigated, Esc closed |
| 10 Dialog | Opened, then pressed Esc and clicked backdrop | Both closed the dialog |
| 11 Pulse | Read computed style of "Running" | Applied `nsh-pulse` animation, oscillating opacity between 0.5 and 1.0 |
| 7 Dark + Chinese | Emulated dark mode and switched to Simplified Chinese (`简体中文`) | Layout intact; long Chinese title faded out character-by-character |

Still pending manual verification in the native macOS window: Chinese IME (AppKit host composition styling and candidate window), scroll feel, whether active state and focus ring work on native, and whether cold start flashes English. Cold start was not tested in this pass: NSH 0.7.2 only allows one `nsh run` dev session at a time even on different ports—a later session terminates the earlier one—and mid-test the demo server was displaced by the frontend app's dev session.

