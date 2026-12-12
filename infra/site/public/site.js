(() => {
  const releases = "https://github.com/s1codeai/s1code/releases/latest";
  const zh = {
    "nav.github": "GitHub",
    "nav.roadmap": "路线图",
    "nav.download": "下载",
    "hero.title": "很多 Agent，<br>一个安静的窗口。",
    "hero.lede": "s1code 是一个原生工作台，用来在本机或远程机器上监督 Claude Code、Codex、Gemini 和其他你已经在用的 coding agent。文字优先，下载只有 32 MB，没有 Electron，没有遥测。",
    "cta.mac": "下载 macOS 版",
    "cta.win": "下载 Windows 预览版",
    "cta.source": "GitHub 源码",
    "hero.fine": `Apple 芯片，macOS 14 及以上，已签名并经 Apple 公证。另有 <a href="${releases}/download/s1code-macos-x64.dmg">Intel Mac 版</a>与 <a href="${releases}/download/s1code-windows-x64-setup.exe">Windows 预览版</a>。`,
    "hero.fine.win": `Windows 10 与 11，x64 预览版，尚未签名。另有 <a href="${releases}/download/s1code-macos-arm64.dmg">Apple 芯片 Mac 版</a>与 <a href="${releases}/download/s1code-macos-x64.dmg">Intel Mac 版</a>。`,
    "s1.title": "你的 Agent，<br>照你原来的方式跑。",
    "s1.p": "s1code 直接驱动本机已安装的 Agent CLI，并继承它们的一切：登录状态、订阅、hooks、技能与 MCP server。不用粘贴密钥，也不转卖 token。",
    "s1.any": "其他 Agent",
    "s1.cmd": "你的命令",
    "s1.note": "每个对话都可以单独选 Agent 和模型。某个 Agent 不支持的控件不会出现。",
    "s2.title": "正文是主角，<br>过程只是一行灰字。",
    "s2.p": "Agent 的回答用页面上最大的字。读文件、搜索、编辑、运行命令，各占安静的一行。一整轮工作收成一句「Worked for 2m 08s」，细节只在你点开时出现。",
    "s2.cap": "点点看，每一行都能再展开一层。",
    "s2.note": "只有一种墨色，深浅不同。色相只留给状态：需要你、新增、删除。",
    "s3.title": "每个对话一个 worktree，<br>离 PR 只有几步。",
    "s3.p": "每个对话都可以在自己的 git worktree 里工作，五个 Agent 同时改一个仓库也互不干扰。提交、推送、开 PR、看 CI、叠后续 PR，都在同一个窗口里完成。",
    "s3.k1": "检查点",
    "s3.v1": "每一轮都会留档。可以回到任意一条消息之前，文件一并恢复。",
    "s3.k2": "Pull request",
    "s3.v2": "从 PR 开对话，读 CI 日志，一步重排 PR 栈。目前只支持 GitHub。",
    "s3.k3": "存储",
    "s3.v3": "按预算清理 worktree 的构建产物，不让它们吃掉磁盘。",
    "s4.title": "会互相交接工作的 Agent。",
    "s4.p": "任何对话都能委派。Claude Code 做计划，Codex 写修复，Gemini 做审查，各自在一个子对话里。审批会冒泡到你正在看的对话，结果在完成时送回，不靠轮询。",
    "s5.title": "这台 Mac，<br>或者任何一台你的机器。",
    "s5.p": "Daemon 是一个无头的单文件程序。把它装成 Linux 主机或另一台 Mac 上的常驻服务，配对一次，那台机器上的对话就出现在本机对话旁边。可以在局域网直连，可以走 Tailscale，也可以登录 S1 Connect，省掉端口转发。",
    "s5.note": `S1 Connect 是可选的。它能看到什么、看不到什么，<a href="/privacy">隐私说明</a>里写得很清楚。`,
    "s6.title": "刻意做小。",
    "s6.p": "Rust Daemon 拥有全部状态与副作用，Native Shell 客户端只负责把它画出来。两者之间没有别的东西：没有 Electron，没有 Chromium，没有 Node.js 运行时。",
    "s6.a": "macOS 版的完整下载",
    "s6.b": "内置的浏览器",
    "s6.c": "发出的遥测、统计或崩溃报告",
    "s7.title": "站在 T3 Code 的肩膀上。",
    "s7.p1": `有 s1code，是因为 <a href="https://t3.codes">T3 Code</a> 先做出了 coding agent 控制台该有的样子。每个里程碑开工前我们都先读它的源码，并尽可能照它的契约与行为来实现：Agent 驱动、编排工具与提示词、Git 与 PR 流程、远程配对，还有直接派生自 T3 MIT 许可源码的 Connect 中继。`,
    "cmp.stack": "技术栈",
    "cmp.stack.t3": "TypeScript 服务端，Electron 44",
    "cmp.stack.s1": "Rust Daemon，原生客户端",
    "cmp.dl": "macOS 下载",
    "cmp.disk": "安装后体积",
    "cmp.tele": "遥测",
    "cmp.tele.t3": "默认开启，可用 <code>DO_NOT_TRACK=1</code> 关闭",
    "cmp.tele.s1": "无",
    "cmp.plat": "平台",
    "cmp.plat.t3": "macOS、Windows、Linux、Web、iOS、Android",
    "cmp.plat.s1": "macOS、Windows 预览版",
    "cmp.agents": "内置 Agent",
    "cmp.agents.t3": "9 个，另可接任意 ACP Agent",
    "cmp.agents.s1": "6 个，另可接任意 ACP Agent",
    "cmp.git": "代码托管",
    "cmp.git.t3": "GitHub、GitLab、Bitbucket、Azure DevOps、Forgejo 等",
    "cmp.only": "独有",
    "cmp.only.t3": "浏览器预览、手机通知、语音输入、工作流、SSH 主机",
    "cmp.only.s1": "worktree 存储预算、每个对话的提交图",
    "cmp.cap": "2026-12-11 在 Apple 芯片上测得，对比 T3 Code 0.1.15 与 s1code 0.1.1：下载体积取自发布文件，安装后体积用 <code>scripts/bench-macos.swift</code> 测量。",
    "s7.p2": `属于我们自己的是技术栈和界面：用惯用 Rust 写的 Daemon、原生客户端，以及更安静的文字优先界面。如果你想要原版，它支持的平台更多，有手机端，社区也大得多，请用 <a href="https://github.com/pingdotgg/t3code">T3 Code</a>。`,
    "s7.legal": "s1code 是独立项目，与 T3 Tools, Inc. 没有隶属关系，也未获其背书。",
    "get.title": "给你的 Agent<br>换个安静点的房间。",
    "get.arm": "macOS · Apple 芯片",
    "get.x64": "macOS · Intel",
    "get.win": "Windows 10 与 11 · x64 预览版",
    "get.linux": "Linux 桌面版",
    "get.soon": "开发中",
    "get.fine": `macOS 版本使用 Developer ID 签名并经 Apple 公证。Linux、macOS 与 Windows 的无头 Daemon 在<a href="${releases}">发布页</a>。`,
    "foot.credit": `灵感来自 <a href="#credits">T3 Code</a>。`,
    "foot.releases": "发布",
    "foot.privacy": "隐私",
  };
  const en = {
    "cta.win": "Download for Windows",
    "hero.fine.win": `Windows 10 and 11, x64 preview, not yet signed. Also for <a href="${releases}/download/s1code-macos-arm64.dmg">Apple silicon</a> and <a href="${releases}/download/s1code-macos-x64.dmg">Intel Macs</a>.`,
  };
  const nodes = [...document.querySelectorAll("[data-i18n]")];
  const cta = document.getElementById("cta");
  if (cta && /Windows/.test(navigator.userAgent)) {
    cta.href = `${releases}/download/s1code-windows-x64-setup.exe`;
    cta.dataset.i18n = "cta.win";
    document.querySelector('[data-i18n="hero.fine"]').dataset.i18n = "hero.fine.win";
  }
  for (const node of nodes) {
    en[node.dataset.i18n] ??= node.innerHTML;
  }
  const stored = () => {
    try {
      return localStorage.getItem("lang");
    } catch {
      return null;
    }
  };
  const query = new URLSearchParams(location.search).get("lang");
  let lang = query ?? stored() ?? (navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en");
  const toggle = document.getElementById("lang");
  const apply = () => {
    const chinese = lang === "zh";
    const table = chinese ? zh : en;
    document.documentElement.lang = chinese ? "zh-CN" : "en";
    for (const node of nodes) {
      node.innerHTML = table[node.dataset.i18n] ?? en[node.dataset.i18n];
    }
    document.title = chinese ? "s1code · 很多 Agent，一个安静的窗口。" : "s1code · Many agents. One quiet window.";
    toggle.textContent = chinese ? "English" : "中文";
    toggle.lang = chinese ? "en" : "zh-CN";
  };
  toggle.addEventListener("click", () => {
    lang = lang === "zh" ? "en" : "zh";
    try {
      localStorage.setItem("lang", lang);
    } catch {}
    apply();
  });
  apply();
})();
