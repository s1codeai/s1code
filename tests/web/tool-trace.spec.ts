import { expect, test, type Locator, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { markDone, openSegments, pickScenario, startScenario, topmostWorked } from "./scenarios";

async function selectedChat(page: Page) {
  const row = page.getByTestId("sidebar").locator('[data-testid^="thread-thr_"][aria-selected="true"]');
  const id = await row.getAttribute("data-testid");
  if (!id) throw new Error("Missing selected conversation");
  return { row: page.getByTestId(id), threadId: id.slice("thread-".length) };
}

function imageReads(page: Page) {
  const requests: { op: string; thread_id: string; path?: string; index?: number }[] = [];
  page.on("websocket", (socket) => {
    if (!socket.url().includes("/s1-dev/socket")) return;
    socket.on("framesent", ({ payload }) => {
      const { op, params } = JSON.parse(String(payload));
      if (op?.endsWith(".image.read")) requests.push({ op, ...params });
      if (op === "asset.url" && params.subject.kind === "workspace") {
        requests.push({ op, path: params.subject.path, thread_id: params.subject.threadId });
      }
    });
  });
  return async () => {
    const { row, threadId } = await selectedChat(page);
    return { row, reads: () => requests.filter(request => threadId === request.thread_id) };
  };
}

test("the file panel isolates workspace HTML and saves the original document", async ({ page }) => {
  await openSeededThread(page);
  await page.keyboard.press("ControlOrMeta+Shift+f");
  await page.getByTestId("file-dir-docs").click();
  await page.getByTestId("file-tree-docs/report.html").click();
  const frame = page.getByTestId("file-html").locator("iframe");
  await expect(frame).toHaveAttribute("sandbox", /allow-scripts/);
  await expect(frame.contentFrame().getByRole("heading", { name: "Import diagnostics" })).toBeVisible();
  const download = page.waitForEvent("download");
  await page.getByTestId("file-download").click();
  expect((await download).suggestedFilename()).toBe("report.html");
});

test("every expandable step shows its chevron on hover and keeps it while open", async ({ page }) => {
  await openSeededThread(page);
  const chat = page.getByTestId("conversation");
  const chevron = (row: Locator) => row.getByTestId("step-chevron");
  const rest = () => page.mouse.move(4, 4);
  const worked = await topmostWorked(chat);
  await rest();
  await expect(chevron(worked)).toHaveCSS("opacity", "0");
  await worked.hover();
  await expect(chevron(worked)).toHaveCSS("opacity", "1");
  await worked.click();
  await rest();
  await expect(chevron(worked)).toHaveCSS("opacity", "1");
  const segment = chat.locator('[data-testid="trace-segment"][aria-expanded="false"]').filter({ visible: true }).first();
  await expect(chevron(segment)).toHaveCSS("opacity", "0");
  await segment.hover();
  await expect(chevron(segment)).toHaveCSS("opacity", "1");
});

test("an image can open before its first read and late Git status does not reload it", async ({ page }) => {
  const publishStatus = new Map<string, () => void>();
  const firstRead = Promise.withResolvers<() => void>();
  const reads: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let seq = 0;
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "asset.url" && params.purpose === "view" && params.subject.path?.endsWith("/parser-flow.svg")) {
        reads.push(params.subject.threadId);
        if (reads.length === 1) return firstRead.resolve(() => server.send(data));
      }
      server.send(data);
    });
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.result?.env_seq != null) seq = frame.result.env_seq;
      if (frame.stream === "env") seq = frame.seq;
      if (frame.event?.type === "thread_upserted") {
        const thread = frame.event.thread;
        delete thread.git_status;
        publishStatus.set(thread.thread_id, () => {
          const git_status = { branch: "main", head_sha: "a".repeat(40), dirty_files: 1 };
          route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "thread_upserted",
            thread: { ...thread, git_status, title: "Git status arrived" } } }));
        });
      }
      route.send(JSON.stringify(frame));
    });
  });
  await startScenario(page, "render", "Render the samples");
  const load = await firstRead.promise;
  const open = page.getByRole("button", { name: "Preview Parser flow", exact: true });
  await expect(open).toBeVisible();
  await open.click();
  const preview = page.getByTestId("markdown-image-preview");
  await expect(preview).toBeVisible();
  await expect(open.locator("..").getByTestId("markdown-image-quote")).toHaveCount(0);
  load();
  await expect(preview.getByRole("img", { name: "Parser flow" })).toBeVisible();
  const downloading = page.waitForEvent("download");
  await preview.getByTestId("result-download").click();
  expect((await downloading).suggestedFilename()).toBe("parser-flow.svg");
  await preview.getByTestId("dialog-close").click();
  await expect(preview).toBeHidden();
  const image = page.getByTestId("markdown-image").filter({ visible: true });
  await expect(image).toHaveAccessibleName("Parser flow");
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  const { threadId } = await selectedChat(page);
  const publish = publishStatus.get(threadId);
  if (!publish) throw new Error("Missing image thread");
  expect(reads.filter(id => id === threadId)).toHaveLength(1);
  publish();
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName("Git status arrived");
  await expect(image).toHaveAccessibleName("Parser flow");
  expect(reads.filter(id => id === threadId)).toHaveLength(1);
});

test("a Markdown image survives returning to the chat without fetching the same file again", async ({ page }) => {
  const selected = imageReads(page);
  await startScenario(page, "render", "Render the samples");
  const image = page.getByTestId("markdown-image").filter({ visible: true });
  await expect(image).toHaveAccessibleName("Parser flow");
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  const { row, reads } = await selected();
  const matching = () => reads().filter(request => request.path?.endsWith("parser-flow.svg"));
  const original = await image.locator("img").getAttribute("src");
  expect(matching()).toHaveLength(1);
  await page.getByTestId("nav-new").click();
  await expect(image).toHaveCount(0);
  await row.click();
  await expect(image).toHaveAccessibleName("Parser flow");
  await expect(image.locator("img")).toHaveAttribute("src", original!);
  expect(matching()).toHaveLength(1);
});

for (const locale of ["en", "zh-CN"]) {
  test(`model selection drives real tool results and follow-up scrolling in ${locale}`, async ({ page }, testInfo) => {
    const selected = imageReads(page);
    await page.addInitScript((lang) => {
      localStorage.setItem("nsh:dev.s1code.app:locale", lang);
      localStorage.setItem("nsh:dev.s1code.app:theme", lang === "en" ? "light" : "dark");
    }, locale);
    await page.goto("/");
    await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
    await page.getByTestId("nav-new").click();
    await page.getByTestId("new-agent-menu").click();
    await page.getByTestId("new-agent-fake").click();
    await expect(page.getByTestId("model-import-stream")).toBeVisible();
    await pickScenario(page, "tools-rich");
    const prompt = "Review these changes";
    await page.locator("textarea").fill(prompt);
    await page.getByTestId("new-send").click();
    await expect(page.getByText("Tool inspection complete. One command failed.", { exact: true }).filter({ visible: true })).toBeVisible({ timeout: 15000 });
    const { reads } = await selected();
    if (locale === "zh-CN") {
      await page.setViewportSize({ width: 440, height: 820 });
      await expect(page.getByRole("button", { name: "打开左栏", exact: true })).toBeVisible();
    }
    const worked = page.getByTestId("worked");
    await expect(worked).toHaveAttribute("aria-expanded", "false");
    const thumbnail = page.getByTestId("viewed-image-thumbnail").filter({ visible: true });
    await expect(thumbnail).toHaveCount(1);
    await expect.poll(async () => (await thumbnail.boundingBox())?.height).toBeLessThanOrEqual(160);
    expect(reads().some(read => read.op === "tool.output.image.read")).toBe(false);
    await thumbnail.click();
    await expect(page.getByTestId("viewed-image-thumbnail-preview")).toBeVisible();
    await page.getByTestId("dialog-close").click();
    await expect(page.getByTestId("viewed-image-thumbnail-preview")).toHaveCount(0);
    await thumbnail.screenshot({ path: testInfo.outputPath("thumbnail.png") });
    const toolImages = page.getByTestId("tool-images-toggle").filter({ visible: true });
    await expect(toolImages).toHaveAttribute("aria-expanded", "false");
    await toolImages.click();
    const firstImage = page.getByTestId("tool-image-thumbnail").filter({ visible: true }).first();
    await expect(firstImage).toBeVisible();
    const quoted = page.getByTestId("composer-bar-attachments");
    const addImage = page.getByTestId("tool-image-thumbnail-quote").filter({ visible: true }).first();
    await firstImage.hover();
    await addImage.click();
    await expect(quoted).toBeVisible();
    await firstImage.hover();
    await addImage.click();
    const remove = quoted.locator('[data-testid$="-remove"]');
    await expect(remove).toHaveCount(1);
    await remove.click();
    await expect(quoted).toHaveCount(0);
    await toolImages.click();
    await expect(page.getByTestId("tool-image-thumbnail")).toBeHidden();
    await expect(worked).toHaveAttribute("aria-expanded", "false");
    await expect(worked).not.toContainText(/failed|失败/i);
    await worked.click();
    await openSegments(page.getByTestId("conversation"));
    await expect(page.getByTestId("conversation").getByText(/exit 1|退出码 1|1 failed|1 项失败/)).toHaveCount(0);
    const failure = page.getByRole("button", { name: /cargo test --color always/ });
    await expect(failure).toHaveAccessibleName(locale === "en" ? "Ran cargo test --color always" : "运行 cargo test --color always");
    await failure.click();
    await expect(failure).toHaveAccessibleName(locale === "en" ? "Ran cargo test --color always, failed" : "运行 cargo test --color always，失败");
    const output = page.getByTestId("stream-output").filter({ visible: true });
    await expect(output).toContainText("Last assertion failed");
    await expect.poll(() => output.evaluate(node => node.scrollHeight - node.scrollTop - node.clientHeight)).toBeLessThan(2);
    await output.hover();
    await expect(output.getByTestId("tool-output-actions")).toBeInViewport();
    await failure.click();
    await expect(output).toHaveCount(0);
    const tasks = page.getByRole("button", { name: locale === "en" ? "Tasks 1/2, Review failure" : "任务 1/2，Review failure" });
    const searchRow = page.getByRole("button", { name: locale === "en" ? "Searched parser documentation" : "搜索 parser documentation", exact: true });
    const imageRow = page.getByRole("button", {
      name: locale === "en" ? "Read parser-flow.svg" : "读取 parser-flow.svg",
      exact: true,
    });
    for (const [row, detail, image] of [
      [tasks, page.getByText("Inspect results", { exact: true }), "tasks"],
      [searchRow, page.getByTestId("tool-web-results"), "web-search"],
      [imageRow, page.getByTestId("viewed-image"), "workspace-image"],
      [page.getByRole("button", { name: /https:\/\/example.com\/parser/ }), page.getByText("Parser reference", { exact: true }), "web-fetch"],
      [page.getByRole("button", { name: /images · preview/ }), page.getByTestId("tool-image"), "mcp-image"],
    ] as const) {
      await expect(detail).toHaveCount(0);
      await row.click();
      await expect(detail).toBeVisible();
      if (row === searchRow) {
        await expect(detail.getByText("Convert a source line into a key and value.")).toBeVisible();
        await expect(detail.getByText(locale === "en" ? "Search result" : "搜索结果", { exact: true })).toBeVisible();
        const url = "https://example.com/parser";
        await expect.soft(detail.getByText(url, { exact: true })).toBeVisible();
        await page.context().route(url, route => route.fulfill({ body: "Parser reference" }));
        const popup = page.context().waitForEvent("page");
        await detail.getByRole("button", { name: "Parser documentation" }).click({ modifiers: ["Control"] });
        const result = await popup;
        await result.waitForURL(url);
        await result.close();
      }
      if (image === "mcp-image") {
        const container = detail.getByTestId("tool-output-image");
        await expect(container).toBeVisible();
        await expect.soft(container).toHaveAccessibleName(locale === "en" ? "Tool output image" : "工具输出图片");
        await expect.poll(() => container.locator("img").evaluate((node) => (node as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);
      }
      if (row === imageRow) {
        await expect.poll(async () => (await detail.boundingBox())?.height).toBeLessThanOrEqual(256);
        expect(reads().filter(read => read.op === "tool.viewed.image.read")).toHaveLength(1);
        expect(reads().some(read => read.path === "parser-flow.svg")).toBe(false);
      }
      await detail.scrollIntoViewIfNeeded();
      await page.screenshot({ path: testInfo.outputPath(`${image}.png`) });
      await row.click();
      await expect(detail).toHaveCount(0);
    }
    const compare = page.getByRole("button", { name: /images · compare/ });
    await compare.click();
    const images = page.getByTestId("tool-output-image");
    await expect(images).toHaveCount(2);
    for (const index of [0, 1]) {
      await expect.soft(images.nth(index)).toHaveAccessibleName(locale === "en" ? `Tool output image ${index + 1}` : `工具输出图片 ${index + 1}`);
    }
    await compare.click();
    await expect(images).toHaveCount(0);
    const toolReads = () => reads().filter(read => read.op === "tool.output.image.read");
    const first = toolReads();
    expect(first.some(read => read.index === 1)).toBe(true);
    await compare.click();
    await expect(images).toHaveCount(2);
    expect(toolReads()).toEqual(first);
    await compare.click();
    await expect(images).toHaveCount(0);
    const lookup = page.getByRole("button", { name: /docs · lookup parser references/ });
    await expect(lookup).toBeVisible();
    await lookup.click();
    await expect(page.getByText("Two matches", { exact: false }).filter({ visible: true }).last()).toBeVisible();
    await expect(page.getByText(/"path": "tests\/parser.rs"/).filter({ visible: true }).last()).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("tool-trace.png") });
    await page.getByTestId("agent-menu").click();
    await pickScenario(page, "profile", "agent-menu");
    const editor = page.locator("textarea").last();
    await editor.focus();
    await page.keyboard.insertText(prompt);
    await page.keyboard.press("Enter");
    await expect(page.getByText(/"profile":"fake"/).filter({ visible: true }).last()).toBeInViewport({ timeout: 15000 });
    await expect(page.getByTestId("worked")).toHaveCount(1);
  });
}

test("a streaming command stays folded until opened, follows its output, and the working row lasts until cancellation", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await startScenario(page, "stream", "Stream the test output");
  const running = page.getByRole("button", { name: /^Running cargo/ });
  const conversation = page.getByTestId("conversation");
  const log = conversation.getByTestId("stream-output").filter({ visible: true });
  const output = conversation.getByText(/batch_\d+::parser_/).filter({ visible: true });
  const working = page.getByTestId("working").filter({ visible: true });
  await expect(running).toHaveCount(1);
  await expect(running).toHaveAttribute("aria-expanded", "false");
  await expect(output).toHaveCount(0);
  await expect(working).toBeVisible();
  await expect(working).toContainText(/Working for\s*\d+/);
  const header = await working.boundingBox();
  const line = await running.boundingBox();
  if (!header || !line) throw new Error("Activity is missing");
  expect(Math.round(line.y - header.y - header.height)).toBe(4);
  await expect(conversation.getByText("cargo", { exact: true }).filter({ visible: true })).toHaveCount(1);
  const original = await running.elementHandle();
  await running.focus();
  await running.press("Enter");
  await expect(running).toHaveAttribute("aria-expanded", "true");
  await expect(output.last()).toBeVisible();
  const visible = await log.elementHandle();
  const atBottom = (back = 0) => page.waitForFunction(({ node, back }) => {
    if (node.scrollTop <= back || node.scrollHeight - node.scrollTop - node.clientHeight >= 1) return 0;
    const offset = node.scrollTop - back;
    if (back) node.scrollTop = offset;
    return offset;
  }, { node: visible, back });
  const reading = await (await atBottom(12)).jsonValue();
  const nextBatch = async () => {
    const text = await log.textContent();
    await page.waitForFunction(({ node, previous }) => node.textContent !== previous, { node: visible, previous: text });
  };
  await nextBatch();
  await nextBatch();
  await expect.poll(() => log.evaluate((node) => node.scrollTop)).toBe(reading);
  await log.evaluate((node) => { node.scrollTop = node.scrollHeight; });
  await atBottom();
  await nextBatch();
  await atBottom();
  await running.press("Space");
  await expect(running).toHaveAttribute("aria-expanded", "false");
  await expect(output).toHaveCount(0);
  await expect(running).toHaveCount(1);
  await expect.poll(() => original?.evaluate((element) => element.isConnected)).toBe(true);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByTestId("worked")).toBeVisible();
  await expect(running).toHaveCount(0);
  await expect(working).toHaveCount(0);
});

async function distantOutput(page: Page) {
  const reads = new Set<string>();
  const waiting: { updates: number; forward: () => void }[] = [];
  let arrived = () => {};
  let updates = 0;
  let late: number | null = null;
  let silent = false;
  let unreadable = false;
  const answer = (all: boolean) => {
    while (waiting[0] && (all || updates - waiting[0].updates >= (late ?? Infinity))) waiting.shift()?.forward();
  };
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op === "command.output") reads.add(id);
      server.send(data);
    });
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const { id, event } = frame;
      const update = event?.item?.kind === "exec_command";
      if (unreadable && reads.has(id)) Object.assign(frame, { ok: false, result: undefined, error: { code: "server_busy" } });
      if (unreadable && update) event.item.status = "completed";
      const forward = () => route.send(unreadable ? JSON.stringify(frame) : data);
      if (late !== 0 && reads.has(id)) {
        waiting.push({ updates, forward });
        return arrived();
      }
      if (update && silent) return;
      forward();
      if (!update) return;
      updates++;
      answer(false);
    });
  });
  return {
    reads: () => reads.size,
    asked: () => new Promise<void>((resolve) => {
      if (waiting.length) resolve();
      else arrived = resolve;
    }),
    silence: () => { silent = true; },
    endUnreadable: () => { unreadable = true; },
    answerAfter: (count: number | null) => {
      late = count;
      answer(count === 0);
    },
  };
}

const belowTheFold = (output: Locator) => output.evaluate((node) => {
  let box = node.parentElement;
  while (box && !/auto|scroll/.test(getComputedStyle(box).overflowY)) box = box.parentElement;
  if (!box) throw new Error("Command output is not in a scroll view");
  return box.scrollHeight - box.clientHeight - box.scrollTop;
});

test("a running command shows output that takes longer to arrive than the next update", async ({ page }) => {
  const output = await distantOutput(page);
  output.answerAfter(2);
  await startScenario(page, "stream", "Watch a distant test run");
  await page.getByRole("button", { name: /^Running cargo/ }).click();
  await expect(page.getByText(/batch_0::parser_0 [\s\S]*batch_2::parser_0 /)).toBeVisible();
  await expect(page.getByRole("button", { name: /^Running cargo/ })).toBeVisible();
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByTestId("worked")).toBeVisible();
});

test("a running command keeps its newest output in view when the output arrives after its row", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const output = await distantOutput(page);
  await startScenario(page, "stream", "Follow a distant test run");
  await page.getByRole("button", { name: /^Running cargo/ }).click();
  await output.asked();
  output.silence();
  output.answerAfter(0);
  const text = page.getByText(/batch_0::parser_0 /);
  await expect(text).toBeVisible();
  await expect.poll(() => belowTheFold(text)).toBeLessThan(2);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByTestId("worked")).toBeVisible();
});

test("a finished command opens with its whole output and opens again without asking for it", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const output = await distantOutput(page);
  output.answerAfter(0);
  await startScenario(page, "stream", "Reread a distant test run");
  const running = page.getByRole("button", { name: /^Running cargo/ });
  await running.click();
  await expect.poll(output.reads).toBeGreaterThan(0);
  await running.click();
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await page.getByTestId("worked").click();
  const command = page.getByTestId(/^step-itm_/).filter({ hasText: "cargo" }).first();
  await page.evaluate(() => {
    const shown: string[] = [];
    Object.assign(window, { shown });
    new MutationObserver(() => {
      const text = document.body.innerText.match(/parser_\d+ \.\.\. ok[\s\S]*/)?.[0];
      if (text) shown.push(text);
    }).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  output.answerAfter(null);
  const asked = output.asked();
  await command.click();
  await asked;
  output.answerAfter(0);
  const text = page.getByText(/batch_0::parser_0 /);
  await expect(text).toBeVisible();
  const shown = await page.evaluate(() => (window as unknown as { shown: string[] }).shown);
  expect(shown[0]).toMatch(/^parser_0 /);
  const reads = output.reads();
  await command.click();
  await expect(text).toHaveCount(0);
  await command.click();
  await expect(text).toBeVisible();
  expect(output.reads()).toBe(reads);
});

test("a command shows the end of its output when the rest is slow to arrive", async ({ page }) => {
  const output = await distantOutput(page);
  await startScenario(page, "stream", "Glance at a distant test run");
  await page.getByRole("button", { name: /^Running cargo/ }).click();
  await output.asked();
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await page.getByTestId("worked").click();
  await expect(page.getByText(/parser_47 \.\.\. ok\s*$/)).toBeVisible();
  await expect(page.getByText(/batch_0::parser_0 /)).toHaveCount(0);
  output.answerAfter(0);
  await expect(page.getByText(/batch_0::parser_0 /)).toBeVisible();
});

test("a finished command whose output cannot be read shows how it ended and why the rest is missing", async ({ page }) => {
  const output = await distantOutput(page);
  output.answerAfter(0);
  await startScenario(page, "stream", "Lose a distant test run");
  await page.getByRole("button", { name: /^Running cargo/ }).click();
  const start = page.getByText(/batch_0::parser_0 /);
  await expect(start).toBeVisible();
  output.endUnreadable();
  await expect(page.getByText("This machine is busy. Try again in a moment.")).toBeVisible();
  await expect(page.getByText(/parser_47 \.\.\. ok\s*$/)).toBeVisible();
  await expect(start).toHaveCount(0);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByTestId("worked")).toBeVisible();
});

test("a terminal error stays visible when its trace is folded", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN"));
  await startScenario(page, "error", "检查失败状态");
  const outcome = page.getByTestId(/^step-itm_/).filter({ visible: true });
  await expect(page.getByTestId("worked")).toHaveAttribute("aria-expanded", "false");
  await expect(outcome).toHaveCount(1);
  await expect(outcome).toContainText(/[\u3400-\u9fff]/);
  await page.getByTestId("worked").click();
  await expect(outcome).toHaveCount(1);
});

test("an idle root can switch to an installed provider and return to Fake", async ({ page }) => {
  await page.goto("/");
  const picker = page.getByTestId("agent-menu");
  await picker.click();
  const codex = page.getByTestId("agent-codex");
  test.skip(!(await codex.isEnabled()), "Requires an installed Codex CLI");
  const before = await picker.textContent();
  const boundaries = page.getByText("New context", { exact: true });
  const initialCount = await boundaries.count();
  await codex.click();
  await expect(picker).not.toHaveText(before ?? "");
  await expect(page.getByTestId("picker-card")).toBeVisible();
  await expect(boundaries).toHaveCount(initialCount);
  await page.getByTestId("agent-fake").click();
  await pickScenario(page, "delegate", "agent-menu");
  await expect(boundaries).toHaveCount(initialCount);
});

async function expandWorked(worked: Locator) {
  await expect(worked).toHaveAttribute("aria-expanded", "false", { timeout: 15000 });
  await worked.click();
}

test("tool rows stay neutral under the pointer and a chat that fits shows no edge fades", async ({ page }) => {
  const title = "Open a short trace";
  await startScenario(page, "tools", title);
  try {
    const worked = page.getByTestId("worked");
    await worked.click();
    const segment = page.getByTestId("trace-segment").filter({ visible: true }).first();
    await segment.click();
    const step = page.getByTestId(/^step-/).filter({ visible: true }).first();
    await step.hover();
    await expect(step).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    await segment.click();
    await worked.click();
    await expect(worked).toHaveAttribute("aria-expanded", "false");
    for (const edge of ["fade-top", "fade-bottom"]) await expect(page.getByTestId(edge)).toHaveCSS("opacity", "0");
  } finally {
    await markDone(page, title);
  }
});

test("short delegated results are readable without a disclosure", async ({ page }) => {
  await startScenario(page, "tools", "Review parser cases");
  const convo = page.getByTestId("conversation");
  const task = convo.getByTestId(/^subagent-itm/);
  await page.setViewportSize({ width: 360, height: 780 });
  await expect(page.getByRole("button", { name: "Open sidebar" })).toBeVisible();
  await expandWorked(convo.getByTestId("worked"));
  await expect(task).toContainText("Reviewed all three cases.");
  await task.scrollIntoViewIfNeeded();
  await expect(task).toBeInViewport();
  await expect(task).not.toHaveAttribute("aria-expanded", /./);
  await expect(convo.getByRole("button", { name: /Review parser cases, completed/ })).toHaveCount(0);
});

test("delegated results expand below their row and keep their state when the right panel opens", async ({ page }, testInfo) => {
  await startScenario(page, "tools-rich", "Review parser cases");
  const transcript = page.getByTestId("conversation");
  const worked = transcript.getByTestId("worked");
  const task = transcript.getByRole("button", { name: "Review parser cases, completed" });
  const title = task.getByText("Review parser cases", { exact: true });
  const result = task.getByTestId("subagent-result");
  await expandWorked(worked);
  await expect(result).toHaveText("Reviewed all three cases.");
  await expect(task).not.toContainText("Whitespace around the");
  await expect(result).not.toContainText("**");
  const titleBefore = await title.boundingBox();
  const previewBefore = await result.boundingBox();
  if (!previewBefore) throw new Error("Result preview missing");
  await page.mouse.move(1, 1);
  await page.screenshot({ path: testInfo.outputPath("subagent-preview.png") });
  await task.click();
  await expect(task).toHaveAttribute("aria-expanded", "true");
  await expect(task).toContainText("Whitespace around the");
  await expect(task).not.toContainText("**");
  await expect(transcript.getByText(/^Reviewed all three cases\./).filter({ visible: true })).toHaveCount(1);
  await expect.poll(() => title.boundingBox()).toEqual(titleBefore);
  const expanded = await result.boundingBox();
  if (!titleBefore || !expanded) throw new Error("Expanded result missing");
  expect(expanded.y).toBeGreaterThanOrEqual(titleBefore.y + titleBefore.height);
  expect(expanded.height).toBeGreaterThan(previewBefore.height);
  await page.mouse.move(1, 1);
  await page.screenshot({ path: testInfo.outputPath("subagent-full-result.png") });
  await worked.click();
  await expect(task).toHaveCount(0);
  await expect(transcript.getByTestId("trace-segment").filter({ visible: true })).toHaveCount(0);
  await expandWorked(worked);
  await expect(task).toHaveAttribute("aria-expanded", "true");
  await page.getByTestId("toggle-workbench").click();
  await expect(page.getByTestId("workbench-launcher")).toBeVisible();
  await expect(task).toHaveAttribute("aria-expanded", "true");
});

test("a delegation group keeps its header in place and opens each child thread", async ({ page }, testInfo) => {
  await startScenario(page, "worktree", "Review both sandbox edits");
  const convo = page.getByTestId("conversation");
  const group = convo.getByTestId("subagent-group");
  const first = convo.getByRole("link", { name: "Sandbox worktree A, completed" });
  const second = convo.getByRole("link", { name: "Sandbox worktree B, completed" });
  await expect(convo.getByText("Received the delegated task update.", { exact: true }).filter({ visible: true })).toHaveCount(2, { timeout: 20000 });
  await expect(convo.getByTestId("working")).toHaveCount(0);
  await expandWorked(await topmostWorked(convo));
  await Promise.all([first, second].map(child => expect(child).toBeVisible({ timeout: 15000 })));
  await group.scrollIntoViewIfNeeded();
  await expect(group).toHaveAttribute("aria-expanded", "true");
  await expect(group).not.toContainText("completed");
  const title = group.getByText("2 subagents", { exact: true });
  const before = await title.boundingBox();
  await group.click();
  await expect(first).toHaveCount(0);
  await expect(second).toHaveCount(0);
  await expect(group).toContainText("2 completed");
  await expect.poll(() => title.boundingBox()).toEqual(before);
  await page.screenshot({ path: testInfo.outputPath("subagents-folded.png") });
  await group.click();
  await expect(first).toBeVisible();
  await expect.poll(() => title.boundingBox()).toEqual(before);
  await page.screenshot({ path: testInfo.outputPath("subagents-expanded.png") });
  await first.click();
  await expect(page.getByTestId("workbench").getByTestId("side-chat-title")).toContainText("Sandbox worktree A");
  await expect(page.getByTestId("thread-title")).toContainText("Review both sandbox edits");
});

async function openWorkbenchTerminal(page: Page) {
  await startScenario(page, "tools", "Inspect the workbench selection");
  await expect(page.getByTestId("worked")).toBeVisible();
  const modifier = await page.evaluate(() => navigator.platform.startsWith("Mac") ? "Meta" : "Control");
  await page.keyboard.press(`${modifier}+j`);
  const terminal = page.getByTestId("terminal-view");
  await expect(terminal).toBeVisible();
  await terminal.locator("input, textarea").focus();
  return { terminal, modifier };
}

function selectTerminalOutput(output: Locator) {
  return output.evaluate((element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
  });
}

test("terminal text opens the app context menu and the floating trigger keeps the selected text", async ({ page }) => {
  const response = await page.request.get("/");
  expect((await response.text()).includes("terminal-context-trigger")).toBe(false);

  const { terminal } = await openWorkbenchTerminal(page);
  const output = terminal.getByText("selected-terminal-output", { exact: true });
  await page.keyboard.type("printf 'selected-%s-output\\n' terminal");
  await page.keyboard.press("Enter");
  await expect(output).toBeVisible();

  await output.click({ button: "right" });
  await expect(page.getByTestId("terminal-copy")).toBeVisible();
  await expect(page.getByTestId("terminal-add-to-chat")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("terminal-copy")).toBeHidden();

  const box = await terminal.boundingBox();
  if (!box) throw new Error("Missing terminal bounds");
  for (const y of [Math.round(box.height / 2), Math.round(box.height - 8)]) {
    await terminal.click({ button: "right", position: { x: 32, y } });
    const paste = page.getByTestId("terminal-paste");
    await expect(paste).toBeVisible();
    await expect(page.getByTestId("terminal-clear")).toBeInViewport({ ratio: 1 });
    const pasteBox = await paste.boundingBox();
    expect(Math.abs(pasteBox!.y - (box.y + y))).toBeLessThan(160);
    await page.keyboard.press("Escape");
    await expect(paste).toBeHidden();
  }

  await selectTerminalOutput(output);
  const actions = page.getByRole("button", { name: "Selection actions", exact: true });
  await expect(actions).toBeVisible();
  await output.click({ button: "right" });
  await expect(page.getByTestId("terminal-copy-selection")).toBeVisible();
  await expect(page.getByTestId("terminal-add-to-chat")).toBeEnabled();
  await page.keyboard.press("Escape");
  await actions.click();
  await page.getByTestId("terminal-selection-add-to-chat").click();
  await expect(actions).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => localStorage.getItem("nsh:dev.s1code.app:composer-drafts"))).toContain('"text":"selected-terminal-output"');
});

for (const locale of ["en", "zh-CN"]) {
  test(`clearing terminal selection takes away adding context in ${locale}`, async ({ page }, testInfo) => {
    await page.addInitScript((lang) => {
      localStorage.setItem("nsh:dev.s1code.app:locale", lang);
      localStorage.setItem("nsh:dev.s1code.app:theme", "light");
    }, locale);
    const { terminal } = await openWorkbenchTerminal(page);
    await page.keyboard.type("printf 'selected-%s-output\\n' terminal");
    await page.keyboard.press("Enter");
    const output = terminal.getByText("selected-terminal-output", { exact: true });
    await expect(output).toBeVisible();
    const actions = page.getByTestId("terminal-selection-actions");
    await selectTerminalOutput(output);
    await expect(actions).toBeVisible();
    const bounds = await terminal.boundingBox();
    if (!bounds) throw new Error("Terminal is outside the viewport");
    await terminal.click({ position: { x: 40, y: bounds.height - 25 } });
    await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe("");
    try {
      await expect(actions).toHaveCount(0);
    } finally {
      await page.screenshot({ path: testInfo.outputPath("terminal-deselected.png") });
    }
    await output.click({ button: "right" });
    await expect(page.getByTestId("terminal-copy")).toBeVisible();
    await expect(page.getByTestId("terminal-add-to-chat")).toHaveCount(0);
    await expect(page.getByTestId("terminal-add-to-side-chat")).toHaveCount(0);
    await page.keyboard.press("Escape");

    await selectTerminalOutput(output);
    await expect(actions).toBeVisible();
    await page.evaluate(() => window.getSelection()?.removeAllRanges());
    await expect(actions).toHaveCount(0);
    await expect.poll(() => page.evaluate(() => localStorage.getItem("nsh:dev.s1code.app:composer-drafts") ?? "")).not.toContain('"kind":"terminal"');
  });
}

test("shift-click in the diff gutter saves both added lines as a single context chip", async ({ page }) => {
  const { terminal, modifier } = await openWorkbenchTerminal(page);
  await page.keyboard.type("test -f .s1-fake-sandbox && printf 'first added line\\nsecond added line\\n' > fixture/modify.txt && printf 'diff-%s-ready\\n' selection");
  await page.keyboard.press("Enter");
  await expect(terminal.getByText("diff-selection-ready", { exact: true })).toBeVisible();
  await page.keyboard.press(`${modifier}+Shift+d`);
  await page.getByTestId("diff-scope-trigger").click();
  await page.getByTestId("diff-scope-uncommitted").click();
  const diff = page.getByTestId("workbench-diff");
  const first = diff.getByText("first added line", { exact: true });
  const second = diff.getByText("second added line", { exact: true });
  const gutter = async (line: Locator) => {
    const bounds = await line.boundingBox();
    const pane = await diff.boundingBox();
    if (!bounds || !pane) throw new Error("Diff line is outside the viewport");
    return { x: pane.x + 43, y: bounds.y + bounds.height / 2 };
  };
  const expand = page.getByTestId("diff-file-toggle-fixture/modify.txt");
  await expect(expand).toHaveAccessibleName("Collapse file");
  await expect(first).toBeVisible();
  const start = await gutter(first);
  const end = await gutter(second);
  await page.mouse.click(start.x, start.y);
  await page.keyboard.down("Shift");
  await page.mouse.click(end.x, end.y);
  await page.keyboard.up("Shift");
  await page.getByRole("button", { name: "Selection actions", exact: true }).click();
  await page.getByTestId("diff-add-to-chat").click();
  await expect.poll(() => page.evaluate(() => localStorage.getItem("nsh:dev.s1code.app:composer-drafts"))).toContain('"rangeLabel":"+1 to +2"');
  const savedDraft = await page.evaluate(() => localStorage.getItem("nsh:dev.s1code.app:composer-drafts"));
  expect(savedDraft).toContain("+first added line\\n+second added line");
});

test("picker favorites share state with the agent list and follow visible shortcuts", async ({ page }) => {
  await page.goto("/");
  const trigger = page.getByTestId("agent-menu");
  await trigger.click();
  const fake = page.getByTestId("agent-fake");
  const openSearch = page.getByTestId("picker-open-search");
  const search = page.getByTestId("picker-search").locator("input");
  await openSearch.click();
  await search.fill("profile");
  const row = page.getByTestId("model-profile");
  await row.hover();
  const favorite = page.getByTestId("favorite-profile");
  await favorite.click();
  await expect(favorite).toHaveAttribute("aria-label", "Remove from favorites");
  await expect(trigger).not.toContainText("profile");
  await page.keyboard.press("Escape");

  await trigger.click();
  await expect(page.getByTestId("permission-menu")).toBeVisible();
  await expect(page.getByTestId("picker-speed")).toBeDisabled();
  await openSearch.click();
  await page.getByTestId("agent-favorites").click();
  await expect(row).toBeVisible();
  await expect(page.getByTestId("model-import-stream")).toHaveCount(0);
  await fake.click();
  const otherModel = page.getByTestId("model-import-stream");
  await expect(otherModel).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+ArrowUp");
  await expect(otherModel).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Shift+ArrowDown");
  await expect(otherModel).toBeVisible();
  await expect(row).toBeVisible();
  await page.keyboard.press("ControlOrMeta+1");
  await expect(trigger).toContainText("profile");
  await expect(page.getByTestId("picker-card")).toBeVisible();
  await page.getByTestId("conversation").click({ position: { x: 8, y: 8 } });
  await expect(page.getByTestId("picker-panel")).toBeHidden();

  await trigger.click();
  await openSearch.click();
  await page.getByTestId("agent-favorites").click();
  await favorite.click();
  await expect(page.getByText("No favorites yet")).toBeVisible();
});

test("an answer image opens the original in a dismissible preview", async ({ page }) => {
  const title = "Preview answer images";
  await startScenario(page, "render", title);
  const image = page.getByTestId("markdown-image").filter({ visible: true });
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  await expect(image).toBeVisible();
  await image.scrollIntoViewIfNeeded();
  await expect(page.getByTestId("render-frame").locator("iframe")).toHaveCSS("opacity", "1");
  await image.click();
  const preview = page.getByTestId("markdown-image-preview");
  await expect(preview).toBeVisible();
  await expect(preview.getByRole("img", { name: "Parser flow" })).toBeVisible();
  await page.getByTestId("dialog-close").click();
  await expect(preview).toHaveCount(0);
  await expect(image).toBeVisible();
});

test("a result enlarges inside its own column and the surrounding space dismisses it", async ({ page }) => {
  await startScenario(page, "render", "Check the image with files beside it");
  const id = (name: string) => page.getByTestId(name).filter({ visible: true });
  await expect(id("copy-answer")).toBeVisible();
  await id("details-files").click();
  await expect(id("files-panel")).toBeVisible();
  const main = id("main");
  const image = id("markdown-image");
  await image.scrollIntoViewIfNeeded();
  await id("thread-title").hover();
  const bar = id("markdown-image-actions");
  await expect(bar).toHaveCSS("opacity", "0");
  await image.hover();
  await expect(bar).toHaveCSS("opacity", "1");
  const before = await main.boundingBox();
  await id("markdown-image-enlarge").click();
  const preview = id("markdown-image-preview");
  await expect(preview).toBeVisible();
  await expect.poll(() => preview.boundingBox()).toEqual(before);
  await expect(id("sidebar")).toBeVisible();
  await expect(id("files-panel")).toBeVisible();
  const body = preview.getByRole("img", { name: "Parser flow" });
  await body.click();
  await expect(preview).toBeVisible();
  const box = await preview.boundingBox();
  const close = await preview.getByTestId("dialog-close").boundingBox();
  expect(close!.x).toBeGreaterThan(box!.x + box!.width - 60);
  expect(close!.y).toBeLessThan(box!.y + 50);
  await preview.click({ position: { x: 5, y: 65 } });
  await expect(preview).toHaveCount(0);
  await image.click();
  await expect(preview).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(preview).toHaveCount(0);
  await expect(image).toBeInViewport();
});
