# 开发流程

> 一页说清楚每天怎么开发。细节与全部命令见 [DEVELOPMENT.md](./DEVELOPMENT.md)。

日常只用 `./scripts/dev.sh`：每个 worktree 一个常驻的 Web 预览，固定地址，改代码自动生效，不构建 macOS app。调样式、看效果、截图都在这个预览上做。

## 每天怎么用

| 我要 | 做什么 |
| :--- | :--- |
| 打开预览 | `./scripts/dev.sh`，浏览器打开它打印的地址。再跑一次也只会返回同一个地址 |
| 改界面（TSX） | 保存即刷新 |
| 改 Daemon（`crates/` 下的 Rust） | 自动重新编译并重启 Daemon，页面自动重连；编译失败时旧 Daemon 继续服务，错误在 `./scripts/dev.sh status` |
| 看日志 | `./scripts/dev.sh logs -f` |
| 停掉 | `./scripts/dev.sh stop` |
| 数据清零重来 | `./scripts/dev.sh reset` |
| 看所有 worktree 的预览 | `./scripts/dev.sh ls` |
| 清理已删除 worktree 的残留 | `./scripts/dev.sh prune` |

预览里选 `Fake` 和一个场景即可测试对话。选择真实提供方会使用本机登录身份和额度。

## 测试

| 范围 | 命令 |
| :--- | :--- |
| Rust 逻辑 | `cargo test -p <crate>` |
| 界面（无头，中英文） | `cargo xtask test-app app/App.test.tsx` |
| 浏览器回归 | `npm --prefix tests/web test -- <spec>`，如 `feedback.spec.ts` |
| 静态检查 | `cargo xtask lint` |
| 全量 | 交给 PR 的 CI，本地不跑 |

## 从失败定位到修复

先核对失败对应的提交和运行次数，再打开具体失败的分片查看第一处断言或编译错误，`Check` 任务只汇总结果。用例单独运行能通过时，按原分片顺序检查前一个用例留下的对话、分支和设置。

| 症状与案例 | 怎样区分原因 | 修复后看什么 |
| :--- | :--- | :--- |
| 选错对话或展开了错误的轮次 [#151](https://github.com/s1codeai/s1code/pull/151) | 看失败快照里实际选中的标题、可见行和展开内容，留意虚拟列表复用的节点 | 明确指定目标对话，等目标轮次和子任务到齐后再按内容或位置定位 |
| 搜索结果没有焦点、审阅页自行关闭 [#135](https://github.com/s1codeai/s1code/pull/135)、[#149](https://github.com/s1codeai/s1code/pull/149) | 让列表快照晚于用户操作到达，检查焦点请求时控件是否已挂载 | 晚到的快照不会覆盖用户的新选择，关闭审阅页后也能正常返回 |
| 重连后控件不可用 [#104](https://github.com/s1codeai/s1code/pull/104)、[#136](https://github.com/s1codeai/s1code/pull/136) | 分别检查连接恢复、首帧到达、重新订阅和可操作状态，旧文本可能仍留在界面上 | 从另一端修改数据，再确认本端收到更新并可继续操作 |
| 改名后测试仍找旧文案 [#89](https://github.com/s1codeai/s1code/pull/89) | 在 `app/` 和 `tests/web/` 同时搜旧文案，并确认静态检查有可对比的基线提交 | 只验证行为时用稳定的 `testID`，验证文案时覆盖 `en` 和 `zh-CN` |
| 本机通过，冷缓存或其他系统失败 [#120](https://github.com/s1codeai/s1code/pull/120)、[#122](https://github.com/s1codeai/s1code/pull/122)、[#123](https://github.com/s1codeai/s1code/pull/123) | 区分锁文件变化、平台 API、路径差异和临时脚本并发写入，保留原始报错 | 核对依赖版本、目标平台和夹具隔离，未运行的平台在验证里如实说明 |
| 点击后过一会儿才有反应（如标为完成） | 拦下 Daemon 回执，看界面是否在回执前已经变化；再查客户端核心的编辑预览是否覆盖了这个字段 | 回执到达前界面已变；分别放行成功和拒绝，拒绝后回到操作前的状态 |
| 重启后绑回原端口或重新加锁，偶发 `AddrInUse`、`WouldBlock` | 让用例单独循环运行，再和会启动子进程的用例一起跑；子进程在 `exec` 之前会短暂持有同一进程里的监听端口和文件锁 | 这类用例放进只有它自己的测试文件（`crates/s1-daemon/tests/remote_restart.rs`），不和别的用例共用进程 |

PR 里写清触发条件、修复前后的行为变化和验证范围。如果只是重跑通过，注明尚未复现，不要据此归因于机器慢或网络抖动。

## 哪些要编译

每个 worktree 的编译产物各自一份，所以日常只停在预览本来就要编的那两样上。

| 档位 | 命令 | 在本 worktree 编什么 |
| :--- | :--- | :--- |
| 预览 | `./scripts/dev.sh`、`tests/web` | `s1-daemon` 与 wasm 客户端，只编一次 |
| 无头 | `cargo xtask test-app <file>`、`./scripts/live-e2e.sh` | 多编一个 NSH 无头运行器，Daemon 复用同一份 |
| 原生 | `./scripts/shots.sh <套件> macos`、`cargo xtask test-app <file> --target macos`、`./scripts/native.sh` | 多编一份完整的 macOS 宿主，只在你明确要求时 |

- **截图走预览**：无头运行不出图，所以截图不再经过原生宿主。在预览里用浏览器工具（本机是 `ego-browser`）固定视口后截前后对比图，步骤见 [DEVELOPMENT.md](./DEVELOPMENT.md) §5.5。
- **预览拍不到的**：窗口边框、原生菜单与对话框、输入法、原生文字度量。只有这些才需要原生档。
- **还没接上的**：依赖假 GitHub 状态或预置仓库的场景目前只有 `shots.sh` 会搭，预览里拍不到。

## 开发版与正式版

| | 开发版（debug） | 正式版 | Demo 版 |
| :--- | :--- | :--- | :--- |
| 怎么来 | `./scripts/dev.sh`、`cargo build`、`nsh run` | `./scripts/package-macos.sh` | `./scripts/package-macos.sh --with-fake` |
| 数据目录 | `dev.sh`：`<worktree>/.s1dev/home`；其余默认 `~/.s1code-dev` | `~/.s1code` | `~/.s1code-demo` |
| Daemon | `target/debug/s1-daemon` | 打包在 app 里 | 打包在 app 里 |
| 网络 | 回环端口 `18000`–`18999`，按 worktree 固定 | 只有本机 socket | 只有本机 socket |

- 这里列的是默认路径。`S1_HOME` 和客户端的 `S1_SOCKET` 能覆盖它们。测试只用隔离运行器，预览只用 `./scripts/dev.sh`。
- 你在 `8790` 上跑的 `nsh run` 属于开发版，现在默认用 `~/.s1code-dev`，不再连 `~/.s1code`。

## 什么时候才构建 macOS app

只在你明确要求时：

- `./scripts/native.sh <port>`：检查原生窗口、焦点、快捷键、输入法。
- `./scripts/shots.sh <套件> macos`：在 macOS 宿主上跑 `app/visual` 截图；不带 `macos` 时脚本直接拒绝并提示走预览。
- `./scripts/package-macos.sh [--arch arm64|x86_64|universal] [--dmg] [--notarize] [--update-archive]`：打正式包，`--dmg` 生成安装包和更新归档，`--update-archive` 可单独生成更新归档，`--notarize` 用 Developer ID 签名并提交 Apple 公证与装订。

## Worktree

- 每个 worktree 一个预览、一个固定端口、一份数据（`.s1dev/`，不进 Git），互不干扰。
- 仓库根目录的 `t3.json` 给 T3 Code 用：新建 worktree 时自动跑 `scripts/setup-worktree.sh`（检查工具链、预取依赖、登记端口、克隆共享的依赖产物，不编译）；`Dev` 与 `Stop Dev` 两个按钮对应 `./scripts/dev.sh` 和 `./scripts/dev.sh stop`。
- 删掉 worktree 后，它的预览 30 秒内自己退出。
- 所有 worktree 共用 4 个编译名额，`s1-daemon` 同一时刻只编一个。同时开多个会话时后来的排队，不会挤爆内存。
- 新 worktree 在 macOS 上从共享缓存克隆第三方依赖的产物，本仓库的 crate 仍各编一份；磁盘清理见 [DEVELOPMENT.md](./DEVELOPMENT.md) §8。

## 出问题

| 现象 | 处理 |
| :--- | :--- |
| 提示端口被别的程序占用 | 用 `lsof -nP -iTCP:<端口> -sTCP:LISTEN` 确认归属。只用 `./scripts/dev.sh stop` 停本工作树的预览，其他进程留给所有者处理 |
| 页面没更新 | 刷新浏览器；还不行就 `./scripts/dev.sh restart` |
| 改了 `locales/app.yml` 没刷新 | NSH 的限制：随便保存一个 TSX 文件，或 `./scripts/dev.sh restart` |
| 日志里出现另一个 `open in a browser` 地址 | 那是 NSH 的内部端口，连不上 Daemon，忽略它 |
| 原生窗口顶部出现 `Update ready · Reload` | NSH 0.9.0 起桌面宿主不再每次保存都重载：点它或按 `⌘R` 应用最新构建。Web 预览仍然即存即更新 |


## 发布

`release.yml` 在推送 `vX.Y.Z` 标签时发布稳定版（标签版本必须与 `Cargo.toml` 和 `app/nsh.json` 一致），在默认分支手动触发或由 `nightly.yml` 触发时发布 `X.Y.Z-nightly.YYYYMMDD.N` 预发行版，发布后只保留最近八个夜间版。两个通道都使用各自的 `v<版本>` 标签，应用用 NSH 更新器的 `source: "runtime"` 读取所选通道的签名清单。发布不重跑测试：开始构建前等待这个提交在 `ci.yml` 上的运行，没有成功的就不发。

`nightly.yml` 决定什么时候自动发夜间版：`main` 的 CI 每次通过后检查一次，距上一个夜间版开始不足三小时、没有新提交或最新提交的 CI 是红的就跳过。失败的发布不算数，下一次 CI 通过会重试。不以定时器为主，是因为 GitHub 的 `schedule` 没有准点保证，本仓库实测晚 14 到 17 小时，也可能整次丢弃；每三小时的 `schedule` 只用来补发三小时窗口内最后合入、之后再没有 CI 触发的提交。手动触发 `release.yml` 不受这些条件限制。

`main` 上的版本号始终是下一个要发的正式版。发完 `vX.Y.Z` 立刻把 `main` 升到 `X.Y.(Z+1)`，此后的夜间版都叫 `X.Y.(Z+1)-nightly.*`，排在已发布的正式版之后；想发正式版时直接推 `vX.Y.(Z+1)` 标签，不用再改版本号。忘了升版本时，夜间版不比最新正式版新，`release.yml` 会直接失败并提示升版本，而不是发出一个用户收不到的夜间版。OTA 与基准版本比对原生代码时忽略只改版本号的行，所以升版本不影响在已发布版本上推 OTA。

每个版本的产物：

- `s1code-windows-x64-setup.exe` 由 `Inno Setup` 安装，并为当前用户注册 `s1code://`。`s1code-<版本>-windows-x86_64.zip` 从同一份最终目录生成，携带内置的 `s1-daemon.exe`。旧版未嵌入更新公钥，首次切换需要手动安装。后续桌面更新沿用 `NSH` 的签名清单、下载校验和重启流程。
- `s1code-macos-arm64.dmg`、`s1code-macos-x64.dmg`：Apple 芯片与 Intel 各一个经 Developer ID 签名与 Apple 公证装订的安装包，在两台 macOS runner 上并行由 `./scripts/package-macos.sh --arch arm64|x86_64 --dmg --notarize` 生成。最新稳定版的固定下载地址是 `https://github.com/s1codeai/s1code/releases/latest/download/<文件名>`。
- `s1-daemon-linux-x64.tar.gz`、`s1-daemon-linux-arm64.tar.gz`、`s1-daemon-macos-arm64.tar.gz`、`s1-daemon-macos-x64.tar.gz`：无头 Daemon，只含二进制，给远端机器安装与自更新用（更新器按 `release.rs` 的 `asset_for` 拼文件名）。Linux 为静态 `musl` 链接，macOS 二进制使用同一 Developer ID 签名。
- `s1code-<版本>-macos-aarch64.tar.gz`、`s1code-<版本>-macos-x86_64.tar.gz`：应用更新用的完整 `.app` 归档，包含已验证的 Apple 公证票据。若能取得上一份同通道归档且能节省下载量，`nsh update-manifest` 会生成对应的 zstd 增量补丁 `*.patch`。
- `latest.json` 与 `latest.json.sig`：应用更新清单和签名，记录版本、更新说明、归档及可用补丁。下载地址固定在该版本的 GitHub Release。
- `SHA256SUMS` 与 `SHA256SUMS.sig`：校验安装包、Daemon 归档、应用更新归档、补丁和清单文件。

稳定版用 fat LTO 加 `codegen-units = 1`，体积最小；夜间版用 thin LTO 加并行代码生成，构建更快、体积略大。发布产物从不包含 Fake Agent（打包脚本与工作流都会检查二进制），也不包含 Web 静态资源：Web 只服务开发环境。

在 `s1codeai/s1code` 的 GitHub Actions 中配置以下值后才能发布：

- Secret `S1_RELEASE_SIGNING_KEY` 保存专用于发布的 Ed25519 私钥，格式为未加密的 PKCS#8 PEM。
- Variable `S1_RELEASE_PUBLIC_KEY` 保存对应的原始 32 字节公钥，编码为 64 位小写十六进制。工作流在编译时把公钥嵌入二进制，并在签名之前核对密钥是否匹配。
- 允许发布 job 的 `GITHUB_TOKEN` 使用 `contents: write` 创建标签和 GitHub Release。

Apple 签名与公证（`release.yml` 必需，缺任何一项直接失败）：

| Secret | 内容 |
| :--- | :--- |
| `APPLE_DEVELOPER_ID_P12` | Developer ID Application 证书与私钥导出的传统 PKCS#12 `.p12`，base64 编码 |
| `APPLE_DEVELOPER_ID_P12_PASSWORD` | `.p12` 的密码 |
| `APPLE_SIGNING_IDENTITY` | 签名身份全名，如 `Developer ID Application: … (TEAMID)` |
| `APPLE_ID`、`APPLE_TEAM_ID`、`APPLE_APP_PASSWORD` | `notarytool` 的 Apple ID、团队 ID 与 App 专用密码 |

本机试装：`./scripts/package-macos.sh --dmg` 在 `target/macos/` 生成本机架构的 DMG，与发布的同名文件一致；加 `--notarize` 自动使用钥匙串里的 Developer ID 与 `s1code-notary`（可用 `S1_NOTARY_PROFILE` 覆盖）完成签名、公证、装订与 `spctl` 校验。打开 DMG 把 `s1code` 拖进「应用程序」即可，正式版用 `~/.s1code`。

`SHA256SUMS.sig` 是对 `SHA256SUMS` 的 64 字节二进制 Ed25519 签名。已有主机信任安装时嵌入的公钥。轮换签名密钥需要先让主机获得信任新公钥的版本。服务主机首次启用自更新时，用签名发布归档中的二进制运行 `service install`。

### Windows 安装包签名

为独立安装包配置 `S1_WINDOWS_SIGNING_PFX`（带私钥的证书文件经 `base64` 编码）和 `S1_WINDOWS_SIGNING_PASSWORD` 两项仓库密钥。仅在构建完成后向临时运行器导入证书。先签应用与内置 `Daemon`，再签安装器，三者都校验发布者指纹、信任链和时间戳。本机已有证书时可运行 `scripts/package-windows.ps1 -Format exe -SigningThumbprint <指纹>`，使用当前用户证书库与 `Windows SDK` 的 `SignTool`。

两项都未配置时发布会警告并保留未签名安装包。配置任一项或将仓库变量 `S1_WINDOWS_REQUIRE_SIGNATURE` 设为 `true` 后，缺少凭据或验签失败均阻止发布。商店账号不能签署单独分发的 `EXE`。应用更新和发布校验仍独立使用 `Ed25519`。

### 应用更新签名

在受控机器上用与 `NSH_VERSION` 相同版本的 `nsh` 生成三套密钥。用离线的 `root.secret` 为 `release.pub` 签发允许发布 `dev.s1code.app` 的证书，证书到期前重新签发。

```bash
mkdir -p keys
nsh keygen keys/update
nsh keygen keys/root
nsh keygen keys/release
nsh certify --root keys/root.secret --key keys/release.pub --apps dev.s1code.app -o keys/release.cert
```

| GitHub Actions 配置 | 内容 |
| :--- | :--- |
| Secret `S1_UPDATER_SIGNING_KEY` | `update.secret` 内容，签署应用更新清单，完整发布及 OTA 均必需 |
| Variable `S1_UPDATER_PUBLIC_KEY` | `update.pub` 内容，打进应用以验证清单，完整发布及 OTA 均必需 |
| Secret `S1_NSHPKG_SIGNING_KEY` | `release.secret` 内容，签署 OTA 包 |
| Secret `S1_NSHPKG_CERT` | `release.cert` 的 base64 编码，附在 OTA 包内 |
| Variable `S1_NSHPKG_ROOT_PUBLIC_KEY` | `root.pub` 内容。想让某个完整版本支持 OTA，要在打包前配置，使应用内置此信任根 |

`root.secret` 留在离线机器。清单密钥与 Daemon 所用的 `S1_RELEASE_SIGNING_KEY` 各自独立。

### 发布 TSX 热更新

从包含 TSX 改动的分支手动运行 `.github/workflows/release-ota.yml`。用 `base_tag` 指定同通道当前对外提供的完整版本，填入新的语义版本 `version`、递增的整数 `build` 和可选的 `notes`。完整应用和 OTA 共用构建号顺序。OTA 的构建号必须大于基线应用和该发布上已有的 OTA，完整应用使用 `release.yml` 的 `GITHUB_RUN_NUMBER`，后续完整发布时应确认该运行编号已经超过已发布的 OTA 构建号。

如果相对 `base_tag` 更改了 Rust、原生扩展、依赖锁文件或 `NSH_VERSION`，工作流会拒绝发布。它用 `nsh publish` 签署 `.nshpkg`，按基线应用内置的信任根验证，再把包附到 `base_tag` 的 GitHub Release 并更新签名清单与校验文件。该发布需允许替换清单附件。清单继续指向该标签下的完整归档，`package` 条目单独记录 TSX 版本和构建号。OTA 更新后的清单沿用完整归档地址，完整应用更新可直接下载归档。
