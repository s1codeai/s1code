import { resolve } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { call } from "./daemon";
import { pickScenario } from "./scenarios";

test("a narrow permission menu opens inside the picker and leaves it open", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 820 });
  await page.goto("/");
  await expect(page.getByTestId("permission-menu")).toHaveCount(0);
  await page.getByTestId("agent-menu").click();
  await page.getByTestId("permission-menu").click();
  const mode = page.getByTestId("permission-approvalRequired");
  await expect(mode).toBeInViewport({ ratio: 1 });
  await mode.click();
  await expect(mode).toBeHidden();
  await expect(page.getByTestId("picker-card")).toBeInViewport({ ratio: 1 });
});

async function useProvider(origin: string, id: string, instance: object, run: () => Promise<void>) {
  const mutate = async (change: object) => {
    const response = await call(origin, "settings.update", { provider_instance_mutation: { instance_id: id, ...change } });
    expect(response.ok).toBe(true);
  };
  await mutate({ operation: "create", instance });
  try {
    await run();
  } finally {
    await mutate({ operation: "remove" });
  }
}

async function levelPoint(page: Page, level: string) {
  const track = await page.getByTestId("picker-effort").boundingBox();
  const stop = await page.getByTestId(`effort-${level}`).boundingBox();
  if (!track || !stop) throw new Error(`No slider stop for ${level}`);
  return { x: stop.x + stop.width / 2, y: track.y + track.height / 2 };
}

async function pressLevel(page: Page, level: string) {
  const { x, y } = await levelPoint(page, level);
  await page.mouse.click(x, y);
}

test("a long Claude catalog reopens at the selected model and preserves its own levels", async ({ page, baseURL }) => {
  await useProvider(baseURL!, "picker-claude", {
    driver: "claude", display_name: "Claude Snapshot",
    config: { binary_path: resolve("../../crates/s1-claude/tests/support/catalog.py") },
  }, async () => {
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("nav-new").click();
    const picker = id("new-agent-menu");
    await picker.click();
    await id("picker-open-search").click();
    await id("new-agent-picker-claude").click();
    await expect(id("model-haiku")).toContainText("Haiku 5.5");
    await expect(id("picker-model-count")).toHaveText(`${await id("picker-models").getByTestId(/^model-/).count()} models`);
    const older = id("picker-models").getByTestId("model-claude-sonnet-4-6");
    await older.scrollIntoViewIfNeeded();
    await older.click();
    await expect(picker).toContainText("Sonnet 4.6");
    await expect(id("picker-card")).toBeVisible();
    await expect(id("effort-max")).toBeAttached();
    await expect(id("effort-xhigh")).toHaveCount(0);
    await pressLevel(page, "max");
    await expect(picker).toContainText("Max");
    await page.keyboard.press("Escape");
    await expect(id("picker-panel")).toBeHidden();
    await picker.click();
    await expect(id("picker-level")).toHaveText("Max");
    await id("picker-open-search").click();
    await expect(older).toBeInViewport({ ratio: 1 });
    await id("picker-back").click();
  });
});

for (const locale of ["en", "zh-CN"]) {
  test(`model and reasoning stay independent across browsing and resizing in ${locale}`, async ({ page, baseURL }, testInfo) => {
    await useProvider(baseURL!, "picker-fixture", {
      driver: "acp", display_name: "Fixture",
      config: { binary_path: resolve("../../crates/s1-daemon/tests/fixtures/acp-registry/agent.py"), launch_args: "--picker" },
    }, async () => {
      await page.addInitScript((lang) => {
        localStorage.setItem("nsh:dev.s1code.app:locale", lang);
        localStorage.setItem("nsh:dev.s1code.app:theme", lang === "en" ? "light" : "dark");
      }, locale);
      await page.goto("/");
      const id = (name: string) => page.getByTestId(name);
      await id("nav-new").click();
      const picker = id("new-agent-menu");
      await picker.click();
      await id("picker-open-search").click();
      await id("new-agent-picker-fixture").click();
      const row = id("picker-models").getByTestId("model-fixture");
      const hint = id("hint-text").filter({ visible: true });
      await row.hover();
      await expect(hint).toHaveCount(1);
      await expect(hint).toContainText("Fixture Model");
      await id("favorite-fixture").hover();
      await expect(hint).toHaveCount(1);
      await expect(hint).toHaveText(locale === "en" ? "Favorite model" : "收藏模型");
      await page.screenshot({ path: testInfo.outputPath("favorite.png") });
      await row.click();
      await expect(picker).toContainText("Fixture Model");
      await expect(id("picker-card")).toBeVisible();
      await pressLevel(page, "low");
      await expect(id("picker-level")).toHaveText(locale === "en" ? "Low" : "低");
      await expect(id("picker-effort")).toBeFocused();
      await page.keyboard.press("ArrowRight");
      await expect(id("picker-level")).toHaveText("Think longer");
      await expect(picker).toContainText("Think longer");
      await id("picker-level").hover();
      await expect(hint).toContainText("Spend more time on difficult tasks.");
      await page.screenshot({ path: testInfo.outputPath("level.png") });
      await expect(id("new-agent-menu-logo")).toBeVisible();
      const label = picker.getByText("Fixture Model", { exact: true });
      const effort = picker.getByText("Think longer", { exact: true });
      const metrics = (text: typeof label) => text.evaluate(node => {
        const { y, height } = node.getBoundingClientRect();
        const { fontSize, lineHeight } = getComputedStyle(node);
        return { y, height, fontSize, lineHeight };
      });
      expect(await metrics(effort)).toEqual(await metrics(label));
      await id("picker-open-search").click();
      await id("new-agent-fake").click();
      await expect(id("model-import-stream")).toBeVisible();
      await expect(picker).toContainText("Fixture Model");
      const search = id("picker-search").locator("input");
      await search.fill("import-stream");
      await page.setViewportSize({ width: 390, height: 720 });
      await expect(id("nav-new")).toBeHidden();
      await expect(search).toHaveValue("import-stream");
      await expect(id("model-import-stream")).toBeVisible();
      await id("picker-back").click();
      await expect(id("picker-effort")).toBeInViewport({ ratio: 1 });
      await pressLevel(page, "low");
      await expect(picker).toContainText(locale === "en" ? "Low" : "低");
      await expect(picker).toContainText("Fixture Model");
      await page.screenshot({ path: testInfo.outputPath("level-narrow.png") });
      await id("picker-open-search").click();
      await expect(search).toHaveValue("");
      await id("picker-close").click();
      await expect(id("picker-panel")).toBeHidden();
      await picker.click();
      await id("new-agent-fake").click();
      await expect(id("effort-low")).toHaveCount(0);
      await id("new-agent-picker-fixture").click();
      await expect(picker).toContainText("Fixture Model");
      await expect(id("picker-level")).toHaveText(locale === "en" ? "Low" : "低");
    });
  });
}

test("a crowded provider row scrolls under faded edges and keeps the chosen one in view", async ({ page, baseURL }, testInfo) => {
  const names = ["North", "South", "East", "West", "Upper", "Lower", "Inner", "Outer", "Final"];
  const config = { binary_path: resolve("../../crates/s1-daemon/tests/fixtures/acp-registry/agent.py"), launch_args: "--picker" };
  const within = (index: number, run: () => Promise<void>): Promise<void> => index === names.length ? run()
    : useProvider(baseURL!, `crowd-${index}`, { driver: "acp", display_name: names[index], config }, () => within(index + 1, run));
  await within(0, async () => {
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("nav-new").click();
    await id("new-agent-menu").click();
    const dock = id("new-agent-dock");
    const last = id(`new-agent-crowd-${names.length - 1}`);
    const edges = () => dock.evaluate((node) => {
      const box = [node, ...node.querySelectorAll("*")].find((entry) => entry.scrollWidth > entry.clientWidth + 1 && getComputedStyle(entry).overflowX !== "visible")!;
      const masked = [node, ...node.querySelectorAll("*")].find((entry) => getComputedStyle(entry).maskImage !== "none");
      const fades = masked ? getComputedStyle(masked).maskImage.match(/rgba\(0, 0, 0, 0\)/g)?.length ?? 0 : 0;
      return { offset: Math.round(box.scrollLeft), limit: box.scrollWidth - box.clientWidth, bar: box.offsetHeight - box.clientHeight, fades };
    });
    await expect(last).toBeEnabled();
    expect((await edges()).limit).toBeGreaterThan(40);
    await dock.hover();
    await page.mouse.wheel(0, -2000);
    await expect.poll(edges).toMatchObject({ offset: 0, bar: 0, fades: 1 });
    await page.screenshot({ path: testInfo.outputPath("start.png") });
    await page.mouse.wheel(0, 60);
    await expect.poll(async () => (await edges()).offset).toBe(60);
    expect((await edges()).fades).toBe(2);
    await page.screenshot({ path: testInfo.outputPath("middle.png") });
    const rest = async () => { const { offset, limit } = await edges(); return limit - offset; };
    await page.mouse.wheel(0, 2000);
    await expect.poll(rest).toBeLessThanOrEqual(1);
    expect((await edges()).fades).toBe(1);
    await last.click();
    await expect(id("new-agent-menu")).toContainText("Fixture Model");
    await expect(last).toContainText("Final");
    await expect.poll(rest).toBeLessThan(1);
    await expect(last).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: testInfo.outputPath("end.png") });
    await page.keyboard.press("Escape");
    await expect(id("picker-panel")).toBeHidden();
    await id("new-agent-menu").click();
    await expect(last).toBeInViewport({ ratio: 1 });
    await id("picker-open-search").click();
    await expect(last).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: testInfo.outputPath("catalog.png") });
  });
});

test("a dragged level previews on the card and commits where it is released", async ({ page, baseURL }) => {
  await useProvider(baseURL!, "picker-fixture", {
    driver: "acp", display_name: "Fixture",
    config: { binary_path: resolve("../../crates/s1-daemon/tests/fixtures/acp-registry/agent.py"), launch_args: "--picker" },
  }, async () => {
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("nav-new").click();
    const picker = id("new-agent-menu");
    await picker.click();
    await id("new-agent-picker-fixture").click();
    await expect(picker).toContainText("Fixture Model");
    await pressLevel(page, "low");
    await expect(picker).toContainText("Low");
    const from = await levelPoint(page, "low");
    const to = await levelPoint(page, "deliberate");
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps: 4 });
    await expect(id("picker-level")).toHaveText("Think longer");
    await expect(picker).toContainText("Low");
    await page.mouse.up();
    await expect(picker).toContainText("Think longer");
  });
});

test("the keyboard moves through models and typing on the card opens the search", async ({ page }) => {
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  await id("nav-new").click();
  const picker = id("new-agent-menu");
  await picker.click();
  await id("new-agent-fake").click();
  await pickScenario(page, "import-stream");
  await picker.click();
  await expect(id("picker-reel")).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(picker).not.toContainText("import-stream");
  await page.keyboard.press("ArrowLeft");
  await expect(picker).toContainText("import-stream");
  await page.keyboard.type("tools-rich");
  await expect(id("picker-search").locator("input")).toHaveValue("tools-rich");
  await page.keyboard.press("Enter");
  await expect(picker).toContainText("tools-rich");
  await expect(id("picker-card")).toBeVisible();
});

test("key steps update the model trigger while the picker is still coalescing writes", async ({ page }) => {
  const now = Date.now();
  await page.clock.install({ time: now });
  let writes = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "settings.update" && params.remember_model) writes++;
      server.send(data);
    });
  });
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  const picker = page.getByTestId("new-agent-menu");
  await picker.click();
  await page.getByTestId("new-agent-fake").click();
  await pickScenario(page, "import-stream");
  await picker.click();
  await expect(page.getByTestId("picker-reel")).toBeFocused();
  await page.clock.pauseAt(new Date(now + 60000));
  const before = writes;
  await page.keyboard.press("ArrowRight");
  await page.clock.runFor(34);
  await expect(picker).not.toContainText("import-stream");
  expect(writes).toBe(before);
  await page.keyboard.press("ArrowRight");
  await page.clock.runFor(34);
  expect(writes).toBe(before);
  await page.keyboard.press("Escape");
  await page.clock.runFor(240);
  await expect(page.getByTestId("picker-panel")).toBeHidden();
  expect(writes).toBe(before + 1);
});

test("a model chosen from a picker opened before workspace hydration belongs to the loaded workspace", async ({ page }) => {
  const ready = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let waiting = true;
    const backlog: (string | Buffer)[] = [];
    server.onMessage((data) => {
      if (waiting && JSON.parse(String(data)).result?.env_seq != null) {
        ready.resolve(() => {
          waiting = false;
          route.send(data);
          for (const frame of backlog) route.send(frame);
        });
      } else if (waiting && JSON.parse(String(data)).stream) backlog.push(data);
      else route.send(data);
    });
  });
  await page.goto("/");
  const release = await ready.promise;
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("picker-open-search").click();
  const search = page.getByTestId("picker-search").locator("input");
  await search.fill("inbox");
  await expect(page.getByTestId("model-inbox")).toHaveCount(0);
  release();
  await page.getByTestId("model-inbox").click();
  await expect(page.getByTestId("new-agent-menu")).toContainText("inbox");
});

test("a sign-in terminal opens before provider login and closes its late session", async ({ page, baseURL }) => {
  const start = Promise.withResolvers<() => void>();
  const released = Promise.withResolvers<string>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "provider.login") start.resolve(() => send({ terminal_id: "term_signin", thread_id: "", cwd: "/checkout" }));
      else if (op === "terminal.close") {
        released.resolve(params.terminal_id);
        send({});
      } else server.send(data);
    });
  });
  await useProvider(baseURL!, "login-claude", {
    driver: "claude", display_name: "Login Fixture",
    config: { binary_path: resolve("../../crates/s1-claude/tests/support/catalog.py") },
  }, async () => {
    await page.goto("/");
    await page.getByTestId("nav-settings").click();
    await page.getByTestId("settings-nav-providers").click();
    const row = page.getByTestId("provider-row-login-claude");
    await row.click();
    await page.getByTestId("provider-sign-in").click();
    const reply = await start.promise;
    const terminal = page.getByTestId("provider-login-terminal");
    await expect(terminal).toBeVisible();
    await page.getByTestId("provider-login-close").click();
    await expect(terminal).toBeHidden();
    reply();
    expect(await released.promise).toBe("term_signin");
    await expect(terminal).toBeHidden();
  });
});
