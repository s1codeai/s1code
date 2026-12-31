import { AGENTS, grid, tasks, type Agent } from "../agents.ts";
import { layersArt, trackArt } from "../art.ts";
import { MEASURED } from "../numbers.ts";
import {
  LATEST,
  REPO,
  T3,
  apple,
  document,
  icon,
  logo,
  mark,
  translator,
  wordmark,
  type Lang,
} from "../ui.ts";
import { appWindow, type Scene } from "../window.ts";

const { launch, memory, cpu, power, processes, server, version } = MEASURED;
const INSTALL = `curl -fsSL ${LATEST}/install.sh | sh -s -- --for you@example.com`;
const DRIFT = [0.05, 0.42, 0.2, 0.5, 0.12, 0.62, 0.3, 0.16];

export const home = (lang: Lang, styles: string, script: string) => {
  const t = translator(lang);
  const other = lang === "zh" ? "en" : "zh";
  const cars = grid(tasks(t));
  const changelog = `${REPO}/releases`;
  const link = (href: string, text: string) => `<a class="u" href="${href}">${text}</a>`;
  const download = (id: string) =>
    `<a class="btn" ${id} href="${LATEST}/s1code-macos-arm64.dmg">${apple}<span>${t("Download for macOS", "下载 macOS 版")}</span></a>`;

  const share = (mb: number) => `calc((100% - 20px) * ${(mb / memory.five).toFixed(4)})`;
  const memoryRow = (name: string, mb: number, agents: Agent[]) =>
    `<div class="ln"><i style="--c:var(--f1);width:${share(memory.idle)}">${name}<span>${mb} MB</span></i>${agents
      .map(
        (agent) =>
          `<i style="--c:${agent === "codex" ? "var(--f3)" : AGENTS[agent].color};width:${share((mb - memory.idle) / agents.length)}"></i>`,
      )
      .join("")}</div>`;
  const figure = (name: string, value: number, unit: string) =>
    `<div><dt>${name}</dt><dd>${value}<small>${unit}</small></dd></div>`;

  const lane = (index: number, color: string, ink: string, body: string) => {
    const [start, reach] = [DRIFT[index]!, index % 2 ? -0.31 : 0.31];
    const at = (x: number) =>
      `calc(${Math.min(1, Math.max(0, x)).toFixed(2)} * (100vw - 100% - 16px))`;
    return `<div class="ln"><div style="--c:${color};--k:${ink};--from:${at(start - reach)};--to:${at(start + reach)};transform:translateX(${at(start)})">${body}</div></div>`;
  };

  const scenes: [Scene, string, string][] = [
    [
      "project",
      t("Projects", "项目"),
      t(
        "Give a project the goal. It starts the chats it needs, on the agents that suit the work, and comes back when there is a result or a decision that is yours.",
        "把目标交给项目，它会按需要开对话、选合适的智能体。有了结果，或者遇到该你决定的事，它才来找你。",
      ),
    ],
    [
      "chat",
      t("Chats and changes", "对话与改动"),
      t(
        "Each step an agent takes is one gray line. The answer stays large, and the diff, files and terminal sit next to it.",
        "智能体的每一步只占一行灰字，结论始终最醒目，改动、文件和终端就在旁边。",
      ),
    ],
    [
      "machines",
      t("Machines", "机器"),
      t(
        "Add a server or a second computer over SSH, S1 Connect, Tailscale or a link. Its chats appear in the same list.",
        "用 SSH、S1 Connect、Tailscale 或邀请链接加上服务器和另一台电脑，它们的对话出现在同一个列表里。",
      ),
    ],
  ];

  const body = `<header><div class="w">${wordmark(`/${lang}`)}<nav><a href="#performance">${t("Performance", "性能")}</a><a href="${changelog}">${t("Changelog", "更新记录")}</a><a href="${REPO}">GitHub</a><a class="now" href="#download">${t("Download", "下载")}</a></nav></div></header><main>
<div class="hero">${trackArt("a", cars, t("Agents running through the s1code mark", "智能体在 s1code 标志里跑"))}<div class="w"><h1>${t("Every agent.<br>Native speed.", "所有智能体，<br>原生速度。")}</h1><p class="lead">${t(`s1code runs Claude Code, Codex, Gemini and your other agents side by side in one native app. It opens in <b>${launch} ms</b>, and with five chats streaming the app itself takes <b>${memory.five} MB</b> of memory.`, `s1code 让 Claude Code、Codex、Gemini 等智能体在一个原生应用里同时干活。<b>${launch} 毫秒</b>打开，5 个对话一起输出时，应用自己只占 <b>${memory.five} MB</b> 内存。`)}</p><div class="act">${download("data-download")}<a class="btn ghost" href="#performance">${t("See the numbers", "看实测数据")}</a></div><p class="fine">${t(`macOS 14 or later, Apple silicon. Also for ${link(`${LATEST}/s1code-macos-x64.dmg`, "Intel Macs")} and ${link(`${LATEST}/s1code-windows-x64-setup.exe`, "Windows (preview)")}.`, `macOS 14 及以上，Apple 芯片。另有 ${link(`${LATEST}/s1code-macos-x64.dmg`, "Intel 版")}和 ${link(`${LATEST}/s1code-windows-x64-setup.exe`, "Windows 预览版")}。`)}</p></div></div>
<div class="w shot" role="img" aria-label="${t("The s1code window", "s1code 窗口")}">${appWindow(t, "chat")}</div>
<section class="go" id="performance"><div class="w"><h2>${t(`Open in ${launch} ms.`, `${launch} 毫秒，打开。`)}</h2></div><div class="rows"><div class="ln" data-dash="${launch}"><div>${mark()}Code</div></div></div><div class="w note"><button type="button" data-again>${t("Again", "再跑一次")}</button><span>${t("From launch to a window on screen. The capsule crosses the page in the same time.", "从启动到窗口出现。胶囊跑完这一整条，用的就是这么久。")}</span></div></section>
<section class="mem"><div class="w hd2"><h2>${t(`Five chats,<br>${memory.five - memory.idle} MB more.`, `5 个对话，<br>只多 ${memory.five - memory.idle} MB。`)}</h2><p class="lead">${t("Memory the app itself uses, with every chat streaming at once. The agents are separate programs and are not counted.", "应用自己占用的内存，每个对话都在同时输出。智能体是各自独立的程序，没有算进来。")}</p></div>
<div class="rows" data-memory>${memoryRow(t("Idle", "空闲"), memory.idle, [])}${memoryRow(t("1 chat", "1 个对话"), memory.one, ["claude"])}${memoryRow(t("5 chats", "5 个对话"), memory.five, ["claude", "codex", "gemini", "deepseek", "opencode"])}</div>
<div class="w"><dl class="nums">${figure(t("CPU with 5 chats, of one core", "5 个对话时的 CPU，占单核"), cpu.five, "%")}${figure(t("CPU when idle", "空闲时的 CPU"), cpu.idle, "%")}${figure(t("Processor power with 5 chats", "5 个对话时的处理器功耗"), power, "mW")}${figure(t("Processes", "进程"), processes, "")}</dl><p class="how">${t(`Measured 30 December 2026 on a Mac mini (M4, 16 GB) with s1code ${version}, median of three runs. Power is what macOS reports for each process, without the display. ${link(`${REPO}#performance`, "How we measured")}`, `2026 年 12 月 30 日在 Mac mini（M4，16 GB）上用 s1code ${version} 测量，取三轮中位数。功耗来自 macOS 的逐进程统计，不含屏幕。${link(`${REPO}#performance`, "测量方法")}`)}</p></div></section>
<section><div class="w tw"><div><h2>${t("Drawn by macOS.<br>Built in Rust.", "界面交给 macOS，<br>核心交给 Rust。")}</h2><p class="lead">${t("The window is made of real macOS views, so text, scrolling and animation come from the system. The browser panel uses the WebKit already in your Mac.", "窗口由真正的 macOS 视图组成，文字、滚动和动画都由系统完成。浏览器面板用的是 Mac 自带的 WebKit。")}</p></div><div class="iso">${layersArt(t)}</div></div></section>
<section><div class="w"><h2>${t("Hand over the goal.<br>Keep the decisions.", "目标交出去，<br>决定留给自己。")}</h2><div class="tabs">${scenes.map(([scene, name], i) => `<button type="button" data-scene="${scene}" aria-pressed="${!i}">${name}</button>`).join("")}</div>${scenes.map(([scene, , caption], i) => `<div data-view="${scene}"${i ? " hidden" : ""}><div class="shot">${appWindow(t, scene)}</div><p class="lead cap">${caption}</p></div>`).join("")}</div></section>
<section><div class="w"><h2>${t("The agents you already use.", "你在用的智能体，都能跑。")}</h2></div><div class="rows" id="rows">${Object.values(
    AGENTS,
  )
    .map((agent, i) =>
      lane(
        i,
        agent.color,
        agent.ink,
        `${logo(agent.logo)}${agent.name}<code>${agent.command}</code>`,
      ),
    )
    .join(
      "",
    )}${lane(7, "var(--f1)", "var(--on)", `${icon("plus")}${t("Any agent that speaks ACP", "任何支持 ACP 的智能体")}<code>${t("your command", "你的命令")}</code>`)}</div><div class="w"><p class="lead after">${t("s1code starts the tools you have installed, with the sign-ins, subscriptions, hooks and MCP servers you already set up.", "s1code 直接启动你装好的工具，沿用现有的登录、订阅、hooks 和 MCP server。")}</p></div></section>
<section><div class="w hd2"><h2>${t(`${server} MB<br>on a server.`, `放在服务器上，<br>只占 ${server} MB。`)}</h2><p class="lead">${t("Agents can keep working on another machine while your laptop is closed. The part of s1code that runs there has no window. The whole lane below is 1 GB of memory; the sliver on the left is s1code.", "合上笔记本，智能体也能在别的机器上接着干。s1code 装在那边的部分没有窗口。下面整条道是 1 GB 内存，最左边那一小条就是它。")}</p></div>
<div class="rows sr"><div class="ln"><div style="--c:var(--f1);width:calc((100% - 16px) * ${(server / 1024).toFixed(5)})"></div><p>${server} MB<span>1 GB</span></p></div></div>
<div class="w"><div class="term"><code tabindex="0"><i>$ </i><span data-command>${INSTALL}</span></code><button type="button" data-copy="${t("Copied", "已复制")}">${t("Copy", "复制")}</button></div></div></section>
<section class="ty"><div class="w"><h2 lang="en">Inspired by T3 Code.</h2><p class="lead">${t(`The way chats start, follow and lead other chats in s1code comes from T3 Code’s orchestrator. Thank you to the ${link(T3, "T3 Code")} team for building it in the open.`, `s1code 里一个对话怎么派活、跟进和带领其他对话，用的就是 T3 Code 的 orchestrator 逻辑。感谢 ${link(T3, "T3 Code")} 团队把它开源。`)}</p></div></section>
<section class="end" id="download"><div class="w">${trackArt("b", cars)}<h2>${t("Start one more.", "再开一个。")}</h2><div class="act">${download("data-download")}<a class="btn ghost" data-windows href="${LATEST}/s1code-windows-x64-setup.exe">Windows</a><a class="btn ghost" href="${REPO}#remote-machines">${t("Linux server", "Linux 服务器")}</a></div><p class="fine">${t("Free and open source.", "免费，开源。")}</p></div></section></main>
<footer><div class="w"><a href="${REPO}/blob/main/LICENSE">${t("MIT License", "MIT 许可证")}</a><a href="${REPO}">GitHub</a><a href="${changelog}">${t("Changelog", "更新记录")}</a><a href="/privacy">${t("Privacy", "隐私")}</a><a href="/${other}" hreflang="${other}">${t("中文", "English")}</a></div></footer>`;

  return document({
    lang,
    path: `/${lang}`,
    title: t("s1code · Every agent. Native speed.", "s1code · 所有智能体，原生速度。"),
    description: t(
      `Run Claude Code, Codex, Gemini and your other coding agents side by side in one native app. Opens in ${launch} ms, ${memory.five} MB of memory with five chats streaming.`,
      `让 Claude Code、Codex、Gemini 等智能体在一个原生应用里同时干活。${launch} 毫秒打开，5 个对话同时输出时只占 ${memory.five} MB 内存。`,
    ),
    styles,
    script,
    head: `<link rel="canonical" href="https://s1code.dev/${lang}"><link rel="alternate" hreflang="en" href="https://s1code.dev/en"><link rel="alternate" hreflang="zh" href="https://s1code.dev/zh"><link rel="alternate" hreflang="x-default" href="https://s1code.dev/">`,
    body,
  });
};
